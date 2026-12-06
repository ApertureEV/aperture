//! DCFC Tracker price fallback (PLAN.md §5b).
//!
//! When a DC fast-charging session has no cost from TeslaMate or a priced
//! geofence, find the charging station with DCFC Tracker and suggest (or, in
//! `auto` mode, apply) a price. Only the backend talks to `dcfctracker.com`,
//! and only when an API key is configured.

pub mod client;
pub mod matcher;
pub mod model;
pub mod pricing;
pub mod settings;
pub mod store;

use std::{sync::Mutex, time::Duration};

use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::{Notify, OnceCell};

use self::{
    client::{Client, DcfcError, Quota},
    matcher::{SessionHints, connector_from_type},
    pricing::SessionInfo,
    settings::{DcfcSettings, Mode},
    store::{NewSuggestion, SessionRow, Status},
};
use crate::{
    config::Config,
    secrets_file::{DCFC_API_KEY, Secret, SecretsFile},
    settings::AppSettings,
};

/// Sessions handled per run (each costs at most ~2 counted requests, often 0 with the cache).
pub const SESSIONS_PER_RUN: i64 = 25;
/// Stop a run when fewer counted requests than this remain today.
pub const QUOTA_RESERVE: u64 = 100;
/// Periodic check interval for new sessions.
pub const TICK: Duration = Duration::from_secs(15 * 60);
/// Nightly retry hour (UTC).
pub const RETRY_HOUR_UTC: u32 = 3;
/// Candidates tried per session before giving up.
const MAX_CANDIDATES: usize = 3;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum KeySource {
    /// The plain environment variable.
    Env,
    /// `<VAR>_FILE` (Docker secret).
    File,
    /// `secrets.age` (saved in Settings).
    Settings,
}

impl KeySource {
    /// `Env` or `File` for a value that came from the process configuration.
    pub fn of(cfg: &Config, var: &str) -> Self {
        if cfg.from_file(var) { KeySource::File } else { KeySource::Env }
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
pub struct RunResult {
    pub processed: u32,
    pub suggested: u32,
    pub auto_applied: u32,
    pub unmatched: u32,
    pub errors: u32,
}

#[derive(Clone, Debug, Default)]
struct RunState {
    running: bool,
    last_sync: Option<DateTime<Utc>>,
    last_result: Option<RunResult>,
    last_error: Option<String>,
    last_retry_day: Option<(i32, u32)>,
}

pub struct Dcfc {
    pub client: Client,
    run_lock: tokio::sync::Mutex<()>,
    state: Mutex<RunState>,
    wake: Notify,
    schema: OnceCell<bool>,
}

impl std::fmt::Debug for Dcfc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dcfc").field("client", &self.client).finish_non_exhaustive()
    }
}

/// `DcfcStatus` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
#[schema(as = DcfcStatus)]
pub struct SyncStatus {
    pub enabled: bool,
    pub configured: bool,
    pub running: bool,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_result: Option<RunResult>,
    pub last_error: Option<String>,
    pub pending: i64,
    pub quota: Option<Quota>,
}

impl Dcfc {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            client: Client::new(base_url),
            run_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(RunState::default()),
            wake: Notify::new(),
            schema: OnceCell::new(),
        }
    }

    /// Creates the DCFC tables once (unless `no_migrate`). Returns whether they are usable.
    pub async fn ensure_schema(&self, app: &crate::appdb::AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.price_suggestions LIMIT 1").execute(pool).await.is_ok();
                }
                match store::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create DCFC tables; the DCFC integration is unavailable");
                        false
                    }
                }
            })
            .await
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().map(|s| s.running).unwrap_or(false)
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub async fn status(&self, pool: Option<&crate::appdb::AppDb>, enabled: bool, configured: bool) -> SyncStatus {
        let st = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        let pending = match pool {
            Some(p) => store::pending_count(p).await.unwrap_or(0),
            None => 0,
        };
        let q = self.client.quota();
        SyncStatus {
            enabled,
            configured,
            running: st.running,
            last_sync: st.last_sync,
            last_result: st.last_result,
            last_error: st.last_error,
            pending,
            quota: (q.updated_at.is_some()).then_some(q),
        }
    }
}

/// The effective API key: real process env (or `_FILE`) first, then `secrets.age`.
pub fn resolve_key(cfg: &Config, secrets: &SecretsFile) -> Option<(Secret, KeySource)> {
    if let Some(k) = &cfg.dcfc_api_key {
        return Some((k.clone(), KeySource::of(cfg, DCFC_API_KEY)));
    }
    secrets.get(DCFC_API_KEY).map(|k| (k, KeySource::Settings))
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Suggested(Status),
    /// Auto-apply found a cost already set.
    CostSet,
    NoStation,
    NoPrice,
}

/// Matches and prices one session. `dbs`: TeslaMate's data, Aperture's own database.
async fn process_one(
    dcfc: &Dcfc,
    dbs: (&PgPool, &crate::appdb::AppDb),
    key: &Secret,
    s: &SessionRow,
    cfg: &DcfcSettings,
    mode: Mode,
    fx: Option<&str>,
) -> Result<Outcome, DcfcError> {
    let (tm, pool) = dbs;
    let (skey, rl, rg) = matcher::search_key(s.lat, s.lng);
    let stations = match store::cached_search(pool, &skey).await.ok().flatten() {
        Some(st) => st,
        None => {
            let list = dcfc.client.stations_in_bbox(key, &matcher::bbox(rl, rg, matcher::SEARCH_HALF_M)).await?;
            if let Err(e) = store::store_search(pool, &skey, &list.data).await {
                tracing::warn!(error = %e, "could not cache DCFC search");
            }
            list.data
        }
    };
    let hints = SessionHints {
        lat: s.lat,
        lng: s.lng,
        brand: s.brand.clone(),
        charger_type: s.charger_type.clone(),
        peak_kw: s.peak_kw,
    };
    let ranked = matcher::rank(stations, &hints);
    if ranked.is_empty() {
        return Ok(Outcome::NoStation);
    }
    let info = SessionInfo {
        start: Some(s.start),
        end: s.end,
        duration_min: s.duration_min,
        energy_added_kwh: s.energy_added_kwh,
        energy_used_kwh: s.energy_used_kwh,
    };
    let connector = connector_from_type(s.charger_type.as_deref());
    for cand in ranked.iter().take(MAX_CANDIDATES) {
        let detail = match store::cached_detail(pool, &cand.station.id).await.ok().flatten() {
            Some(d) => d,
            None => {
                let d = match dcfc.client.station(key, &cand.station.id).await {
                    Ok(d) => d,
                    Err(DcfcError::NotFound) => continue,
                    Err(e) => return Err(e),
                };
                if let Err(e) = store::store_detail(pool, &d).await {
                    tracing::warn!(error = %e, "could not cache DCFC station");
                }
                d
            }
        };
        let Some(price) = pricing::resolve(&detail, &info, cfg.use_member_rate, connector) else { continue };
        let Some(cost) = pricing::cost(&price, &info) else { continue };
        let st = &detail.station;
        let name = if st.name.is_empty() { cand.station.name.clone() } else { st.name.clone() };
        let url = st.url.clone().or_else(|| cand.station.url.clone()).filter(|u| u.starts_with("https://dcfctracker.com/"));
        let new = NewSuggestion {
            charge_id: s.id,
            station_id: cand.station.id.clone(),
            station_name: name.chars().take(200).collect(),
            network: st.network_name.clone().or_else(|| st.network.clone()).or_else(|| cand.station.network.clone()),
            station_url: url,
            distance_m: (cand.distance_m * 10.0).round() / 10.0,
            unit: price.unit.as_str(),
            rate: price.rate,
            session_fee: price.session_fee,
            cost,
            member_rate: price.member,
            price_basis: price.basis.as_str(),
            price_captured_at: price.captured_at,
            converted: None,
        };
        // Non-USD currency with ECB conversion on: convert at the session day's rate.
        let mut new = new;
        if let Some(currency) = fx {
            let day = s.start.date_naive();
            let series = crate::fuel::usd_rate_series_for(pool, currency, day).await;
            new.converted = crate::fuel::fx::convert_usd(&series, currency, cost, day);
        }
        // Auto writes app-currency money only: USD, or a converted cost.
        let auto = mode == Mode::Auto && (fx.is_none() || new.converted.is_some());
        let stored = store::insert(tm, pool, &new, auto).await.map_err(|e| DcfcError::Upstream(format!("database: {e}")))?;
        return Ok(match stored {
            Some(status) => Outcome::Suggested(status),
            None => Outcome::CostSet,
        });
    }
    Ok(Outcome::NoPrice)
}

/// One sync run. `retry` also retries sessions that failed before; `only`
/// limits the run to one session (used by tests and targeted retries).
pub async fn run_once(st: &crate::AppState, retry: bool, only: Option<i64>) -> Result<RunResult, String> {
    let dcfc = &st.dcfc;
    let Ok(_guard) = dcfc.run_lock.try_lock() else { return Err("a sync is already running".into()) };
    let (Some(tm), Some(pool)) = (st.db(), st.app_db.as_ref()) else { return Err("database not configured".into()) };
    let Some((key, _)) = resolve_key(&st.cfg, &st.secrets) else { return Err("no API key configured".into()) };
    if !dcfc.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err("DCFC tables are not available".into());
    }
    let cfg = DcfcSettings::load(&st.kv).await;
    let currency = AppSettings::load(&st.kv).await.currency;
    let fx_enabled = crate::insights::InsightSettings::load(&st.kv).await.ecb_enabled;
    let mode = cfg.effective_mode(&currency, fx_enabled);
    let fx = (fx_enabled && !currency.eq_ignore_ascii_case("USD")).then_some(currency.as_str());
    if let Ok(mut s) = dcfc.state.lock() {
        s.running = true;
    }
    let mut res = RunResult::default();
    let mut err: Option<String> = None;
    let mut sessions = match store::candidates(tm, pool, false, SESSIONS_PER_RUN, only).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "DCFC: could not list sessions");
            err = Some("could not list sessions".into());
            vec![]
        }
    };
    if retry && only.is_none() {
        match store::candidates(tm, pool, true, SESSIONS_PER_RUN, None).await {
            Ok(v) => sessions.extend(v),
            Err(e) => tracing::warn!(error = %e, "DCFC: could not list retry sessions"),
        }
    }
    for s in &sessions {
        if dcfc.client.remaining().is_some_and(|r| r < QUOTA_RESERVE) {
            err = Some(format!("stopped: fewer than {QUOTA_RESERVE} requests left today"));
            break;
        }
        res.processed += 1;
        match process_one(dcfc, (tm, pool), &key, s, &cfg, mode, fx).await {
            Ok(o) => {
                let outcome = match &o {
                    Outcome::Suggested(Status::Auto) => {
                        res.auto_applied += 1;
                        "auto"
                    }
                    Outcome::Suggested(_) => {
                        res.suggested += 1;
                        "suggested"
                    }
                    Outcome::CostSet => "cost_set",
                    Outcome::NoStation => {
                        res.unmatched += 1;
                        "no_station"
                    }
                    Outcome::NoPrice => {
                        res.unmatched += 1;
                        "no_price"
                    }
                };
                if let Err(e) = store::record_attempt(pool, s.id, outcome).await {
                    tracing::warn!(error = %e, "DCFC: could not record attempt");
                }
            }
            Err(e) => {
                res.errors += 1;
                let fatal = matches!(e, DcfcError::Unauthorized | DcfcError::PlanRequired | DcfcError::RateLimited { .. });
                if !fatal {
                    let _ = store::record_attempt(pool, s.id, "error").await;
                }
                tracing::warn!(charge_id = s.id, error = %e, "DCFC: session not priced");
                err = Some(e.to_string());
                if fatal {
                    break;
                }
            }
        }
    }
    tracing::info!(
        processed = res.processed,
        suggested = res.suggested,
        auto = res.auto_applied,
        unmatched = res.unmatched,
        errors = res.errors,
        "DCFC sync finished"
    );
    if let Ok(mut s) = dcfc.state.lock() {
        s.running = false;
        s.last_sync = Some(Utc::now());
        s.last_result = Some(res.clone());
        s.last_error = err;
    }
    Ok(res)
}

/// Background job: every [`TICK`] (or when woken by "Sync now"), process new
/// sessions if the integration is enabled and a key is configured; once a
/// night also retry earlier failures. Runs are sequential.
pub async fn run_background(st: crate::AppState) {
    // Let the server settle before the first run.
    tokio::time::sleep(Duration::from_secs(30)).await;
    loop {
        let cfg = DcfcSettings::load(&st.kv).await;
        if cfg.enabled && resolve_key(&st.cfg, &st.secrets).is_some() && st.db().is_some() {
            let now = Utc::now();
            let today = (now.year(), now.ordinal());
            let retry = now.hour() == RETRY_HOUR_UTC
                && st.dcfc.state.lock().map(|s| s.last_retry_day != Some(today)).unwrap_or(false);
            if let Err(e) = run_once(&st, retry, None).await {
                tracing::debug!(reason = %e, "DCFC sync skipped");
            } else if retry && let Ok(mut s) = st.dcfc.state.lock() {
                s.last_retry_day = Some(today);
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = st.dcfc.wake.notified() => {}
        }
    }
}
