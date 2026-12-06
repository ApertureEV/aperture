//! `$APERTURE_STATE_DIR/secrets.age`: secrets entered in the UI, age-encrypted to the master
//! key (docs/API.md "Secrets & encryption", docs/SECRETS.md). Never in the database.
//!
//! * The decrypted payload is strict `KEY=VALUE` lines; blank lines and `#` comments are
//!   allowed. Nothing is ever sourced or executed. Quotes, `export`, spaces around `=` and
//!   control characters are rejected (the line is ignored with a warning that never contains
//!   the value).
//! * Only known keys are loaded into the overlay; other syntactically valid lines are
//!   preserved verbatim on rewrite.
//! * Writes are atomic (temp file in the same dir + fsync + rename) with mode 0600.
//! * Without a master key nothing is written (`EncryptionKeyMissing`); there is no plaintext
//!   fallback. A legacy plaintext `secrets.env` is migrated (then zeroed and deleted) once a
//!   master key is present, and ignored until then.
//! * A real process env var (or its `_FILE`) always wins over this file (see `Config`).

use std::{
    collections::HashMap,
    fmt,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroizing;

use crate::vault::MasterKey;

/// The encrypted secrets file.
pub const FILE_NAME: &str = "secrets.age";
/// The legacy plaintext file (migrated into [`FILE_NAME`], then deleted).
pub const LEGACY_FILE_NAME: &str = "secrets.env";
pub const DCFC_API_KEY: &str = "APERTURE_DCFC_API_KEY";
/// EIA Open Data API key (weekly fuel prices).
pub const EIA_API_KEY: &str = "APERTURE_EIA_API_KEY";
pub const NOTIFY_URL: &str = "APERTURE_NOTIFY_URL";
pub const NOTIFY_TOKEN: &str = "APERTURE_NOTIFY_TOKEN";
pub const ANTHROPIC_API_KEY: &str = "APERTURE_ANTHROPIC_API_KEY";
pub const OPENAI_API_KEY: &str = "APERTURE_OPENAI_API_KEY";
pub const GEMINI_API_KEY: &str = "APERTURE_GEMINI_API_KEY";
/// Optional key for a local OpenAI-compatible server.
pub const LOCAL_AI_API_KEY: &str = "APERTURE_LOCAL_AI_API_KEY";
/// The AI provider keys (Ion).
pub const AI_KEYS: [&str; 4] = [ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, LOCAL_AI_API_KEY];
/// Tesla Fleet connection: MyTeslaMate API token (static).
pub const MYTESLAMATE_TOKEN: &str = "APERTURE_MYTESLAMATE_TOKEN";
/// Tesla Fleet connection: Teslemetry access token (static).
pub const TESLEMETRY_TOKEN: &str = "APERTURE_TESLEMETRY_TOKEN";
/// Tesla Fleet connection (Tesla direct): the OAuth refresh token. Single-use: rotated on every refresh.
pub const TESLA_REFRESH_TOKEN: &str = "APERTURE_TESLA_REFRESH_TOKEN";
/// Which env-provided refresh token the rotated one in this file descends from (sha256 prefix, not a secret).
pub const TESLA_REFRESH_SEED: &str = "APERTURE_TESLA_REFRESH_SEED";
/// The Tesla Fleet token variables (provider tokens).
pub const FLEET_KEYS: [&str; 3] = [MYTESLAMATE_TOKEN, TESLEMETRY_TOKEN, TESLA_REFRESH_TOKEN];
/// The MyTeslaMate / TeslaMateApi password or token of the mirror (saved by `PUT /api/v1/mirror/config`).
pub const TMAPI_TOKEN: &str = "APERTURE_TMAPI_TOKEN";
const KNOWN_KEYS: &[&str] = &[
    DCFC_API_KEY, EIA_API_KEY, NOTIFY_URL, NOTIFY_TOKEN, ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, LOCAL_AI_API_KEY,
    MYTESLAMATE_TOKEN, TESLEMETRY_TOKEN, TESLA_REFRESH_TOKEN, TESLA_REFRESH_SEED, TMAPI_TOKEN,
];

/// A secret string (`secrecy::SecretString`: zeroized on drop, never in `Debug`).
/// Read it with [`ExposeSecret::expose_secret`] only at the exact point of use.
#[derive(Clone)]
pub struct Secret(SecretString);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(SecretString::from(s.into()))
    }
    /// Last four characters, for display only.
    pub fn last4(&self) -> String {
        let s = self.0.expose_secret();
        let n = s.chars().count();
        s.chars().skip(n.saturating_sub(4)).collect()
    }
}

impl From<SecretString> for Secret {
    fn from(s: SecretString) -> Self {
        Self(s)
    }
}

impl ExposeSecret<str> for Secret {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

/// Constant-time comparison.
impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;
        self.0.expose_secret().as_bytes().ct_eq(other.0.expose_secret().as_bytes()).into()
    }
}
impl Eq for Secret {}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// A sensitive HTTP header value (`HeaderValue::set_sensitive(true)`: never logged or
/// HPACK-indexed). `None` when the value is not a valid header value.
pub fn sensitive_header(value: &str) -> Option<axum::http::HeaderValue> {
    let mut v = axum::http::HeaderValue::from_str(value).ok()?;
    v.set_sensitive(true);
    Some(v)
}

/// `Authorization: Bearer <token>`, marked sensitive.
pub fn bearer_header(token: &Secret) -> Option<axum::http::HeaderValue> {
    let v = Zeroizing::new(format!("Bearer {}", token.expose_secret()));
    sensitive_header(&v)
}

/// `Authorization: Bearer <token>` for a request builder, marked sensitive. A token that is
/// not a valid header value (validated tokens never are) yields an empty value, which the
/// server rejects.
pub fn auth_header(token: &Secret) -> axum::http::HeaderValue {
    bearer_header(token).unwrap_or_else(|| {
        let mut v = axum::http::HeaderValue::from_static("");
        v.set_sensitive(true);
        v
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SecretsError {
    /// The state directory is missing or not writable.
    NotWritable,
    /// The value failed validation (message is safe to show; never echoes the value).
    Invalid(&'static str),
    /// No master key: secrets cannot be saved from Settings (never written in plaintext).
    EncryptionKeyMissing,
    /// `secrets.age` exists but the master key cannot decrypt it: writes are refused so the
    /// file is not overwritten under another key.
    KeyMismatch,
}

impl fmt::Display for SecretsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretsError::NotWritable => f.write_str("state directory is not writable"),
            SecretsError::Invalid(m) => f.write_str(m),
            SecretsError::EncryptionKeyMissing => f.write_str("no master key is configured, so secrets cannot be saved"),
            SecretsError::KeyMismatch => f.write_str("secrets.age cannot be decrypted with the configured master key"),
        }
    }
}

/// HTTP mapping of the encryption errors (`None` for the others, which handlers map themselves).
pub fn encryption_error(e: &SecretsError) -> Option<crate::error::AppError> {
    use axum::http::StatusCode;
    match e {
        SecretsError::EncryptionKeyMissing => Some(crate::error::AppError::new(
            StatusCode::CONFLICT,
            "encryption_key_missing",
            "Saving keys in Settings needs a master key (encryption at rest). Create one with `aperture keygen`, \
             mount it as the aperture_master_key Docker secret and restart, or pass this key with an environment \
             variable or its _FILE variant.",
        )),
        SecretsError::KeyMismatch => Some(crate::error::AppError::new(
            StatusCode::CONFLICT,
            "encryption_key_mismatch",
            "secrets.age was encrypted with a different master key; restore the original key file",
        )),
        _ => None,
    }
}

/// The variables Settings could save before #54 (the user-entered keys; not the refresh-token seed).
pub const UI_KEYS: [&str; 11] = [
    DCFC_API_KEY, EIA_API_KEY, NOTIFY_URL, NOTIFY_TOKEN, ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, LOCAL_AI_API_KEY,
    MYTESLAMATE_TOKEN, TESLEMETRY_TOKEN, TESLA_REFRESH_TOKEN,
];

/// API keys come from the environment unless `APERTURE_ALLOW_UI_SECRETS=true` (docs/API.md "API keys and
/// security switches come from the environment"). Call before any write of a user-entered secret: 409
/// `env_only` naming `var`, so the user knows what to set.
pub fn ensure_ui_secrets(cfg: &crate::config::Config, var: &str) -> Result<(), crate::error::AppError> {
    if cfg.allow_ui_secrets {
        return Ok(());
    }
    Err(crate::error::AppError::new(
        axum::http::StatusCode::CONFLICT,
        "env_only",
        format!(
            "API keys come from the server environment: set {var} (or {var}_FILE) and restart Aperture. \
             APERTURE_ALLOW_UI_SECRETS=true allows saving keys in Settings."
        ),
    ))
}

/// Validates a DCFC Tracker API key: `dcfc_` prefix, `[A-Za-z0-9_-]`, 12..=200 chars.
pub fn validate_dcfc_key(v: &str) -> Result<(), SecretsError> {
    if v.contains(['\n', '\r', '\0']) {
        return Err(SecretsError::Invalid("the API key must be a single line"));
    }
    if !v.starts_with("dcfc_") {
        return Err(SecretsError::Invalid("a DCFC Tracker API key starts with dcfc_"));
    }
    if !(12..=200).contains(&v.len()) {
        return Err(SecretsError::Invalid("the API key has an unexpected length"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(SecretsError::Invalid("the API key contains characters that are not allowed"));
    }
    Ok(())
}

/// Validates an EIA API key: `[A-Za-z0-9_-]`, 8..=128 chars (EIA issues 40-character keys).
pub fn validate_eia_key(v: &str) -> Result<(), SecretsError> {
    if v.contains(['\n', '\r', '\0']) {
        return Err(SecretsError::Invalid("the API key must be a single line"));
    }
    if !(8..=128).contains(&v.len()) {
        return Err(SecretsError::Invalid("the API key has an unexpected length"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(SecretsError::Invalid("the API key contains characters that are not allowed"));
    }
    Ok(())
}

/// Validates a notification target: `https://` (or `http://` for a LAN ntfy), ≤ 512 chars,
/// a host, no user-info, and nothing the secrets file cannot hold verbatim.
pub fn validate_notify_url(v: &str) -> Result<(), SecretsError> {
    let rest = v
        .strip_prefix("https://")
        .or_else(|| v.strip_prefix("http://"))
        .ok_or(SecretsError::Invalid("the URL must start with https:// (or http:// on your LAN)"))?;
    if v.len() > 512 {
        return Err(SecretsError::Invalid("the URL is too long"));
    }
    if v.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '$' | '\\' | '<' | '>')) {
        return Err(SecretsError::Invalid("the URL contains characters that are not allowed"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(SecretsError::Invalid("put credentials in the token field, not in the URL"));
    }
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => authority,
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':')) {
        return Err(SecretsError::Invalid("the URL has no valid host"));
    }
    // Where it may point (private Docker network only) is the egress guard's job:
    // `egress::validate_internal_url` at save time, `egress::internal` at connect time.
    Ok(())
}

/// Host (and port) of a notification URL, for display only: never the path,
/// which can be a secret ntfy topic.
pub fn url_host(v: &str) -> Option<String> {
    let rest = v.strip_prefix("https://").or_else(|| v.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then(|| authority.to_string())
}

/// Validates an optional bearer token: 8..=256 chars of `[A-Za-z0-9._~+/=:-]`.
pub fn validate_notify_token(v: &str) -> Result<(), SecretsError> {
    if !(8..=256).contains(&v.len()) {
        return Err(SecretsError::Invalid("the token must be 8 to 256 characters"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '~' | '+' | '/' | '=' | ':' | '-')) {
        return Err(SecretsError::Invalid("the token contains characters that are not allowed"));
    }
    Ok(())
}

/// Validates an Anthropic API key: `sk-ant-` prefix, `[A-Za-z0-9_-]`, 20..=300 chars.
pub fn validate_anthropic_key(v: &str) -> Result<(), SecretsError> {
    if v.contains(['\n', '\r', '\0']) {
        return Err(SecretsError::Invalid("the API key must be a single line"));
    }
    if !v.starts_with("sk-ant-") {
        return Err(SecretsError::Invalid("an Anthropic API key starts with sk-ant-"));
    }
    if !(20..=300).contains(&v.len()) {
        return Err(SecretsError::Invalid("the API key has an unexpected length"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(SecretsError::Invalid("the API key contains characters that are not allowed"));
    }
    Ok(())
}

/// Validates an AI provider key for `var` (one of [`AI_KEYS`]).
pub fn validate_ai_key(var: &str, v: &str) -> Result<(), SecretsError> {
    if var == ANTHROPIC_API_KEY {
        return validate_anthropic_key(v);
    }
    if v.contains(['\n', '\r', '\0']) {
        return Err(SecretsError::Invalid("the API key must be a single line"));
    }
    if var == OPENAI_API_KEY && !v.starts_with("sk-") {
        return Err(SecretsError::Invalid("an OpenAI API key starts with sk-"));
    }
    let min = if var == LOCAL_AI_API_KEY { 1 } else { 20 };
    if !(min..=300).contains(&v.len()) {
        return Err(SecretsError::Invalid("the API key has an unexpected length"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
        return Err(SecretsError::Invalid("the API key contains characters that are not allowed"));
    }
    Ok(())
}

/// Validates a Tesla Fleet token (provider API token or Tesla OAuth refresh token):
/// 8..=4096 characters of `[A-Za-z0-9._~+/=:-]` (JWTs and UUID-style tokens).
pub fn validate_fleet_token(v: &str) -> Result<(), SecretsError> {
    if v.contains(['\n', '\r', '\0']) {
        return Err(SecretsError::Invalid("the token must be a single line"));
    }
    if !(8..=4096).contains(&v.len()) {
        return Err(SecretsError::Invalid("the token has an unexpected length"));
    }
    if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '~' | '+' | '/' | '=' | ':' | '-')) {
        return Err(SecretsError::Invalid("the token contains characters that are not allowed"));
    }
    Ok(())
}

fn validate_seed(v: &str) -> Result<(), SecretsError> {
    if v.len() == 16 && v.chars().all(|c| c.is_ascii_hexdigit()) { Ok(()) } else { Err(SecretsError::Invalid("invalid seed")) }
}

/// The mirror's password/token: same rule as `config::TmapiConfig::parse` (≥ 8 characters, no
/// whitespace or control characters), capped at 512.
pub fn validate_tmapi_token(v: &str) -> Result<(), SecretsError> {
    if !(8..=512).contains(&v.len()) || v.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(SecretsError::Invalid("the password/token looks invalid (8 to 512 characters, no spaces)"));
    }
    Ok(())
}

fn validate_known(key: &str, value: &str) -> Result<(), SecretsError> {
    match key {
        k if FLEET_KEYS.contains(&k) => validate_fleet_token(value),
        TESLA_REFRESH_SEED => validate_seed(value),
        TMAPI_TOKEN => validate_tmapi_token(value),
        DCFC_API_KEY => validate_dcfc_key(value),
        EIA_API_KEY => validate_eia_key(value),
        NOTIFY_URL => validate_notify_url(value),
        NOTIFY_TOKEN => validate_notify_token(value),
        k if AI_KEYS.contains(&k) => validate_ai_key(k, value),
        _ => Err(SecretsError::Invalid("unknown key")),
    }
}

fn valid_name(k: &str) -> bool {
    let mut c = k.chars();
    matches!(c.next(), Some('A'..='Z')) && c.all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
}

#[derive(PartialEq, Eq)]
pub enum Line {
    Blank(String),
    Pair(String, Zeroizing<String>),
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Line::Blank(_) => f.write_str("Blank"),
            Line::Pair(k, _) => write!(f, "Pair({k}, <redacted>)"),
        }
    }
}

/// Parses one line strictly. `Err` carries a reason (never the value).
pub fn parse_line(line: &str) -> Result<Line, &'static str> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return Ok(Line::Blank(line.to_string()));
    }
    let Some((k, v)) = line.split_once('=') else { return Err("missing '='") };
    if !valid_name(k) {
        return Err("invalid key name");
    }
    if v.is_empty() {
        return Err("empty value");
    }
    if v.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '$' | '\\')) {
        return Err("value contains whitespace, quotes or shell characters");
    }
    Ok(Line::Pair(k.to_string(), Zeroizing::new(v.to_string())))
}

/// Parses a whole file: returns the lines to keep and the known, valid pairs.
pub fn parse(content: &str) -> (Vec<Line>, HashMap<String, SecretString>) {
    let mut lines = Vec::new();
    let mut known = HashMap::new();
    for (i, raw) in content.lines().enumerate() {
        match parse_line(raw) {
            Ok(Line::Pair(k, v)) => {
                if KNOWN_KEYS.contains(&k.as_str()) {
                    match validate_known(&k, &v) {
                        Ok(()) => {
                            known.insert(k.clone(), SecretString::from(v.as_str()));
                        }
                        Err(e) => tracing::warn!(line = i + 1, key = %k, reason = %e, "ignoring invalid value in the secrets file"),
                    }
                }
                lines.push(Line::Pair(k, v));
            }
            Ok(blank) => lines.push(blank),
            Err(reason) => tracing::warn!(line = i + 1, reason, "ignoring malformed line in the secrets file"),
        }
    }
    (lines, known)
}

fn render(lines: &[Line]) -> Zeroizing<String> {
    let mut s = Zeroizing::new(String::new());
    for l in lines {
        match l {
            Line::Blank(b) => s.push_str(b),
            Line::Pair(k, v) => {
                s.push_str(k);
                s.push('=');
                s.push_str(v);
            }
        }
        s.push('\n');
    }
    s
}

/// What `open` found on disk (startup diagnostics; never contains values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadState {
    /// No `secrets.age` (yet).
    Empty,
    /// `secrets.age` decrypted.
    Loaded,
    /// `secrets.age` exists but there is no master key: ignored, writes refused.
    Locked,
    /// `secrets.age` exists but the master key does not decrypt it: ignored, writes refused.
    WrongKey,
}

/// The decrypted overlay of `secrets.age`.
pub struct SecretsFile {
    dir: PathBuf,
    master: Option<Arc<MasterKey>>,
    overlay: RwLock<HashMap<String, SecretString>>,
    /// Values kept in memory only (a rotated Tesla refresh token without a master key); they
    /// win over the file and are lost on restart.
    volatile: RwLock<HashMap<String, SecretString>>,
    state: RwLock<LoadState>,
    /// Serialises writers (a std mutex: all file I/O here is short and blocking).
    write_lock: std::sync::Mutex<()>,
}

impl fmt::Debug for SecretsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretsFile")
            .field("dir", &self.dir)
            .field("encrypted", &self.master.is_some())
            .field("keys", &self.overlay.read().map(|m| m.len()).unwrap_or(0))
            .finish()
    }
}

impl SecretsFile {
    /// Opens the state dir: migrates a legacy plaintext `secrets.env` (master key present), then
    /// loads `secrets.age`.
    pub fn open(dir: impl Into<PathBuf>, master: Option<Arc<MasterKey>>) -> Self {
        let s = Self {
            dir: dir.into(),
            master,
            overlay: RwLock::new(HashMap::new()),
            volatile: RwLock::new(HashMap::new()),
            state: RwLock::new(LoadState::Empty),
            write_lock: std::sync::Mutex::new(()),
        };
        if s.master.is_some() && s.legacy_path().exists() {
            match s.migrate_legacy() {
                Ok(n) => tracing::warn!(
                    keys = n,
                    "migrated plaintext secrets.env into encrypted secrets.age; the plaintext file was wiped and deleted"
                ),
                Err(e) => tracing::error!(reason = %e, "could not migrate plaintext secrets.env into secrets.age; it was left in place"),
            }
        } else if s.legacy_path().exists() {
            tracing::warn!(
                "a plaintext secrets.env exists but no master key is configured: it is ignored until a key is added \
                 (see docs/SECRETS.md); it will then be encrypted and deleted"
            );
        }
        s.reload();
        s
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// True when a master key is loaded (saving from Settings is possible).
    pub fn encrypted(&self) -> bool {
        self.master.is_some()
    }

    pub fn load_state(&self) -> LoadState {
        self.state.read().map(|s| *s).unwrap_or(LoadState::Empty)
    }

    /// A plaintext `secrets.env` is waiting for a master key.
    pub fn plaintext_pending(&self) -> bool {
        self.legacy_path().exists()
    }

    fn path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    fn legacy_path(&self) -> PathBuf {
        self.dir.join(LEGACY_FILE_NAME)
    }

    /// Decrypts `secrets.age`. `Ok(None)` when it does not exist.
    fn read_plain(&self) -> Result<Option<Zeroizing<String>>, LoadState> {
        let ct = match std::fs::read(self.path()) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                tracing::warn!(error = %e.kind(), "could not read secrets.age");
                return Ok(None);
            }
        };
        let Some(master) = &self.master else { return Err(LoadState::Locked) };
        let pt = master.decrypt(&ct).map_err(|_| LoadState::WrongKey)?;
        String::from_utf8(pt.to_vec()).map(|s| Some(Zeroizing::new(s))).map_err(|_| LoadState::WrongKey)
    }

    /// Re-reads the file into the overlay (missing file → empty overlay).
    pub fn reload(&self) {
        let (known, state) = match self.read_plain() {
            Ok(Some(c)) => (parse(&c).1, LoadState::Loaded),
            Ok(None) => (HashMap::new(), LoadState::Empty),
            Err(LoadState::Locked) => {
                tracing::warn!("secrets.age exists but no master key is configured; saved keys are unavailable");
                (HashMap::new(), LoadState::Locked)
            }
            Err(st) => {
                tracing::error!("secrets.age cannot be decrypted with the configured master key (wrong key?)");
                (HashMap::new(), st)
            }
        };
        if let Ok(mut m) = self.overlay.write() {
            *m = known;
        }
        if let Ok(mut s) = self.state.write() {
            *s = state;
        }
    }

    pub fn get(&self, key: &str) -> Option<Secret> {
        if let Some(v) = self.volatile.read().ok()?.get(key) {
            return Some(Secret::from(v.clone()));
        }
        self.overlay.read().ok()?.get(key).cloned().map(Secret::from)
    }

    /// Keeps values in memory only (used when they cannot be persisted: no master key).
    pub fn set_volatile(&self, pairs: &[(&str, Option<&str>)]) {
        if let Ok(mut m) = self.volatile.write() {
            for (k, v) in pairs {
                match v {
                    Some(v) => m.insert((*k).to_string(), SecretString::from(*v)),
                    None => m.remove(*k),
                };
            }
        }
    }

    /// True when the directory exists and a file can be created in it.
    pub fn is_writable(&self) -> bool {
        tempfile::Builder::new().prefix(".probe-").tempfile_in(&self.dir).is_ok()
    }

    /// Sets (`Some`) or removes (`None`) a known key, rewriting the file atomically.
    pub fn set(&self, key: &str, value: Option<&str>) -> Result<(), SecretsError> {
        self.set_many(&[(key, value)])
    }

    /// Sets or removes several known keys in one atomic rewrite (all or nothing).
    pub fn set_many(&self, pairs: &[(&str, Option<&str>)]) -> Result<(), SecretsError> {
        for (key, value) in pairs {
            if !KNOWN_KEYS.contains(key) {
                return Err(SecretsError::Invalid("unknown key"));
            }
            if let Some(v) = value {
                validate_known(key, v)?;
            }
        }
        let clears: Vec<(&str, Option<&str>)> = pairs.iter().map(|(k, _)| (*k, None)).collect();
        let g = self.write_lock.lock().map_err(|_| SecretsError::NotWritable)?;
        let mut lines = match self.read_plain() {
            Ok(Some(c)) => parse(&c).0,
            Ok(None) if self.master.is_none() => {
                // Nothing stored: clearing only drops in-memory values; saving needs a key.
                if pairs.iter().all(|(_, v)| v.is_none()) {
                    self.set_volatile(&clears);
                    return Ok(());
                }
                return Err(SecretsError::EncryptionKeyMissing);
            }
            Ok(None) => Vec::new(),
            Err(LoadState::Locked) => return Err(SecretsError::EncryptionKeyMissing),
            Err(_) => return Err(SecretsError::KeyMismatch),
        };
        for (key, value) in pairs {
            lines.retain(|l| !matches!(l, Line::Pair(k, _) if k == key));
            if let Some(v) = value {
                lines.push(Line::Pair(key.to_string(), Zeroizing::new(v.to_string())));
            }
        }
        let empty = lines.iter().all(|l| matches!(l, Line::Blank(b) if b.trim().is_empty()));
        if empty {
            match std::fs::remove_file(self.path()) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(SecretsError::NotWritable),
            }
        } else {
            self.write_encrypted(&render(&lines))?;
        }
        drop(g);
        // A saved value replaces any in-memory one.
        self.set_volatile(&clears);
        self.reload();
        Ok(())
    }

    fn write_encrypted(&self, plaintext: &str) -> Result<(), SecretsError> {
        let master = self.master.as_ref().ok_or(SecretsError::EncryptionKeyMissing)?;
        let ct = master.encrypt(plaintext.as_bytes()).map_err(|_| SecretsError::NotWritable)?;
        write_atomic(&self.dir, &self.path(), &ct).map_err(|e| {
            tracing::warn!(error = %e.kind(), "could not write secrets.age");
            SecretsError::NotWritable
        })
    }

    /// Moves a plaintext `secrets.env` into `secrets.age` (for keys in both, the newer file wins),
    /// verifies the result by decrypting it, then wipes (zeros + fsync) and deletes the plaintext.
    /// Returns the number of known keys migrated.
    pub fn migrate_legacy(&self) -> Result<usize, String> {
        let master = self.master.as_ref().ok_or("no master key")?;
        let _g = self.write_lock.lock().map_err(|_| "lock poisoned")?;
        let legacy = Zeroizing::new(std::fs::read_to_string(self.legacy_path()).map_err(|e| format!("read: {:?}", e.kind()))?);
        let (legacy_lines, legacy_known) = parse(&legacy);
        let mut lines = match self.read_plain() {
            Ok(Some(c)) => parse(&c).0,
            Ok(None) => Vec::new(),
            Err(_) => return Err("secrets.age exists and cannot be decrypted with this key".into()),
        };
        // The newer file wins for keys in both (a plaintext file dropped in after secrets.age
        // was written is newer; a leftover from an interrupted migration is older).
        let mtime = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let legacy_newer = match (mtime(self.legacy_path()), mtime(self.path())) {
            (Some(l), Some(a)) => l > a,
            _ => true,
        };
        for l in legacy_lines {
            let Line::Pair(k, _) = &l else { continue };
            let exists = lines.iter().any(|x| matches!(x, Line::Pair(xk, _) if xk == k));
            if exists && legacy_newer {
                let key = k.clone();
                lines.retain(|x| !matches!(x, Line::Pair(xk, _) if *xk == key));
            } else if exists {
                continue;
            }
            lines.push(l);
        }
        let plain = render(&lines);
        let ct = master.encrypt(plain.as_bytes()).map_err(|e| e.to_string())?;
        write_atomic(&self.dir, &self.path(), &ct).map_err(|e| format!("write: {:?}", e.kind()))?;
        // Verify what is on disk before touching the plaintext.
        let on_disk = std::fs::read(self.path()).map_err(|e| format!("re-read: {:?}", e.kind()))?;
        let check = master.decrypt(&on_disk).map_err(|e| e.to_string())?;
        if check.as_slice() != plain.as_bytes() {
            return Err("verification of the written file failed".into());
        }
        wipe_and_delete(&self.legacy_path()).map_err(|e| format!("wipe: {:?}", e.kind()))?;
        Ok(legacy_known.len())
    }

    /// Re-encrypts `secrets.age` under `new` (`aperture rekey`). A file already encrypted to
    /// `new` is left as is (the command is resumable). Returns whether the file was rewritten.
    pub fn rekey(&self, new: &MasterKey) -> Result<bool, String> {
        let _g = self.write_lock.lock().map_err(|_| "lock poisoned")?;
        let ct = match std::fs::read(self.path()) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(format!("read: {:?}", e.kind())),
        };
        if new.decrypt(&ct).is_ok() {
            return Ok(false);
        }
        let master = self.master.as_ref().ok_or("no current master key")?;
        let plain = master.decrypt(&ct).map_err(|_| "secrets.age cannot be decrypted with the current master key")?;
        let out = new.encrypt(&plain).map_err(|e| e.to_string())?;
        write_atomic(&self.dir, &self.path(), &out).map_err(|e| format!("write: {:?}", e.kind()))?;
        let on_disk = std::fs::read(self.path()).map_err(|e| format!("re-read: {:?}", e.kind()))?;
        if new.decrypt(&on_disk).map_err(|e| e.to_string())?.as_slice() != plain.as_slice() {
            return Err("verification failed".into());
        }
        Ok(true)
    }
}

/// Temp file in the same dir (0600) + fsync + rename + dir fsync.
fn write_atomic(dir: &Path, path: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut b = tempfile::Builder::new();
    b.prefix(".secrets-").suffix(".tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        b.permissions(std::fs::Permissions::from_mode(0o600));
    }
    let mut tmp = b.tempfile_in(dir)?;
    tmp.write_all(content)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Overwrites a file with zeros, fsyncs it and deletes it. (On copy-on-write or journaling
/// filesystems old blocks may survive; docs/SECRETS.md says to rotate keys that were stored
/// in plaintext.)
fn wipe_and_delete(path: &Path) -> std::io::Result<()> {
    let len = std::fs::metadata(path)?.len();
    {
        let mut f = std::fs::OpenOptions::new().write(true).open(path)?;
        let zeros = [0u8; 4096];
        let mut left = len;
        while left > 0 {
            let n = left.min(zeros.len() as u64) as usize;
            f.write_all(&zeros[..n])?;
            left -= n as u64;
        }
        f.sync_all()?;
    }
    std::fs::remove_file(path)?;
    #[cfg(unix)]
    if let Some(d) = path.parent()
        && let Ok(d) = std::fs::File::open(d)
    {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "dcfc_test_xxxxxxxxxxxx";

    fn master() -> Option<Arc<MasterKey>> {
        Some(Arc::new(MasterKey::generate()))
    }

    fn decrypted(m: &Option<Arc<MasterKey>>, dir: &Path) -> String {
        let ct = std::fs::read(dir.join(FILE_NAME)).unwrap();
        String::from_utf8(m.as_ref().unwrap().decrypt(&ct).unwrap().to_vec()).unwrap()
    }

    #[test]
    fn parser_rejects_bad_lines() {
        assert!(matches!(parse_line("# comment"), Ok(Line::Blank(_))));
        assert!(matches!(parse_line(""), Ok(Line::Blank(_))));
        assert_eq!(parse_line("FOO=bar"), Ok(Line::Pair("FOO".into(), Zeroizing::new("bar".into()))));
        for bad in [
            "export FOO=bar", "FOO = bar", "FOO=\"bar\"", "FOO='bar'", "FOO=$(id)", "FOO=`id`", "FOO=a b", "foo=bar",
            "FOO", "FOO=", "1FOO=x", "FOO=a\\b", "FOO=a\tb",
        ] {
            assert!(parse_line(bad).is_err(), "{bad}");
        }
        assert_eq!(format!("{:?}", parse_line("FOO=topsecret").unwrap()), "Pair(FOO, <redacted>)");
    }

    #[test]
    fn key_validation() {
        assert!(validate_dcfc_key(KEY).is_ok());
        assert!(validate_dcfc_key("other_prefix_notakey1").is_err());
        assert!(validate_dcfc_key("dcfc_short").is_err());
        assert!(validate_dcfc_key("dcfc_test_xxxx\nEVIL=1").is_err());
        assert!(validate_dcfc_key("dcfc_test_xxxx;rm -rf").is_err());
        assert!(validate_dcfc_key(&format!("dcfc_{}", "x".repeat(300))).is_err());
    }

    #[test]
    fn anthropic_key_validation() {
        assert!(validate_anthropic_key("sk-ant-test-xxxxxxxxxxxxxxxx").is_ok());
        assert!(validate_anthropic_key("sk-test-xxxxxxxxxxxxxxxxxxxx").is_err());
        assert!(validate_anthropic_key("sk-ant-x").is_err());
        assert!(validate_anthropic_key("sk-ant-test-xxxx\nEVIL=1xxxxx").is_err());
        assert!(validate_anthropic_key("sk-ant-test-xxxx xxxxxxxxxxx").is_err());
    }

    #[test]
    fn ai_key_validation() {
        assert!(validate_ai_key(OPENAI_API_KEY, "sk-test-xxxxxxxxxxxxxxxxxxxx").is_ok());
        assert!(validate_ai_key(OPENAI_API_KEY, "pk-test-xxxxxxxxxxxxxxxxxxxx").is_err());
        assert!(validate_ai_key(GEMINI_API_KEY, "test-gemini-key-xxxxxxxxxxxx").is_ok());
        assert!(validate_ai_key(GEMINI_API_KEY, "short").is_err());
        assert!(validate_ai_key(LOCAL_AI_API_KEY, "lm-studio").is_ok());
        assert!(validate_ai_key(LOCAL_AI_API_KEY, "a b").is_err());
    }

    #[test]
    fn parse_keeps_unknown_and_drops_invalid_known() {
        let (lines, known) = parse(&format!("# hi\nOTHER_KEY=1\n{DCFC_API_KEY}=not-a-key\nbad line\n{DCFC_API_KEY}={KEY}\n"));
        assert_eq!(known.get(DCFC_API_KEY).map(|s| s.expose_secret().to_string()).as_deref(), Some(KEY));
        assert!(!known.contains_key("OTHER_KEY"));
        assert_eq!(lines.len(), 4, "malformed line dropped");
    }

    #[test]
    fn age_roundtrip_save_load_clear() {
        let dir = tempfile::tempdir().unwrap();
        let m = master();
        let s = SecretsFile::open(dir.path(), m.clone());
        assert!(s.get(DCFC_API_KEY).is_none());
        assert!(s.is_writable() && s.encrypted());
        s.set(DCFC_API_KEY, Some(KEY)).unwrap();
        assert_eq!(s.get(DCFC_API_KEY).unwrap().expose_secret(), KEY);
        let path = dir.path().join(FILE_NAME);
        let raw = std::fs::read(&path).unwrap();
        assert!(raw.starts_with(b"age-encryption.org/v1"), "age binary format");
        assert!(!String::from_utf8_lossy(&raw).contains(KEY), "never plaintext on disk");
        assert_eq!(decrypted(&m, dir.path()), format!("{DCFC_API_KEY}={KEY}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(!dir.path().join(LEGACY_FILE_NAME).exists());
        // A fresh instance with the same key loads it (startup path).
        assert_eq!(SecretsFile::open(dir.path(), m.clone()).get(DCFC_API_KEY).unwrap().last4(), "xxxx");
        // Clearing the last key removes the file.
        s.set(DCFC_API_KEY, None).unwrap();
        assert!(!path.exists());
        assert!(s.get(DCFC_API_KEY).is_none());
        // Bad values never reach the file.
        assert!(matches!(s.set(DCFC_API_KEY, Some("dcfc_x\nB=1")), Err(SecretsError::Invalid(_))));
        assert!(!path.exists());
        assert!(matches!(s.set("PATH", Some("x")), Err(SecretsError::Invalid(_))));
    }

    #[test]
    fn migrates_plaintext_and_wipes_it() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join(LEGACY_FILE_NAME);
        std::fs::write(&legacy, format!("# old\nOTHER_KEY=1\n{DCFC_API_KEY}={KEY}\n{ANTHROPIC_API_KEY}=sk-ant-test-xxxxxxxxxxxxxxxx\n")).unwrap();
        // Without a key: ignored, never read, nothing written.
        let s = SecretsFile::open(dir.path(), None);
        assert!(s.get(DCFC_API_KEY).is_none() && s.plaintext_pending());
        assert!(!dir.path().join(FILE_NAME).exists());
        assert_eq!(s.set(DCFC_API_KEY, Some(KEY)), Err(SecretsError::EncryptionKeyMissing));
        // With a key: migrated, verified, plaintext gone.
        let m = master();
        let s = SecretsFile::open(dir.path(), m.clone());
        assert!(!legacy.exists(), "plaintext deleted");
        assert!(!s.plaintext_pending());
        assert_eq!(s.get(DCFC_API_KEY).unwrap().expose_secret(), KEY);
        assert_eq!(s.get(ANTHROPIC_API_KEY).unwrap().last4(), "xxxx");
        let plain = decrypted(&m, dir.path());
        assert!(plain.contains("OTHER_KEY=1") && plain.contains(KEY));
        // A plaintext file written after secrets.age wins for the keys it has; others are kept.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&legacy, format!("{DCFC_API_KEY}=dcfc_test_newnewnewnew\n{EIA_API_KEY}=eiatestkey000000\n")).unwrap();
        let s = SecretsFile::open(dir.path(), m.clone());
        assert!(!legacy.exists());
        assert_eq!(s.get(DCFC_API_KEY).unwrap().expose_secret(), "dcfc_test_newnewnewnew");
        assert_eq!(s.get(EIA_API_KEY).unwrap().expose_secret(), "eiatestkey000000");
        assert_eq!(s.get(ANTHROPIC_API_KEY).unwrap().last4(), "xxxx");
    }

    #[test]
    fn wrong_or_missing_key() {
        let dir = tempfile::tempdir().unwrap();
        let m = master();
        SecretsFile::open(dir.path(), m.clone()).set(DCFC_API_KEY, Some(KEY)).unwrap();
        let before = std::fs::read(dir.path().join(FILE_NAME)).unwrap();
        // Wrong key: nothing loaded, writes refused, file untouched.
        let wrong = SecretsFile::open(dir.path(), master());
        assert_eq!(wrong.load_state(), LoadState::WrongKey);
        assert!(wrong.get(DCFC_API_KEY).is_none());
        assert_eq!(wrong.set(EIA_API_KEY, Some("eiatestkey000000")), Err(SecretsError::KeyMismatch));
        // Missing key: locked, writes refused.
        let none = SecretsFile::open(dir.path(), None);
        assert_eq!(none.load_state(), LoadState::Locked);
        assert!(none.get(DCFC_API_KEY).is_none());
        assert_eq!(none.set(DCFC_API_KEY, None), Err(SecretsError::EncryptionKeyMissing));
        assert_eq!(std::fs::read(dir.path().join(FILE_NAME)).unwrap(), before);
        // Nothing stored and no key: clearing is fine, saving is refused.
        let empty = tempfile::tempdir().unwrap();
        let s = SecretsFile::open(empty.path(), None);
        assert_eq!(s.load_state(), LoadState::Empty);
        assert_eq!(s.set(DCFC_API_KEY, None), Ok(()));
        assert_eq!(s.set(DCFC_API_KEY, Some(KEY)), Err(SecretsError::EncryptionKeyMissing));
        assert!(std::fs::read_dir(empty.path()).unwrap().next().is_none(), "nothing written");
        // Volatile values (rotated refresh token without a key) live in memory only.
        s.set_volatile(&[(TESLA_REFRESH_TOKEN, Some("rt-test-0000-aaaa"))]);
        assert_eq!(s.get(TESLA_REFRESH_TOKEN).unwrap().expose_secret(), "rt-test-0000-aaaa");
        assert!(SecretsFile::open(empty.path(), None).get(TESLA_REFRESH_TOKEN).is_none());
    }

    #[test]
    fn rekey_reencrypts_and_is_resumable() {
        let dir = tempfile::tempdir().unwrap();
        let old = master();
        let s = SecretsFile::open(dir.path(), old.clone());
        s.set(DCFC_API_KEY, Some(KEY)).unwrap();
        let new = MasterKey::generate();
        assert_eq!(s.rekey(&new), Ok(true));
        assert_eq!(s.rekey(&new), Ok(false), "already under the new key");
        let reopened = SecretsFile::open(dir.path(), Some(Arc::new(new)));
        assert_eq!(reopened.get(DCFC_API_KEY).unwrap().expose_secret(), KEY);
        assert_eq!(SecretsFile::open(dir.path(), old).load_state(), LoadState::WrongKey);
    }

    #[test]
    fn notify_values() {
        for ok in [
            "http://ntfy/aperture-xyz",
            "http://ntfy:80/topic",
            "http://10.0.0.12:8080/topic",
            "http://172.18.0.5/t",
            "http://192.168.1.20/t",
            "http://[fd00::12]:8080/t",
            "https://hooks.internal/a/b?x=1&y=2",
            "http://n8n.home.arpa/webhook/abc",
        ] {
            assert!(validate_notify_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "ntfy/topic",
            "ftp://ntfy/x",
            "http://user:pw@ntfy/x",
            "http:///x",
            "http://ntfy/a b",
            "http://ntfy/$(id)",
            "http://ntfy/\"x",
            "http://ntfy/x\nB=1",
        ] {
            assert!(validate_notify_url(bad).is_err(), "{bad}");
        }
        assert_eq!(url_host("http://ntfy:8080/secret?x"), Some("ntfy:8080".into()));
        assert!(validate_notify_token("tk_abcdefgh12345").is_ok());
        assert!(validate_notify_token("short").is_err());
        assert!(validate_notify_token("has space in it").is_err());
        let dir = tempfile::tempdir().unwrap();
        let m = master();
        let s = SecretsFile::open(dir.path(), m.clone());
        s.set(NOTIFY_URL, Some("http://ntfy/topic-abc")).unwrap();
        s.set(NOTIFY_TOKEN, Some("tk_abcdefgh12345")).unwrap();
        let s2 = SecretsFile::open(dir.path(), m);
        assert_eq!(s2.get(NOTIFY_URL).unwrap().expose_secret(), "http://ntfy/topic-abc");
        assert_eq!(s2.get(NOTIFY_TOKEN).unwrap().last4(), "2345");
    }

    #[test]
    fn fleet_tokens_and_set_many() {
        assert!(validate_fleet_token("test-token-0000-0000").is_ok());
        assert!(validate_fleet_token("eyJ0ZXN0IjoxfQ.eyJ0ZXN0IjoxfQ.c2lnbmF0dXJl").is_ok());
        assert!(validate_fleet_token("short").is_err());
        assert!(validate_fleet_token("test-token\nEVIL=1xx").is_err());
        assert!(validate_fleet_token("test token with spaces").is_err());
        assert!(validate_fleet_token(&"x".repeat(5000)).is_err());
        let dir = tempfile::tempdir().unwrap();
        let s = SecretsFile::open(dir.path(), master());
        s.set_many(&[(TESLA_REFRESH_TOKEN, Some("rt-test-0000-aaaa")), (TESLA_REFRESH_SEED, Some("0123456789abcdef"))]).unwrap();
        assert_eq!(s.get(TESLA_REFRESH_TOKEN).unwrap().expose_secret(), "rt-test-0000-aaaa");
        assert_eq!(s.get(TESLA_REFRESH_SEED).unwrap().expose_secret(), "0123456789abcdef");
        // A bad value aborts the whole write.
        assert!(s.set_many(&[(TESLA_REFRESH_TOKEN, Some("rt-test-0000-bbbb")), (TESLA_REFRESH_SEED, Some("nothex"))]).is_err());
        assert_eq!(s.get(TESLA_REFRESH_TOKEN).unwrap().expose_secret(), "rt-test-0000-aaaa");
        s.set_many(&[(TESLA_REFRESH_TOKEN, None), (TESLA_REFRESH_SEED, None)]).unwrap();
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn unwritable_dir() {
        let s = SecretsFile::open("/nonexistent-aperture-state-dir", master());
        assert!(!s.is_writable());
        assert_eq!(s.set(DCFC_API_KEY, Some(KEY)), Err(SecretsError::NotWritable));
    }

    #[test]
    fn secret_debug_is_redacted_and_headers_sensitive() {
        let k = Secret::new(KEY);
        assert_eq!(format!("{k:?}"), "<redacted>");
        assert_eq!(k.last4(), "xxxx");
        let h = bearer_header(&k).unwrap();
        assert!(h.is_sensitive());
        assert_eq!(format!("{h:?}"), "Sensitive");
        assert!(sensitive_header("a\nb").is_none());
    }
}
