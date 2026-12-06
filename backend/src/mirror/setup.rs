//! First-run setup and the mirror config saved in Settings (docs/API.md "Data source:
//! MyTeslaMate (TeslaMateApi mirror)", "Configuration").
//!
//! * `{url, auth, user}` → `aperture.settings` key [`SETTINGS_KEY`]; the password/token →
//!   `secrets.age` ([`TMAPI_TOKEN`], needs the master key). Env (`APERTURE_TMAPI_*`) wins.
//! * Saving validates exactly like the env variables ([`TmapiConfig::parse`]), runs the dry
//!   run ([`test`]), prepares Aperture's database with the startup safety checks
//!   ([`store::prepare_database`]) and switches the running process to mirror mode: the
//!   TeslaMate-data pool is set ([`AppState::set_db`]), the egress guard selects the MyTeslaMate
//!   host, and the sync and live tasks (always running, idle until now) pick it up.
//! * Another instance: only while the mirror is empty, or with `reset` (empties the mirrored
//!   TeslaMate tables, [`store::RESET_TABLES`]; Aperture's own tables are never touched).

use std::sync::Arc;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Active, Mirror, MirrorConfigSource, MirrorProvider,
    client::{Client, MAX_BODY, MirrorError},
    convert::{CarsData, SettingsData},
    store,
};
use crate::{
    AppState,
    config::{Config, Source, TmapiAuth, TmapiConfig},
    egress::{self, Purpose},
    error::AppError,
    secrets_file::{SecretsError, TMAPI_TOKEN},
};

/// `aperture.settings` key of the config saved in Settings (never the token).
pub const SETTINGS_KEY: &str = "tmapi";

/// What is stored under [`SETTINGS_KEY`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedConfig {
    pub url: String,
    pub auth: String,
    pub user: Option<String>,
}

/// TeslaMate's own database (`DATABASE_*`) is configured: self-hosted TeslaMate, which the UI
/// can't switch away from.
pub fn teslamate_mode(cfg: &Config) -> bool {
    matches!(cfg.source, Source::TeslaMate) && cfg.db.is_some()
}

/// `APERTURE_SOURCE=teslamateapi`: the mirror is configured by `APERTURE_TMAPI_*` (env wins).
pub fn env_configured(cfg: &Config) -> bool {
    cfg.source.tmapi().is_some()
}

/// A mirror config can be saved from the UI: not self-hosted TeslaMate, not set via env, and
/// Aperture's own database exists (it will hold the mirror).
pub fn can_configure(st: &AppState) -> bool {
    !teslamate_mode(&st.cfg) && !env_configured(&st.cfg) && st.app_db.is_some()
}

/// `SetupState` in docs/API.md.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SetupState {
    Unconfigured,
    Teslamate,
    Myteslamate,
    Teslamateapi,
}

/// `SetupStatus` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct SetupStatus {
    pub state: SetupState,
    /// `PUT /api/v1/mirror/config` can work (no `DATABASE_*`, Aperture's own database, not set via env).
    pub can_configure_mirror: bool,
    /// The master key is loaded: the password/token can be saved.
    pub encryption: bool,
    /// View-only mode: nothing can be saved.
    pub view_only: bool,
}

/// `GET /api/v1/setup`.
pub async fn status(st: &AppState) -> SetupStatus {
    let state = if teslamate_mode(&st.cfg) {
        SetupState::Teslamate
    } else {
        match st.mirror.config().map(|c| MirrorProvider::of(&c)) {
            Some(MirrorProvider::Myteslamate) => SetupState::Myteslamate,
            Some(MirrorProvider::Teslamateapi) => SetupState::Teslamateapi,
            None => SetupState::Unconfigured,
        }
    };
    SetupStatus {
        state,
        can_configure_mirror: can_configure(st),
        encryption: st.secrets.encrypted(),
        view_only: crate::ultra_secure::view_only_active(&st.cfg, &st.kv).await,
    }
}

// ------------------------------------------------------------------ test (dry run)

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct MirrorTestCar {
    pub id: i64,
    pub name: Option<String>,
}

/// TeslaMate's display units (`/globalsettings`).
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct MirrorUnits {
    /// `km` | `mi`
    pub length: &'static str,
    /// `C` | `F`
    pub temperature: &'static str,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MirrorTestErrorCode {
    Blocked,
    Unauthorized,
    AddonOff,
    Unreachable,
    Upstream,
}

/// `MirrorTestResult` in docs/API.md.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct MirrorTestResult {
    pub ok: bool,
    pub provider: MirrorProvider,
    pub cars: Vec<MirrorTestCar>,
    pub units: Option<MirrorUnits>,
    /// Safe, user-facing; never the token or a URL path.
    pub error: Option<String>,
    pub error_code: Option<MirrorTestErrorCode>,
}

/// A config from the UI: the shared validation (400 `invalid_request`), then, for a self-hosted
/// TeslaMateApi, the egress guard's private-network check (400 `egress_blocked`). A MyTeslaMate
/// host was already validated against the `tmapi_myteslamate` pattern by the parser.
pub async fn validate(url: &str, auth: TmapiAuth, user: Option<String>, token: String) -> Result<TmapiConfig, AppError> {
    let user = user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
    let cfg = TmapiConfig::parse(url.trim(), Some(auth.as_str()), user, token).map_err(|e| AppError::invalid_request(e.message))?;
    if !cfg.external {
        egress::validate_internal_url(Purpose::TeslaMateMirrorLocal, &cfg.base_url).await?;
    }
    Ok(cfg)
}

fn friendly(e: &MirrorError, provider: MirrorProvider) -> (MirrorTestErrorCode, String) {
    use MirrorTestErrorCode as C;
    let name = match provider {
        MirrorProvider::Myteslamate => "MyTeslaMate",
        MirrorProvider::Teslamateapi => "TeslaMateApi",
    };
    match e {
        MirrorError::Blocked(m) => (C::Blocked, format!("Aperture's network policy blocked the request: {m}")),
        MirrorError::Unauthorized(c) => (C::Unauthorized, format!("{name} did not accept the login and password (HTTP {c}).")),
        MirrorError::AddonOff => (
            C::AddonOff,
            match provider {
                MirrorProvider::Myteslamate => {
                    "Nothing answers at this address. Turn on “TeslaMate API” in MyTeslaMate and check the URL.".to_string()
                }
                MirrorProvider::Teslamateapi => "Nothing answers at this address (HTTP 404). Check the URL.".to_string(),
            },
        ),
        MirrorError::Network(m) => (
            C::Unreachable,
            match provider {
                // The default deployment's egress proxy only relays hosts listed in allowlist.toml.
                MirrorProvider::Myteslamate => format!(
                    "Could not reach MyTeslaMate: {m}. If Aperture uses the egress proxy, add your exact instance host to \
                     allowlist.toml on the server."
                ),
                MirrorProvider::Teslamateapi => format!("Could not reach TeslaMateApi: {m}."),
            },
        ),
        MirrorError::Api(_) | MirrorError::Upstream(_) | MirrorError::Db(_) => (C::Upstream, format!("{name} answered, but not as expected: {e}")),
    }
}

/// The dry run: `/api/v1/cars` and `/api/v1/globalsettings`. Stores nothing, selects nothing,
/// and leaves the running mirror's status alone.
pub async fn test(st: &AppState, cfg: Arc<TmapiConfig>) -> MirrorTestResult {
    let provider = MirrorProvider::of(&cfg);
    let fail = |e: MirrorError| {
        let (code, msg) = friendly(&e, provider);
        MirrorTestResult { ok: false, provider, cars: vec![], units: None, error: Some(msg), error_code: Some(code) }
    };
    let scratch = Mirror::new(None, false);
    let base = st.mirror.base(&cfg);
    let c = match Client::probe(&scratch, cfg, base) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let cars: CarsData = match c.get("/cars", &[], MAX_BODY).await {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let settings: SettingsData = match c.get("/globalsettings", &[], MAX_BODY).await {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let cars = cars
        .cars
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.car_id > 0)
        .map(|c| MirrorTestCar { id: c.car_id, name: super::convert::non_empty(&c.name).map(str::to_string) })
        .collect();
    let units = settings.settings.map(|s| MirrorUnits { length: s.length(), temperature: s.temperature() });
    MirrorTestResult { ok: true, provider, cars, units, error: None, error_code: None }
}

// ------------------------------------------------------------------ save / remove

fn conflict(code: &'static str, msg: impl Into<String>) -> AppError {
    AppError::new(StatusCode::CONFLICT, code, msg)
}

fn secrets_error(st: &AppState, e: SecretsError) -> AppError {
    match e {
        SecretsError::NotWritable => conflict(
            "state_not_writable",
            format!("Mount a volume at {} to save this from Settings, or set APERTURE_TMAPI_* on the server", st.cfg.state_dir.display()),
        ),
        SecretsError::Invalid(m) => AppError::bad_request(m),
        e => crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error")),
    }
}

/// The checks that don't depend on the input (409s), in the order the UI should explain them.
fn check_configurable(st: &AppState) -> Result<(), AppError> {
    if teslamate_mode(&st.cfg) {
        return Err(conflict(
            "teslamate_mode",
            "Aperture reads your own TeslaMate database (DATABASE_* on the server). Switching to MyTeslaMate is done on the server.",
        ));
    }
    if env_configured(&st.cfg) {
        return Err(conflict("set_via_env", "The data source is set on the server (APERTURE_SOURCE and APERTURE_TMAPI_*)."));
    }
    if st.app_db.is_none() {
        return Err(conflict(
            "no_app_database",
            "Aperture needs its own database (APERTURE_DB_*) to keep a copy of your data. Add it on the server and restart.",
        ));
    }
    Ok(())
}

/// Aperture's database as a mirror for `host`: prepared (created on first use; a real TeslaMate
/// database is refused), and whether the recorded host changes. Errors: 409
/// `not_a_mirror_database`, 409 `mirror_not_empty`, 503 when the database is unreachable.
async fn prepare(pool: &sqlx::PgPool, host: &str, reset: bool) -> Result<bool, AppError> {
    if let Err(e) = store::prepare_database(pool, host).await {
        if e.downcast_ref::<sqlx::Error>().is_some() {
            tracing::warn!(error = %e, "could not prepare the mirror database");
            return Err(AppError::db_unavailable());
        }
        return Err(conflict(
            "not_a_mirror_database",
            "Aperture's database holds a TeslaMate database, not an Aperture mirror; nothing was written. Give Aperture its own, empty database.",
        ));
    }
    let db_err = |e: sqlx::Error| {
        tracing::warn!(error = %e, "mirror database check failed");
        AppError::db_unavailable()
    };
    let recorded = store::mirror_host(pool).await.map_err(db_err)?;
    let other = recorded.as_deref().is_some_and(|h| h != host);
    if other && !reset && !store::is_empty(pool).await.map_err(db_err)? {
        return Err(conflict(
            "mirror_not_empty",
            format!(
                "Aperture holds the history imported from {}. Switching to {host} deletes it and imports again; confirm to continue.",
                recorded.unwrap_or_default()
            ),
        ));
    }
    Ok(other || reset)
}

/// Switches the running process to `cfg` (after [`prepare`]): resets/records the host, sets
/// the TeslaMate-data pool and the egress host, wakes the sync.
async fn activate(st: &AppState, pool: sqlx::PgPool, cfg: TmapiConfig, switch: bool, reset: bool) -> Result<(), AppError> {
    if switch {
        store::switch_host(&pool, &cfg.host, reset).await.map_err(|e| {
            tracing::warn!(error = %e, "could not switch the mirror to another instance");
            AppError::db_unavailable()
        })?;
        if reset {
            tracing::info!(host = %cfg.host, "mirror reset: mirrored TeslaMate tables emptied for the new instance");
        }
    }
    st.set_db(pool);
    st.mirror
        .set_active(Some(Active { cfg: Arc::new(cfg), source: MirrorConfigSource::Settings }))
        .map_err(|e| AppError::new(StatusCode::BAD_REQUEST, "egress_blocked", e.to_string()))?;
    crate::db::schema_check::request_recheck();
    Ok(())
}

/// `PUT /api/v1/mirror/config` (after input validation by the handler).
pub async fn save(st: &AppState, cfg: TmapiConfig, reset: bool) -> Result<(), AppError> {
    check_configurable(st)?;
    if !st.secrets.encrypted() {
        return Err(crate::secrets_file::encryption_error(&SecretsError::EncryptionKeyMissing).unwrap_or_else(|| AppError::internal("internal error")));
    }
    let cfg = Arc::new(cfg);
    let t = test(st, cfg.clone()).await;
    if !t.ok {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "mirror_test_failed", t.error.unwrap_or_else(|| "the test failed".into())));
    }
    let cfg = Arc::unwrap_or_clone(cfg);
    // No sync may run while the database or the host changes.
    let Some(_guard) = st.mirror.try_start() else {
        return Err(conflict("busy", "A sync is running; try again in a minute."));
    };
    let pool = st.app_pool()?.pg().clone();
    let switch = prepare(&pool, &cfg.host, reset).await?;
    // The token first (it needs the master key), then the rest; only then anything destructive.
    let token = secrecy::ExposeSecret::expose_secret(&cfg.token).to_string();
    let secrets = st.secrets.clone();
    tokio::task::spawn_blocking(move || secrets.set(TMAPI_TOKEN, Some(&token)))
        .await
        .map_err(|_| AppError::internal("internal error"))?
        .map_err(|e| secrets_error(st, e))?;
    let saved = SavedConfig { url: cfg.base_url.clone(), auth: cfg.auth.as_str().into(), user: cfg.user.clone() };
    st.kv.put(SETTINGS_KEY, serde_json::to_value(&saved).unwrap_or(Value::Null)).await;
    tracing::info!(host = %cfg.host, provider = ?MirrorProvider::of(&cfg), "mirror config saved in Settings");
    activate(st, pool, cfg, switch, reset).await
}

/// `DELETE /api/v1/mirror/config`: forgets the config saved in Settings; the data stays.
pub async fn remove(st: &AppState) -> Result<(), AppError> {
    match st.mirror.active().map(|a| a.source) {
        Some(MirrorConfigSource::Settings) => {}
        Some(_) => return Err(conflict("set_via_env", "The data source is set on the server (APERTURE_SOURCE and APERTURE_TMAPI_*).")),
        None => return Err(AppError::not_found("no mirror config is saved")),
    }
    let Some(_guard) = st.mirror.try_start() else {
        return Err(conflict("busy", "A sync is running; try again in a minute."));
    };
    let secrets = st.secrets.clone();
    tokio::task::spawn_blocking(move || secrets.set(TMAPI_TOKEN, None))
        .await
        .map_err(|_| AppError::internal("internal error"))?
        .map_err(|e| secrets_error(st, e))?;
    st.kv.put(SETTINGS_KEY, Value::Null).await;
    st.mirror.set_active(None).map_err(|e| AppError::internal(e.to_string()))?;
    tracing::info!("mirror config removed in Settings; sync stopped (the mirrored data stays)");
    Ok(())
}

/// Startup: a config saved in Settings (env wins) switches to mirror mode, like saving it does.
/// Problems are logged; Aperture then starts unconfigured (the onboarding shows).
pub async fn load_on_startup(st: &AppState) {
    if !can_configure(st) {
        return;
    }
    let Some(saved) = st.kv.get(SETTINGS_KEY).await.and_then(|v| serde_json::from_value::<SavedConfig>(v).ok()) else { return };
    let Some(token) = st.secrets.get(TMAPI_TOKEN) else {
        tracing::warn!("a MyTeslaMate/TeslaMateApi config is saved but its password is not in secrets.age; set it up again in the app");
        return;
    };
    let token = secrecy::ExposeSecret::expose_secret(&token).to_string();
    let cfg = match TmapiConfig::parse(&saved.url, Some(&saved.auth), saved.user, token) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "the saved mirror config is not valid; set it up again in the app");
            return;
        }
    };
    let Ok(app) = st.app_pool() else { return };
    let pool = app.pg().clone();
    let r = async {
        let switch = prepare(&pool, &cfg.host, false).await?;
        activate(st, pool, cfg, switch, false).await
    }
    .await;
    match r {
        Ok(()) => tracing::info!("mirror mode from the config saved in Settings"),
        Err(e) => tracing::warn!(error = %e.message, "could not start the mirror saved in Settings; set it up again in the app"),
    }
}
