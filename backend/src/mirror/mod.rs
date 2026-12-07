//! TeslaMateApi mirror (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)").
//!
//! For people without their own TeslaMate database (e.g. MyTeslaMate's hosted TeslaMate),
//! Aperture copies the data a TeslaMateApi serves into its **own** Postgres, in TeslaMate's
//! table layout, so every existing query works unchanged:
//! * [`store::prepare_database`]: safety check + schema creation (`schema.sql`);
//! * [`sync`]: settings, cars, drives, charges, updates and their details, every 5 minutes;
//! * [`live`]: `/status` polling into the same live hub MQTT feeds;
//! * [`setup`]: the config saved in Settings (first run, change, disconnect) without a restart.
//!
//! The config comes from `APERTURE_TMAPI_*` (env wins) or from Settings, and can change at run
//! time; the background tasks read it on every run. Every request goes through the egress guard
//! ([`client`]); the token is only ever sent in the `Authorization` header and never logged or
//! returned (not even `token_last4`, #54).

pub mod client;
pub mod convert;
pub mod geofences;
pub mod live;
pub mod setup;
pub mod store;
pub mod sync;

use std::{
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, OwnedMutexGuard};

use self::{
    client::{Client, MirrorError},
    store::MirrorCounts,
};
use crate::{
    AppState,
    config::{TmapiAuth, TmapiConfig},
    egress,
    time::Ts,
};

/// Background sync interval.
pub const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);

/// `DataSource` in docs/API.md.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DataSource {
    /// TeslaMate's Postgres + MQTT (default).
    Teslamate,
    /// A mirror of a TeslaMateApi, e.g. MyTeslaMate.
    Teslamateapi,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MirrorAuth {
    Basic,
    Bearer,
}

/// `MirrorProvider` in docs/API.md: MyTeslaMate's hosted add-on or a self-hosted TeslaMateApi.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MirrorProvider {
    Myteslamate,
    Teslamateapi,
}

impl MirrorProvider {
    pub fn of(cfg: &TmapiConfig) -> Self {
        if cfg.external { MirrorProvider::Myteslamate } else { MirrorProvider::Teslamateapi }
    }
}

/// Where the mirror config came from (`MirrorStatus.config_source`).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MirrorConfigSource {
    /// `APERTURE_TMAPI_*` environment variables.
    Env,
    /// Env, with the token from `APERTURE_TMAPI_TOKEN_FILE`.
    File,
    /// Saved in Settings (`aperture.settings` key `tmapi` + `secrets.age`).
    Settings,
}

/// `MirrorStatus` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct MirrorStatus {
    pub source: DataSource,
    /// TeslaMateApi host, never the token.
    pub host: Option<String>,
    pub auth: Option<MirrorAuth>,
    pub token_last4: Option<String>,
    /// Result of the last request; `null` before the first.
    pub reachable: Option<bool>,
    /// E.g. Ultra Secure Mode blocks an external host.
    pub blocked_reason: Option<String>,
    pub syncing: bool,
    pub last_sync_at: Option<Ts>,
    pub last_success_at: Option<Ts>,
    pub last_error: Option<String>,
    /// Last successful `/status` poll.
    pub live_polled_at: Option<Ts>,
    pub counts: MirrorCounts,
    /// Every finished drive/charge has its detail.
    pub backfill_complete: bool,
    /// Where the config came from; `null` while no mirror is configured.
    pub config_source: Option<MirrorConfigSource>,
    /// `myteslamate` for a `*.api.myteslamate.com` host, else `teslamateapi`; `null` while none.
    pub provider: Option<MirrorProvider>,
    /// Basic-auth user name (not a secret); `null` for bearer.
    pub user: Option<String>,
    /// How geofences relate to TeslaMate; `null` in `teslamate` mode.
    pub geofences: Option<geofences::GeofenceSync>,
}

#[derive(Debug, Default)]
struct RunState {
    reachable: Option<bool>,
    last_blocked: Option<String>,
    last_sync_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    live_polled_at: Option<DateTime<Utc>>,
}

/// The config in use and where it came from.
#[derive(Clone, Debug)]
pub struct Active {
    pub cfg: Arc<TmapiConfig>,
    pub source: MirrorConfigSource,
}

pub struct Mirror {
    active: RwLock<Option<Active>>,
    /// Debug builds' integration tests: a loopback mock instead of `cfg.base_url`.
    test_base: Option<String>,
    /// ≤ 2 requests/s across sync and live polling.
    pub(crate) throttle: tokio::sync::Mutex<Option<Instant>>,
    run_lock: Arc<tokio::sync::Mutex<()>>,
    state: Mutex<RunState>,
    wake: Notify,
    /// The config changed (the live poller re-reads it).
    changed: Notify,
}

impl std::fmt::Debug for Mirror {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mirror").field("active", &self.active()).field("test_base", &self.test_base).finish_non_exhaustive()
    }
}

impl Mirror {
    /// `env`: the `APERTURE_TMAPI_*` config, if any (`token_from_file`: its token came from
    /// `APERTURE_TMAPI_TOKEN_FILE`). A config saved in Settings is set later ([`setup`]).
    pub fn new(env: Option<TmapiConfig>, token_from_file: bool) -> Self {
        let source = if token_from_file { MirrorConfigSource::File } else { MirrorConfigSource::Env };
        Self {
            active: RwLock::new(env.map(|c| Active { cfg: Arc::new(c), source })),
            test_base: None,
            throttle: tokio::sync::Mutex::new(None),
            run_lock: Arc::new(tokio::sync::Mutex::new(())),
            state: Mutex::new(RunState::default()),
            wake: Notify::new(),
            changed: Notify::new(),
        }
    }

    /// Debug builds only (integration tests): requests go to `base` (a loopback mock).
    #[cfg(debug_assertions)]
    pub fn with_test_base(env: Option<TmapiConfig>, token_from_file: bool, base: &str) -> Self {
        Self { test_base: Some(base.trim_end_matches('/').to_string()), ..Self::new(env, token_from_file) }
    }

    pub fn enabled(&self) -> bool {
        self.active.read().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    pub fn active(&self) -> Option<Active> {
        self.active.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The config in use right now.
    pub fn config(&self) -> Option<Arc<TmapiConfig>> {
        self.active().map(|a| a.cfg)
    }

    /// Where the TeslaMate data comes from right now.
    pub fn data_source(&self) -> DataSource {
        if self.enabled() { DataSource::Teslamateapi } else { DataSource::Teslamate }
    }

    /// Replaces the config (Settings: first run, change, disconnect). Also points the egress
    /// guard at the MyTeslaMate host (only a validated `*.api.myteslamate.com` host is accepted)
    /// or clears it, and forgets the previous connection's status.
    pub(crate) fn set_active(&self, a: Option<Active>) -> Result<(), MirrorError> {
        match a.as_ref().map(|a| &a.cfg) {
            Some(c) if c.external => egress::select_tmapi_host(&c.host).map_err(client::egress_error)?,
            _ => egress::clear_tmapi_host(),
        }
        *self.active.write().unwrap_or_else(|e| e.into_inner()) = a;
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = RunState::default();
        self.changed.notify_waiters();
        self.wake.notify_one();
        Ok(())
    }

    pub(crate) async fn changed(&self) {
        self.changed.notified().await;
    }

    /// The base URL requests go to for `cfg` (the test mock in integration tests).
    pub(crate) fn base(&self, cfg: &TmapiConfig) -> String {
        self.test_base.clone().unwrap_or_else(|| cfg.base_url.clone())
    }

    /// A client for this run (egress-guarded; fails while Ultra Secure Mode blocks the host).
    pub fn client(&self) -> Result<Client<'_>, MirrorError> {
        let cfg = self.config().ok_or_else(|| MirrorError::Blocked("the mirror is not configured".into()))?;
        let base = self.base(&cfg);
        let r = Client::new(self, cfg, base);
        if let Err(e) = &r {
            self.note(Err(e));
        }
        r
    }

    /// Records the outcome of a request (`reachable`, blocked reason).
    pub(crate) fn note(&self, r: Result<(), &MirrorError>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match r {
            Ok(()) => {
                s.reachable = Some(true);
                s.last_blocked = None;
            }
            Err(MirrorError::Blocked(m)) => {
                s.reachable = Some(false);
                s.last_blocked = Some(m.clone());
            }
            Err(e) => {
                s.reachable = Some(e.reached());
                s.last_blocked = None;
            }
        }
    }

    pub(crate) fn note_live_poll(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).live_polled_at = Some(Utc::now());
    }

    pub fn is_running(&self) -> bool {
        self.run_lock.try_lock().is_err()
    }

    /// Takes the run lock if no run is active.
    pub fn try_start(&self) -> Option<OwnedMutexGuard<()>> {
        self.run_lock.clone().try_lock_owned().ok()
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Why requests can't go out right now, if they can't.
    fn blocked_reason(&self) -> Option<String> {
        let cfg = self.config()?;
        if cfg.external && !egress::internet_access() {
            return Some(format!(
                "Internet access is off (Ultra Secure Mode): Aperture cannot reach {}. Turn internet access on in \
                 Settings → Privacy & Security, or use a self-hosted TeslaMateApi on your private network.",
                cfg.host
            ));
        }
        self.state.lock().unwrap_or_else(|e| e.into_inner()).last_blocked.clone()
    }
}

/// One sync run while holding `guard` (the run lock). Errors are recorded in the status.
pub async fn run_locked(st: &AppState, _guard: OwnedMutexGuard<()>) -> Result<sync::RunSummary, MirrorError> {
    let m = &st.mirror;
    let pool = st.db().ok_or_else(|| MirrorError::Db("no database configured".into()))?;
    m.state.lock().unwrap_or_else(|e| e.into_inner()).last_sync_at = Some(Utc::now());
    let res = match m.client() {
        Ok(c) => sync::run(&c, pool).await,
        Err(e) => Err(e),
    };
    if let Ok(sum) = &res
        && !sum.renumbered_geofences.is_empty()
    {
        crate::geofence_backend::refresh_parking_cache(st).await;
    }
    let mut s = m.state.lock().unwrap_or_else(|e| e.into_inner());
    match &res {
        Ok(sum) => {
            s.last_success_at = Some(Utc::now());
            s.last_error = None;
            tracing::info!(
                cars = sum.cars,
                drives = sum.drives,
                charges = sum.charges,
                updates = sum.updates,
                details = sum.details,
                detail_errors = sum.detail_errors,
                geofences = sum.geofences,
                "TeslaMateApi mirror sync done"
            );
        }
        Err(e) => {
            s.last_error = Some(e.to_string());
            tracing::warn!(error = %e, "TeslaMateApi mirror sync failed");
        }
    }
    res
}

/// Waits for the run lock, then runs once (background loop, startup).
pub async fn run_once(st: &AppState) -> Result<sync::RunSummary, MirrorError> {
    let guard = st.mirror.run_lock.clone().lock_owned().await;
    run_locked(st, guard).await
}

/// Every [`SYNC_EVERY`], at startup and when woken (`POST /api/v1/mirror/sync`, a config saved
/// in Settings). Runs in every mode and idles while no mirror is configured; returns at once
/// when TeslaMate's own database is configured (the mirror can't be used then).
pub async fn run_background(st: AppState) {
    if setup::teslamate_mode(&st.cfg) {
        return;
    }
    loop {
        if st.mirror.enabled() && st.db().is_some() {
            let _ = run_once(&st).await;
        }
        tokio::select! {
            _ = tokio::time::sleep(SYNC_EVERY) => {}
            _ = st.mirror.wake.notified() => {}
        }
    }
}

/// `GET /api/v1/mirror`.
pub async fn status(st: &AppState) -> MirrorStatus {
    let m = &st.mirror;
    let active = m.active();
    let (counts, backfill_complete) = match (st.db(), active.is_some()) {
        (Some(p), true) => store::counts(p).await.unwrap_or_else(|e| {
            tracing::debug!(error = %e, "mirror counts unavailable");
            Default::default()
        }),
        _ => Default::default(),
    };
    let geofences = match (st.db(), active.is_some()) {
        (Some(p), true) => Some(geofences::capability(p).await.mode()),
        _ => None,
    };
    let blocked_reason = m.blocked_reason();
    let s = m.state.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = active.as_ref().map(|a| &a.cfg);
    MirrorStatus {
        source: m.data_source(),
        host: cfg.map(|c| c.host.clone()),
        auth: cfg.map(|c| match c.auth {
            TmapiAuth::Basic => MirrorAuth::Basic,
            TmapiAuth::Bearer => MirrorAuth::Bearer,
        }),
        token_last4: None, // never part of a secret (#54); kept for compatibility
        reachable: s.reachable,
        blocked_reason,
        syncing: m.is_running(),
        last_sync_at: s.last_sync_at.map(Ts),
        last_success_at: s.last_success_at.map(Ts),
        last_error: s.last_error.clone(),
        live_polled_at: s.live_polled_at.map(Ts),
        counts,
        backfill_complete,
        config_source: active.as_ref().map(|a| a.source),
        provider: cfg.map(|c| MirrorProvider::of(c)),
        user: cfg.and_then(|c| c.user.clone()),
        geofences,
    }
}

/// Startup with `APERTURE_SOURCE=teslamateapi`: waits up to a minute for Aperture's database,
/// then [`store::prepare_database`]. A real TeslaMate database is refused.
pub async fn prepare_on_startup(pool: &sqlx::PgPool, cfg: &TmapiConfig) -> anyhow::Result<()> {
    let mut last = None;
    for _ in 0..30 {
        match sqlx::query("SELECT 1").execute(pool).await {
            Ok(_) => {
                last = None;
                break;
            }
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    if let Some(e) = last {
        anyhow::bail!("APERTURE_SOURCE=teslamateapi: Aperture's database is not reachable: {e}");
    }
    match store::prepare_database(pool, &cfg.host).await? {
        store::Prepared::Created => tracing::info!("created the TeslaMateApi mirror schema in Aperture's database"),
        store::Prepared::Existing => tracing::info!("using the existing TeslaMateApi mirror in Aperture's database"),
    }
    Ok(())
}
