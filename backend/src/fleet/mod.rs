//! Optional Tesla Fleet connection (docs/API.md "Tesla Fleet connection").
//!
//! Aperture's own, opt-in connection for two extras TeslaMate cannot provide:
//! * billed Supercharger sessions (`/api/1/dx/charging/history`) matched to TeslaMate
//!   sessions and written as their cost (`cost_source = "tesla"`), and
//! * FSD miles from the Fleet Telemetry counter `SelfDrivingMilesSinceReset` (Teslemetry only).
//!
//! TeslaMate's own connection to Tesla is separate and untouched. Every request goes through
//! the egress guard for the provider selected in settings (none by default); Ultra Secure Mode
//! blocks all of it.

pub mod client;
pub mod fsd;
pub mod history;
pub mod matcher;
pub mod settings;
pub mod store;
pub mod teslemetry;

use crate::appdb::AppDb;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::sync::{Notify, OnceCell};

use self::{
    client::{AccessToken, CallCounter, Ctx, FleetError},
    settings::{FleetSettings, ProviderId},
    store::{ApplyOpts, Counts, Reading},
};
use crate::{AppState, egress, time::Ts};

/// Background check interval.
pub const TICK: Duration = Duration::from_secs(60);
/// Charging-history pages fetched per run (50 sessions each).
pub const PAGES_PER_RUN: usize = 20;
pub const PAGE_SIZE: usize = 50;
/// Daily syncs re-read this much history (late bills, corrections).
pub const OVERLAP: TimeDelta = TimeDelta::days(7);
/// A running backfill continues this often.
pub const BACKFILL_EVERY: TimeDelta = TimeDelta::minutes(10);
pub const DAILY_EVERY: TimeDelta = TimeDelta::hours(24);
/// Teslemetry recorded-history pulls.
pub const FSD_HISTORY_EVERY: Duration = Duration::from_secs(30 * 60);
/// Keep streaming this long after TeslaMate stops reporting `driving`.
pub const STREAM_AFTER_DRIVE: Duration = Duration::from_secs(10 * 60);
const PROGRESS_KEY: &str = "fleet_sync";

/// Integration tests point the client at local mocks (plain HTTP on loopback).
#[derive(Clone, Debug)]
pub struct TestBases {
    pub api: String,
    pub auth: String,
}

/// `TeslaSyncResult` in docs/API.md.
#[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
pub struct SyncResult {
    pub fetched: u32,
    pub new: u32,
    pub matched: u32,
    pub applied: u32,
    pub unmatched: u32,
    pub skipped_manual: u32,
    pub needs_fx: u32,
}

impl SyncResult {
    fn count(&mut self, status: &str) {
        match status {
            "applied" => self.applied += 1,
            "matched" => self.matched += 1,
            "skipped_manual" => self.skipped_manual += 1,
            "needs_fx" => self.needs_fx += 1,
            _ => self.unmatched += 1,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct RunState {
    running: bool,
    last_sync: Option<DateTime<Utc>>,
    last_result: Option<SyncResult>,
    last_error: Option<String>,
    retry_until: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default)]
struct FsdState {
    stream: &'static str,
    last_error: Option<String>,
    history_synced_at: Option<DateTime<Utc>>,
    last_history_run: Option<Instant>,
    history_due: bool,
    /// Car → the day its streaming/recording config was last written.
    configured: HashMap<i64, NaiveDate>,
    /// Car → last SSE cursor.
    cursors: HashMap<i64, u64>,
}

/// Per-car history progress (kv `fleet_sync`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CarProgress {
    /// Fetched completely up to here.
    pub synced_through: Option<DateTime<Utc>>,
    /// An interrupted backfill continues from here.
    pub next_from: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub cars: BTreeMap<i64, CarProgress>,
    pub last_sync: Option<DateTime<Utc>>,
}

impl Progress {
    async fn load(kv: &crate::settings::KvStore) -> Self {
        kv.get(PROGRESS_KEY).await.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }
    async fn save(&self, kv: &crate::settings::KvStore) {
        kv.put(PROGRESS_KEY, serde_json::to_value(self).unwrap_or_default()).await;
    }
    /// Every car fetched completely at least once.
    pub fn backfill_done(&self, car_ids: &[i64]) -> bool {
        !car_ids.is_empty() && car_ids.iter().all(|c| self.cars.get(c).is_some_and(|p| p.synced_through.is_some() && p.next_from.is_none()))
    }
    pub fn synced_through(&self) -> Option<DateTime<Utc>> {
        self.cars.values().filter_map(|p| p.synced_through).min()
    }
}

pub struct Fleet {
    pub(crate) test_bases: Option<TestBases>,
    /// Tesla direct access token; the mutex also serialises refreshes.
    pub(crate) token: tokio::sync::Mutex<Option<AccessToken>>,
    pub(crate) calls: Mutex<CallCounter>,
    run_lock: tokio::sync::Mutex<()>,
    state: Mutex<RunState>,
    fsd_state: Mutex<FsdState>,
    wake: Notify,
    schema: OnceCell<bool>,
}

impl std::fmt::Debug for Fleet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fleet").field("test_bases", &self.test_bases).finish_non_exhaustive()
    }
}

impl Default for Fleet {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Fleet {
    pub fn new(test_bases: Option<TestBases>) -> Self {
        Self {
            test_bases,
            token: tokio::sync::Mutex::new(None),
            calls: Mutex::new(CallCounter::default()),
            run_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(RunState::default()),
            fsd_state: Mutex::new(FsdState { stream: "off", ..Default::default() }),
            wake: Notify::new(),
            schema: OnceCell::new(),
        }
    }

    /// Creates the tables once (unless `no_migrate`). Returns whether they are usable.
    pub async fn ensure_schema(&self, app: &crate::appdb::AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.tesla_charging_sessions LIMIT 1").execute(pool).await.is_ok()
                        && sqlx::query("SELECT 1 FROM aperture.fsd_samples LIMIT 1").execute(pool).await.is_ok();
                }
                match store::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create Tesla Fleet tables; the Tesla connection is unavailable");
                        false
                    }
                }
            })
            .await
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().map(|s| s.running).unwrap_or(false)
    }

    pub(crate) fn retry_until(&self) -> Option<DateTime<Utc>> {
        self.state.lock().ok().and_then(|s| s.retry_until)
    }

    pub(crate) fn set_retry_until(&self, t: DateTime<Utc>) {
        if let Ok(mut s) = self.state.lock() {
            s.retry_until = Some(t);
        }
    }

    pub(crate) fn note_error(&self, msg: &str) {
        if let Ok(mut s) = self.state.lock() {
            s.last_error = Some(msg.to_string());
        }
    }

    /// Forgets the cached access token, rate-limit backoff and FSD config (settings changed).
    pub async fn reset(&self) {
        *self.token.lock().await = None;
        if let Ok(mut s) = self.state.lock() {
            s.retry_until = None;
        }
        if let Ok(mut f) = self.fsd_state.lock() {
            f.configured.clear();
            f.cursors.clear();
            f.last_error = None;
        }
    }

    fn set_fsd(&self, f: impl FnOnce(&mut FsdState)) {
        if let Ok(mut s) = self.fsd_state.lock() {
            f(&mut s);
        }
    }

    fn fsd(&self) -> FsdState {
        self.fsd_state.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Provider selected and its credentials present (token; plus client id for Tesla direct).
pub fn configured(st: &AppState, s: &FleetSettings) -> bool {
    s.provider != ProviderId::None
        && client::resolve_token(&st.cfg, &st.secrets, s.provider).is_some()
        && (!s.provider.is_direct() || s.client_id.is_some())
}

/// Why nothing can be sent right now (Ultra Secure Mode), if so.
pub fn blocked_reason() -> Option<String> {
    (!egress::internet_access()).then(|| {
        if egress::ultra_secure_locked() {
            "internet access is off (Ultra Secure Mode, forced by APERTURE_ULTRA_SECURE)".to_string()
        } else {
            "internet access is off (Ultra Secure Mode)".to_string()
        }
    })
}

fn ctx<'a>(st: &'a AppState, s: &'a FleetSettings) -> Ctx<'a> {
    Ctx { fleet: &st.fleet, cfg: &st.cfg, secrets: &st.secrets, kv: &st.kv, settings: s }
}

/// Fatal for a run: stop instead of trying the next car.
fn fatal(e: &FleetError) -> bool {
    !matches!(e, FleetError::NotFound | FleetError::Upstream(_))
}

// ------------------------------------------------------------------ charging history

async fn apply_opts(st: &AppState, s: &FleetSettings) -> ApplyOpts {
    ApplyOpts {
        import: s.import_charging,
        overwrite_manual: s.overwrite_manual,
        currency: crate::settings::AppSettings::load(&st.kv).await.currency,
        ecb_enabled: crate::insights::InsightSettings::load(&st.kv).await.ecb_enabled,
    }
}

/// Matches (and applies) every stored session that is not applied yet. No network.
async fn process_pending(tm: &PgPool, pool: &AppDb, opts: &ApplyOpts, res: &mut SyncResult) -> Result<u32, sqlx::Error> {
    let rows = store::pending(pool, 2000).await?;
    let n = rows.len() as u32;
    for s in &rows {
        let status = store::process(tm, pool, s, opts).await?;
        res.count(status);
    }
    Ok(n)
}

/// `TeslaRematchResult` in docs/API.md.
#[derive(Serialize, Debug, Default, utoipa::ToSchema)]
#[schema(as = TeslaRematchResult)]
pub struct RematchResult {
    pub sessions: u32,
    pub matched: u32,
    pub applied: u32,
    pub unmatched: u32,
}

pub async fn rematch(st: &AppState) -> Result<RematchResult, String> {
    let (tm, pool) = st.pools().map_err(|_| "database not configured")?;
    if !st.fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err("Tesla Fleet tables are not available".into());
    }
    let s = FleetSettings::load(&st.kv).await;
    let opts = apply_opts(st, &s).await;
    let mut res = SyncResult::default();
    let n = process_pending(tm, pool, &opts, &mut res).await.map_err(|e| {
        tracing::warn!(error = %e, "Tesla re-match failed");
        "database error".to_string()
    })?;
    Ok(RematchResult { sessions: n, matched: res.matched, applied: res.applied, unmatched: res.unmatched + res.needs_fx + res.skipped_manual })
}

fn history_path(vin: &str, from: DateTime<Utc>, to: DateTime<Utc>, page: usize) -> String {
    format!(
        "/api/1/dx/charging/history?vin={}&startTime={}&endTime={}&pageNo={page}&pageSize={PAGE_SIZE}&sortBy=chargeStartDateTime&sortOrder=ASC",
        client::enc(vin),
        client::enc(&client::iso(from)),
        client::enc(&client::iso(to)),
    )
}

/// One charging-history run: fetch (backfill or daily window) and match. `restart` restarts the
/// backfill from `backfill_from`.
pub async fn run_once(st: &AppState, restart: bool) -> Result<SyncResult, String> {
    let fleet = &st.fleet;
    let Ok(_guard) = fleet.run_lock.try_lock() else { return Err("a sync is already running".into()) };
    let (tm, pool) = st.pools().map_err(|_| "database not configured")?;
    if !fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err("Tesla Fleet tables are not available".into());
    }
    let s = FleetSettings::load_synced(&st.kv).await;
    if !configured(st, &s) {
        return Err("the Tesla connection is not configured".into());
    }
    if let Ok(mut r) = fleet.state.lock() {
        r.running = true;
    }
    let res = sync_inner(st, tm, pool, &s, restart).await;
    let now = Utc::now();
    if let Ok(mut r) = fleet.state.lock() {
        r.running = false;
        r.last_sync = Some(now);
        match &res {
            Ok((out, err)) => {
                r.last_result = Some(out.clone());
                r.last_error = err.clone();
            }
            Err(e) => r.last_error = Some(e.clone()),
        }
    }
    let (out, _) = res?;
    tracing::info!(
        fetched = out.fetched,
        new = out.new,
        applied = out.applied,
        matched = out.matched,
        unmatched = out.unmatched,
        needs_fx = out.needs_fx,
        "Tesla charging history sync finished"
    );
    Ok(out)
}

async fn sync_inner(st: &AppState, tm: &PgPool, pool: &AppDb, s: &FleetSettings, restart: bool) -> Result<(SyncResult, Option<String>), String> {
    let db_err = |e: sqlx::Error| {
        tracing::warn!(error = %e, "Tesla sync: database error");
        "database error".to_string()
    };
    let mut progress = if restart { Progress::default() } else { Progress::load(&st.kv).await };
    let now = Utc::now();
    let start_default = s.backfill_start(now.date_naive()).and_hms_opt(0, 0, 0).map(|n| n.and_utc()).unwrap_or(now);
    let vins = store::car_vins(tm).await.map_err(db_err)?;
    let n_cars: i64 = sqlx::query_scalar("SELECT count(*) FROM cars").fetch_one(tm).await.map_err(db_err)?;
    let c = ctx(st, s);
    let mut res = SyncResult::default();
    let mut err: Option<String> = None;
    let mut pages_left = PAGES_PER_RUN;
    'cars: for (car_id, vin) in &vins {
        let p = progress.cars.entry(*car_id).or_default().clone();
        let from = p.next_from.or(p.synced_through.map(|t| t - OVERLAP)).unwrap_or(start_default).max(start_default.min(now));
        let mut page = 1;
        let mut last_start: Option<DateTime<Utc>> = None;
        loop {
            if pages_left == 0 {
                // Continue the backfill next run from the newest session seen.
                if let Some(t) = last_start.or(p.next_from) {
                    progress.cars.entry(*car_id).or_default().next_from = Some(t);
                }
                break 'cars;
            }
            pages_left -= 1;
            let v = match c.json(Method::GET, &history_path(vin, from, now, page), None).await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(car_id, error = %e, "Tesla charging history request failed");
                    let f = fatal(&e);
                    err = Some(e.to_string());
                    if let Some(t) = last_start {
                        progress.cars.entry(*car_id).or_default().next_from = Some(t);
                    }
                    if f {
                        break 'cars;
                    }
                    continue 'cars;
                }
            };
            let pg = history::parse_page(&v, PAGE_SIZE);
            for item in &pg.items {
                let car = store::car_for(&vins, n_cars as usize, item.vin.as_deref().or(Some(vin.as_str())));
                let fields = c.cfg.master_key.as_ref().map(|k| k.fields());
                let new = store::upsert(pool, car, item, fields).await.map_err(db_err)?;
                res.fetched += 1;
                res.new += u32::from(new);
                last_start = Some(last_start.map_or(item.start, |t| t.max(item.start)));
            }
            if !pg.has_more || pg.raw_len == 0 {
                let e = progress.cars.entry(*car_id).or_default();
                e.synced_through = Some(now);
                e.next_from = None;
                break;
            }
            page += 1;
        }
    }
    progress.last_sync = Some(now);
    progress.save(&st.kv).await;
    // Match / apply everything not applied yet (new bills, late TeslaMate sessions, new FX rates).
    let opts = apply_opts(st, s).await;
    let mut matched = SyncResult::default();
    process_pending(tm, pool, &opts, &mut matched).await.map_err(db_err)?;
    res.matched = matched.matched;
    res.applied = matched.applied;
    res.unmatched = matched.unmatched;
    res.skipped_manual = matched.skipped_manual;
    res.needs_fx = matched.needs_fx;
    Ok((res, err))
}

/// `TeslaFleetTestResult` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
#[schema(as = TeslaFleetTestResult)]
pub struct TestResult {
    pub ok: bool,
    pub provider: ProviderId,
    pub vehicles: usize,
    pub matched_cars: usize,
}

/// `GET /api/1/vehicles` at the provider (1 call; 2 for Tesla direct with a token refresh).
pub async fn test(st: &AppState) -> Result<TestResult, FleetError> {
    let s = FleetSettings::load_synced(&st.kv).await;
    if s.provider == ProviderId::None {
        return Err(FleetError::NotConfigured("no provider selected".into()));
    }
    if !configured(st, &s) {
        return Err(FleetError::NotConfigured(if s.provider.is_direct() && s.client_id.is_none() { "no client id".into() } else { "no token".into() }));
    }
    let v = ctx(st, &s).json(Method::GET, "/api/1/vehicles", None).await?;
    let list = v.get("response").and_then(|r| r.as_array()).cloned().unwrap_or_default();
    let vins: Vec<String> = match st.db() {
        Some(pool) => store::car_vins(pool).await.unwrap_or_default().into_iter().map(|x| x.1).collect(),
        None => vec![],
    };
    let matched = list
        .iter()
        .filter_map(|x| x.get("vin").and_then(|v| v.as_str()))
        .filter(|v| vins.iter().any(|t| t.eq_ignore_ascii_case(v)))
        .count();
    Ok(TestResult { ok: true, provider: s.provider, vehicles: list.len(), matched_cars: matched })
}

// ------------------------------------------------------------------ status

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct FsdStatus {
    pub available: bool,
    pub stream: &'static str,
    pub last_sample_at: Option<Ts>,
    pub samples: i64,
    pub history_synced_at: Option<Ts>,
    pub last_error: Option<String>,
}

/// `TeslaFleetStatus` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
#[schema(as = TeslaFleetStatus)]
pub struct Status {
    pub provider: ProviderId,
    pub configured: bool,
    pub blocked: Option<String>,
    pub running: bool,
    pub last_sync: Option<Ts>,
    pub last_result: Option<SyncResult>,
    pub last_error: Option<String>,
    pub backfill_done: bool,
    pub synced_through: Option<Ts>,
    pub calls_today: u32,
    pub daily_call_cap: u32,
    pub retry_after: Option<Ts>,
    pub sessions: Counts,
    pub fsd: FsdStatus,
}

pub async fn status(st: &AppState) -> Status {
    let s = FleetSettings::load(&st.kv).await;
    let r = st.fleet.state.lock().map(|r| r.clone()).unwrap_or_default();
    let f = st.fleet.fsd();
    let progress = Progress::load(&st.kv).await;
    let today = Utc::now().date_naive();
    let calls = st.fleet.calls.lock().map(|c| *c).unwrap_or_default();
    let calls_today = match calls.day {
        Some(d) if d == today => calls.n,
        Some(_) => 0,
        None => st
            .kv
            .get("fleet_calls")
            .await
            .filter(|v| v.get("day").and_then(|d| d.as_str()) == Some(today.to_string().as_str()))
            .and_then(|v| v.get("n").and_then(|n| n.as_u64()))
            .unwrap_or(0) as u32,
    };
    let (sessions, span, car_ids) = match st.pools() {
        Ok((tm, pool)) if st.fleet.ensure_schema(pool, st.cfg.no_migrate).await => (
            store::counts(pool).await.unwrap_or_default(),
            store::sample_span(pool, None).await.unwrap_or((0, None, None)),
            store::car_vins(tm).await.unwrap_or_default().into_iter().map(|x| x.0).collect::<Vec<_>>(),
        ),
        _ => (Counts::default(), (0, None, None), vec![]),
    };
    let fsd_on = s.fsd_active();
    Status {
        provider: s.provider,
        configured: configured(st, &s),
        blocked: if s.provider == ProviderId::None { None } else { blocked_reason() },
        running: r.running,
        last_sync: r.last_sync.or(progress.last_sync).map(Ts),
        last_result: r.last_result,
        last_error: r.last_error,
        backfill_done: progress.backfill_done(&car_ids),
        synced_through: progress.synced_through().map(Ts),
        calls_today,
        daily_call_cap: s.daily_call_cap,
        retry_after: r.retry_until.filter(|t| *t > Utc::now()).map(Ts),
        sessions,
        fsd: FsdStatus {
            available: fsd_on,
            stream: if fsd_on { f.stream } else { "off" },
            last_sample_at: span.2.map(Ts),
            samples: span.0,
            history_synced_at: f.history_synced_at.map(Ts),
            last_error: f.last_error,
        },
    }
}

// ------------------------------------------------------------------ FSD

async fn fsd_cursor(st: &AppState, car_id: i64) -> Option<u64> {
    st.kv.get(&format!("fleet_fsd_cursor:{car_id}")).await.and_then(|v| v.as_u64())
}

/// Streaming/recording config (once a day per car) and recorded history (every 30 min, or
/// right after a drive). Errors are recorded in the FSD status.
pub async fn fsd_history_once(st: &AppState, s: &FleetSettings, force: bool) -> Result<u64, String> {
    let (tm, pool) = st.pools().map_err(|_| "database not configured")?;
    if !s.fsd_active() || !configured(st, s) || !st.fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Ok(0);
    }
    let f = st.fleet.fsd();
    let due = force || f.history_due || f.last_history_run.is_none_or(|t| t.elapsed() >= FSD_HISTORY_EVERY);
    if !due {
        return Ok(0);
    }
    st.fleet.set_fsd(|f| {
        f.last_history_run = Some(Instant::now());
        f.history_due = false;
    });
    let res = fsd_history_inner(st, tm, pool, s, &f).await;
    if let Err(e) = &res {
        st.fleet.set_fsd(|f| f.last_error = Some(e.clone()));
    }
    res
}

async fn fsd_history_inner(st: &AppState, tm: &PgPool, pool: &AppDb, s: &FleetSettings, f: &FsdState) -> Result<u64, String> {
    let db_err = |e: sqlx::Error| {
        tracing::warn!(error = %e, "FSD samples: database error");
        "database error while storing FSD samples".to_string()
    };
    let c = ctx(st, s);
    let today = Utc::now().date_naive();
    let mut stored = 0;
    for (car_id, vin) in store::car_vins(tm).await.map_err(db_err)? {
        if f.configured.get(&car_id) != Some(&today) {
            match teslemetry::ensure_config(&c, &vin).await {
                Ok(()) => st.fleet.set_fsd(|f| {
                    f.configured.insert(car_id, today);
                }),
                Err(e) => {
                    tracing::warn!(car_id, error = %e, "Teslemetry FSD field config failed");
                    st.fleet.set_fsd(|f| f.last_error = Some(e.to_string()));
                    if fatal(&e) {
                        return Err(e.to_string());
                    }
                }
            }
        }
        let cursor = fsd_cursor(st, car_id).await;
        match teslemetry::history(&c, &vin, cursor).await {
            Ok((rows, next)) => {
                stored += store::insert_samples(pool, car_id, &rows, "history").await.map_err(db_err)?;
                if let Some(n) = next {
                    st.kv.put(&format!("fleet_fsd_cursor:{car_id}"), serde_json::json!(n)).await;
                }
                st.fleet.set_fsd(|f| {
                    f.history_synced_at = Some(Utc::now());
                    f.last_error = None;
                });
            }
            Err(e) => {
                tracing::warn!(car_id, error = %e, "Teslemetry FSD history failed");
                st.fleet.set_fsd(|f| f.last_error = Some(e.to_string()));
                if fatal(&e) {
                    return Err(e.to_string());
                }
            }
        }
    }
    Ok(stored)
}

/// Reconnect backoff after a failed or very short connection: 5 s doubling to 5 min.
pub fn backoff(failures: u32) -> Duration {
    Duration::from_secs((5u64 << failures.min(6)).min(300))
}

/// One car's live stream: reconnects (resuming from the cursor) until `stop` is set, with
/// backoff for real drops. Long-lived connections (`egress::external_stream`).
async fn car_stream(st: AppState, pool: AppDb, car_id: i64, vin: String, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering;
    let mut failures = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let s = FleetSettings::load(&st.kv).await;
        let c = ctx(&st, &s);
        let cursor = st.fleet.fsd().cursors.get(&car_id).copied();
        let started = Instant::now();
        st.fleet.set_fsd(|f| f.stream = "connected");
        let pool2 = pool.clone();
        let res = teslemetry::stream_once(&c, &vin, cursor, &stop, |d| {
            let pool = pool2.clone();
            async move {
                if let Err(e) = store::insert_samples(&pool, car_id, &d.readings, "stream").await {
                    tracing::warn!(error = %e, "could not store FSD samples");
                }
            }
        })
        .await;
        match res {
            Ok(cur) => {
                if let Some(c) = cur {
                    st.fleet.set_fsd(|f| {
                        f.cursors.insert(car_id, c);
                    });
                }
                // A connection that dropped right away counts as a failure.
                failures = if started.elapsed() >= Duration::from_secs(10) { 0 } else { failures + 1 };
            }
            Err(e) => {
                tracing::warn!(car_id, error = %e, "Teslemetry SSE failed");
                st.fleet.set_fsd(|f| {
                    f.stream = "error";
                    f.last_error = Some(e.to_string());
                });
                failures += 1;
            }
        }
        if failures > 0 && !stop.load(Ordering::SeqCst) {
            let until = Instant::now() + backoff(failures - 1);
            while Instant::now() < until && !stop.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// Live FSD samples: one long-lived SSE connection per car while TeslaMate reports it
/// `driving` (and 10 min after). Idle (no connection) otherwise.
pub async fn run_fsd_stream(st: AppState) {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    tokio::time::sleep(Duration::from_secs(20)).await;
    let mut last_driving: HashMap<i64, Instant> = HashMap::new();
    let mut tasks: HashMap<i64, (Arc<AtomicBool>, tokio::task::JoinHandle<()>)> = HashMap::new();
    loop {
        tasks.retain(|_, (_, h)| !h.is_finished());
        let s = FleetSettings::load(&st.kv).await;
        let active = s.fsd_active() && configured(&st, &s) && egress::internet_access();
        let pools = st.db().cloned().zip(st.app_db.clone()).filter(|_| active);
        let ready = match &pools {
            Some((_, p)) => st.fleet.ensure_schema(p, st.cfg.no_migrate).await,
            None => false,
        };
        if !ready {
            for (_, (stop, _)) in tasks.drain() {
                stop.store(true, Ordering::SeqCst);
            }
            st.fleet.set_fsd(|f| f.stream = "off");
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        }
        let (tm, pool) = pools.expect("checked");
        for (car_id, vin) in store::car_vins(&tm).await.unwrap_or_default() {
            let driving = st.live.get(car_id).await.and_then(|l| l.state).is_some_and(|s| s == "driving");
            if driving {
                last_driving.insert(car_id, Instant::now());
            }
            let wanted = last_driving.get(&car_id).is_some_and(|t| t.elapsed() <= STREAM_AFTER_DRIVE);
            if wanted && !tasks.contains_key(&car_id) {
                let stop = Arc::new(AtomicBool::new(false));
                let h = tokio::spawn(car_stream(st.clone(), pool.clone(), car_id, vin, stop.clone()));
                tasks.insert(car_id, (stop, h));
            } else if !wanted && last_driving.remove(&car_id).is_some() {
                // The drive is over: stop streaming and pull recorded history to fill any gap.
                if let Some((stop, _)) = tasks.remove(&car_id) {
                    stop.store(true, Ordering::SeqCst);
                }
                st.fleet.set_fsd(|f| f.history_due = true);
                st.fleet.wake();
            }
        }
        if tasks.is_empty() {
            st.fleet.set_fsd(|f| {
                if f.stream != "error" {
                    f.stream = "idle";
                }
            });
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}

/// Background job: charging history (backfill every 10 min until done, then daily) and FSD
/// history, whenever a provider is configured. Woken by settings changes and "Sync now".
pub async fn run_background(st: AppState) {
    tokio::time::sleep(Duration::from_secs(25)).await;
    loop {
        let s = FleetSettings::load_synced(&st.kv).await;
        if s.provider != ProviderId::None && configured(&st, &s) && egress::internet_access() && st.db().is_some() {
            let progress = Progress::load(&st.kv).await;
            let car_ids: Vec<i64> = match st.db() {
                Some(p) => store::car_vins(p).await.unwrap_or_default().into_iter().map(|x| x.0).collect(),
                None => vec![],
            };
            let since = progress.last_sync.map(|t| Utc::now() - t);
            let due = match since {
                None => true,
                Some(d) if !progress.backfill_done(&car_ids) => d >= BACKFILL_EVERY,
                Some(d) => d >= DAILY_EVERY,
            };
            let backing_off = st.fleet.retry_until().is_some_and(|t| t > Utc::now());
            if due
                && !backing_off
                && let Err(e) = run_once(&st, false).await
            {
                tracing::debug!(reason = %e, "Tesla charging history sync skipped");
            }
            if !backing_off && let Err(e) = fsd_history_once(&st, &s, false).await {
                tracing::debug!(reason = %e, "FSD history sync skipped");
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = st.fleet.wake.notified() => {}
        }
    }
}

// ------------------------------------------------------------------ FSD views

fn series(readings: &[Reading], total: bool) -> Vec<(DateTime<Utc>, f64)> {
    readings.iter().filter_map(|r| if total { r.total_miles } else { r.miles }.map(|v| (r.ts, v))).collect()
}

/// `DriveFsd` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct DriveFsd {
    pub drive_id: i64,
    pub available: bool,
    pub fsd_km: Option<f64>,
    pub driven_km: Option<f64>,
    pub pct: Option<f64>,
    pub denominator: Option<&'static str>,
    pub increments: usize,
    pub segments: Vec<fsd::Segment>,
}

struct DriveRow {
    id: i64,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    distance_km: Option<f64>,
}

async fn drive_rows(pool: &PgPool, car_id: Option<i64>, drive_id: Option<i64>, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> Result<Vec<(i64, DriveRow)>, sqlx::Error> {
    let rows: Vec<(i64, i64, NaiveDateTime, NaiveDateTime, Option<f64>)> = sqlx::query_as(
        "SELECT id::int8, car_id::int8, start_date, end_date, distance::float8 FROM drives \
         WHERE end_date IS NOT NULL AND ($1::int8 IS NULL OR car_id = $1) AND ($2::int8 IS NULL OR id = $2) \
           AND ($3::timestamp IS NULL OR start_date >= $3) AND ($4::timestamp IS NULL OR start_date < $4) \
         ORDER BY start_date",
    )
    .bind(car_id)
    .bind(drive_id)
    .bind(from.map(|t| t.naive_utc()))
    .bind(to.map(|t| t.naive_utc()))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, car, s, e, d)| (car, DriveRow { id, start: s.and_utc(), end: e.and_utc(), distance_km: d }))
        .collect())
}

/// FSD share of one drive (`None` when the drive does not exist).
pub async fn drive_fsd(st: &AppState, drive_id: i64) -> Result<Option<DriveFsd>, sqlx::Error> {
    let (tm, pool) = st.pools().map_err(|_| sqlx::Error::PoolClosed)?;
    let Some((car_id, d)) = drive_rows(tm, None, Some(drive_id), None, None).await?.into_iter().next() else {
        // Unfinished drives exist too: report "not available" rather than 404.
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM drives WHERE id = $1)").bind(drive_id).fetch_one(tm).await?;
        return Ok(exists.then(|| empty_drive(drive_id)));
    };
    if !st.fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Ok(Some(empty_drive(drive_id)));
    }
    let readings = store::samples(pool, car_id, Some(d.start - fsd::BEFORE)).await?;
    let baseline = readings.iter().any(|r| r.miles.is_some() && r.ts <= d.start);
    if !baseline {
        return Ok(Some(empty_drive(drive_id)));
    }
    let steps = fsd::steps(&series(&readings, false));
    let total = fsd::steps(&series(&readings, true));
    let share = fsd::share(&steps, &total, d.start, d.end, d.distance_km);
    let in_drive: Vec<fsd::Step> =
        steps.iter().copied().filter(|s| s.ts >= d.start - fsd::BEFORE && s.ts <= d.end + fsd::AFTER).collect();
    let segments = if in_drive.is_empty() {
        vec![]
    } else {
        let path: Vec<(i64, f64, f64)> = crate::db::drives::path(tm, drive_id).await?.into_iter().map(|p| (p.2, p.0, p.1)).collect();
        fsd::segments(&path, &in_drive)
    };
    Ok(Some(DriveFsd {
        drive_id: d.id,
        available: true,
        fsd_km: Some(share.fsd_km),
        driven_km: share.driven_km,
        pct: share.pct,
        denominator: share.denominator,
        increments: share.increments,
        segments,
    }))
}

fn empty_drive(drive_id: i64) -> DriveFsd {
    DriveFsd { drive_id, available: false, fsd_km: None, driven_km: None, pct: None, denominator: None, increments: 0, segments: vec![] }
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct FsdMonth {
    pub month: Ts,
    pub fsd_km: f64,
    pub driven_km: f64,
    pub pct: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct FsdDrive {
    pub drive_id: i64,
    pub start_date: Ts,
    pub distance_km: Option<f64>,
    pub fsd_km: f64,
    pub pct: Option<f64>,
}

/// `FsdSummary` in docs/API.md.
#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct FsdSummary {
    pub car_id: i64,
    pub from: Option<Ts>,
    pub to: Option<Ts>,
    pub available: bool,
    pub first_sample: Option<Ts>,
    pub last_sample: Option<Ts>,
    pub fsd_km: f64,
    pub driven_km: f64,
    pub pct: Option<f64>,
    pub months: Vec<FsdMonth>,
    /// Drives in the window that start after the first sample (`drives` holds the newest 100).
    pub covered_drives: usize,
    pub drives: Vec<FsdDrive>,
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn pct(f: f64, d: f64) -> Option<f64> {
    (d > 0.0).then(|| ((f / d * 100.0).clamp(0.0, 100.0) * 10.0).round() / 10.0)
}

/// FSD totals, monthly trend and per-drive shares for drives that start after the first sample.
pub async fn summary(st: &AppState, car_id: i64, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> Result<FsdSummary, sqlx::Error> {
    let mut out = FsdSummary {
        car_id,
        from: from.map(Ts),
        to: to.map(Ts),
        available: false,
        first_sample: None,
        last_sample: None,
        fsd_km: 0.0,
        driven_km: 0.0,
        pct: None,
        months: vec![],
        covered_drives: 0,
        drives: vec![],
    };
    let (tm, pool) = st.pools().map_err(|_| sqlx::Error::PoolClosed)?;
    if !st.fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Ok(out);
    }
    let (n, first, last) = store::sample_span(pool, Some(car_id)).await?;
    if n == 0 {
        return Ok(out);
    }
    out.available = true;
    out.first_sample = first.map(Ts);
    out.last_sample = last.map(Ts);
    let Some(first) = first else { return Ok(out) };
    let lower = from.map_or(first, |f| f.max(first));
    let drives = drive_rows(tm, Some(car_id), None, Some(lower), to).await?;
    if drives.is_empty() {
        return Ok(out);
    }
    let readings = store::samples(pool, car_id, Some(drives[0].1.start - fsd::BEFORE)).await?;
    let steps = fsd::steps(&series(&readings, false));
    let total = fsd::steps(&series(&readings, true));
    let mut months: BTreeMap<(i32, u32), (f64, f64)> = BTreeMap::new();
    let mut per_drive = Vec::with_capacity(drives.len());
    for (_, d) in &drives {
        let sh = fsd::share(&steps, &total, d.start, d.end, d.distance_km);
        let driven = sh.driven_km.unwrap_or(0.0);
        out.fsd_km += sh.fsd_km;
        out.driven_km += driven;
        let m = months.entry((d.start.year(), d.start.month())).or_default();
        m.0 += sh.fsd_km;
        m.1 += driven;
        per_drive.push(FsdDrive { drive_id: d.id, start_date: Ts(d.start), distance_km: d.distance_km.map(r2), fsd_km: sh.fsd_km, pct: sh.pct });
    }
    out.fsd_km = r2(out.fsd_km);
    out.driven_km = r2(out.driven_km);
    out.pct = pct(out.fsd_km, out.driven_km);
    out.months = months
        .into_iter()
        .filter_map(|((y, mo), (f, d))| {
            let start = NaiveDate::from_ymd_opt(y, mo, 1)?.and_hms_opt(0, 0, 0)?.and_utc();
            Some(FsdMonth { month: Ts(start), fsd_km: r2(f), driven_km: r2(d), pct: pct(f, d) })
        })
        .collect();
    out.covered_drives = per_drive.len();
    per_drive.reverse();
    per_drive.truncate(100);
    out.drives = per_drive;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_paths() {
        let mut p = Progress::default();
        assert!(!p.backfill_done(&[1]));
        assert!(!p.backfill_done(&[]));
        p.cars.insert(1, CarProgress { synced_through: Some(Utc::now()), next_from: None });
        assert!(p.backfill_done(&[1]));
        assert!(!p.backfill_done(&[1, 2]));
        p.cars.insert(2, CarProgress { synced_through: Some(Utc::now()), next_from: Some(Utc::now()) });
        assert!(!p.backfill_done(&[1, 2]), "an interrupted backfill is not done");
        let t = DateTime::parse_from_rfc3339("2026-11-01T00:00:00Z").unwrap().with_timezone(&Utc);
        let path = history_path("5YJ3E1EA0XF000000", t, t, 2);
        assert!(path.starts_with("/api/1/dx/charging/history?vin=5YJ3E1EA0XF000000&startTime=2026-11-01T00%3A00%3A00%2B00%3A00"));
        assert!(path.contains("&pageNo=2&pageSize=50&sortBy=chargeStartDateTime&sortOrder=ASC"));
        assert_eq!(pct(1.0, 4.0), Some(25.0));
        assert_eq!(pct(1.0, 0.0), None);
        assert_eq!(backoff(0), Duration::from_secs(5));
        assert_eq!(backoff(2), Duration::from_secs(20));
        assert_eq!(backoff(10), Duration::from_secs(300));
    }
}
