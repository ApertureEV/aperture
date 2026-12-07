//! Configuration from environment variables. Secrets are never logged:
//! `Debug` on [`Config`] redacts them, and they are held as `secrecy` types.
//!
//! Every secret variable in [`SECRET_VARS`] can also be given as `<VAR>_FILE` (the
//! Postgres/Docker secrets convention): the plain variable wins, then the file's content
//! (trailing CR/LF trimmed), then `secrets.age` for the keys Settings can save.

use std::{cell::RefCell, collections::BTreeSet, fmt, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, bail};
use secrecy::{ExposeSecret, SecretSlice, SecretString};
use zeroize::Zeroizing;
use axum::http::HeaderName;
use sqlx::postgres::PgConnectOptions;

use crate::{
    cf_access::{self, CfAccessConfig},
    proxy_auth::{self, ProxyAuthConfig},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    Tailscale,
    Password,
    None,
    /// Verified Cloudflare Access JWT (`Cf-Access-Jwt-Assertion` / `CF_Authorization`).
    CloudflareAccess,
    /// Pangolin SSO: `Remote-Email` / `Remote-User` from a trusted peer + shared secret.
    Pangolin,
    /// Any SSO proxy: a configurable identity header from a trusted peer + shared secret.
    ProxyHeader,
}

impl AuthMode {
    pub fn as_str(self) -> &'static str {
        match self {
            AuthMode::Tailscale => "tailscale",
            AuthMode::Password => "password",
            AuthMode::None => "none",
            AuthMode::CloudflareAccess => "cloudflare_access",
            AuthMode::Pangolin => "pangolin",
            AuthMode::ProxyHeader => "proxy_header",
        }
    }
}

/// Why car control is off (`Health.car_control_reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisabledReason {
    /// `APERTURE_CAR_CONTROL` is unset or `off` (the default).
    Environment,
    /// The binary was built without the `car-control` Cargo feature.
    NotCompiled,
    /// `APERTURE_ULTRA_SECURE=on` forces vehicle controls off, whatever else is set.
    UltraSecure,
}

impl DisabledReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DisabledReason::Environment => "disabled by environment",
            DisabledReason::NotCompiled => "not compiled in",
            DisabledReason::UltraSecure => "Ultra Secure Mode",
        }
    }
}

/// Car commands through TeslaMateApi: the runtime kill switch. `Enabled` only
/// exists in builds with the `car-control` feature, so a default build cannot
/// even represent an enabled state.
#[derive(Clone, Debug)]
pub enum CarControlConfig {
    Disabled(DisabledReason),
    #[cfg(feature = "car-control")]
    Enabled(crate::control::TeslaMateApiConfig),
}

impl CarControlConfig {
    pub fn is_enabled(&self) -> bool {
        !matches!(self, CarControlConfig::Disabled(_))
    }
}

#[derive(Clone)]
pub struct MqttConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<SecretString>,
    pub namespace: Option<String>,
}

impl fmt::Debug for MqttConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MqttConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username.as_ref().map(|_| "<set>"))
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("namespace", &self.namespace)
            .finish()
    }
}

#[derive(Clone)]
pub struct Config {
    /// The TeslaMate data: TeslaMate's database (`teslamate` mode, `DATABASE_*`), or Aperture's
    /// own database holding the mirror (`teslamateapi` mode, `APERTURE_DB_*`).
    pub db: Option<PgConnectOptions>,
    /// Host/port/database only, for log lines (never the password).
    pub db_display: String,
    /// Aperture's own database when it is separate from `db` (`teslamate` mode with
    /// `APERTURE_DB_*`). `None`: the `aperture` schema lives in `db` (legacy layout, mirror).
    pub app_db: Option<PgConnectOptions>,
    /// Host/port/database of `app_db`, for log lines.
    pub app_db_display: String,
    /// Where Aperture's own tables live (docs/API.md "Aperture's database").
    pub db_layout: DbLayout,
    pub mqtt: Option<MqttConfig>,
    pub bind: SocketAddr,
    pub auth: AuthMode,
    pub allowed_users: Vec<String>,
    pub password_hash: Option<String>,
    /// HMAC key of the password-mode session cookie.
    pub session_secret: Option<SecretSlice<u8>>,
    pub cookie_secure: bool,
    /// `pangolin` / `proxy_header` modes.
    pub proxy: Option<ProxyAuthConfig>,
    /// `tailscale` mode: `APERTURE_TRUSTED_PROXIES`. When set, `Tailscale-User-Login` is accepted only from
    /// these socket peers (the tailscale sidecar), which allows a non-loopback bind.
    pub tailscale_trusted: Vec<proxy_auth::Cidr>,
    /// `cloudflare_access` mode.
    pub cf: Option<CfAccessConfig>,
    /// Where the UI sends the user to sign out of the proxy's SSO (`Me.logout_url`).
    pub logout_url: Option<String>,
    pub tiles_dir: PathBuf,
    /// Skip creating the `aperture` schema/table (in-memory app settings only).
    pub no_migrate: bool,
    /// Writable state volume holding `secrets.age` (`APERTURE_STATE_DIR`, default `/data/state`).
    pub state_dir: PathBuf,
    /// `APERTURE_DCFC_API_KEY` from the real process env (beats `secrets.age`).
    pub dcfc_api_key: Option<crate::secrets_file::Secret>,
    /// `APERTURE_EIA_API_KEY` from the real process env (beats `secrets.age`).
    pub eia_api_key: Option<crate::secrets_file::Secret>,
    /// Car control kill switch (`APERTURE_CAR_CONTROL`, default off).
    pub car_control: CarControlConfig,
    /// `APERTURE_NOTIFY_URL` (ntfy topic URL or webhook) from the real process env (beats `secrets.age`).
    pub notify_url: Option<crate::secrets_file::Secret>,
    /// `APERTURE_NOTIFY_TOKEN` (optional bearer token) from the real process env.
    pub notify_token: Option<crate::secrets_file::Secret>,
    /// AI provider keys from the process env (`APERTURE_{ANTHROPIC,OPENAI,GEMINI,LOCAL_AI}_API_KEY`),
    /// keyed by variable name. They win over `secrets.age`; never logged.
    pub ai_keys: std::collections::HashMap<&'static str, crate::secrets_file::Secret>,
    /// Tesla Fleet tokens from the process env (`APERTURE_{MYTESLAMATE,TESLEMETRY}_TOKEN`,
    /// `APERTURE_TESLA_REFRESH_TOKEN`), keyed by variable name. They win over `secrets.age`; never logged.
    pub fleet_tokens: std::collections::HashMap<&'static str, crate::secrets_file::Secret>,
    /// Secret variables whose value came from `<VAR>_FILE` (names only; source `file`).
    pub file_secrets: BTreeSet<&'static str>,
    /// Where the master key is read from (`APERTURE_MASTER_KEY_FILE`, default the Docker secret).
    pub master_key_path: PathBuf,
    /// The age master identity, when the key file exists. `None`: no encryption at rest
    /// (Settings cannot save secrets, Ion history and raw Tesla JSON are not stored).
    pub master_key: Option<Arc<crate::vault::MasterKey>>,
    /// `APERTURE_VIEW_ONLY=on`: View-only mode, locked for the life of the process. No mutating
    /// route is registered at all (see `api::build_router`).
    pub view_only: bool,
    /// `APERTURE_ALLOW_UI_SECRETS=true`: API keys and the Privacy & Security switches can be changed in
    /// Settings. Default false: they come only from the environment (docs/API.md, #54).
    pub allow_ui_secrets: bool,
    /// `APERTURE_INTERNET_ACCESS=off`: internet access for external purposes is forced off for the life
    /// of the process (the internet half of Ultra Secure Mode). Default true.
    pub internet_access: bool,
    /// Per-client request rate limits (`APERTURE_RATE_LIMIT*`).
    pub rate_limit: RateLimitConfig,
    /// Where TeslaMate data comes from (`APERTURE_SOURCE`, docs/API.md "Data source").
    pub source: Source,
    /// RivianMate's Postgres (`APERTURE_RIVIANMATE_DATABASE_URL`), read-only; `None` = not configured.
    pub rivianmate: Option<RivianMateConfig>,
}

/// Where Aperture's own tables (the `aperture` schema) live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbLayout {
    /// `teslamate` mode with `APERTURE_DB_*`: Aperture's own database (the default deployment).
    Separate,
    /// `teslamate` mode without `APERTURE_DB_*`: the `aperture` schema inside TeslaMate's
    /// database (deprecated; kept so existing deployments keep working).
    Legacy,
    /// `teslamateapi` mode: one database (Aperture's) holds the mirror and the `aperture`
    /// schema. `from_database_env`: it was configured with the old `DATABASE_*` names.
    Mirror { from_database_env: bool },
}

impl DbLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            DbLayout::Separate => "separate",
            DbLayout::Legacy => "legacy",
            DbLayout::Mirror { .. } => "mirror",
        }
    }
}

/// `APERTURE_SOURCE`: TeslaMate's own database (default) or a mirror of a TeslaMateApi.
#[derive(Clone, Debug, Default)]
pub enum Source {
    #[default]
    TeslaMate,
    TeslaMateApi(TmapiConfig),
}

impl Source {
    pub fn as_str(&self) -> &'static str {
        match self {
            Source::TeslaMate => "teslamate",
            Source::TeslaMateApi(_) => "teslamateapi",
        }
    }
    pub fn tmapi(&self) -> Option<&TmapiConfig> {
        match self {
            Source::TeslaMateApi(t) => Some(t),
            Source::TeslaMate => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmapiAuth {
    Basic,
    Bearer,
}

impl TmapiAuth {
    pub fn as_str(self) -> &'static str {
        match self {
            TmapiAuth::Basic => "basic",
            TmapiAuth::Bearer => "bearer",
        }
    }
}

/// The TeslaMateApi to mirror. `Debug` never prints the token.
#[derive(Clone)]
pub struct TmapiConfig {
    /// Scheme + host (+ port), no path, no trailing slash.
    pub base_url: String,
    pub host: String,
    /// `*.api.myteslamate.com` (external egress) vs a private Docker-network service (internal).
    pub external: bool,
    pub auth: TmapiAuth,
    /// Basic-auth user name.
    pub user: Option<String>,
    pub token: crate::secrets_file::Secret,
}

impl fmt::Debug for TmapiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmapiConfig")
            .field("base_url", &self.base_url)
            .field("external", &self.external)
            .field("auth", &self.auth)
            .field("user", &self.user)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Which input a [`TmapiError`] is about (env variable or UI field).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmapiField {
    Url,
    Auth,
    User,
    Token,
}

impl TmapiField {
    /// The environment variable for this input.
    pub fn env_var(self) -> &'static str {
        match self {
            TmapiField::Url => "APERTURE_TMAPI_URL",
            TmapiField::Auth => "APERTURE_TMAPI_AUTH",
            TmapiField::User => "APERTURE_TMAPI_USER",
            TmapiField::Token => "APERTURE_TMAPI_TOKEN",
        }
    }
}

/// A TeslaMateApi config that failed validation. The message never echoes the token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TmapiError {
    pub field: TmapiField,
    pub message: String,
}

impl fmt::Display for TmapiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TmapiError {}

fn tmapi_err(field: TmapiField, message: impl Into<String>) -> TmapiError {
    TmapiError { field, message: message.into() }
}

impl TmapiConfig {
    /// Validates a TeslaMateApi config: the one set of rules for `APERTURE_TMAPI_*` (env) and
    /// for a config saved in the UI (`PUT /api/v1/mirror/config`).
    /// * `url`: `https://<instance>.api.myteslamate.com` (port 443) or `http(s)://` elsewhere
    ///   (a self-hosted TeslaMateApi; its address is checked by the egress guard); base URL only
    ///   (no credentials, path, query or fragment);
    /// * `auth`: `basic` (default) or `bearer`;
    /// * `user` (basic): default = the instance label of a MyTeslaMate host, else required; no `:`;
    /// * `token`: at least 8 characters, no whitespace or control characters.
    pub fn parse(url: &str, auth: Option<&str>, user: Option<String>, token: String) -> Result<Self, TmapiError> {
        use TmapiField::{Auth, Token, Url, User};
        let url = url::Url::parse(url.trim_end_matches('/')).map_err(|_| tmapi_err(Url, "the URL is not valid"))?;
        if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
            return Err(tmapi_err(Url, "the URL must not contain credentials, a query or a fragment (enter the user and password separately)"));
        }
        if !matches!(url.path(), "" | "/") {
            return Err(tmapi_err(Url, "the URL must be the base URL only (no path), e.g. https://your-instance.api.myteslamate.com"));
        }
        let host = url.host_str().ok_or_else(|| tmapi_err(Url, "the URL has no host"))?.to_ascii_lowercase();
        let external = crate::egress::is_tmapi_external_host(&host);
        if external {
            crate::egress::validate_tmapi_host(&host).map_err(|e| tmapi_err(Url, e))?;
            if url.scheme() != "https" || url.port().is_some_and(|p| p != 443) {
                return Err(tmapi_err(Url, "MyTeslaMate must be https:// on port 443"));
            }
        } else if !matches!(url.scheme(), "http" | "https") {
            return Err(tmapi_err(Url, "the URL must be http(s)://"));
        }
        let auth = match auth.unwrap_or("basic") {
            "basic" => TmapiAuth::Basic,
            "bearer" => TmapiAuth::Bearer,
            _ => return Err(tmapi_err(Auth, "the sign-in method must be basic or bearer")),
        };
        let user = match (auth, user) {
            (TmapiAuth::Basic, Some(u)) => Some(u),
            (TmapiAuth::Basic, None) if external => host.split('.').next().map(String::from),
            (TmapiAuth::Basic, None) => return Err(tmapi_err(User, "Basic Auth needs a user name for a self-hosted TeslaMateApi")),
            (TmapiAuth::Bearer, _) => None,
        };
        if user.as_deref().is_some_and(|u| u.contains(':')) {
            return Err(tmapi_err(User, "the user name must not contain ':'"));
        }
        if token.len() < 8 || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(tmapi_err(Token, "the password/token looks invalid (at least 8 characters, no spaces)"));
        }
        let base_url = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default())
            + &url.port().map(|p| format!(":{p}")).unwrap_or_default();
        Ok(TmapiConfig { base_url, host, external, auth, user, token: crate::secrets_file::Secret::new(token) })
    }
}

/// Parses the `APERTURE_TMAPI_*` variables (only read when `APERTURE_SOURCE=teslamateapi`).
fn parse_tmapi(get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<TmapiConfig> {
    let url = get("APERTURE_TMAPI_URL").context("APERTURE_SOURCE=teslamateapi requires APERTURE_TMAPI_URL")?;
    let token = get("APERTURE_TMAPI_TOKEN").context("APERTURE_SOURCE=teslamateapi requires APERTURE_TMAPI_TOKEN (or _FILE)")?;
    TmapiConfig::parse(&url, get("APERTURE_TMAPI_AUTH").as_deref(), get("APERTURE_TMAPI_USER"), token)
        .map_err(|e| anyhow::anyhow!("{}: {}", e.field.env_var(), e.message))
}

/// A RivianMate database to mirror (Settings → Vehicle Connectivity). Internal network only.
#[derive(Clone, Debug)]
pub struct RivianMateConfig {
    pub opts: PgConnectOptions,
    /// Host only (no port, user or password), for the internal-address check.
    pub host: String,
    /// `host:port/database` for status and logs (never the user or password).
    pub display: String,
}

impl RivianMateConfig {
    /// Parses `postgres://user:password@host:port/database`. The error never echoes the value.
    pub fn parse(url: &str) -> anyhow::Result<Self> {
        let opts: PgConnectOptions =
            url.parse().map_err(|_| anyhow::anyhow!("APERTURE_RIVIANMATE_DATABASE_URL is not a valid postgres URL"))?;
        let host = opts.get_host().to_string();
        if host.is_empty() || host.starts_with('/') {
            bail!("APERTURE_RIVIANMATE_DATABASE_URL must name a host (a Unix socket is not supported)");
        }
        let display = format!("{}:{}/{}", host, opts.get_port(), opts.get_database().unwrap_or(""));
        Ok(Self { opts, host, display })
    }
}

/// Per-client rate limits (tower_governor, GCRA). `None` = that limit is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimitConfig {
    /// Every `/api` request: `APERTURE_RATE_LIMIT_PER_MIN` (default 600) with a burst of
    /// `APERTURE_RATE_LIMIT_BURST` (default 120).
    pub global: Option<(u32, u32)>,
    /// Login, Ion chat and car commands: `APERTURE_RATE_LIMIT_STRICT_PER_MIN` (default 10)
    /// with a burst of `APERTURE_RATE_LIMIT_STRICT_BURST` (default 10).
    pub strict: Option<(u32, u32)>,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self { global: Some((600, 120)), strict: Some((10, 10)) }
    }
}

fn rate_limit_config(get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<RateLimitConfig> {
    if let Some(v) = get("APERTURE_RATE_LIMIT")
        && !parse_bool("APERTURE_RATE_LIMIT", &v)?
    {
        return Ok(RateLimitConfig { global: None, strict: None });
    }
    let num = |name: &str, default: u32| -> anyhow::Result<u32> {
        match get(name) {
            None => Ok(default),
            Some(v) => match v.parse::<u32>() {
                Ok(n) if (1..=1_000_000).contains(&n) => Ok(n),
                _ => bail!("{name} must be a whole number 1..1000000"),
            },
        }
    };
    let d = RateLimitConfig::default();
    let (g, gb) = d.global.unwrap_or((600, 120));
    let (s, sb) = d.strict.unwrap_or((10, 10));
    Ok(RateLimitConfig {
        global: Some((num("APERTURE_RATE_LIMIT_PER_MIN", g)?, num("APERTURE_RATE_LIMIT_BURST", gb)?)),
        strict: Some((num("APERTURE_RATE_LIMIT_STRICT_PER_MIN", s)?, num("APERTURE_RATE_LIMIT_STRICT_BURST", sb)?)),
    })
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("db", &self.db_display)
            .field("app_db", &self.app_db_display)
            .field("db_layout", &self.db_layout)
            .field("mqtt", &self.mqtt)
            .field("bind", &self.bind)
            .field("auth", &self.auth)
            .field("allowed_users", &self.allowed_users.len())
            .field("password_hash", &self.password_hash.as_ref().map(|_| "<redacted>"))
            .field("session_secret", &self.session_secret.as_ref().map(|_| "<redacted>"))
            .field("cookie_secure", &self.cookie_secure)
            .field("proxy", &self.proxy)
            .field("tailscale_trusted", &self.tailscale_trusted)
            .field("cf", &self.cf)
            .field("logout_url", &self.logout_url)
            .field("tiles_dir", &self.tiles_dir)
            .field("no_migrate", &self.no_migrate)
            .field("state_dir", &self.state_dir)
            .field("dcfc_api_key", &self.dcfc_api_key.as_ref().map(|_| "<redacted>"))
            .field("eia_api_key", &self.eia_api_key.as_ref().map(|_| "<redacted>"))
            .field("car_control", &self.car_control)
            .field("notify_url", &self.notify_url.as_ref().map(|_| "<redacted>"))
            .field("notify_token", &self.notify_token.as_ref().map(|_| "<redacted>"))
            .field("ai_keys", &self.ai_keys.keys().collect::<Vec<_>>())
            .field("fleet_tokens", &self.fleet_tokens.keys().collect::<Vec<_>>())
            .field("file_secrets", &self.file_secrets)
            .field("master_key_path", &self.master_key_path)
            .field("master_key", &self.master_key.as_ref().map(|_| "<present>"))
            .field("view_only", &self.view_only)
            .field("allow_ui_secrets", &self.allow_ui_secrets)
            .field("internet_access", &self.internet_access)
            .field("rate_limit", &self.rate_limit)
            .field("source", &self.source)
            .finish()
    }
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Secret variables that also accept `<VAR>_FILE`.
pub const SECRET_VARS: &[&str] = &[
    "APERTURE_SESSION_SECRET",
    "APERTURE_PASSWORD_HASH",
    "APERTURE_PROXY_SECRET",
    "DATABASE_URL",
    "DATABASE_PASS",
    "APERTURE_DB_URL",
    "APERTURE_DB_PASS",
    "MQTT_PASSWORD",
    "TESLAMATEAPI_TOKEN",
    crate::secrets_file::TMAPI_TOKEN,
    "APERTURE_RIVIANMATE_DATABASE_URL",
    crate::secrets_file::ANTHROPIC_API_KEY,
    crate::secrets_file::OPENAI_API_KEY,
    crate::secrets_file::GEMINI_API_KEY,
    crate::secrets_file::LOCAL_AI_API_KEY,
    crate::secrets_file::DCFC_API_KEY,
    crate::secrets_file::EIA_API_KEY,
    crate::secrets_file::NOTIFY_URL,
    crate::secrets_file::NOTIFY_TOKEN,
    crate::secrets_file::MYTESLAMATE_TOKEN,
    crate::secrets_file::TESLEMETRY_TOKEN,
    crate::secrets_file::TESLA_REFRESH_TOKEN,
];

/// Largest `_FILE` read (secrets are short; this bounds a mistaken path).
const MAX_SECRET_FILE: u64 = 64 * 1024;

/// Reads a `_FILE` secret: content with trailing CR/LF trimmed (the Docker convention).
pub fn read_secret_file(var: &str, path: &str) -> anyhow::Result<Zeroizing<String>> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| anyhow::anyhow!("{var}_FILE: cannot open the file ({:?})", e.kind()))?;
    let mut buf = Zeroizing::new(String::new());
    f.take(MAX_SECRET_FILE + 1)
        .read_to_string(&mut buf)
        .map_err(|e| anyhow::anyhow!("{var}_FILE: cannot read the file ({:?})", e.kind()))?;
    if buf.len() as u64 > MAX_SECRET_FILE {
        bail!("{var}_FILE: the file is larger than {MAX_SECRET_FILE} bytes");
    }
    let trimmed = buf.trim_end_matches(['\n', '\r']).len();
    buf.truncate(trimmed);
    if buf.is_empty() {
        bail!("{var}_FILE: the file is empty");
    }
    Ok(buf)
}

/// `{prefix}_URL`, or `{prefix}_HOST` (+ `_PORT`, `_NAME`, `_USER`, `_PASS`). Returns the
/// options and a password-free `host:port/name` for log lines; `None` when neither is set.
fn parse_db(
    get: &impl Fn(&str) -> Option<String>,
    prefix: &str,
    default_name: &str,
    default_user: &str,
) -> anyhow::Result<Option<(PgConnectOptions, String)>> {
    if let Some(url) = get(&format!("{prefix}_URL")) {
        let opts: PgConnectOptions = url.parse().with_context(|| format!("{prefix}_URL is not a valid postgres URL"))?;
        let display = format!("{}:{}/{}", opts.get_host(), opts.get_port(), opts.get_database().unwrap_or(""));
        return Ok(Some((opts, display)));
    }
    let Some(host) = get(&format!("{prefix}_HOST")) else { return Ok(None) };
    let port: u16 = get(&format!("{prefix}_PORT"))
        .map(|p| p.parse())
        .transpose()
        .with_context(|| format!("{prefix}_PORT must be a port number"))?
        .unwrap_or(5432);
    let name = get(&format!("{prefix}_NAME")).unwrap_or_else(|| default_name.into());
    let mut opts = PgConnectOptions::new()
        .host(&host)
        .port(port)
        .database(&name)
        .username(&get(&format!("{prefix}_USER")).unwrap_or_else(|| default_user.into()));
    if let Some(pass) = get(&format!("{prefix}_PASS")).map(Zeroizing::new) {
        // sqlx keeps its own copy (PgConnectOptions has no secret type).
        opts = opts.password(&pass);
    }
    Ok(Some((opts, format!("{host}:{port}/{name}"))))
}

fn parse_bool(name: &str, v: &str) -> anyhow::Result<bool> {
    match v.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => bail!("{name} must be true or false"),
    }
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(var)
    }

    /// Builds the config from an arbitrary lookup (used by tests).
    pub fn from_lookup(raw: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        // `<VAR>_FILE` for secret variables, resolved lazily so only variables that are
        // actually consulted are looked up (car control reads nothing while off).
        let file_secrets: RefCell<BTreeSet<&'static str>> = RefCell::new(BTreeSet::new());
        let file_error: RefCell<Option<anyhow::Error>> = RefCell::new(None);
        let get = |name: &str| -> Option<String> {
            if let Some(v) = raw(name) {
                return Some(v);
            }
            let var = SECRET_VARS.iter().find(|v| **v == name)?;
            let path = raw(&format!("{name}_FILE"))?;
            match read_secret_file(name, &path) {
                Ok(v) => {
                    file_secrets.borrow_mut().insert(var);
                    Some(v.to_string())
                }
                Err(e) => {
                    file_error.borrow_mut().get_or_insert(e);
                    None
                }
            }
        };
        let cfg = Self::build(&get, &raw);
        if let Some(e) = file_error.into_inner() {
            return Err(e);
        }
        let mut cfg = cfg?;
        cfg.file_secrets = file_secrets.into_inner();
        Ok(cfg)
    }

    /// True when `var` was read from `<var>_FILE`.
    pub fn from_file(&self, var: &str) -> bool {
        self.file_secrets.contains(var)
    }

    fn build(get: &impl Fn(&str) -> Option<String>, raw: &impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let source = match get("APERTURE_SOURCE").as_deref().unwrap_or("teslamate") {
            "teslamate" => Source::TeslaMate,
            "teslamateapi" => Source::TeslaMateApi(parse_tmapi(get)?),
            other => bail!("APERTURE_SOURCE must be teslamate or teslamateapi (got {other:?})"),
        };
        let teslamate_db = parse_db(get, "DATABASE", "teslamate", "teslamate")?;
        let own_db = parse_db(get, "APERTURE_DB", "aperture", "aperture")?;
        let none = || (None, "<not configured>".to_string());
        let ((db, db_display), (app_db, app_db_display), db_layout) = match (&source, own_db) {
            // Mirror: one database, Aperture's. `DATABASE_*` still accepted (warned at startup).
            (Source::TeslaMateApi(_), Some(own)) => ((Some(own.0), own.1), none(), DbLayout::Mirror { from_database_env: false }),
            (Source::TeslaMateApi(_), None) => {
                let from_env = teslamate_db.is_some();
                (teslamate_db.map(|(o, d)| (Some(o), d)).unwrap_or_else(none), none(), DbLayout::Mirror { from_database_env: from_env })
            }
            (Source::TeslaMate, Some(own)) => {
                (teslamate_db.map(|(o, d)| (Some(o), d)).unwrap_or_else(none), (Some(own.0), own.1), DbLayout::Separate)
            }
            (Source::TeslaMate, None) => (teslamate_db.map(|(o, d)| (Some(o), d)).unwrap_or_else(none), none(), DbLayout::Legacy),
        };
        // Pin the search path. Postgres defaults to `"$user", public`, so when the DB role is
        // named `aperture` (as the deploy docs recommend) unqualified TeslaMate tables such as
        // `settings` would resolve to Aperture's own `aperture.settings` instead of
        // `public.settings`. Aperture's tables are always schema-qualified.
        let db = db.map(|o| o.options([("search_path", "public")]));
        // The mirror's live state comes from polling TeslaMateApi, not MQTT.
        let mqtt = match get("MQTT_HOST").filter(|_| matches!(source, Source::TeslaMate)) {
            Some(host) => Some(MqttConfig {
                host,
                port: get("MQTT_PORT")
                    .map(|p| p.parse())
                    .transpose()
                    .context("MQTT_PORT must be a port number")?
                    .unwrap_or(1883),
                username: get("MQTT_USERNAME"),
                password: get("MQTT_PASSWORD").map(SecretString::from),
                namespace: get("MQTT_NAMESPACE"),
            }),
            None => None,
        };

        let bind: SocketAddr = get("APERTURE_BIND")
            .unwrap_or_else(|| "127.0.0.1:8080".into())
            .parse()
            .context("APERTURE_BIND must be ip:port")?;

        let auth = match get("APERTURE_AUTH").as_deref().unwrap_or("tailscale") {
            "tailscale" => AuthMode::Tailscale,
            "password" => AuthMode::Password,
            "none" => AuthMode::None,
            "cloudflare_access" => AuthMode::CloudflareAccess,
            "pangolin" => AuthMode::Pangolin,
            "proxy_header" => AuthMode::ProxyHeader,
            other => bail!(
                "APERTURE_AUTH must be tailscale, password, none, cloudflare_access, pangolin or proxy_header (got {other:?})"
            ),
        };

        let allowed_users = get("APERTURE_ALLOWED_USERS")
            .map(|s| {
                s.split(',')
                    .map(|u| u.trim().to_ascii_lowercase())
                    .filter(|u| !u.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let password_hash = get("APERTURE_PASSWORD_HASH");
        let session_secret: Option<SecretSlice<u8>> = get("APERTURE_SESSION_SECRET").map(|s| s.into_bytes().into());
        let cookie_secure = match get("APERTURE_COOKIE_SECURE") {
            Some(v) => parse_bool("APERTURE_COOKIE_SECURE", &v)?,
            None => true,
        };
        let tiles_dir = PathBuf::from(get("APERTURE_TILES_DIR").unwrap_or_else(|| "/data/tiles".into()));
        let allow_non_loopback = match get("APERTURE_ALLOW_NON_LOOPBACK") {
            Some(v) => parse_bool("APERTURE_ALLOW_NON_LOOPBACK", &v)?,
            None => false,
        };

        let no_migrate = match get("APERTURE_NO_MIGRATE") {
            Some(v) => parse_bool("APERTURE_NO_MIGRATE", &v)?,
            None => false,
        };
        let view_only = match get("APERTURE_VIEW_ONLY") {
            Some(v) => parse_bool("APERTURE_VIEW_ONLY", &v)?,
            None => false,
        };
        let allow_ui_secrets = match get("APERTURE_ALLOW_UI_SECRETS") {
            Some(v) => parse_bool("APERTURE_ALLOW_UI_SECRETS", &v)?,
            None => false,
        };
        let internet_access = match get("APERTURE_INTERNET_ACCESS") {
            Some(v) => parse_bool("APERTURE_INTERNET_ACCESS", &v)?,
            None => true,
        };
        let rate_limit = rate_limit_config(&get)?;

        let proxy = match auth {
            AuthMode::Pangolin | AuthMode::ProxyHeader => Some(proxy_config(auth, get)?),
            _ => None,
        };
        let tailscale_trusted = match (auth, get("APERTURE_TRUSTED_PROXIES")) {
            (AuthMode::Tailscale, Some(v)) => {
                let list = proxy_auth::parse_cidr_list(&v).map_err(|e| anyhow::anyhow!("APERTURE_TRUSTED_PROXIES: {e}"))?;
                if list.iter().any(|c| c.prefix() == 0) {
                    bail!("APERTURE_TRUSTED_PROXIES must not contain a /0 network in tailscale mode");
                }
                list
            }
            _ => Vec::new(),
        };
        let cf = match auth {
            AuthMode::CloudflareAccess => Some(cf_config(get)?),
            _ => None,
        };
        let logout_url = match get("APERTURE_LOGOUT_URL") {
            Some(u) if u.starts_with('/') || u.starts_with("https://") => Some(u),
            Some(_) => bail!("APERTURE_LOGOUT_URL must be a path (/...) or an https:// URL"),
            None if auth == AuthMode::CloudflareAccess => Some(cf_access::LOGOUT_PATH.to_string()),
            None => None,
        };

        let state_dir = PathBuf::from(get("APERTURE_STATE_DIR").unwrap_or_else(|| "/data/state".into()));
        let dcfc_api_key = match get("APERTURE_DCFC_API_KEY") {
            Some(k) => {
                crate::secrets_file::validate_dcfc_key(&k)
                    .map_err(|e| anyhow::anyhow!("APERTURE_DCFC_API_KEY is invalid: {e}"))?;
                Some(crate::secrets_file::Secret::new(k))
            }
            None => None,
        };
        let eia_api_key = match get("APERTURE_EIA_API_KEY") {
            Some(k) => {
                crate::secrets_file::validate_eia_key(&k).map_err(|e| anyhow::anyhow!("APERTURE_EIA_API_KEY is invalid: {e}"))?;
                Some(crate::secrets_file::Secret::new(k))
            }
            None => None,
        };
        let notify_url = match get("APERTURE_NOTIFY_URL") {
            Some(u) => {
                crate::secrets_file::validate_notify_url(&u)
                    .map_err(|e| anyhow::anyhow!("APERTURE_NOTIFY_URL is invalid: {e}"))?;
                Some(crate::secrets_file::Secret::new(u))
            }
            None => None,
        };
        let notify_token = match get("APERTURE_NOTIFY_TOKEN") {
            Some(t) => {
                crate::secrets_file::validate_notify_token(&t)
                    .map_err(|e| anyhow::anyhow!("APERTURE_NOTIFY_TOKEN is invalid: {e}"))?;
                Some(crate::secrets_file::Secret::new(t))
            }
            None => None,
        };

        let car_control = car_control_config(get)?;
        let mut ai_keys = std::collections::HashMap::new();
        for var in crate::secrets_file::AI_KEYS {
            if let Some(k) = get(var) {
                crate::secrets_file::validate_ai_key(var, &k).map_err(|e| anyhow::anyhow!("{var} is invalid: {e}"))?;
                ai_keys.insert(var, crate::secrets_file::Secret::new(k));
            }
        }
        let mut fleet_tokens = std::collections::HashMap::new();
        for var in crate::secrets_file::FLEET_KEYS {
            if let Some(k) = get(var) {
                crate::secrets_file::validate_fleet_token(&k).map_err(|e| anyhow::anyhow!("{var} is invalid: {e}"))?;
                fleet_tokens.insert(var, crate::secrets_file::Secret::new(k));
            }
        }

        match auth {
            AuthMode::None if !bind.ip().is_loopback() => {
                bail!("APERTURE_AUTH=none is only allowed when APERTURE_BIND is a loopback address")
            }
            AuthMode::Tailscale if !bind.ip().is_loopback() && !allow_non_loopback && tailscale_trusted.is_empty() => {
                bail!(
                    "APERTURE_AUTH=tailscale trusts the Tailscale-User-Login header, so APERTURE_BIND \
                     must be loopback, or APERTURE_TRUSTED_PROXIES must name the tailscale sidecar's \
                     address (APERTURE_ALLOW_NON_LOOPBACK=true only if a trusted proxy is the sole client)"
                )
            }
            AuthMode::Password => {
                let Some(hash) = &password_hash else {
                    bail!("APERTURE_AUTH=password requires APERTURE_PASSWORD_HASH (argon2 PHC string)");
                };
                argon2::PasswordHash::new(hash)
                    .map_err(|_| anyhow::anyhow!("APERTURE_PASSWORD_HASH is not a valid PHC string"))?;
                match &session_secret {
                    Some(s) if s.expose_secret().len() >= 32 => {}
                    Some(_) => bail!("APERTURE_SESSION_SECRET must be at least 32 characters"),
                    None => bail!("APERTURE_AUTH=password requires APERTURE_SESSION_SECRET"),
                }
            }
            _ => {}
        }

        let rivianmate = get("APERTURE_RIVIANMATE_DATABASE_URL")
            .filter(|v| !v.trim().is_empty())
            .map(|v| RivianMateConfig::parse(v.trim()))
            .transpose()?;

        let master_key_path = crate::vault::configured_path(raw);
        let master_key = crate::vault::MasterKey::load_configured(&master_key_path, &state_dir)
            .map_err(|e| anyhow::anyhow!("master key {}: {e}", master_key_path.display()))?
            .map(Arc::new);

        Ok(Config {
            db,
            db_display,
            app_db,
            app_db_display,
            db_layout,
            mqtt,
            bind,
            auth,
            allowed_users,
            password_hash,
            session_secret,
            cookie_secure,
            proxy,
            tailscale_trusted,
            cf,
            logout_url,
            tiles_dir,
            no_migrate,
            state_dir,
            dcfc_api_key,
            eia_api_key,
            car_control,
            notify_url,
            notify_token,
            ai_keys,
            fleet_tokens,
            file_secrets: BTreeSet::new(),
            master_key_path,
            master_key,
            view_only,
            allow_ui_secrets,
            internet_access,
            rate_limit,
            source,
            rivianmate,
        })
    }

    /// The MQTT topic prefix up to and including `cars/`.
    pub fn mqtt_prefix(namespace: Option<&str>) -> String {
        match namespace {
            Some(ns) => format!("teslamate/{ns}/cars/"),
            None => "teslamate/cars/".to_string(),
        }
    }
}

/// Reads the kill switch first. Only when it is `on` **and** the `car-control`
/// feature is compiled in are any TeslaMateApi variables read at all.
fn car_control_config(get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<CarControlConfig> {
    // Ultra Secure Mode wins over everything: no TeslaMateApi variable is read at all.
    if get("APERTURE_ULTRA_SECURE")
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "1" | "true" | "yes"))
    {
        return Ok(CarControlConfig::Disabled(DisabledReason::UltraSecure));
    }
    let on = match get("APERTURE_CAR_CONTROL") {
        Some(v) => match v.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => bail!("APERTURE_CAR_CONTROL must be on or off (got {v:?})"),
        },
        None => false,
    };
    if !on {
        return Ok(CarControlConfig::Disabled(DisabledReason::Environment));
    }
    #[cfg(feature = "car-control")]
    let cc = crate::control::TeslaMateApiConfig::from_lookup(get).map(CarControlConfig::Enabled);
    #[cfg(not(feature = "car-control"))]
    let cc = Ok(CarControlConfig::Disabled(DisabledReason::NotCompiled));
    cc
}

fn header_name(var: &str, v: &str) -> anyhow::Result<HeaderName> {
    HeaderName::from_bytes(v.trim().as_bytes()).map_err(|_| anyhow::anyhow!("{var}: {v:?} is not a valid header name"))
}

/// `pangolin` / `proxy_header`: these bind non-loopback by design (the tunnel
/// connector is another container), so a trusted-proxy list and/or a shared
/// secret is mandatory instead of `APERTURE_ALLOW_NON_LOOPBACK`.
fn proxy_config(auth: AuthMode, get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<ProxyAuthConfig> {
    let mode = auth.as_str();
    let trusted = match get("APERTURE_TRUSTED_PROXIES") {
        Some(v) => proxy_auth::parse_cidr_list(&v).map_err(|e| anyhow::anyhow!("APERTURE_TRUSTED_PROXIES: {e}"))?,
        None => Vec::new(),
    };
    let secret: Option<SecretSlice<u8>> = get("APERTURE_PROXY_SECRET").map(|s| s.into_bytes().into());
    let secret_header = match get("APERTURE_PROXY_SECRET_HEADER") {
        Some(h) if secret.is_none() => {
            bail!("APERTURE_PROXY_SECRET_HEADER ({h}) is set but APERTURE_PROXY_SECRET is not")
        }
        Some(h) => header_name("APERTURE_PROXY_SECRET_HEADER", &h)?,
        None => HeaderName::from_static(proxy_auth::DEFAULT_SECRET_HEADER),
    };
    if trusted.is_empty() && secret.is_none() {
        bail!(
            "APERTURE_AUTH={mode} trusts an identity header, so it needs APERTURE_TRUSTED_PROXIES (the \
             tunnel connector's CIDR) and/or APERTURE_PROXY_SECRET (a shared-secret header the proxy adds)"
        );
    }
    if let Some(s) = &secret
        && s.expose_secret().len() < proxy_auth::MIN_SECRET_LEN
    {
        bail!("APERTURE_PROXY_SECRET must be at least {} characters", proxy_auth::MIN_SECRET_LEN);
    }
    if secret.is_none() && trusted.iter().any(|c| c.prefix() == 0) {
        bail!("APERTURE_TRUSTED_PROXIES must not contain a /0 network unless APERTURE_PROXY_SECRET is set");
    }
    let user_headers = match (auth, get("APERTURE_PROXY_USER_HEADER")) {
        (_, Some(v)) => v
            .split(',')
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(|h| header_name("APERTURE_PROXY_USER_HEADER", h))
            .collect::<anyhow::Result<Vec<_>>>()?,
        (AuthMode::Pangolin, None) => {
            proxy_auth::PANGOLIN_USER_HEADERS.iter().map(|h| HeaderName::from_static(h)).collect()
        }
        _ => bail!("APERTURE_AUTH=proxy_header requires APERTURE_PROXY_USER_HEADER (e.g. Remote-User)"),
    };
    if user_headers.is_empty() {
        bail!("APERTURE_PROXY_USER_HEADER is empty");
    }
    if user_headers.contains(&secret_header) {
        bail!("APERTURE_PROXY_SECRET_HEADER must differ from the identity header");
    }
    Ok(ProxyAuthConfig { trusted, secret_header, secret, user_headers })
}

fn cf_config(get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<CfAccessConfig> {
    let Some(team) = get("APERTURE_CF_TEAM_DOMAIN") else {
        bail!("APERTURE_AUTH=cloudflare_access requires APERTURE_CF_TEAM_DOMAIN (e.g. your-team.cloudflareaccess.com)");
    };
    let team = team.trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
    if crate::egress::validate_cf_team_domain(&team).is_err() {
        bail!("APERTURE_CF_TEAM_DOMAIN must be a host name like your-team.cloudflareaccess.com");
    }
    let Some(aud) = get("APERTURE_CF_AUD") else {
        bail!("APERTURE_AUTH=cloudflare_access requires APERTURE_CF_AUD (the Access application's AUD tag)");
    };
    // Override for tests / unusual setups; plain http only to loopback.
    let certs_url = match get("APERTURE_CF_CERTS_URL") {
        Some(u)
            if u.starts_with("https://") || u.starts_with("http://127.0.0.1:") || u.starts_with("http://localhost:") =>
        {
            u
        }
        Some(_) => bail!("APERTURE_CF_CERTS_URL must be an https:// URL"),
        None => format!("https://{team}/cdn-cgi/access/certs"),
    };
    Ok(CfAccessConfig { team_domain: team, aud, certs_url })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> anyhow::Result<Config> {
        let m: HashMap<String, String> =
            pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn ui_secrets_and_internet_env() {
        let c = cfg(&[]).unwrap();
        assert!(!c.allow_ui_secrets, "keys come from the environment by default (#54)");
        assert!(c.internet_access);
        let c = cfg(&[("APERTURE_ALLOW_UI_SECRETS", "true"), ("APERTURE_INTERNET_ACCESS", "off")]).unwrap();
        assert!(c.allow_ui_secrets);
        assert!(!c.internet_access);
        assert!(cfg(&[("APERTURE_ALLOW_UI_SECRETS", "maybe")]).is_err());
        assert!(cfg(&[("APERTURE_INTERNET_ACCESS", "sometimes")]).is_err());
    }

    #[test]
    fn defaults() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.auth, AuthMode::Tailscale);
        assert_eq!(c.bind.to_string(), "127.0.0.1:8080");
        assert!(c.cookie_secure);
        assert!(c.db.is_none());
        assert_eq!(c.tiles_dir, PathBuf::from("/data/tiles"));
    }

    #[test]
    fn source_teslamateapi() {
        let src = ("APERTURE_SOURCE", "teslamateapi");
        let tok = ("APERTURE_TMAPI_TOKEN", "fake-token-1234");
        assert!(matches!(cfg(&[]).unwrap().source, Source::TeslaMate));
        // MyTeslaMate: user defaults to the instance label; MQTT is ignored in this mode.
        let c = cfg(&[src, tok, ("APERTURE_TMAPI_URL", "https://demo.api.myteslamate.com/"), ("MQTT_HOST", "mosquitto")]).unwrap();
        let t = c.source.tmapi().unwrap();
        assert!(t.external && t.auth == TmapiAuth::Basic);
        assert_eq!((t.base_url.as_str(), t.user.as_deref()), ("https://demo.api.myteslamate.com", Some("demo")));
        assert!(c.mqtt.is_none());
        assert!(!format!("{c:?}").contains("fake-token"));
        // Self-hosted: internal, basic needs a user; bearer doesn't.
        let local = ("APERTURE_TMAPI_URL", "http://teslamateapi:8080");
        assert!(cfg(&[src, tok, local]).is_err());
        let c = cfg(&[src, tok, local, ("APERTURE_TMAPI_AUTH", "bearer")]).unwrap();
        let t = c.source.tmapi().unwrap();
        assert!(!t.external && t.base_url == "http://teslamateapi:8080" && t.user.is_none());
        // Refused.
        for url in [
            "http://demo.api.myteslamate.com",
            "https://demo.api.myteslamate.com:8443",
            "https://a.b.api.myteslamate.com",
            "https://demo.api.myteslamate.com/api/v1",
            "https://user:pw@demo.api.myteslamate.com",
            "https://demo.api.myteslamate.com/?token=x",
            "ftp://teslamateapi",
        ] {
            assert!(cfg(&[src, tok, ("APERTURE_TMAPI_URL", url)]).is_err(), "{url}");
        }
        assert!(cfg(&[src, ("APERTURE_TMAPI_URL", "https://demo.api.myteslamate.com")]).is_err(), "token required");
        assert!(cfg(&[src, ("APERTURE_TMAPI_TOKEN", "short"), ("APERTURE_TMAPI_URL", "https://demo.api.myteslamate.com")]).is_err());
        assert!(cfg(&[("APERTURE_SOURCE", "grafana")]).is_err());
    }

    #[test]
    fn tailscale_non_loopback_needs_trusted_proxy() {
        let bind = ("APERTURE_BIND", "0.0.0.0:8080");
        assert!(cfg(&[bind]).is_err());
        let c = cfg(&[bind, ("APERTURE_TRUSTED_PROXIES", "172.31.251.10/32")]).unwrap();
        assert_eq!(c.tailscale_trusted.len(), 1);
        assert!(cfg(&[bind, ("APERTURE_TRUSTED_PROXIES", "0.0.0.0/0")]).is_err());
        assert!(cfg(&[bind, ("APERTURE_TRUSTED_PROXIES", "not-an-ip")]).is_err());
        // Loopback default without the option still works; other modes ignore it here.
        assert!(cfg(&[]).unwrap().tailscale_trusted.is_empty());
        assert!(cfg(&[bind, ("APERTURE_ALLOW_NON_LOOPBACK", "true")]).unwrap().tailscale_trusted.is_empty());
    }

    #[test]
    fn none_requires_loopback() {
        assert!(cfg(&[("APERTURE_AUTH", "none"), ("APERTURE_BIND", "0.0.0.0:8080")]).is_err());
        assert!(cfg(&[("APERTURE_AUTH", "none"), ("APERTURE_BIND", "127.0.0.1:9000")]).is_ok());
        assert!(cfg(&[("APERTURE_AUTH", "none"), ("APERTURE_BIND", "[::1]:9000")]).is_ok());
    }

    #[test]
    fn password_requires_hash_and_secret() {
        assert!(cfg(&[("APERTURE_AUTH", "password")]).is_err());
        use argon2::{Argon2, PasswordHasher};
        let hash = Argon2::default().hash_password(b"test-only").unwrap().to_string();
        let hash = hash.as_str();
        assert!(cfg(&[("APERTURE_AUTH", "password"), ("APERTURE_PASSWORD_HASH", hash)]).is_err());
        assert!(
            cfg(&[
                ("APERTURE_AUTH", "password"),
                ("APERTURE_PASSWORD_HASH", hash),
                ("APERTURE_SESSION_SECRET", "0123456789abcdef0123456789abcdef"), // gitleaks:allow (test literal)
            ])
            .is_ok()
        );
    }

    #[test]
    fn db_layouts() {
        let tm = ("DATABASE_HOST", "database");
        let own = ("APERTURE_DB_HOST", "aperture-db");
        // teslamate mode + APERTURE_DB_*: Aperture's own database (defaults aperture/aperture).
        let c = cfg(&[tm, own, ("APERTURE_DB_PASS", "own_db_test_pw")]).unwrap();
        assert_eq!(c.db_layout, DbLayout::Separate);
        assert_eq!((c.db_display.as_str(), c.app_db_display.as_str()), ("database:5432/teslamate", "aperture-db:5432/aperture"));
        assert_eq!(c.app_db.as_ref().unwrap().get_username(), "aperture");
        assert!(!format!("{c:?}").contains("own_db_test_pw"));
        // Without APERTURE_DB_*: the legacy layout (schema `aperture` in TeslaMate's database).
        let c = cfg(&[tm]).unwrap();
        assert_eq!(c.db_layout, DbLayout::Legacy);
        assert!(c.app_db.is_none());
        // A URL works too.
        let c = cfg(&[tm, ("APERTURE_DB_URL", "postgres://aperture@aperture-db:5433/own")]).unwrap();
        assert_eq!(c.app_db_display, "aperture-db:5433/own");
        assert!(cfg(&[tm, ("APERTURE_DB_URL", "not a url")]).is_err());
        assert!(cfg(&[tm, own, ("APERTURE_DB_PORT", "x")]).is_err());
        // Mirror: one database; APERTURE_DB_* preferred, DATABASE_* still accepted.
        let mirror = [("APERTURE_SOURCE", "teslamateapi"), ("APERTURE_TMAPI_TOKEN", "fake-token-1234"), ("APERTURE_TMAPI_URL", "https://demo.api.myteslamate.com")];
        let c = cfg(&[mirror[0], mirror[1], mirror[2], own]).unwrap();
        assert_eq!(c.db_layout, DbLayout::Mirror { from_database_env: false });
        assert_eq!(c.db_display, "aperture-db:5432/aperture");
        assert!(c.app_db.is_none());
        let c = cfg(&[mirror[0], mirror[1], mirror[2], tm]).unwrap();
        assert_eq!(c.db_layout, DbLayout::Mirror { from_database_env: true });
        assert_eq!(c.db_display, "database:5432/teslamate");
        let c = cfg(&[mirror[0], mirror[1], mirror[2], tm, own]).unwrap();
        assert_eq!((c.db_layout, c.db_display.as_str()), (DbLayout::Mirror { from_database_env: false }, "aperture-db:5432/aperture"));
    }

    #[test]
    fn app_db_password_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pw");
        std::fs::write(&f, "own_db_file_pw\n").unwrap();
        let p = f.display().to_string();
        let c = cfg(&[("DATABASE_HOST", "database"), ("APERTURE_DB_HOST", "aperture-db"), ("APERTURE_DB_PASS_FILE", &p)]).unwrap();
        assert!(c.from_file("APERTURE_DB_PASS"));
        assert!(!format!("{c:?}").contains("own_db_file_pw"));
    }

    #[test]
    fn db_from_parts_and_redaction() {
        let c = cfg(&[
            ("DATABASE_HOST", "database"),
            ("DATABASE_PASS", "aperture_test"),
            ("DATABASE_USER", "teslamate"),
        ])
        .unwrap();
        assert_eq!(c.db_display, "database:5432/teslamate");
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("aperture_test"));
    }

    #[test]
    fn proxy_modes_require_trusted_peer_or_secret() {
        let secret = "0123456789abcdef0123456789abcdef"; // gitleaks:allow (test literal)
        assert!(cfg(&[("APERTURE_AUTH", "pangolin"), ("APERTURE_BIND", "0.0.0.0:8080")]).is_err());
        // A non-loopback bind is fine once the protections are configured.
        let c = cfg(&[
            ("APERTURE_AUTH", "pangolin"),
            ("APERTURE_BIND", "0.0.0.0:8080"),
            ("APERTURE_TRUSTED_PROXIES", "172.20.0.0/24"),
        ])
        .unwrap();
        assert_eq!(c.logout_url, None);
        let p = c.proxy.unwrap();
        assert_eq!(p.user_headers, vec!["remote-email", "remote-user"]);
        assert!(p.secret.is_none());
        let c = cfg(&[("APERTURE_AUTH", "pangolin"), ("APERTURE_PROXY_SECRET", secret)]).unwrap();
        let dbg = format!("{c:?}");
        assert!(dbg.contains("<redacted>") && !dbg.contains(secret));
        assert!(cfg(&[("APERTURE_AUTH", "pangolin"), ("APERTURE_PROXY_SECRET", "short")]).is_err());
        assert!(cfg(&[("APERTURE_AUTH", "pangolin"), ("APERTURE_TRUSTED_PROXIES", "0.0.0.0/0")]).is_err());
        assert!(cfg(&[("APERTURE_AUTH", "pangolin"), ("APERTURE_TRUSTED_PROXIES", "not-an-ip")]).is_err());
        assert!(
            cfg(&[
                ("APERTURE_AUTH", "pangolin"),
                ("APERTURE_TRUSTED_PROXIES", "10.0.0.0/8"),
                ("APERTURE_PROXY_SECRET_HEADER", "X-Secret"),
            ])
            .is_err(),
            "secret header without a secret"
        );
        // proxy_header needs an explicit identity header.
        assert!(cfg(&[("APERTURE_AUTH", "proxy_header"), ("APERTURE_TRUSTED_PROXIES", "10.0.0.0/8")]).is_err());
        let c = cfg(&[
            ("APERTURE_AUTH", "proxy_header"),
            ("APERTURE_TRUSTED_PROXIES", "10.0.0.0/8"),
            ("APERTURE_PROXY_USER_HEADER", "X-Forwarded-Email"),
            ("APERTURE_LOGOUT_URL", "https://auth.example.com/logout"),
        ])
        .unwrap();
        assert_eq!(c.proxy.unwrap().user_headers, vec!["x-forwarded-email"]);
        assert_eq!(c.logout_url.as_deref(), Some("https://auth.example.com/logout"));
        assert!(
            cfg(&[
                ("APERTURE_AUTH", "pangolin"),
                ("APERTURE_TRUSTED_PROXIES", "10.0.0.0/8"),
                ("APERTURE_LOGOUT_URL", "javascript:alert(1)"),
            ])
            .is_err()
        );
    }

    #[test]
    fn cloudflare_access_config() {
        assert!(cfg(&[("APERTURE_AUTH", "cloudflare_access")]).is_err());
        assert!(
            cfg(&[("APERTURE_AUTH", "cloudflare_access"), ("APERTURE_CF_TEAM_DOMAIN", "your-team.cloudflareaccess.com")])
                .is_err()
        );
        let c = cfg(&[
            ("APERTURE_AUTH", "cloudflare_access"),
            ("APERTURE_BIND", "0.0.0.0:8080"),
            ("APERTURE_CF_TEAM_DOMAIN", "https://Your-Team.cloudflareaccess.com/"),
            ("APERTURE_CF_AUD", "test-aud"),
        ])
        .unwrap();
        assert_eq!(c.logout_url.as_deref(), Some("/cdn-cgi/access/logout"));
        let cf = c.cf.unwrap();
        assert_eq!(cf.team_domain, "your-team.cloudflareaccess.com");
        assert_eq!(cf.issuer(), "https://your-team.cloudflareaccess.com");
        assert_eq!(cf.certs_url, "https://your-team.cloudflareaccess.com/cdn-cgi/access/certs");
        assert!(
            cfg(&[
                ("APERTURE_AUTH", "cloudflare_access"),
                ("APERTURE_CF_TEAM_DOMAIN", "your-team.cloudflareaccess.com"),
                ("APERTURE_CF_AUD", "test-aud"),
                ("APERTURE_CF_CERTS_URL", "http://example.com/certs"),
            ])
            .is_err()
        );
        assert!(
            cfg(&[("APERTURE_AUTH", "cloudflare_access"), ("APERTURE_CF_TEAM_DOMAIN", "bad/domain"), ("APERTURE_CF_AUD", "x")])
                .is_err()
        );
        // The JWKS host must be a Cloudflare Access team domain (egress allowlist).
        assert!(
            cfg(&[("APERTURE_AUTH", "cloudflare_access"), ("APERTURE_CF_TEAM_DOMAIN", "auth.example.com"), ("APERTURE_CF_AUD", "x")])
                .is_err()
        );
    }

    #[test]
    fn state_dir_and_dcfc_key() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.state_dir, PathBuf::from("/data/state"));
        assert!(c.dcfc_api_key.is_none());
        let c = cfg(&[("APERTURE_DCFC_API_KEY", "dcfc_test_xxxxxxxxxxxx"), ("APERTURE_STATE_DIR", "/tmp/s")]).unwrap();
        assert_eq!(c.state_dir, PathBuf::from("/tmp/s"));
        assert!(!format!("{c:?}").contains("dcfc_test_xxxxxxxxxxxx"));
        assert!(cfg(&[("APERTURE_DCFC_API_KEY", "not-a-key")]).is_err());
    }

    #[test]
    fn fleet_tokens_from_env_are_redacted() {
        let c = cfg(&[("APERTURE_TESLEMETRY_TOKEN", "test-teslemetry-token-0000")]).unwrap();
        assert!(c.fleet_tokens.contains_key("APERTURE_TESLEMETRY_TOKEN"));
        assert!(!format!("{c:?}").contains("test-teslemetry-token-0000"));
        assert!(cfg(&[("APERTURE_MYTESLAMATE_TOKEN", "has space")]).is_err());
    }

    /// Records every env var name the config asks for.
    fn cfg_recording(pairs: &[(&str, &str)]) -> (anyhow::Result<Config>, Vec<String>) {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let asked = std::cell::RefCell::new(Vec::new());
        let r = Config::from_lookup(|k| {
            asked.borrow_mut().push(k.to_string());
            m.get(k).cloned()
        });
        (r, asked.into_inner())
    }

    const TMA_ENV: &[(&str, &str)] = &[
        ("TESLAMATEAPI_URL", "http://teslamateapi:8080"),
        ("TESLAMATEAPI_TOKEN", "test-token-not-real"),
        ("APERTURE_CAR_COMMANDS", "charge_start"),
    ];

    #[test]
    fn car_control_off_by_default_and_never_reads_teslamateapi_env() {
        for off in [None, Some("off"), Some("false"), Some("0")] {
            let mut env = TMA_ENV.to_vec();
            if let Some(v) = off {
                env.push(("APERTURE_CAR_CONTROL", v));
            }
            let (c, asked) = cfg_recording(&env);
            let c = c.unwrap();
            assert!(matches!(c.car_control, CarControlConfig::Disabled(DisabledReason::Environment)));
            assert!(!c.car_control.is_enabled());
            assert!(
                !asked.iter().any(|k| k.starts_with("TESLAMATEAPI") || k.starts_with("APERTURE_CAR_COMMAND")),
                "read {asked:?}"
            );
        }
        assert!(cfg(&[("APERTURE_CAR_CONTROL", "maybe")]).is_err());
        // Ultra Secure Mode forces controls off even when the switch says on.
        let c = cfg(&[("APERTURE_CAR_CONTROL", "on"), ("APERTURE_ULTRA_SECURE", "on")]).unwrap();
        assert!(matches!(c.car_control, CarControlConfig::Disabled(DisabledReason::UltraSecure)));
    }

    #[cfg(not(feature = "car-control"))]
    #[test]
    fn car_control_on_without_feature_is_not_compiled_in() {
        let mut env = TMA_ENV.to_vec();
        env.push(("APERTURE_CAR_CONTROL", "on"));
        let (c, asked) = cfg_recording(&env);
        let c = c.unwrap();
        assert!(matches!(c.car_control, CarControlConfig::Disabled(DisabledReason::NotCompiled)));
        assert!(!asked.iter().any(|k| k.starts_with("TESLAMATEAPI") || k.starts_with("APERTURE_CAR_COMMAND")), "read {asked:?}");
    }

    #[cfg(feature = "car-control")]
    #[test]
    fn car_control_on_reads_teslamateapi_env() {
        let mut env = TMA_ENV.to_vec();
        env.push(("APERTURE_CAR_CONTROL", "on"));
        let (c, asked) = cfg_recording(&env);
        let c = c.unwrap();
        assert!(c.car_control.is_enabled());
        assert!(asked.iter().any(|k| k == "TESLAMATEAPI_URL"));
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("test-token-not-real"), "{dbg}");
        // Enabled without a URL/token refuses to start.
        assert!(cfg(&[("APERTURE_CAR_CONTROL", "on")]).is_err());
    }

    #[test]
    fn notify_env() {
        let c = cfg(&[("APERTURE_NOTIFY_URL", "http://ntfy/secret-topic"), ("APERTURE_NOTIFY_TOKEN", "tk_testtoken123")]).unwrap();
        assert_eq!(c.notify_url.as_ref().unwrap().expose_secret(), "http://ntfy/secret-topic");
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("secret-topic") && !dbg.contains("tk_testtoken123"));
        assert!(cfg(&[("APERTURE_NOTIFY_URL", "ftp://ntfy/t")]).is_err());
        assert!(cfg(&[("APERTURE_NOTIFY_TOKEN", "a b")]).is_err());
    }

    #[test]
    fn file_variants_precedence_and_trim() {
        let dir = tempfile::tempdir().unwrap();
        let f = |name: &str, content: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, content).unwrap();
            p.display().to_string()
        };
        let ant = f("ant", "sk-ant-test-fromfilexxxxxxxxxx\r\n\n");
        let sess = f("sess", "0123456789abcdef0123456789abcdef\n"); // gitleaks:allow (test literal)
        let mqtt = f("mqtt", "mqtt-test-pass\n");
        let dbp = f("db", "db-test-pass\n");
        // _FILE alone: used, trailing newlines trimmed, source "file".
        let c = cfg(&[
            ("APERTURE_ANTHROPIC_API_KEY_FILE", &ant),
            ("APERTURE_SESSION_SECRET_FILE", &sess),
            ("MQTT_HOST", "mosquitto"),
            ("MQTT_USERNAME", "u"),
            ("MQTT_PASSWORD_FILE", &mqtt),
            ("DATABASE_HOST", "database"),
            ("DATABASE_PASS_FILE", &dbp),
        ])
        .unwrap();
        assert_eq!(c.ai_keys["APERTURE_ANTHROPIC_API_KEY"].expose_secret(), "sk-ant-test-fromfilexxxxxxxxxx");
        assert!(c.from_file("APERTURE_ANTHROPIC_API_KEY") && c.from_file("MQTT_PASSWORD") && c.from_file("DATABASE_PASS"));
        assert_eq!(c.session_secret.as_ref().unwrap().expose_secret().len(), 32);
        assert_eq!(c.mqtt.as_ref().unwrap().password.as_ref().unwrap().expose_secret(), "mqtt-test-pass");
        let dbg = format!("{c:?}");
        for leak in ["fromfile", "mqtt-test-pass", "db-test-pass", "0123456789abcdef"] {
            assert!(!dbg.contains(leak), "{leak} in {dbg}");
        }
        // The plain variable wins over _FILE (source "env").
        let c = cfg(&[("APERTURE_ANTHROPIC_API_KEY", "sk-ant-test-fromenvxxxxxxxxxxx"), ("APERTURE_ANTHROPIC_API_KEY_FILE", &ant)]).unwrap();
        assert_eq!(c.ai_keys["APERTURE_ANTHROPIC_API_KEY"].expose_secret(), "sk-ant-test-fromenvxxxxxxxxxxx");
        assert!(!c.from_file("APERTURE_ANTHROPIC_API_KEY"));
        // A missing or empty _FILE refuses to start; the error names the variable, never content.
        let e = cfg(&[("APERTURE_DCFC_API_KEY_FILE", "/nonexistent/aperture-test")]).unwrap_err().to_string();
        assert!(e.contains("APERTURE_DCFC_API_KEY_FILE"), "{e}");
        assert!(cfg(&[("APERTURE_EIA_API_KEY_FILE", &f("empty", "\n"))]).is_err());
        // Validation still applies to file values.
        assert!(cfg(&[("APERTURE_DCFC_API_KEY_FILE", &f("bad", "not-a-key\n"))]).is_err());
        // Non-secret variables have no _FILE variant.
        assert_eq!(cfg(&[("APERTURE_BIND_FILE", &f("bind", "0.0.0.0:1\n"))]).unwrap().bind.to_string(), "127.0.0.1:8080");
    }

    #[test]
    fn master_key_file() {
        let keys = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let k = crate::vault::MasterKey::generate();
        let p = keys.path().join("master.key");
        std::fs::write(&p, format!("# test\n{}\n", k.identity_string().expose_secret())).unwrap();
        let ps = p.display().to_string();
        let ss = state.path().display().to_string();
        let c = cfg(&[("APERTURE_MASTER_KEY_FILE", &ps), ("APERTURE_STATE_DIR", &ss)]).unwrap();
        assert_eq!(c.master_key.as_ref().unwrap().recipient(), k.recipient());
        assert!(!format!("{c:?}").contains("AGE-SECRET-KEY"));
        // Missing file: encryption off, still starts.
        let c = cfg(&[("APERTURE_MASTER_KEY_FILE", "/nonexistent/aperture-master.key")]).unwrap();
        assert!(c.master_key.is_none());
        // Garbage or a key inside the state dir: refuses to start.
        std::fs::write(&p, "not a key").unwrap();
        assert!(cfg(&[("APERTURE_MASTER_KEY_FILE", &ps)]).is_err());
        let inside = state.path().join("master.key");
        std::fs::write(&inside, k.identity_string().expose_secret()).unwrap();
        let e = cfg(&[("APERTURE_MASTER_KEY_FILE", &inside.display().to_string()), ("APERTURE_STATE_DIR", &ss)]).unwrap_err().to_string();
        assert!(e.contains("state directory"), "{e}");
    }

    #[test]
    fn allowlist_and_prefix() {
        let c = cfg(&[("APERTURE_ALLOWED_USERS", " Alice@Example.com , bob@example.com,")]).unwrap();
        assert_eq!(c.allowed_users, vec!["alice@example.com", "bob@example.com"]);
        assert_eq!(Config::mqtt_prefix(None), "teslamate/cars/");
        assert_eq!(Config::mqtt_prefix(Some("ns")), "teslamate/ns/cars/");
    }
}
