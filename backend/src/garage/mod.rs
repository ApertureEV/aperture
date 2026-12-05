//! Garage: Aperture-owned data about vehicles, keyed by `(source, car id)`.
//!
//! Profiles (nickname, note) live in `aperture.vehicle_profiles`, never in TeslaMate's tables.
//! Reading them is best effort: when the table is unavailable (no permission to create it,
//! `APERTURE_NO_MIGRATE` without a migration) cars are listed without profiles.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::appdb::AppDb;

/// Data provider (logger) of a vehicle: `ProviderId` in docs/API.md, shared with Vehicle
/// Connectivity. TODO(#67): when `connectivity::ProviderId` lands, use it here and drop this copy.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    #[default]
    Teslamate,
}

impl ProviderId {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderId::Teslamate => "teslamate",
        }
    }
}

/// Aperture-owned vehicle fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub nickname: Option<String>,
    pub note: Option<String>,
}

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.vehicle_profiles (
        source text NOT NULL,
        car_id int8 NOT NULL,
        nickname text,
        note text,
        updated_at timestamptz NOT NULL DEFAULT now(),
        PRIMARY KEY (source, car_id))",
];

pub async fn ensure_schema(app: &AppDb) -> Result<(), sqlx::Error> {
    for q in DDL {
        sqlx::query(*q).execute(app.pg()).await?;
    }
    Ok(())
}

/// Whether the table can be used, without creating it (`APERTURE_NO_MIGRATE`).
pub async fn table_exists(app: &AppDb) -> bool {
    sqlx::query("SELECT 1 FROM aperture.vehicle_profiles LIMIT 1").execute(app.pg()).await.is_ok()
}

static WARNED: AtomicBool = AtomicBool::new(false);

/// All profiles of `source`, by car id. Empty (and one warning) when the table is unavailable.
pub async fn load_all(app: &AppDb, source: ProviderId) -> HashMap<i64, Profile> {
    let rows = sqlx::query("SELECT car_id, nickname, note FROM aperture.vehicle_profiles WHERE source = $1")
        .bind(source.as_str())
        .fetch_all(app.pg())
        .await;
    match rows {
        Ok(rows) => rows
            .iter()
            .filter_map(|r| {
                Some((r.try_get::<i64, _>("car_id").ok()?, Profile { nickname: r.try_get("nickname").ok()?, note: r.try_get("note").ok()? }))
            })
            .collect(),
        Err(e) => {
            if !WARNED.swap(true, Ordering::Relaxed) {
                tracing::warn!(error = %e, "aperture.vehicle_profiles is not usable; vehicles are listed without nicknames and notes");
            }
            HashMap::new()
        }
    }
}

/// Stores (or, when both fields are empty, removes) the profile of one car.
pub async fn save(app: &AppDb, source: ProviderId, car_id: i64, p: &Profile) -> Result<(), sqlx::Error> {
    if p.nickname.is_none() && p.note.is_none() {
        sqlx::query("DELETE FROM aperture.vehicle_profiles WHERE source = $1 AND car_id = $2")
            .bind(source.as_str())
            .bind(car_id)
            .execute(app.pg())
            .await?;
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO aperture.vehicle_profiles (source, car_id, nickname, note) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (source, car_id) DO UPDATE SET nickname = EXCLUDED.nickname, note = EXCLUDED.note, updated_at = now()",
    )
    .bind(source.as_str())
    .bind(car_id)
    .bind(&p.nickname)
    .bind(&p.note)
    .execute(app.pg())
    .await?;
    Ok(())
}

/// Fills the Aperture-owned fields (nickname, note, label) of `cars` from Aperture's database.
/// Without one (or without the table) the cars keep no profile and a name-based label.
pub async fn apply_profiles(cars: &mut [crate::db::cars::Car], app: Option<&AppDb>) {
    let Some(app) = app else { return };
    let mut all = load_all(app, ProviderId::Teslamate).await;
    for c in cars.iter_mut().filter(|c| c.source == ProviderId::Teslamate) {
        let p = all.remove(&c.id).unwrap_or_default();
        c.label = label(p.nickname.as_deref(), c.name.as_deref(), c.id);
        c.nickname = p.nickname;
        c.note = p.note;
    }
}

/// `nickname ?? name ?? "Car {id}"`.
pub fn label(nickname: Option<&str>, name: Option<&str>, id: i64) -> String {
    nickname.or(name).filter(|s| !s.trim().is_empty()).map_or_else(|| format!("Car {id}"), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_fallbacks() {
        assert_eq!(label(Some("Steve's"), Some("Demo"), 1), "Steve's");
        assert_eq!(label(None, Some("Demo"), 1), "Demo");
        assert_eq!(label(None, None, 7), "Car 7");
        assert_eq!(label(None, Some(" "), 7), "Car 7");
    }
}
