//! Shared application state.

use std::sync::Arc;

use sqlx::PgPool;

use crate::{
    ai::Ai,
    appdb::AppDb,
    auth::LoginLimiter,
    cf_access::CfVerifier,
    config::Config,
    dcfc::{Dcfc, client::DEFAULT_BASE_URL},
    error::AppError,
    fuel::Fuel,
    mqtt::LiveHub,
    notify::Notifier,
    secrets_file::SecretsFile,
    settings::KvStore,
    vehicle::Vehicle,
};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    /// The TeslaMate data (TeslaMate's database, or the mirror in Aperture's database).
    /// Set once: at construction, or when a mirror config saved in Settings switches a first-run
    /// ("unconfigured") process to mirror mode without a restart. Read it with [`AppState::db`].
    db: Arc<std::sync::OnceLock<PgPool>>,
    /// Aperture's own tables (the `aperture` schema): a separate database, or the same pool
    /// as `db` in the legacy and mirror layouts (`crate::appdb`).
    pub app_db: Option<AppDb>,
    pub live: Arc<LiveHub>,
    pub kv: Arc<KvStore>,
    pub login_limiter: Arc<LoginLimiter>,
    /// Cloudflare Access verifier (with its key cache), only in that mode.
    pub cf: Option<Arc<CfVerifier>>,
    /// `$APERTURE_STATE_DIR/secrets.age` overlay (UI-entered secrets, age-encrypted).
    pub secrets: Arc<SecretsFile>,
    /// DCFC Tracker integration (talks to dcfctracker.com only when a key is configured).
    pub dcfc: Arc<Dcfc>,
    /// Opt-in EIA fuel prices / ECB exchange rates (fetched only while enabled in settings).
    pub fuel: Arc<Fuel>,
    /// Car commands. `Some` only in a `car-control` build with `APERTURE_CAR_CONTROL=on`;
    /// this is the only TeslaMateApi client in the process.
    #[cfg(feature = "car-control")]
    pub control: Option<Arc<crate::control::CarControl>>,
    /// Smart-charging automation state. `Some` only together with `control`.
    #[cfg(feature = "car-control")]
    pub smart_charge: Option<Arc<crate::smart_charge::scheduler::SmartChargeRuntime>>,
    /// Notifications (POSTs only to the configured URL, only when enabled).
    pub notify: Arc<Notifier>,
    /// Ion (AI assistant) + MCP. Talks only to the selected AI provider, through the egress guard.
    pub ai: Arc<Ai>,
    /// Time-of-use geofence schedules (schema guard + background job wake-up).
    pub tariffs: Arc<crate::tariff::store::Tariffs>,
    /// Vehicle profile: NHTSA endpoints (opt-in) and their cache.
    pub vehicle: Arc<Vehicle>,
    /// Optional Tesla Fleet connection (Supercharger bills, FSD miles); talks only to the
    /// provider selected in settings, through the egress guard.
    pub fleet: Arc<crate::fleet::Fleet>,
    /// Latest TeslaMate schema check (`db::schema_check`).
    pub schema: Arc<crate::db::schema_check::SchemaWatch>,
    /// TeslaMateApi mirror (`APERTURE_SOURCE=teslamateapi`); inert in `teslamate` mode.
    pub mirror: Arc<crate::mirror::Mirror>,
    /// Vehicle connectivity: mirrored providers (RivianMate), read on the internal network only.
    pub providers: Arc<crate::connectivity::Providers>,
}

impl AppState {
    /// One database for everything (legacy layout, mirror mode, most tests).
    pub fn new(cfg: Config, db: Option<PgPool>, live: Arc<LiveHub>, kv: KvStore) -> Self {
        let app_db = db.clone().map(AppDb::shared);
        Self::with_app_db(cfg, db, app_db, live, kv)
    }

    /// TeslaMate data in `db`, Aperture's own tables in `app_db`.
    pub fn with_app_db(cfg: Config, db: Option<PgPool>, app_db: Option<AppDb>, live: Arc<LiveHub>, kv: KvStore) -> Self {
        let cf = cfg.cf.clone().map(|c| Arc::new(CfVerifier::new(c)));
        let mirror = Arc::new(crate::mirror::Mirror::new(cfg.source.tmapi().cloned(), cfg.from_file(crate::secrets_file::TMAPI_TOKEN)));
        let secrets = Arc::new(SecretsFile::open(&cfg.state_dir, cfg.master_key.clone()));
        #[cfg(feature = "car-control")]
        let control = match &cfg.car_control {
            crate::config::CarControlConfig::Enabled(c) => {
                // Egress settings are validated at startup (`egress::init_from_env`).
                Some(Arc::new(
                    crate::control::CarControl::new(c.clone(), app_db.clone(), cfg.no_migrate).expect("TeslaMateApi egress client"),
                ))
            }
            crate::config::CarControlConfig::Disabled(_) => None,
        };
        // Car-command tools exist only when car control is compiled in and enabled.
        #[cfg(feature = "car-control")]
        let ai_commands = control.as_ref().map(|c| c.commands().iter().map(|n| n.as_str().to_string()).collect());
        #[cfg(not(feature = "car-control"))]
        let ai_commands: Option<Vec<String>> = None;
        #[cfg(feature = "car-control")]
        let smart_charge = control.as_ref().map(|_| Arc::new(crate::smart_charge::scheduler::SmartChargeRuntime::new()));
        let providers = Arc::new(crate::connectivity::Providers::new(&cfg));
        Self {
            providers,
            #[cfg(feature = "car-control")]
            control,
            #[cfg(feature = "car-control")]
            smart_charge,
            cf,
            cfg: Arc::new(cfg),
            db: Arc::new(db.map(std::sync::OnceLock::from).unwrap_or_default()),
            app_db,
            live,
            kv: Arc::new(kv),
            login_limiter: Arc::new(LoginLimiter::default()),
            secrets,
            dcfc: Arc::new(Dcfc::new(DEFAULT_BASE_URL)),
            fuel: Arc::new(Fuel::default()),
            notify: Arc::new(Notifier::new()),
            ai: Arc::new(Ai::new(crate::ai::tools::RegistryOptions::from_state(ai_commands))),
            tariffs: Arc::new(crate::tariff::store::Tariffs::new()),
            vehicle: Arc::new(Vehicle::default()),
            fleet: Arc::new(crate::fleet::Fleet::default()),
            schema: Arc::default(),
            mirror,
        }
    }

    /// Points the DCFC client at another base URL (integration tests' local mock).
    pub fn with_dcfc_base_url(mut self, url: impl Into<String>) -> Self {
        self.dcfc = Arc::new(Dcfc::new(url));
        self
    }

    /// Test hook (debug builds only): NHTSA vPIC / recalls pointed at local mocks.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn with_nhtsa_test_base_urls(mut self, vpic: &str, recalls: &str) -> Self {
        self.vehicle = Arc::new(Vehicle::new(crate::vehicle::nhtsa::Nhtsa::new(vpic, recalls)));
        self
    }

    /// Test hook (debug builds only): the Tesla Fleet provider's API and token hosts pointed at local mocks.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn with_fleet_test_base_urls(mut self, api: &str, auth: &str) -> Self {
        self.fleet = Arc::new(crate::fleet::Fleet::new(Some(crate::fleet::TestBases { api: api.trim_end_matches('/').into(), auth: auth.trim_end_matches('/').into() })));
        self
    }

    /// Test hook (debug builds only): the TeslaMateApi mirror's requests go to a local mock.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn with_mirror_test_base_url(mut self, base: &str) -> Self {
        self.mirror = Arc::new(crate::mirror::Mirror::with_test_base(self.cfg.source.tmapi().cloned(), self.cfg.from_file(crate::secrets_file::TMAPI_TOKEN), base));
        self
    }

    /// Points the EIA and ECB clients at other base URLs (integration tests' local mocks).
    pub fn with_fuel_base_urls(mut self, eia: impl Into<String>, ecb: impl Into<String>) -> Self {
        self.fuel = Arc::new(Fuel::new(eia, ecb));
        self
    }

    /// Test hook (debug builds only): Ion's cloud providers pointed at local mocks.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn with_ai_test_base_urls(mut self, anthropic: &str, openai: &str, gemini: &str) -> Self {
        let opts = crate::ai::tools::RegistryOptions::from_state(self.car_command_names());
        self.ai = Arc::new(Ai::with_test_base_urls(opts, anthropic, openai, gemini));
        self
    }

    /// Allowlisted car commands while car control is compiled in and enabled.
    pub fn car_command_names(&self) -> Option<Vec<String>> {
        #[cfg(feature = "car-control")]
        return self.control.as_ref().map(|c| c.commands().iter().map(|n| n.as_str().to_string()).collect());
        #[cfg(not(feature = "car-control"))]
        None
    }

    /// The TeslaMate data, when configured (TeslaMate's database, or the mirror in Aperture's).
    pub fn db(&self) -> Option<&PgPool> {
        self.db.get()
    }

    /// First-run switch to mirror mode: the TeslaMate data now lives in `pool` (Aperture's own
    /// database). No-op when a pool is already set (it is never replaced).
    pub fn set_db(&self, pool: PgPool) {
        let _ = self.db.set(pool);
    }

    /// The TeslaMate data.
    pub fn pool(&self) -> Result<&PgPool, AppError> {
        self.db().ok_or_else(AppError::db_unavailable)
    }

    /// Aperture's own tables.
    pub fn app_pool(&self) -> Result<&AppDb, AppError> {
        self.app_db.as_ref().ok_or_else(AppError::db_unavailable)
    }

    /// Both (for code that reads or writes TeslaMate's tables and Aperture's).
    pub fn pools(&self) -> Result<(&PgPool, &AppDb), AppError> {
        Ok((self.pool()?, self.app_pool()?))
    }
}
