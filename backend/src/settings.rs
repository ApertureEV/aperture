//! Aperture's own key/value state in `aperture.settings(key text primary key, value jsonb)`.
//!
//! The schema is created at startup when permitted. If the database is missing,
//! the role lacks permission, or `APERTURE_NO_MIGRATE` is set, values live in
//! memory only (lost on restart) and a warning is logged.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::RwLock;

use crate::appdb::AppDb;

const DDL: &[&str] =
    &["CREATE SCHEMA IF NOT EXISTS aperture", "CREATE TABLE IF NOT EXISTS aperture.settings (key text PRIMARY KEY, value jsonb NOT NULL)"];

async fn ddl(pool: &PgPool) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(pool, DDL).await?;
    Ok(())
}

/// Creates `aperture.settings` in Aperture's database.
pub async fn ensure_schema(app: &AppDb) -> Result<(), sqlx::Error> {
    ddl(app.pg()).await
}

pub struct KvStore {
    pool: Option<PgPool>,
    persistent: AtomicBool,
    memory: RwLock<HashMap<String, Value>>,
}

impl KvStore {
    pub fn memory_only() -> Self {
        Self { pool: None, persistent: AtomicBool::new(false), memory: RwLock::new(HashMap::new()) }
    }

    /// Creates the schema (unless `no_migrate`) and loads existing values from Aperture's database.
    pub async fn init(app: Option<AppDb>, no_migrate: bool) -> Self {
        let pool = app.as_ref().map(|a| a.pg().clone());
        let store = Self { pool: pool.clone(), persistent: AtomicBool::new(false), memory: RwLock::new(HashMap::new()) };
        let Some(pool) = pool else {
            tracing::warn!("no database configured; Aperture settings are kept in memory only");
            return store;
        };
        if no_migrate {
            tracing::warn!("APERTURE_NO_MIGRATE set; Aperture settings are kept in memory only");
            return store;
        }
        if let Err(e) = ddl(&pool).await {
            // The table may already exist and be usable even if CREATE SCHEMA is denied.
            tracing::warn!(error = %e, "could not create aperture schema; trying to use an existing one");
        }
        match sqlx::query_as::<_, (String, Value)>("SELECT key, value FROM aperture.settings")
            .fetch_all(&pool)
            .await
        {
            Ok(rows) => {
                store.persistent.store(true, Ordering::Relaxed);
                store.memory.write().await.extend(rows);
            }
            Err(e) => {
                tracing::warn!(error = %e, "aperture.settings is not usable; settings are kept in memory only")
            }
        }
        store
    }

    pub fn is_persistent(&self) -> bool {
        self.persistent.load(Ordering::Relaxed)
    }

    pub async fn get(&self, key: &str) -> Option<Value> {
        self.memory.read().await.get(key).cloned()
    }

    pub async fn put(&self, key: &str, value: Value) {
        if self.is_persistent()
            && let Some(pool) = &self.pool
            && let Err(e) = sqlx::query(
                "INSERT INTO aperture.settings (key, value) VALUES ($1, $2) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(key)
            .bind(&value)
            .execute(pool)
            .await
        {
            tracing::warn!(error = %e, key, "could not persist setting; kept in memory");
        }
        self.memory.write().await.insert(key.to_string(), value);
    }

    /// Writes `key` inside a caller's transaction (when persistent). Call
    /// [`KvStore::set_cached`] after the commit so readers see the new value.
    pub async fn put_in(&self, conn: &mut sqlx::PgConnection, key: &str, value: &Value) -> Result<(), sqlx::Error> {
        if self.is_persistent() {
            sqlx::query(
                "INSERT INTO aperture.settings (key, value) VALUES ($1, $2) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(key)
            .bind(value)
            .execute(conn)
            .await?;
        }
        Ok(())
    }

    /// Updates the in-memory copy only (after [`KvStore::put_in`] committed).
    pub async fn set_cached(&self, key: &str, value: Value) {
        self.memory.write().await.insert(key.to_string(), value);
    }
}

// ---------------------------------------------------------------- AppSettings

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct AppSettings {
    pub currency: String,
    pub heatmap_default_resolution: u8,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { currency: "USD".into(), heatmap_default_resolution: 9, theme: "light".into() }
    }
}

#[derive(Deserialize, Debug, Default, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct AppSettingsPatch {
    #[garde(length(min = 3, max = 3), custom(crate::api::rules::opt_text))]
    #[schema(min_length = 3, max_length = 3, pattern = "^[A-Za-z]{3}$")]
    pub currency: Option<String>,
    #[garde(range(min = 6, max = 11))]
    #[schema(minimum = 6, maximum = 11)]
    pub heatmap_default_resolution: Option<u8>,
    #[garde(length(max = 6))]
    #[schema(pattern = "^(system|dark|light)$")]
    pub theme: Option<String>,
}

impl AppSettings {
    pub async fn load(kv: &KvStore) -> Self {
        let mut s = Self::default();
        if let Some(v) = kv.get("currency").await.and_then(|v| v.as_str().map(String::from))
            && valid_currency(&v)
        {
            s.currency = v;
        }
        if let Some(v) = kv.get("heatmap_default_resolution").await.and_then(|v| v.as_u64())
            && (6..=11).contains(&v)
        {
            s.heatmap_default_resolution = v as u8;
        }
        if let Some(v) = kv.get("theme").await.and_then(|v| v.as_str().map(String::from))
            && valid_theme(&v)
        {
            s.theme = v;
        }
        s
    }

    pub fn validate_patch(p: &AppSettingsPatch) -> Result<(), String> {
        if let Some(c) = &p.currency
            && !valid_currency(c)
        {
            return Err("currency must be a 3-letter ISO 4217 code".into());
        }
        if let Some(r) = p.heatmap_default_resolution
            && !(6..=11).contains(&r)
        {
            return Err("heatmap_default_resolution must be 6..11".into());
        }
        if let Some(t) = &p.theme
            && !valid_theme(t)
        {
            return Err("theme must be system, dark or light".into());
        }
        Ok(())
    }

    pub async fn apply(kv: &KvStore, p: AppSettingsPatch) {
        if let Some(c) = p.currency {
            kv.put("currency", Value::String(c.to_ascii_uppercase())).await;
        }
        if let Some(r) = p.heatmap_default_resolution {
            kv.put("heatmap_default_resolution", Value::from(r)).await;
        }
        if let Some(t) = p.theme {
            kv.put("theme", Value::String(t)).await;
        }
    }
}

fn valid_currency(c: &str) -> bool {
    c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn valid_theme(t: &str) -> bool {
    matches!(t, "system" | "dark" | "light")
}

// ------------------------------------------------------------- DeparturePlan

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct DeparturePlan {
    pub car_id: i64,
    pub enabled: bool,
    pub time: String,
    pub days: Vec<u8>,
    pub timezone: String,
    pub target_soc: Option<u8>,
    /// "Precondition before departure" (sent to the car only via a confirmed command).
    #[serde(default)]
    pub precondition: bool,
    /// "Start charging so it's ready" (off-peak charging finished by departure).
    #[serde(default)]
    pub charge_ready: bool,
}

#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct DeparturePlanInput {
    #[garde(skip)]
    pub enabled: bool,
    #[garde(length(min = 5, max = 5))]
    #[schema(pattern = "^([01][0-9]|2[0-3]):[0-5][0-9]$")]
    pub time: String,
    #[garde(length(max = 7), inner(range(min = 0, max = 6)))]
    #[schema(max_items = 7)]
    pub days: Vec<i64>,
    #[garde(length(min = 1, max = 64), custom(crate::api::rules::text))]
    #[schema(min_length = 1, max_length = 64)]
    pub timezone: String,
    #[garde(range(min = 1, max = 100))]
    #[schema(minimum = 1, maximum = 100)]
    pub target_soc: Option<i64>,
    #[serde(default)]
    #[garde(skip)]
    pub precondition: bool,
    #[serde(default)]
    #[garde(skip)]
    pub charge_ready: bool,
}

impl DeparturePlan {
    pub fn default_for(car_id: i64) -> Self {
        Self {
            car_id,
            enabled: false,
            time: "08:00".into(),
            days: vec![1, 2, 3, 4, 5],
            timezone: "UTC".into(),
            target_soc: None,
            precondition: false,
            charge_ready: false,
        }
    }

    pub fn key(car_id: i64) -> String {
        format!("departure:{car_id}")
    }

    pub async fn load(kv: &KvStore, car_id: i64) -> Self {
        kv.get(&Self::key(car_id))
            .await
            .and_then(|v| serde_json::from_value::<DeparturePlan>(v).ok())
            .map(|mut p| {
                p.car_id = car_id;
                p
            })
            .unwrap_or_else(|| Self::default_for(car_id))
    }

    pub fn from_input(car_id: i64, i: DeparturePlanInput) -> Result<Self, String> {
        if !valid_hhmm(&i.time) {
            return Err("time must be HH:MM (00:00..23:59)".into());
        }
        // Fixed 7-day bitmap: nothing here is sized by the input (garde caps `days` at 7 too).
        if i.days.len() > 7 {
            return Err("days has at most 7 entries".into());
        }
        let mut seen = [false; 7];
        for &d in &i.days {
            let Some(slot) = usize::try_from(d).ok().and_then(|d| seen.get_mut(d)) else {
                return Err("days must be 0..6 (0 = Sunday)".into());
            };
            *slot = true;
        }
        let days: Vec<u8> = (0u8..7).filter(|d| seen[*d as usize]).collect();
        if !valid_timezone(&i.timezone) {
            return Err("timezone must be an IANA name such as Europe/Berlin".into());
        }
        let target_soc = match i.target_soc {
            Some(s) if (1..=100).contains(&s) => Some(s as u8),
            Some(_) => return Err("target_soc must be 1..100 or null".into()),
            None => None,
        };
        Ok(Self {
            car_id,
            enabled: i.enabled,
            time: i.time,
            days,
            timezone: i.timezone,
            target_soc,
            precondition: i.precondition,
            charge_ready: i.charge_ready,
        })
    }
}

fn valid_hhmm(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() != 5 || b[2] != b':' || !b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit()) {
        return false;
    }
    let h = (b[0] - b'0') * 10 + (b[1] - b'0');
    let m = (b[3] - b'0') * 10 + (b[4] - b'0');
    h < 24 && m < 60
}

/// Syntactic check of an IANA zone name (no tz database is bundled).
fn valid_timezone(tz: &str) -> bool {
    !tz.is_empty()
        && tz.len() <= 64
        && !tz.starts_with('/')
        && !tz.contains("..")
        && tz.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(time: &str, days: Vec<i64>, tz: &str, soc: Option<i64>) -> DeparturePlanInput {
        DeparturePlanInput {
            enabled: true,
            time: time.into(),
            days,
            timezone: tz.into(),
            target_soc: soc,
            precondition: false,
            charge_ready: false,
        }
    }

    #[test]
    fn departure_validation() {
        let p = DeparturePlan::from_input(1, input("07:30", vec![5, 1, 1], "America/Los_Angeles", Some(80))).unwrap();
        assert_eq!(p.days, vec![1, 5]);
        assert_eq!(p.target_soc, Some(80));
        assert!(DeparturePlan::from_input(1, input("24:00", vec![], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("7:30", vec![], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:60", vec![], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![7], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![-1], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![1; 8], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![i64::MAX], "UTC", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![], "UTC", Some(0))).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![], "UTC", Some(101))).is_err());
        assert!(DeparturePlan::from_input(1, input("07:30", vec![], "../etc", None)).is_err());
        assert!(DeparturePlan::from_input(1, input("23:59", vec![], "Etc/GMT+5", Some(100))).is_ok());
    }

    #[tokio::test]
    async fn memory_store_roundtrip() {
        let kv = KvStore::memory_only();
        assert_eq!(AppSettings::load(&kv).await, AppSettings::default());
        let patch = AppSettingsPatch { currency: Some("eur".into()), heatmap_default_resolution: Some(8), theme: None };
        AppSettings::validate_patch(&patch).unwrap();
        AppSettings::apply(&kv, patch).await;
        let s = AppSettings::load(&kv).await;
        assert_eq!(s.currency, "EUR");
        assert_eq!(s.heatmap_default_resolution, 8);
        assert!(AppSettings::validate_patch(&AppSettingsPatch { heatmap_default_resolution: Some(12), ..Default::default() }).is_err());
        assert!(AppSettings::validate_patch(&AppSettingsPatch { theme: Some("pink".into()), ..Default::default() }).is_err());

        assert_eq!(DeparturePlan::load(&kv, 3).await, DeparturePlan::default_for(3));
        let p = DeparturePlan::from_input(3, input("06:15", vec![0, 6], "UTC", None)).unwrap();
        kv.put(&DeparturePlan::key(3), serde_json::to_value(&p).unwrap()).await;
        assert_eq!(DeparturePlan::load(&kv, 3).await, p);
    }
}
