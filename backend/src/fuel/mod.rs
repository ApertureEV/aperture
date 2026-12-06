//! "Cost savings vs. gas": the comparison vehicle, the gas price of each
//! week, and currency conversion.
//!
//! * [`classes`]: curated larger-engine comparison classes, auto-selected from `cars.model`.
//! * [`eia`]: weekly U.S. retail gasoline prices from the EIA API (opt-in, needs a key).
//! * [`fx`]: ECB euro reference rates (opt-in) to convert USD prices into the app currency.
//! * [`store`]: the `aperture.fuel_prices` / `aperture.fx_rates` caches.
//!
//! Egress: only `egress::external(Purpose::EiaFuel)` and `egress::external(Purpose::EcbFx)`,
//! built per fetch. [`sync_egress`] keeps the egress switches equal to the settings, so a
//! disabled source can't be contacted at all.

pub mod classes;
pub mod eia;
pub mod fx;
pub mod store;
pub mod units;

use crate::appdb::AppDb;
use secrecy::ExposeSecret;
use std::{collections::BTreeMap, sync::Mutex, time::Duration};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::sync::{Notify, OnceCell};

use self::{
    classes::{ClassId, FuelGrade, VehicleClass},
    eia::{AreaInfo, EiaArea},
};
use crate::{
    config::Config,
    dcfc::KeySource,
    egress::{self, Purpose},
    insights::settings::{GradeChoice, InsightSettings, PriceSource, VehicleMode},
    secrets_file::{EIA_API_KEY, Secret, SecretsFile},
    settings::{AppSettings, KvStore},
};

/// Background check interval.
pub const TICK: Duration = Duration::from_secs(60 * 60);
/// Minimum time between scheduled fetches of the same source.
pub const REFRESH: chrono::TimeDelta = chrono::TimeDelta::hours(24);
pub const ECB_DEFAULT_BASE_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref";
/// The full ECB history is a few MiB of XML.
const ECB_MAX_BODY: usize = 16 * 1024 * 1024;
const EIA_MAX_PAGES: usize = 10;
const SYNC_LOG_KEY: &str = "fuel_sync";

/// Sets the EIA / ECB egress switches from the settings. Call on settings load
/// (startup), on every settings change, and before every fetch.
pub fn sync_egress(s: &InsightSettings) {
    egress::set_public_data_enabled(Purpose::EiaFuel, s.eia_enabled);
    egress::set_public_data_enabled(Purpose::EcbFx, s.ecb_enabled);
}

// ------------------------------------------------------------------ vehicle

/// `ComparisonVehicle` in docs/API.md.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ComparisonVehicle {
    pub mode: VehicleMode,
    pub class_id: Option<ClassId>,
    pub label: String,
    pub mpg: f64,
    pub l_per_100km: f64,
    pub grade: FuelGrade,
    pub car_model: Option<String>,
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// The comparison vehicle for a car known only by `cars.model`.
pub fn resolve_vehicle(s: &InsightSettings, car_model: Option<&str>) -> ComparisonVehicle {
    resolve_vehicle_with(s, classes::auto_select(car_model), car_model)
}

/// The comparison vehicle under the settings, given the auto-selected class
/// (from the vehicle profile, see [`classes::auto_select_profile`]).
pub fn resolve_vehicle_with(s: &InsightSettings, auto: ClassId, car_model: Option<&str>) -> ComparisonVehicle {
    let class = match s.vehicle_mode {
        VehicleMode::Auto => Some(classes::get(auto)),
        VehicleMode::Class => Some(classes::get(s.vehicle_class.unwrap_or(auto))),
        VehicleMode::Custom => None,
    };
    let (class_id, label, l100, base_grade) = match class {
        Some(VehicleClass { id, label, mpg, grade, .. }) => (Some(id), label.to_string(), units::mpg_to_l_per_100km(mpg), grade),
        None => (None, "Custom".to_string(), s.petrol_l_per_100km, FuelGrade::Regular),
    };
    let grade = match s.fuel_grade {
        GradeChoice::Auto => base_grade,
        GradeChoice::Regular => FuelGrade::Regular,
        GradeChoice::Premium => FuelGrade::Premium,
    };
    ComparisonVehicle {
        mode: s.vehicle_mode,
        class_id,
        label,
        mpg: r1(units::l_per_100km_to_mpg(l100)),
        l_per_100km: (l100 * 100.0).round() / 100.0,
        grade,
        car_model: car_model.map(str::to_string),
    }
}

// --------------------------------------------------------------- price book

/// How USD prices become app-currency prices.
#[derive(Clone, Debug, PartialEq)]
pub enum FxMode {
    /// The app currency is USD.
    Usd,
    /// 1 USD in the app currency per ECB day (empty when ECB is off or not cached).
    Ecb(String, Vec<(NaiveDate, f64)>),
}

/// The gas price for one day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayPrice {
    /// App currency per litre.
    pub per_l: f64,
    /// Priced from the EIA week (else "My price").
    pub eia: bool,
    pub week: Option<NaiveDate>,
    pub fx_date: Option<NaiveDate>,
}

/// Gas price lookup per day: the EIA week of that day (converted with that day's ECB
/// rate when needed), else the manual price. Pure; loaded by [`context`].
#[derive(Clone, Debug, PartialEq)]
pub struct PriceBook {
    pub source: PriceSource,
    pub manual_per_l: f64,
    /// EIA weeks, USD per gallon, oldest first.
    pub weeks: Vec<(NaiveDate, f64)>,
    pub fx: FxMode,
}

impl PriceBook {
    pub fn manual(per_l: f64) -> Self {
        Self { source: PriceSource::Manual, manual_per_l: per_l, weeks: vec![], fx: FxMode::Usd }
    }

    pub fn price(&self, day: NaiveDate) -> DayPrice {
        let manual = DayPrice { per_l: self.manual_per_l, eia: false, week: None, fx_date: None };
        if self.source != PriceSource::Eia {
            return manual;
        }
        let Some((week, usd_gal)) = eia::week_price(&self.weeks, day) else { return manual };
        let usd_l = units::per_gal_to_per_l(usd_gal);
        match &self.fx {
            FxMode::Usd => DayPrice { per_l: usd_l, eia: true, week: Some(week), fx_date: None },
            FxMode::Ecb(_, series) => match fx::rate_on(series, day) {
                Some((d, rate)) => DayPrice { per_l: usd_l * rate, eia: true, week: Some(week), fx_date: Some(d) },
                None => manual,
            },
        }
    }
}

/// Everything the savings maths needs besides drives and charges.
#[derive(Clone, Debug, PartialEq)]
pub struct FuelContext {
    pub vehicle: ComparisonVehicle,
    pub book: PriceBook,
    pub co2_kg_per_l: f64,
    pub area: Option<EiaArea>,
}

impl FuelContext {
    /// Manual pricing, no car model, km units (tests and fallbacks).
    pub fn manual(s: &InsightSettings) -> Self {
        Self {
            vehicle: resolve_vehicle(s, None),
            book: PriceBook::manual(s.petrol_price_per_l),
            co2_kg_per_l: units::GASOLINE_KG_CO2_PER_L,
            area: None,
        }
    }
}

async fn car_model(pool: &PgPool, car_id: i64) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>("SELECT model FROM cars WHERE id = $1")
        .bind(car_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .flatten()
}

/// The auto-selected class for a car: `vehicle::profile` (VIN model code, then its
/// sedan/suv/pickup class), with TeslaMate `cars.model` as the fallback. Also returns `cars.model`.
pub async fn auto_class(pool: &PgPool, app: Option<&AppDb>, car_id: i64) -> (ClassId, Option<String>) {
    let model = car_model(pool, car_id).await;
    let profile = crate::vehicle::profile(pool, app, car_id).await.ok().flatten();
    let class = match &profile {
        Some(p) => classes::auto_select_profile(p.model_code.as_deref(), p.vehicle_class, model.as_deref()),
        None => classes::auto_select(model.as_deref()),
    };
    (class, model)
}

/// Loads the fuel context for a car. `from`: the earliest day that will be priced
/// (limits the cached rows read). Missing tables or rows fall back to "My price".
/// `app`: Aperture's database (the price cache); `None` reads no cached prices.
pub async fn context(pool: &PgPool, app: Option<&AppDb>, kv: &KvStore, car_id: Option<i64>, s: &InsightSettings, from: Option<NaiveDate>) -> FuelContext {
    let (auto, model) = match car_id {
        Some(id) => auto_class(pool, app, id).await,
        None => (classes::auto_select(None), None),
    };
    let vehicle = resolve_vehicle_with(s, auto, model.as_deref());
    let unit = crate::db::teslamate_settings(pool).await.map(|t| t.unit_of_length).unwrap_or_else(|_| "km".into());
    let currency = AppSettings::load(kv).await.currency;
    let mut book = PriceBook::manual(s.petrol_price_per_l);
    let eia_on = s.fuel_price_source == PriceSource::Eia && s.eia_enabled;
    if eia_on && let Some(app) = app {
        let pool = app;
        book.source = PriceSource::Eia;
        let since = from.map(|d| d - chrono::TimeDelta::days(eia::MAX_WEEK_AGE_DAYS));
        book.weeks = store::prices(pool, s.eia_area, vehicle.grade, since).await.unwrap_or_default();
        if !currency.eq_ignore_ascii_case("USD") {
            let series = if s.ecb_enabled {
                let since = from.map(|d| d - chrono::TimeDelta::days(fx::MAX_CARRY_DAYS));
                store::usd_series(pool, &currency, since).await.unwrap_or_default()
            } else {
                vec![]
            };
            book.fx = FxMode::Ecb(currency.clone(), series);
        }
    }
    FuelContext { vehicle, book, co2_kg_per_l: units::co2_kg_per_l(&unit), area: eia_on.then_some(s.eia_area) }
}

/// 1 USD in `currency` on `day` (ECB, carried forward ≤ 7 days), for DCFC conversion.
pub async fn usd_rate_series_for(pool: &AppDb, currency: &str, day: NaiveDate) -> Vec<(NaiveDate, f64)> {
    store::usd_series(pool, currency, Some(day - chrono::TimeDelta::days(fx::MAX_CARRY_DAYS + 1))).await.unwrap_or_default()
}

// ---------------------------------------------------------------- key

/// The effective EIA key: real process env (or `_FILE`) first, then `secrets.age`.
pub fn resolve_key(cfg: &Config, secrets: &SecretsFile) -> Option<(Secret, KeySource)> {
    if let Some(k) = &cfg.eia_api_key {
        return Some((k.clone(), KeySource::of(cfg, EIA_API_KEY)));
    }
    secrets.get(EIA_API_KEY).map(|k| (k, KeySource::Settings))
}

// ---------------------------------------------------------------- sync

/// Persisted fetch log (`aperture.settings` key `fuel_sync`): enforces "at most daily".
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct SyncLog {
    /// Last EIA fetch per `AREA:grade`.
    #[serde(default)]
    eia_fetched: BTreeMap<String, DateTime<Utc>>,
    /// `AREA:grade` tags whose history was backfilled.
    #[serde(default)]
    eia_backfilled: Vec<String>,
    eia_last_sync: Option<DateTime<Utc>>,
    eia_last_error: Option<String>,
    ecb_fetched: Option<DateTime<Utc>>,
    #[serde(default)]
    ecb_hist_done: bool,
    ecb_last_sync: Option<DateTime<Utc>>,
    ecb_last_error: Option<String>,
}

impl SyncLog {
    async fn load(kv: &KvStore) -> Self {
        kv.get(SYNC_LOG_KEY).await.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }
    async fn save(&self, kv: &KvStore) {
        kv.put(SYNC_LOG_KEY, serde_json::to_value(self).unwrap_or_default()).await;
    }
}

pub struct Fuel {
    eia_base: String,
    ecb_base: String,
    run_lock: tokio::sync::Mutex<()>,
    running: Mutex<bool>,
    wake: Notify,
    force: Mutex<bool>,
    schema: OnceCell<bool>,
}

impl std::fmt::Debug for Fuel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fuel").field("eia_base", &self.eia_base).field("ecb_base", &self.ecb_base).finish_non_exhaustive()
    }
}

impl Default for Fuel {
    fn default() -> Self {
        Self::new(eia::DEFAULT_BASE_URL, ECB_DEFAULT_BASE_URL)
    }
}

/// GET through an egress client; errors never contain the URL (the EIA key is in it).
async fn fetch(purpose: Purpose, url: &str, max: usize) -> Result<(u16, Vec<u8>), String> {
    let c = egress::external(purpose).map_err(|e| e.to_string())?;
    let resp = c.get(url).map_err(|e| e.to_string())?.send().await.map_err(|e| {
        if egress::is_blocked(&e) { "blocked by the egress policy".to_string() } else { format!("network error: {}", e.without_url()) }
    })?;
    let status = resp.status().as_u16();
    let body = egress::read_limited(resp, max).await.map_err(|e| match e {
        egress::EgressError::TooLarge(n) => format!("response larger than {n} bytes"),
        _ => "could not read the response".to_string(),
    })?;
    Ok((status, body))
}

impl Fuel {
    pub fn new(eia_base: impl Into<String>, ecb_base: impl Into<String>) -> Self {
        Self {
            eia_base: eia_base.into().trim_end_matches('/').to_string(),
            ecb_base: ecb_base.into().trim_end_matches('/').to_string(),
            run_lock: tokio::sync::Mutex::new(()),
            running: Mutex::new(false),
            wake: Notify::new(),
            force: Mutex::new(false),
            schema: OnceCell::new(),
        }
    }

    pub async fn ensure_schema(&self, app: &AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.fuel_prices LIMIT 1").execute(pool).await.is_ok();
                }
                match store::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create fuel price tables; EIA/ECB caching is unavailable");
                        false
                    }
                }
            })
            .await
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().map(|r| *r).unwrap_or(false)
    }

    /// Wakes the background job; `force` ignores the once-a-day limit.
    pub fn wake(&self, force: bool) {
        if force && let Ok(mut f) = self.force.lock() {
            *f = true;
        }
        self.wake.notify_one();
    }

    /// Fetches all EIA pages for one area + grade starting at `start`.
    pub async fn fetch_eia(&self, key: &Secret, area: EiaArea, grade: FuelGrade, start: NaiveDate) -> Result<Vec<(NaiveDate, f64)>, String> {
        let mut out = Vec::new();
        let mut offset = 0;
        let scrub = |m: String| m.replace(key.expose_secret(), "***");
        for _ in 0..EIA_MAX_PAGES {
            let url = eia::data_url(&self.eia_base, key.expose_secret(), area, grade, start, offset);
            let (status, body) = fetch(Purpose::EiaFuel, &url, egress::DEFAULT_JSON_LIMIT).await.map_err(scrub)?;
            match status {
                200 => {}
                401 | 403 => return Err("EIA rejected the API key".into()),
                429 => return Err("EIA rate limit reached; try again later".into()),
                s => {
                    let detail = eia::parse(&body).err().unwrap_or_default();
                    return Err(scrub(format!("EIA returned HTTP {s} {detail}").trim().to_string()));
                }
            }
            let page = eia::parse(&body).map_err(scrub)?;
            let n = page.raw_rows;
            out.extend(page.rows);
            offset += n;
            if n < eia::PAGE || page.total.is_some_and(|t| offset >= t) {
                break;
            }
        }
        Ok(out)
    }

    /// Fetches one ECB file (`eurofxref-daily.xml`, `eurofxref-hist-90d.xml`, `eurofxref-hist.xml`).
    pub async fn fetch_ecb(&self, file: &str) -> Result<Vec<fx::EcbRate>, String> {
        let url = format!("{}/{file}", self.ecb_base);
        let (status, body) = fetch(Purpose::EcbFx, &url, ECB_MAX_BODY).await?;
        if status != 200 {
            return Err(format!("the ECB returned HTTP {status}"));
        }
        fx::parse_ecb_xml(&String::from_utf8_lossy(&body))
    }
}

/// One sync pass. `force` ignores the once-a-day limit.
pub async fn sync_once(st: &crate::AppState, force: bool) -> Result<(), String> {
    let fuel = &st.fuel;
    let Ok(_guard) = fuel.run_lock.try_lock() else { return Err("a fuel price sync is already running".into()) };
    let s = InsightSettings::load(&st.kv).await;
    sync_egress(&s);
    let (Some(tm), Some(pool)) = (st.db(), st.app_db.as_ref()) else { return Err("database not configured".into()) };
    let currency = AppSettings::load(&st.kv).await.currency;
    let ecb_needed = s.ecb_enabled && !currency.eq_ignore_ascii_case("USD");
    let key = resolve_key(&st.cfg, &st.secrets);
    if !(s.eia_enabled && key.is_some()) && !ecb_needed {
        return Ok(());
    }
    if !fuel.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err("fuel price tables are not available".into());
    }
    if let Ok(mut r) = fuel.running.lock() {
        *r = true;
    }
    let mut log = SyncLog::load(&st.kv).await;
    let now = Utc::now();
    let today = now.date_naive();
    let first_drive = store::first_drive_day(tm).await.ok().flatten();
    let due = |t: Option<&DateTime<Utc>>| force || t.is_none_or(|t| now - *t >= REFRESH);

    // EIA: both grades for the selected area (switching the class needs no new fetch).
    if s.eia_enabled
        && let Some((key, _)) = &key
    {
        for grade in [FuelGrade::Regular, FuelGrade::Premium] {
            let tag = format!("{}:{}", s.eia_area.code(), grade.as_str());
            let backfilled = log.eia_backfilled.contains(&tag);
            if backfilled && !due(log.eia_fetched.get(&tag)) {
                continue;
            }
            let history_from = first_drive.unwrap_or(today - chrono::TimeDelta::days(365)) - chrono::TimeDelta::days(14);
            let start = if backfilled {
                let latest = store::price_stats(pool, s.eia_area, grade).await.ok().and_then(|x| x.2).map(|l| l.0);
                latest.map(|w| w - chrono::TimeDelta::days(21)).unwrap_or(history_from)
            } else {
                history_from
            };
            log.eia_fetched.insert(tag.clone(), now);
            match fuel.fetch_eia(key, s.eia_area, grade, start).await {
                Ok(rows) => match store::upsert_prices(pool, s.eia_area, grade, &rows).await {
                    Ok(()) => {
                        tracing::info!(area = s.eia_area.code(), grade = grade.as_str(), weeks = rows.len(), "EIA fuel prices updated");
                        if !backfilled {
                            log.eia_backfilled.push(tag);
                        }
                        log.eia_last_sync = Some(now);
                        log.eia_last_error = None;
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "could not store EIA prices");
                        log.eia_last_error = Some("could not store prices".into());
                    }
                },
                Err(e) => {
                    tracing::warn!(error = %e, "EIA fetch failed");
                    log.eia_last_error = Some(e);
                    break;
                }
            }
        }
    }

    // ECB: daily file normally; 90-day or full history when the cache has gaps.
    if ecb_needed && due(log.ecb_fetched.as_ref()) {
        let (min, max) = store::fx_span(pool).await.unwrap_or((None, None));
        let need_from = first_drive.unwrap_or(today - chrono::TimeDelta::days(30));
        let lacks_history = min.is_none_or(|m| m > need_from + chrono::TimeDelta::days(fx::MAX_CARRY_DAYS));
        let file = if lacks_history && need_from < today - chrono::TimeDelta::days(85) && !log.ecb_hist_done {
            "eurofxref-hist.xml"
        } else if lacks_history || max.is_none_or(|m| m < today - chrono::TimeDelta::days(5)) {
            "eurofxref-hist-90d.xml"
        } else {
            "eurofxref-daily.xml"
        };
        log.ecb_fetched = Some(now);
        match fuel.fetch_ecb(file).await {
            Ok(rates) => match store::upsert_fx(pool, &rates).await {
                Ok(()) => {
                    tracing::info!(file, rates = rates.len(), "ECB exchange rates updated");
                    if file == "eurofxref-hist.xml" {
                        log.ecb_hist_done = true;
                    }
                    log.ecb_last_sync = Some(now);
                    log.ecb_last_error = None;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "could not store ECB rates");
                    log.ecb_last_error = Some("could not store exchange rates".into());
                }
            },
            Err(e) => {
                tracing::warn!(error = %e, "ECB fetch failed");
                log.ecb_last_error = Some(e);
            }
        }
    }
    log.save(&st.kv).await;
    if let Ok(mut r) = fuel.running.lock() {
        *r = false;
    }
    Ok(())
}

/// Background job: hourly (or when woken), fetch what is enabled and due.
pub async fn run_background(st: crate::AppState) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        let force = st.fuel.force.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or(false);
        if let Err(e) = sync_once(&st, force).await {
            tracing::debug!(reason = %e, "fuel price sync skipped");
        }
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = st.fuel.wake.notified() => {}
        }
    }
}

// ---------------------------------------------------------------- status

#[derive(Serialize, Debug, utoipa::ToSchema)]
#[schema(as = FuelKeyView)]
pub struct KeyView {
    pub configured: bool,
    pub source: Option<KeySource>,
    pub last4: Option<String>,
    pub writable: bool,
    pub state_dir: String,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct WeekPrice {
    pub week: NaiveDate,
    pub usd_per_gal: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct EiaStatus {
    pub enabled: bool,
    pub area: EiaArea,
    pub grade: FuelGrade,
    pub key: KeyView,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub running: bool,
    pub weeks: i64,
    pub history_from: Option<NaiveDate>,
    pub latest: Option<WeekPrice>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct DayRate {
    pub date: NaiveDate,
    pub rate: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct EcbStatus {
    pub enabled: bool,
    pub needed: bool,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub history_from: Option<NaiveDate>,
    pub latest: Option<DayRate>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct TodayPrice {
    pub source: PriceSource,
    pub per_l: f64,
    pub per_gal: f64,
    pub week: Option<NaiveDate>,
    pub fx_date: Option<NaiveDate>,
    pub fallback_reason: Option<&'static str>,
}

/// `FuelStatus` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct FuelStatus {
    pub vehicle: Option<ComparisonVehicle>,
    pub classes: Vec<VehicleClass>,
    pub areas: Vec<AreaInfo>,
    pub units: String,
    pub currency: String,
    pub eia: EiaStatus,
    pub ecb: EcbStatus,
    pub price: TodayPrice,
}

pub async fn status(st: &crate::AppState, car_id: Option<i64>) -> FuelStatus {
    let s = InsightSettings::load(&st.kv).await;
    let currency = AppSettings::load(&st.kv).await.currency;
    let key = resolve_key(&st.cfg, &st.secrets);
    let secrets = st.secrets.clone();
    let writable = tokio::task::spawn_blocking(move || secrets.is_writable()).await.unwrap_or(false);
    let log = SyncLog::load(&st.kv).await;
    let today = Utc::now().date_naive();
    let tm = st.db();
    let pool = st.app_db.as_ref();
    let have_tables = match pool {
        Some(p) => st.fuel.ensure_schema(p, st.cfg.no_migrate).await,
        None => false,
    };
    let (ctx, units) = match tm {
        Some(p) => {
            let ctx = context(p, pool, &st.kv, car_id, &s, Some(today)).await;
            let u = crate::db::teslamate_settings(p).await.map(|t| t.unit_of_length).unwrap_or_else(|_| "km".into());
            (ctx, u)
        }
        None => (FuelContext::manual(&s), "km".into()),
    };
    let grade = ctx.vehicle.grade;
    let (weeks, history_from, latest) = match pool.filter(|_| have_tables) {
        Some(p) => store::price_stats(p, s.eia_area, grade).await.unwrap_or((0, None, None)),
        None => (0, None, None),
    };
    let (fx_from, fx_latest) = match pool.filter(|_| have_tables && !currency.eq_ignore_ascii_case("USD")) {
        Some(p) => {
            let (min, _) = store::fx_span(p).await.unwrap_or((None, None));
            let series = store::usd_series(p, &currency, Some(today - chrono::TimeDelta::days(30))).await.unwrap_or_default();
            (min, series.last().map(|(d, r)| DayRate { date: *d, rate: *r }))
        }
        None => (None, None),
    };
    let today_price = ctx.book.price(today);
    let fallback_reason = if s.fuel_price_source != PriceSource::Eia || today_price.eia {
        None
    } else if !s.eia_enabled {
        Some("eia_disabled")
    } else if key.is_none() && weeks == 0 {
        Some("no_key")
    } else if eia::week_price(&ctx.book.weeks, today).is_none() {
        Some("no_data")
    } else {
        Some("no_fx")
    };
    FuelStatus {
        vehicle: car_id.map(|_| ctx.vehicle.clone()),
        classes: classes::all(),
        areas: EiaArea::infos(),
        units,
        eia: EiaStatus {
            enabled: s.eia_enabled,
            area: s.eia_area,
            grade,
            key: KeyView {
                configured: key.is_some(),
                source: key.as_ref().map(|k| k.1),
                last4: key.as_ref().map(|k| k.0.last4()),
                writable,
                state_dir: st.cfg.state_dir.display().to_string(),
            },
            last_sync: log.eia_last_sync,
            last_error: log.eia_last_error,
            running: st.fuel.is_running(),
            weeks,
            history_from,
            latest: latest.map(|(week, usd_per_gal)| WeekPrice { week, usd_per_gal }),
        },
        ecb: EcbStatus {
            enabled: s.ecb_enabled,
            needed: !currency.eq_ignore_ascii_case("USD"),
            last_sync: log.ecb_last_sync,
            last_error: log.ecb_last_error,
            history_from: fx_from,
            latest: fx_latest,
        },
        price: TodayPrice {
            source: s.fuel_price_source,
            per_l: (today_price.per_l * 1000.0).round() / 1000.0,
            per_gal: (units::per_l_to_per_gal(today_price.per_l) * 1000.0).round() / 1000.0,
            week: today_price.week,
            fx_date: today_price.fx_date,
            fallback_reason,
        },
        currency,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn vehicle_resolution() {
        let mut s = InsightSettings::default();
        let v = resolve_vehicle(&s, Some("Y"));
        assert_eq!((v.class_id, v.label.as_str(), v.mpg, v.grade), (Some(ClassId::MidsizeSuvV6), "Midsize SUV (V6)", 20.0, FuelGrade::Regular));
        assert_eq!(v.l_per_100km, 11.76);
        assert_eq!(v.car_model.as_deref(), Some("Y"));
        assert_eq!(resolve_vehicle(&s, Some("X")).grade, FuelGrade::Premium);
        s.vehicle_mode = VehicleMode::Class;
        s.vehicle_class = Some(ClassId::FullsizePickupV8);
        assert_eq!(resolve_vehicle(&s, Some("3")).class_id, Some(ClassId::FullsizePickupV8));
        s.vehicle_class = None;
        assert_eq!(resolve_vehicle(&s, Some("S")).class_id, Some(ClassId::LargeLuxurySedanV8), "class mode without a class → auto");
        s.vehicle_mode = VehicleMode::Custom;
        s.petrol_l_per_100km = 9.4;
        let v = resolve_vehicle(&s, Some("Y"));
        assert_eq!((v.class_id, v.label.as_str(), v.l_per_100km, v.mpg), (None, "Custom", 9.4, 25.0));
        s.fuel_grade = GradeChoice::Premium;
        assert_eq!(resolve_vehicle(&s, None).grade, FuelGrade::Premium);
    }

    #[test]
    fn price_book_weekly_lookup_and_fx() {
        let weeks = vec![(d("2026-11-02"), 3.785_411_784), (d("2026-11-09"), 2.0 * 3.785_411_784)];
        let mut b = PriceBook { source: PriceSource::Eia, manual_per_l: 1.5, weeks, fx: FxMode::Usd };
        let p = b.price(d("2026-11-05"));
        assert!((p.per_l - 1.0).abs() < 1e-12 && p.eia && p.week == Some(d("2026-11-02")));
        assert!((b.price(d("2026-11-10")).per_l - 2.0).abs() < 1e-12);
        let early = b.price(d("2026-10-30"));
        assert_eq!((early.per_l, early.eia), (1.5, false), "before the first EIA week → My price");
        // non-USD: needs an ECB rate for the day
        b.fx = FxMode::Ecb("EUR".into(), vec![(d("2026-11-06"), 0.9)]);
        let p = b.price(d("2026-11-07"));
        assert!((p.per_l - 0.9).abs() < 1e-12 && p.fx_date == Some(d("2026-11-06")));
        assert!(!b.price(d("2026-11-05")).eia, "no rate on or before the day → My price");
        b.fx = FxMode::Ecb("EUR".into(), vec![]);
        assert!(!b.price(d("2026-11-07")).eia);
        b.source = PriceSource::Manual;
        assert_eq!(b.price(d("2026-11-07")).per_l, 1.5);
    }
}
