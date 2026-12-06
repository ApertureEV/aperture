//! Egress guard: the only place Aperture builds an outbound HTTP client.
//!
//! Policy (docs/NETWORK.md):
//! - **External** clients ([`external`], [`cloudflare_jwks`]) reach only a fixed
//!   public host per [`Purpose`] (`dcfctracker.com`, `api.anthropic.com`,
//!   `<team>.cloudflareaccess.com`), over HTTPS on port 443 with rustls, and
//!   only to public IP addresses.
//! - **Internal** clients ([`internal`]) reach only private addresses on the
//!   Docker network: RFC 1918 and IPv6 ULA `fd00::/8`, plus Tailscale CGNAT
//!   `100.64.0.0/10` when `APERTURE_EGRESS_ALLOW_TAILNET=1`.
//! - Loopback, link-local, cloud metadata, multicast, unspecified and reserved
//!   addresses are always rejected.
//!
//! Enforcement happens at connect time, not only on the URL string: every
//! client has a DNS resolver that drops disallowed addresses (so DNS rebinding
//! can't reach an internal address), redirects are disabled, proxy env vars
//! are ignored (`APERTURE_EGRESS_PROXY` is the only proxy, external clients
//! only), and every request URL is checked before it is sent (IP literals
//! never reach the resolver).
//!
//! Building a `reqwest::Client` anywhere else is a clippy error (clippy.toml).

use std::{
    fmt,
    future::Future,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::http::StatusCode;
use reqwest::{
    Method, RequestBuilder, Response, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    redirect,
};
use url::Host;
use serde::{Serialize, de::DeserializeOwned};

use crate::{error::AppError, state::AppState};

/// Default cap for JSON response bodies read with [`read_json`].
pub const DEFAULT_JSON_LIMIT: usize = 4 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a save-time URL check waits for DNS.
const VALIDATE_DNS_TIMEOUT: Duration = Duration::from_secs(3);
const USER_AGENT: &str = concat!("aperture/", env!("CARGO_PKG_VERSION"));
/// AWS IMDS over IPv6 (inside `fd00::/8`, so it needs an explicit block).
const AWS_V6_METADATA: Ipv6Addr = Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254);

// --------------------------------------------------------------- allowlist

// The canonical external allowlist: `(key, host)`. build.rs parses the lines
// between the markers into the build fingerprint, and
// scripts/check-egress-lock.sh compares them with security/egress.lock.
// Keep one entry per line in exactly this form.
// egress-allowlist:begin
pub const EXTERNAL_ALLOWLIST: &[(&str, &str)] = &[
    ("dcfc_tracker", "dcfctracker.com"),
    ("ai_anthropic", "api.anthropic.com"),
    ("ai_openai", "api.openai.com"),
    ("ai_gemini", "generativelanguage.googleapis.com"),
    ("cloudflare_jwks", "*.cloudflareaccess.com"),
    ("nhtsa_vpic", "vpic.nhtsa.dot.gov"),
    ("nhtsa_recalls", "api.nhtsa.gov"),
    ("eia_fuel", "api.eia.gov"),
    ("ecb_fx", "www.ecb.europa.eu"),
    ("fleet_myteslamate", "api.myteslamate.com"),
    ("fleet_teslemetry", "api.teslemetry.com"),
    ("fleet_tesla_na", "fleet-api.prd.na.vn.cloud.tesla.com"),
    ("fleet_tesla_eu", "fleet-api.prd.eu.vn.cloud.tesla.com"),
    ("fleet_tesla_cn", "fleet-api.prd.cn.vn.cloud.tesla.cn"),
    ("fleet_auth_tesla", "fleet-auth.prd.vn.cloud.tesla.com"),
    ("fleet_auth_tesla_cn", "auth.tesla.cn"),
    ("tmapi_myteslamate", "*.api.myteslamate.com"),
];
// egress-allowlist:end

fn allowlisted(key: &str) -> &'static str {
    EXTERNAL_ALLOWLIST.iter().find(|(k, _)| *k == key).map(|(_, h)| *h).expect("key in EXTERNAL_ALLOWLIST")
}

fn cf_access_suffix() -> &'static str {
    allowlisted("cloudflare_jwks").trim_start_matches('*')
}

// ---------------------------------------------------------------- purposes

/// The assistant's ("Ion") model provider. Only the one selected in settings is active
/// (see [`select_ai_provider`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AiProvider {
    /// External: `api.anthropic.com`.
    Anthropic,
    /// External: `api.openai.com`.
    OpenAi,
    /// External: `generativelanguage.googleapis.com`.
    Gemini,
    /// Internal: an Ollama / OpenAI-compatible server on the Docker network (or tailnet with the flag).
    Local,
}

impl AiProvider {
    pub const ALL: [AiProvider; 4] = [AiProvider::Anthropic, AiProvider::OpenAi, AiProvider::Gemini, AiProvider::Local];

    pub fn as_str(self) -> &'static str {
        match self {
            AiProvider::Anthropic => "anthropic",
            AiProvider::OpenAi => "openai",
            AiProvider::Gemini => "gemini",
            AiProvider::Local => "local",
        }
    }

    /// The fixed public host (`None` for `Local`, which is internal).
    pub fn host(self) -> Option<&'static str> {
        match self {
            AiProvider::Anthropic => Some(allowlisted("ai_anthropic")),
            AiProvider::OpenAi => Some(allowlisted("ai_openai")),
            AiProvider::Gemini => Some(allowlisted("ai_gemini")),
            AiProvider::Local => None,
        }
    }

    fn code(self) -> u8 {
        match self {
            AiProvider::Anthropic => 1,
            AiProvider::OpenAi => 2,
            AiProvider::Gemini => 3,
            AiProvider::Local => 4,
        }
    }
}

/// Aperture's optional Tesla Fleet connection (Supercharger history, FSD-miles telemetry).
/// Only the one selected in settings is active (see [`select_fleet_provider`]). TeslaMate's
/// own connection to Tesla is separate and not affected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FleetProvider {
    /// External: `api.myteslamate.com` (static bearer token).
    MyTeslaMate,
    /// External: `api.teslemetry.com` (REST + SSE stream; static bearer token).
    Teslemetry,
    /// External: Tesla Fleet API, North America / Asia-Pacific region, plus token refresh.
    TeslaNa,
    /// External: Tesla Fleet API, Europe / Middle East / Africa region, plus token refresh.
    TeslaEu,
    /// External: Tesla Fleet API, China region, plus token refresh.
    TeslaCn,
}

impl FleetProvider {
    pub const ALL: [FleetProvider; 5] = [
        FleetProvider::MyTeslaMate,
        FleetProvider::Teslemetry,
        FleetProvider::TeslaNa,
        FleetProvider::TeslaEu,
        FleetProvider::TeslaCn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FleetProvider::MyTeslaMate => "myteslamate",
            FleetProvider::Teslemetry => "teslemetry",
            FleetProvider::TeslaNa => "tesla_na",
            FleetProvider::TeslaEu => "tesla_eu",
            FleetProvider::TeslaCn => "tesla_cn",
        }
    }

    /// The provider's API host.
    pub fn host(self) -> &'static str {
        match self {
            FleetProvider::MyTeslaMate => allowlisted("fleet_myteslamate"),
            FleetProvider::Teslemetry => allowlisted("fleet_teslemetry"),
            FleetProvider::TeslaNa => allowlisted("fleet_tesla_na"),
            FleetProvider::TeslaEu => allowlisted("fleet_tesla_eu"),
            FleetProvider::TeslaCn => allowlisted("fleet_tesla_cn"),
        }
    }

    /// The OAuth token-refresh host (Tesla direct only; the proxies use static tokens).
    pub fn auth_host(self) -> Option<&'static str> {
        match self {
            FleetProvider::TeslaNa | FleetProvider::TeslaEu => Some(allowlisted("fleet_auth_tesla")),
            FleetProvider::TeslaCn => Some(allowlisted("fleet_auth_tesla_cn")),
            FleetProvider::MyTeslaMate | FleetProvider::Teslemetry => None,
        }
    }

    fn code(self) -> u8 {
        match self {
            FleetProvider::MyTeslaMate => 1,
            FleetProvider::Teslemetry => 2,
            FleetProvider::TeslaNa => 3,
            FleetProvider::TeslaEu => 4,
            FleetProvider::TeslaCn => 5,
        }
    }
}

/// Why a client talks to the network. Each purpose is either external or internal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Purpose {
    /// External: `dcfctracker.com` (only used once an API key is configured).
    DcfcTracker,
    /// The selected AI provider: external with a fixed host, or internal for `Local`.
    AiProvider(AiProvider),
    /// External: `<team>.cloudflareaccess.com`, only in `cloudflare_access` auth mode.
    /// Build it with [`cloudflare_jwks`].
    CloudflareJwks,
    /// Internal: ntfy / webhook on the Docker network.
    Notifications,
    /// Internal: TeslaMateApi on the Docker network.
    TeslaMateApi,
    /// External: `vpic.nhtsa.dot.gov` (VIN decode). Opt-in; see [`set_public_data_enabled`].
    NhtsaVpic,
    /// External: `api.nhtsa.gov` (recalls by make/model/year). Opt-in.
    NhtsaRecalls,
    /// External: `api.eia.gov` (US retail fuel prices). Opt-in.
    EiaFuel,
    /// External: `www.ecb.europa.eu` (daily reference exchange rates). Opt-in.
    EcbFx,
    /// External: the selected Tesla Fleet provider's API host. See [`select_fleet_provider`].
    TeslaFleet(FleetProvider),
    /// External: OAuth token refresh for a Tesla-direct Fleet provider (none for the proxies).
    TeslaFleetAuth(FleetProvider),
    /// External: the user's hosted TeslaMateApi, `<instance>.api.myteslamate.com`
    /// (`APERTURE_SOURCE=teslamateapi`). Build it with [`tmapi_mirror`].
    TeslaMateMirror,
    /// Internal: a self-hosted TeslaMateApi on the Docker network (`APERTURE_SOURCE=teslamateapi`).
    TeslaMateMirrorLocal,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::DcfcTracker => "dcfc_tracker",
            Purpose::AiProvider(AiProvider::Anthropic) => "ai_anthropic",
            Purpose::AiProvider(AiProvider::OpenAi) => "ai_openai",
            Purpose::AiProvider(AiProvider::Gemini) => "ai_gemini",
            Purpose::AiProvider(AiProvider::Local) => "ai_local",
            Purpose::CloudflareJwks => "cloudflare_jwks",
            Purpose::Notifications => "notifications",
            Purpose::TeslaMateApi => "teslamate_api",
            Purpose::NhtsaVpic => "nhtsa_vpic",
            Purpose::NhtsaRecalls => "nhtsa_recalls",
            Purpose::EiaFuel => "eia_fuel",
            Purpose::EcbFx => "ecb_fx",
            Purpose::TeslaFleet(FleetProvider::MyTeslaMate) => "fleet_myteslamate",
            Purpose::TeslaFleet(FleetProvider::Teslemetry) => "fleet_teslemetry",
            Purpose::TeslaFleet(FleetProvider::TeslaNa) => "fleet_tesla_na",
            Purpose::TeslaFleet(FleetProvider::TeslaEu) => "fleet_tesla_eu",
            Purpose::TeslaFleet(FleetProvider::TeslaCn) => "fleet_tesla_cn",
            Purpose::TeslaFleetAuth(FleetProvider::TeslaCn) => "fleet_auth_tesla_cn",
            Purpose::TeslaFleetAuth(_) => "fleet_auth_tesla",
            Purpose::TeslaMateMirror => "tmapi_myteslamate",
            Purpose::TeslaMateMirrorLocal => "tmapi_local",
        }
    }

    pub fn is_external(self) -> bool {
        match self {
            Purpose::DcfcTracker | Purpose::CloudflareJwks => true,
            Purpose::NhtsaVpic | Purpose::NhtsaRecalls | Purpose::EiaFuel | Purpose::EcbFx => true,
            Purpose::TeslaFleet(_) | Purpose::TeslaFleetAuth(_) | Purpose::TeslaMateMirror => true,
            Purpose::AiProvider(p) => p != AiProvider::Local,
            Purpose::Notifications | Purpose::TeslaMateApi | Purpose::TeslaMateMirrorLocal => false,
        }
    }

    /// The fixed public host of an external purpose (`None` for Cloudflare, whose host is
    /// per team, and for internal purposes).
    pub fn fixed_host(self) -> Option<&'static str> {
        match self {
            Purpose::DcfcTracker => Some(allowlisted("dcfc_tracker")),
            Purpose::NhtsaVpic => Some(allowlisted("nhtsa_vpic")),
            Purpose::NhtsaRecalls => Some(allowlisted("nhtsa_recalls")),
            Purpose::EiaFuel => Some(allowlisted("eia_fuel")),
            Purpose::EcbFx => Some(allowlisted("ecb_fx")),
            Purpose::TeslaFleet(p) => Some(p.host()),
            Purpose::TeslaFleetAuth(p) => p.auth_host(),
            Purpose::AiProvider(p) => p.host(),
            _ => None,
        }
    }

    /// Message for a rejected internal URL (400 `egress_blocked`).
    pub fn blocked_message(self) -> &'static str {
        match self {
            Purpose::Notifications => {
                "Notifications can only be sent to services on your private Docker network (e.g. http://ntfy:80/topic)"
            }
            Purpose::TeslaMateApi => {
                "TeslaMateApi must be a service on your private Docker network (e.g. http://teslamateapi:8080)"
            }
            Purpose::AiProvider(AiProvider::Local) => {
                "A local AI server must be on your private Docker network (e.g. http://ollama:11434)"
            }
            Purpose::TeslaMateMirrorLocal => {
                "A self-hosted TeslaMateApi must be on your private Docker network (e.g. http://teslamateapi:8080); \
                 MyTeslaMate's is https://<instance>.api.myteslamate.com"
            }
            _ => "This address is not allowed by Aperture's network policy",
        }
    }

    fn total_timeout(self) -> Duration {
        match self {
            Purpose::CloudflareJwks => Duration::from_secs(5),
            Purpose::AiProvider(_) => Duration::from_secs(300),
            Purpose::DcfcTracker => Duration::from_secs(20),
            Purpose::NhtsaVpic | Purpose::NhtsaRecalls | Purpose::EiaFuel | Purpose::EcbFx => Duration::from_secs(20),
            Purpose::TeslaFleet(_) | Purpose::TeslaFleetAuth(_) => Duration::from_secs(30),
            // A drive's detail holds every GPS point of the drive (several MB for long drives).
            Purpose::TeslaMateMirror | Purpose::TeslaMateMirrorLocal => Duration::from_secs(60),
            Purpose::Notifications | Purpose::TeslaMateApi => Duration::from_secs(15),
        }
    }

    fn read_timeout(self) -> Duration {
        match self {
            Purpose::AiProvider(_) => Duration::from_secs(120),
            p => p.total_timeout(),
        }
    }
}

// ------------------------------------------------------- AI selection

/// 0 = none, else [`AiProvider::code`].
static AI_SELECTED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Records the AI provider selected in settings (`None` = assistant off). Call it when
/// settings load and on every change. AI clients for any other provider can't be built,
/// and existing ones stop sending.
pub fn select_ai_provider(p: Option<AiProvider>) {
    AI_SELECTED.store(p.map_or(0, AiProvider::code), std::sync::atomic::Ordering::SeqCst);
}

/// The AI provider currently selected in settings.
pub fn selected_ai_provider() -> Option<AiProvider> {
    let c = AI_SELECTED.load(std::sync::atomic::Ordering::SeqCst);
    AiProvider::ALL.into_iter().find(|p| p.code() == c)
}

// ------------------------------------------------- opt-in public data

/// The opt-in public-data purposes (all off until their feature is enabled in settings).
pub const PUBLIC_DATA: [Purpose; 4] = [Purpose::NhtsaVpic, Purpose::NhtsaRecalls, Purpose::EiaFuel, Purpose::EcbFx];

/// Bit per [`PUBLIC_DATA`] entry; 0 = all off.
static PUBLIC_DATA_ENABLED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn public_data_bit(p: Purpose) -> Option<u8> {
    PUBLIC_DATA.iter().position(|q| *q == p).map(|i| 1u8 << i)
}

/// Records whether an opt-in public-data purpose is enabled in settings. Call it when
/// settings load and on every change. Clients for a disabled purpose can't be built,
/// and existing ones stop sending. Non-public-data purposes are ignored.
pub fn set_public_data_enabled(p: Purpose, enabled: bool) {
    if let Some(bit) = public_data_bit(p) {
        if enabled {
            PUBLIC_DATA_ENABLED.fetch_or(bit, std::sync::atomic::Ordering::SeqCst);
        } else {
            PUBLIC_DATA_ENABLED.fetch_and(!bit, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// Whether an opt-in public-data purpose is currently enabled.
pub fn public_data_enabled(p: Purpose) -> bool {
    public_data_bit(p).is_some_and(|bit| PUBLIC_DATA_ENABLED.load(std::sync::atomic::Ordering::SeqCst) & bit != 0)
}

// ------------------------------------------------ Ultra Secure Mode

/// Internet access for external purposes (true until Ultra Secure Mode turns it off).
static INTERNET_ACCESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Set when `APERTURE_ULTRA_SECURE=on`: internet access is forced off and can't be re-enabled
/// from settings for the life of the process.
static ULTRA_SECURE_LOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Reads `APERTURE_ULTRA_SECURE` once at startup. `on`/`1`/`true` forces Ultra Secure Mode:
/// internet access off and locked. Returns whether the lock is active.
pub fn init_ultra_secure_from_env() -> bool {
    let on = std::env::var("APERTURE_ULTRA_SECURE")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "1" | "true" | "yes"))
        .unwrap_or(false);
    if on {
        ULTRA_SECURE_LOCKED.store(true, std::sync::atomic::Ordering::SeqCst);
        INTERNET_ACCESS.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    on
}

/// Turns internet access for external purposes on or off (the settings switch). Ignored
/// (stays off) while Ultra Secure Mode is locked by the environment. Returns the new state.
pub fn set_internet_access(enabled: bool) -> bool {
    if ULTRA_SECURE_LOCKED.load(std::sync::atomic::Ordering::SeqCst) {
        INTERNET_ACCESS.store(false, std::sync::atomic::Ordering::SeqCst);
        return false;
    }
    INTERNET_ACCESS.store(enabled, std::sync::atomic::Ordering::SeqCst);
    enabled
}

/// Whether external purposes may currently reach the internet.
pub fn internet_access() -> bool {
    INTERNET_ACCESS.load(std::sync::atomic::Ordering::SeqCst)
}

/// Whether Ultra Secure Mode is forced by `APERTURE_ULTRA_SECURE`.
pub fn ultra_secure_locked() -> bool {
    ULTRA_SECURE_LOCKED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Cloudflare Access signing keys stay reachable when internet access is off: without
/// them nobody can sign in in `cloudflare_access` mode. Everything else external is blocked.
fn check_internet_access(purpose: Purpose) -> Result<(), EgressError> {
    internet_check(purpose, internet_access())
}

fn internet_check(purpose: Purpose, internet: bool) -> Result<(), EgressError> {
    if purpose.is_external() && purpose != Purpose::CloudflareJwks && !internet {
        return Err(blocked(purpose, "internet access is off (Ultra Secure Mode)".to_string()));
    }
    Ok(())
}

// ------------------------------------------------ Tesla Fleet selection

/// 0 = none, else [`FleetProvider::code`].
static FLEET_SELECTED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Records the Tesla Fleet provider selected in settings (`None` = off, the default). Call
/// it when settings load and on every change. Clients for any other provider can't be
/// built, and existing ones stop sending.
pub fn select_fleet_provider(p: Option<FleetProvider>) {
    FLEET_SELECTED.store(p.map_or(0, FleetProvider::code), std::sync::atomic::Ordering::SeqCst);
}

/// The Tesla Fleet provider currently selected in settings.
pub fn selected_fleet_provider() -> Option<FleetProvider> {
    let c = FLEET_SELECTED.load(std::sync::atomic::Ordering::SeqCst);
    FleetProvider::ALL.into_iter().find(|p| p.code() == c)
}

fn fleet_check(purpose: Purpose, selected: Option<FleetProvider>) -> Result<(), EgressError> {
    match purpose {
        Purpose::TeslaFleet(p) | Purpose::TeslaFleetAuth(p) if selected != Some(p) => {
            Err(blocked(purpose, format!("{} is not the Tesla Fleet provider selected in settings", p.as_str())))
        }
        _ => Ok(()),
    }
}

fn check_ai_selected(purpose: Purpose) -> Result<(), EgressError> {
    check_internet_access(purpose)?;
    fleet_check(purpose, selected_fleet_provider())?;
    if public_data_bit(purpose).is_some() && !public_data_enabled(purpose) {
        return Err(blocked(purpose, format!("{} is not enabled in settings", purpose.as_str())));
    }
    match purpose {
        Purpose::AiProvider(p) if selected_ai_provider() != Some(p) => {
            Err(blocked(purpose, format!("{} is not the AI provider selected in settings", p.as_str())))
        }
        _ => Ok(()),
    }
}

// ------------------------------------------------------------- fingerprint

/// sha256 of `egress.rs` at build time (build.rs).
pub const SOURCE_SHA256: &str = env!("APERTURE_EGRESS_SRC_SHA256");
/// Fingerprint computed by build.rs from the source hash and the allowlist it parsed.
pub const BUILD_FINGERPRINT: &str = env!("APERTURE_EGRESS_FINGERPRINT");

/// `sha256("aperture-egress-v1\n" + source_sha256 + "\n" + "key host\n"…)`, hex.
/// Must match build.rs and scripts/check-egress-lock.sh.
pub fn fingerprint_of(source_sha256: &str, allowlist: &[(&str, &str)]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(format!("aperture-egress-v1\n{source_sha256}\n"));
    for (k, v) in allowlist {
        h.update(format!("{k} {v}\n"));
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The fingerprint re-derived from the compiled-in allowlist. Startup refuses to run
/// when it differs from [`BUILD_FINGERPRINT`].
pub fn verify_fingerprint() -> Result<&'static str, EgressError> {
    let derived = fingerprint_of(SOURCE_SHA256, EXTERNAL_ALLOWLIST);
    if derived != BUILD_FINGERPRINT {
        return Err(EgressError::Config(format!(
            "egress policy fingerprint mismatch (built {BUILD_FINGERPRINT}, compiled allowlist gives {derived})"
        )));
    }
    Ok(BUILD_FINGERPRINT)
}

impl fmt::Display for Purpose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// ------------------------------------------------------------------ errors

#[derive(Debug, thiserror::Error)]
pub enum EgressError {
    #[error("egress blocked ({purpose}): {reason}")]
    Blocked { purpose: Purpose, reason: String },
    #[error("egress misconfigured: {0}")]
    Config(String),
    #[error("response is larger than {0} bytes")]
    TooLarge(usize),
    #[error("invalid JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
}

/// Whether an error (e.g. a `reqwest::Error` from `send()`) was caused by the egress policy.
pub fn is_blocked(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur = Some(e);
    while let Some(err) = cur {
        if matches!(err.downcast_ref::<EgressError>(), Some(EgressError::Blocked { .. })) {
            return true;
        }
        cur = err.source();
    }
    false
}

fn blocked(purpose: Purpose, reason: impl Into<String>) -> EgressError {
    EgressError::Blocked { purpose, reason: reason.into() }
}

// ---------------------------------------------------------- classification

/// What kind of address an IP is, for the egress policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpClass {
    /// `0.0.0.0/8`, `::`.
    Unspecified,
    /// `127.0.0.0/8`, `::1`.
    Loopback,
    /// Cloud metadata services (`169.254.169.254`, `fd00:ec2::254`, Alibaba Cloud's CGNAT-range address).
    Metadata,
    /// `169.254.0.0/16`, `fe80::/10`.
    LinkLocal,
    /// `224.0.0.0/4`, `ff00::/8`.
    Multicast,
    /// `255.255.255.255`.
    Broadcast,
    /// RFC 1918 and IPv6 ULA `fd00::/8`: the Docker network.
    Private,
    /// Tailscale / carrier-grade NAT `100.64.0.0/10`.
    Tailnet,
    /// Benchmarking, documentation, `240.0.0.0/4`, other special-purpose ranges.
    Reserved,
    /// Everything else: the public internet.
    Public,
}

fn classify_v4(ip: Ipv4Addr) -> IpClass {
    let o = ip.octets();
    if ip == Ipv4Addr::new(169, 254, 169, 254) || ip == Ipv4Addr::new(100, 100, 100, 200) {
        IpClass::Metadata
    } else if o[0] == 0 {
        IpClass::Unspecified
    } else if o[0] == 127 {
        IpClass::Loopback
    } else if o[0] == 169 && o[1] == 254 {
        IpClass::LinkLocal
    } else if ip.is_broadcast() {
        IpClass::Broadcast
    } else if (224..=239).contains(&o[0]) {
        IpClass::Multicast
    } else if o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168) {
        IpClass::Private
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        IpClass::Tailnet
    } else if o[0] >= 240
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && (18..=19).contains(&o[1]))
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
    {
        IpClass::Reserved
    } else {
        IpClass::Public
    }
}

/// Classifies an address. IPv4-mapped (`::ffff:a.b.c.d`) and NAT64
/// (`64:ff9b::a.b.c.d`) IPv6 addresses are classified by their IPv4 address.
pub fn classify(ip: IpAddr) -> IpClass {
    match ip {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return classify_v4(v4);
            }
            let s = v6.segments();
            if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
                let o = v6.octets();
                return classify_v4(Ipv4Addr::new(o[12], o[13], o[14], o[15]));
            }
            if v6.is_unspecified() {
                IpClass::Unspecified
            } else if v6.is_loopback() {
                IpClass::Loopback
            } else if v6 == AWS_V6_METADATA {
                IpClass::Metadata
            } else if s[0] & 0xffc0 == 0xfe80 {
                IpClass::LinkLocal
            } else if s[0] & 0xff00 == 0xff00 {
                IpClass::Multicast
            } else if s[0] & 0xff00 == 0xfd00 {
                IpClass::Private
            } else if s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8) {
                IpClass::Public
            } else {
                IpClass::Reserved
            }
        }
    }
}

/// Which addresses a client may connect to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// Public addresses only.
    External,
    /// Private (and optionally tailnet) addresses only.
    Internal,
    /// The explicit egress proxy: private or public, never the always-blocked classes.
    Proxy,
}

#[derive(Clone, Copy, Debug)]
struct AddrPolicy {
    reach: Reach,
    allow_tailnet: bool,
    /// Test-only: loopback mock servers. Always false in release builds.
    allow_loopback: bool,
}

impl AddrPolicy {
    fn check(&self, ip: IpAddr) -> Result<(), IpClass> {
        let c = classify(ip);
        let internal = matches!(self.reach, Reach::Internal | Reach::Proxy);
        let ok = match c {
            IpClass::Loopback => self.allow_loopback,
            IpClass::Public => matches!(self.reach, Reach::External | Reach::Proxy),
            IpClass::Private => internal,
            IpClass::Tailnet => internal && self.allow_tailnet,
            _ => false,
        };
        if ok { Ok(()) } else { Err(c) }
    }
}

fn class_reason(c: IpClass) -> &'static str {
    match c {
        IpClass::Unspecified => "unspecified address",
        IpClass::Loopback => "loopback address",
        IpClass::Metadata => "cloud metadata address",
        IpClass::LinkLocal => "link-local address",
        IpClass::Multicast => "multicast address",
        IpClass::Broadcast => "broadcast address",
        IpClass::Private => "private address (external clients may only reach public hosts)",
        IpClass::Tailnet => "tailnet address (set APERTURE_EGRESS_ALLOW_TAILNET=1 to allow)",
        IpClass::Reserved => "reserved address",
        IpClass::Public => "public internet address",
    }
}

// ---------------------------------------------------------------- settings

/// Process-wide egress settings from the environment.
#[derive(Clone, Debug, Default)]
struct Settings {
    /// `APERTURE_EGRESS_ALLOW_TAILNET`: internal clients may also reach `100.64.0.0/10`.
    allow_tailnet: bool,
    /// `APERTURE_EGRESS_PROXY`: the only proxy external clients use (never internal ones).
    proxy: Option<Url>,
    /// A setting that did not parse; every client build fails with it.
    error: Option<String>,
}

impl Settings {
    fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let get = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let mut s = Settings::default();
        match get("APERTURE_EGRESS_ALLOW_TAILNET").map(|v| v.to_ascii_lowercase()).as_deref() {
            None | Some("0" | "false" | "no" | "off") => {}
            Some("1" | "true" | "yes" | "on") => s.allow_tailnet = true,
            Some(_) => s.error = Some("APERTURE_EGRESS_ALLOW_TAILNET must be 1 or 0".into()),
        }
        if let Some(p) = get("APERTURE_EGRESS_PROXY") {
            match Url::parse(&p) {
                Ok(u) if matches!(u.scheme(), "http" | "https") && u.host().is_some() => s.proxy = Some(u),
                // Never echo the value: it may carry credentials.
                _ => s.error = Some("APERTURE_EGRESS_PROXY must be an http:// or https:// proxy URL".into()),
            }
        }
        s
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

fn settings() -> &'static Settings {
    SETTINGS.get_or_init(|| Settings::from_lookup(|k| std::env::var(k).ok()))
}

/// Reads and validates the egress env vars. Call once at startup to fail fast.
pub fn init_from_env() -> Result<(), EgressError> {
    match &settings().error {
        Some(e) => Err(EgressError::Config(e.clone())),
        None => Ok(()),
    }
}

/// Whether internal clients may reach the tailnet (`APERTURE_EGRESS_ALLOW_TAILNET=1`).
pub fn tailnet_allowed() -> bool {
    settings().allow_tailnet
}

// ------------------------------------------------------ test escape hatch

#[cfg(debug_assertions)]
static TEST_LOOPBACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Loopback is only ever allowed in debug builds after an explicit
/// [`testing::allow_loopback`] call (integration tests' mock servers).
fn loopback_escape() -> bool {
    #[cfg(debug_assertions)]
    {
        TEST_LOOPBACK.load(std::sync::atomic::Ordering::SeqCst)
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// Test-only hooks. This module does not exist in release builds.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub mod testing {
    /// Lets clients built after this call reach loopback mock servers over plain
    /// HTTP on any port. For integration tests only; not compiled into release builds.
    pub fn allow_loopback() {
        super::TEST_LOOPBACK.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- resolver

type LookupFuture = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;

/// Name → addresses. The system resolver in production; a fake in tests.
trait Lookup: Send + Sync {
    fn lookup(&self, host: String) -> LookupFuture;
}

struct SystemLookup;

impl Lookup for SystemLookup {
    fn lookup(&self, host: String) -> LookupFuture {
        Box::pin(async move { Ok(tokio::net::lookup_host((host.as_str(), 0)).await?.map(|a| a.ip()).collect()) })
    }
}

/// DNS resolver that keeps only the addresses the client's policy allows.
#[derive(Clone)]
struct GuardResolver {
    purpose: Purpose,
    policy: AddrPolicy,
    /// External clients: the only names that may be resolved.
    names: Option<Arc<Vec<String>>>,
    /// The egress proxy's host name, resolved with [`Reach::Proxy`].
    proxy_host: Option<String>,
    lookup: Arc<dyn Lookup>,
}

fn normalize_host(h: &str) -> String {
    h.trim_end_matches('.').to_ascii_lowercase()
}

impl GuardResolver {
    async fn resolve_filtered(&self, raw: &str) -> Result<Vec<IpAddr>, EgressError> {
        let host = normalize_host(raw);
        let policy = if self.proxy_host.as_deref() == Some(host.as_str()) {
            AddrPolicy { reach: Reach::Proxy, ..self.policy }
        } else {
            if let Some(names) = &self.names
                && !names.contains(&host)
                && !(self.policy.allow_loopback && host == "localhost")
            {
                return Err(blocked(self.purpose, format!("host {host} is not on the allowlist")));
            }
            self.policy
        };
        let ips = self
            .lookup
            .lookup(host.clone())
            .await
            .map_err(|e| blocked(self.purpose, format!("could not resolve {host}: {e}")))?;
        let mut first_reject = None;
        let ok: Vec<IpAddr> = ips
            .into_iter()
            .filter(|ip| match policy.check(*ip) {
                Ok(()) => true,
                Err(c) => {
                    first_reject.get_or_insert(c);
                    false
                }
            })
            .collect();
        if ok.is_empty() {
            let why = first_reject.map(class_reason).unwrap_or("no addresses");
            tracing::warn!(purpose = %self.purpose, host = %host, reason = why, "egress blocked at DNS");
            return Err(blocked(self.purpose, format!("{host} resolves to a disallowed {why}")));
        }
        Ok(ok)
    }
}

impl Resolve for GuardResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let me = self.clone();
        Box::pin(async move {
            let ips = me.resolve_filtered(name.as_str()).await?;
            // The port is replaced with the URL's by the connector.
            let addrs: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addrs)
        })
    }
}

// ------------------------------------------------------------------ client

/// An outbound HTTP client bound to one [`Purpose`] and its policy.
/// Build one with [`external`], [`cloudflare_jwks`] or [`internal`].
pub struct EgressClient {
    purpose: Purpose,
    http: reqwest::Client,
    /// External clients: allowed hosts (exact match). Empty for internal clients.
    hosts: Arc<Vec<String>>,
    policy: AddrPolicy,
}

impl fmt::Debug for EgressClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EgressClient")
            .field("purpose", &self.purpose)
            .field("hosts", &self.hosts)
            .field("reach", &self.policy.reach)
            .finish()
    }
}

struct Spec {
    purpose: Purpose,
    hosts: Vec<String>,
    allow_tailnet: bool,
    allow_loopback: bool,
    proxy: Option<Url>,
    lookup: Arc<dyn Lookup>,
    /// Long-lived stream (SSE): no total timeout, only an idle (read) timeout.
    stream: bool,
}

/// Idle timeout for long-lived streams: a stream with no bytes for this long is closed.
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// Purposes allowed to hold a long-lived stream (only Teslemetry's telemetry SSE today).
fn stream_capable(purpose: Purpose) -> bool {
    matches!(purpose, Purpose::TeslaFleet(FleetProvider::Teslemetry))
}

fn build(spec: Spec) -> Result<EgressClient, EgressError> {
    let external = spec.purpose.is_external();
    let policy = AddrPolicy {
        reach: if external { Reach::External } else { Reach::Internal },
        allow_tailnet: spec.allow_tailnet && !external,
        allow_loopback: spec.allow_loopback,
    };
    let hosts = Arc::new(spec.hosts);
    // Internal traffic never goes through the proxy.
    let proxy = spec.proxy.filter(|_| external);
    let resolver = GuardResolver {
        purpose: spec.purpose,
        policy,
        names: external.then(|| hosts.clone()),
        proxy_host: proxy.as_ref().and_then(|u| u.host_str()).map(normalize_host),
        lookup: spec.lookup,
    };
    // The one sanctioned place a reqwest client is built (see clippy.toml).
    #[allow(clippy::disallowed_methods)]
    let mut b = reqwest::Client::builder()
        .use_rustls_tls()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(USER_AGENT)
        .dns_resolver(Arc::new(resolver));
    b = if spec.stream {
        b.read_timeout(STREAM_IDLE_TIMEOUT)
    } else {
        b.read_timeout(spec.purpose.read_timeout()).timeout(spec.purpose.total_timeout())
    };
    if external {
        b = b.https_only(!spec.allow_loopback);
    }
    if let Some(p) = proxy {
        b = b.proxy(reqwest::Proxy::all(p).map_err(|_| EgressError::Config("invalid APERTURE_EGRESS_PROXY".into()))?);
    }
    let http = b.build().map_err(|e| EgressError::Config(format!("building HTTP client: {e}")))?;
    Ok(EgressClient { purpose: spec.purpose, http, hosts, policy })
}

fn spec(purpose: Purpose, hosts: Vec<String>) -> Result<Spec, EgressError> {
    init_from_env()?;
    let s = settings();
    Ok(Spec {
        purpose,
        hosts,
        allow_tailnet: s.allow_tailnet,
        allow_loopback: loopback_escape(),
        proxy: s.proxy.clone(),
        lookup: Arc::new(SystemLookup),
        stream: false,
    })
}

/// A client for an external purpose with a fixed host (`DcfcTracker`, or
/// `AiProvider(Anthropic | OpenAi | Gemini)` while that provider is selected).
pub fn external(purpose: Purpose) -> Result<EgressClient, EgressError> {
    if !purpose.is_external() {
        return Err(EgressError::Config(format!("{purpose} is an internal purpose; use egress::internal")));
    }
    check_ai_selected(purpose)?;
    let Some(host) = purpose.fixed_host() else {
        return Err(EgressError::Config(format!("{purpose} has no fixed host; use egress::cloudflare_jwks")));
    };
    build(spec(purpose, vec![host.to_string()])?)
}

/// Like [`external`], but for a long-lived stream (SSE): no total timeout, closed after
/// [`STREAM_IDLE_TIMEOUT`] without data. Same host, selection and Ultra Secure checks.
/// Only stream-capable purposes (Teslemetry telemetry) may use it.
pub fn external_stream(purpose: Purpose) -> Result<EgressClient, EgressError> {
    if !stream_capable(purpose) {
        return Err(EgressError::Config(format!("{purpose} may not hold a long-lived stream")));
    }
    if !purpose.is_external() {
        return Err(EgressError::Config(format!("{purpose} is an internal purpose; use egress::internal")));
    }
    check_ai_selected(purpose)?;
    let Some(host) = purpose.fixed_host() else {
        return Err(EgressError::Config(format!("{purpose} has no fixed host")));
    };
    let mut sp = spec(purpose, vec![host.to_string()])?;
    sp.stream = true;
    build(sp)
}

/// Checks a Cloudflare Access team domain (`<team>.cloudflareaccess.com`).
pub fn validate_cf_team_domain(team: &str) -> Result<(), String> {
    let suffix = cf_access_suffix();
    let label = team.strip_suffix(suffix).unwrap_or("");
    if label.is_empty()
        || label.starts_with(['.', '-'])
        || !team.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
    {
        return Err(format!("the Cloudflare team domain must look like your-team{suffix}"));
    }
    Ok(())
}

// ------------------------------------------------ TeslaMateApi mirror

fn tmapi_suffix() -> &'static str {
    allowlisted("tmapi_myteslamate").trim_start_matches('*')
}

/// Checks a MyTeslaMate TeslaMateApi host: exactly one label before `.api.myteslamate.com`.
pub fn validate_tmapi_host(host: &str) -> Result<(), String> {
    let suffix = tmapi_suffix();
    let label = host.strip_suffix(suffix).unwrap_or("");
    if label.is_empty()
        || label.len() > 63
        || label.starts_with('-')
        || label.ends_with('-')
        || !label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!("a MyTeslaMate TeslaMateApi host must look like your-instance{suffix}"));
    }
    Ok(())
}

/// Whether `host` is a MyTeslaMate TeslaMateApi host (external), as opposed to a self-hosted one.
pub fn is_tmapi_external_host(host: &str) -> bool {
    normalize_host(host).ends_with(tmapi_suffix())
}

/// The one external TeslaMateApi host the mirror may reach: from `APERTURE_TMAPI_URL` at
/// startup, or from the config saved in Settings. `None`: no MyTeslaMate host is reachable.
static TMAPI_HOST: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Selects the external TeslaMateApi host. Guarded: only a host that passes
/// [`validate_tmapi_host`] (`*.api.myteslamate.com`, one label) is accepted; anything else
/// leaves the selection unchanged.
pub fn select_tmapi_host(host: &str) -> Result<(), EgressError> {
    let h = normalize_host(host);
    validate_tmapi_host(&h).map_err(EgressError::Config)?;
    *TMAPI_HOST.write().unwrap_or_else(|e| e.into_inner()) = Some(h);
    Ok(())
}

/// No MyTeslaMate host is reachable any more (the UI-saved mirror config was removed).
pub fn clear_tmapi_host() {
    *TMAPI_HOST.write().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn selected_tmapi_host() -> Option<String> {
    TMAPI_HOST.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The external client for the user's MyTeslaMate TeslaMateApi: the host selected right now
/// (re-read on every build); blocked while internet access is off.
pub fn tmapi_mirror() -> Result<EgressClient, EgressError> {
    let host = selected_tmapi_host().ok_or_else(|| EgressError::Config("no TeslaMateApi host selected".into()))?;
    tmapi_probe(&host)
}

/// The external client for one validated MyTeslaMate host, without selecting it: the dry run of
/// `POST /api/v1/mirror/test`. Same rules as [`tmapi_mirror`] (allowlist pattern
/// `tmapi_myteslamate`, HTTPS:443, blocked while internet access is off).
pub fn tmapi_probe(host: &str) -> Result<EgressClient, EgressError> {
    let h = normalize_host(host);
    validate_tmapi_host(&h).map_err(EgressError::Config)?;
    check_internet_access(Purpose::TeslaMateMirror)?;
    build(spec(Purpose::TeslaMateMirror, vec![h])?)
}

/// The external client for Cloudflare Access JWKS (`cloudflare_access` mode only).
pub fn cloudflare_jwks(team_domain: &str) -> Result<EgressClient, EgressError> {
    let team = normalize_host(team_domain);
    validate_cf_team_domain(&team).map_err(EgressError::Config)?;
    build(spec(Purpose::CloudflareJwks, vec![team])?)
}

/// A client for an internal purpose (`Notifications`, `TeslaMateApi`, `AiProvider(Local)`
/// while selected): private Docker-network addresses only.
pub fn internal(purpose: Purpose) -> Result<EgressClient, EgressError> {
    if purpose.is_external() {
        return Err(EgressError::Config(format!("{purpose} is an external purpose; use egress::external")));
    }
    check_ai_selected(purpose)?;
    build(spec(purpose, Vec::new())?)
}

fn is_loopback_host(h: &Host<&str>) -> bool {
    match h {
        Host::Domain(d) => normalize_host(d) == "localhost",
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    }
}

impl EgressClient {
    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

    /// External clients: the allowed hosts. Empty for internal clients.
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// Checks a URL against this client's policy (scheme, port, host allowlist, IP literals).
    /// Host names of internal clients are checked again by the resolver at connect time.
    pub fn check_url(&self, url: &Url) -> Result<(), EgressError> {
        let p = self.purpose;
        let host = url.host().ok_or_else(|| blocked(p, "URL has no host"))?;
        if self.policy.allow_loopback && is_loopback_host(&host) {
            return Ok(());
        }
        let ip = match host {
            Host::Ipv4(v4) => Some(IpAddr::V4(v4)),
            Host::Ipv6(v6) => Some(IpAddr::V6(v6)),
            Host::Domain(_) => None,
        };
        if self.policy.reach == Reach::External {
            if url.scheme() != "https" {
                return Err(blocked(p, "only https:// is allowed"));
            }
            if url.port_or_known_default() != Some(443) {
                return Err(blocked(p, "only port 443 is allowed"));
            }
            let Host::Domain(d) = host else {
                return Err(blocked(p, "IP addresses are not allowed; use the service's host name"));
            };
            if !self.hosts.iter().any(|h| *h == d) {
                return Err(blocked(p, format!("host {d} is not on the allowlist")));
            }
            return Ok(());
        }
        if !matches!(url.scheme(), "http" | "https") {
            return Err(blocked(p, "only http:// and https:// are allowed"));
        }
        match (ip, host) {
            (Some(ip), _) => self.policy.check(ip).map_err(|c| blocked(p, class_reason(c))),
            (None, h) if is_loopback_host(&h) => Err(blocked(p, class_reason(IpClass::Loopback))),
            _ => Ok(()),
        }
    }

    /// A request builder for `url`, after [`Self::check_url`]. AI clients also require
    /// their provider to still be the one selected in settings.
    pub fn request(&self, method: Method, url: &str) -> Result<RequestBuilder, EgressError> {
        check_ai_selected(self.purpose)?;
        let u = Url::parse(url).map_err(|_| blocked(self.purpose, "invalid URL"))?;
        self.check_url(&u)?;
        Ok(self.http.request(method, u))
    }

    pub fn get(&self, url: &str) -> Result<RequestBuilder, EgressError> {
        self.request(Method::GET, url)
    }

    pub fn post(&self, url: &str) -> Result<RequestBuilder, EgressError> {
        self.request(Method::POST, url)
    }
}

/// Reads a response body, failing once it exceeds `max` bytes.
pub async fn read_limited(mut resp: Response, max: usize) -> Result<Vec<u8>, EgressError> {
    if resp.content_length().is_some_and(|l| l > max as u64) {
        return Err(EgressError::TooLarge(max));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if buf.len() + chunk.len() > max {
            return Err(EgressError::TooLarge(max));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Reads and parses a JSON body of at most `max` bytes (see [`DEFAULT_JSON_LIMIT`]).
pub async fn read_json<T: DeserializeOwned>(resp: Response, max: usize) -> Result<T, EgressError> {
    Ok(serde_json::from_slice(&read_limited(resp, max).await?)?)
}

// ------------------------------------------------------ save-time checks

async fn check_internal_url(
    raw: &str,
    policy: AddrPolicy,
    lookup: &dyn Lookup,
) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "The URL is not valid.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http:// and https:// URLs are allowed.".into());
    }
    let host = url.host().ok_or("The URL has no host.")?;
    let ips = match host {
        Host::Ipv4(v4) => vec![IpAddr::V4(v4)],
        Host::Ipv6(v6) => vec![IpAddr::V6(v6)],
        Host::Domain(d) => match tokio::time::timeout(VALIDATE_DNS_TIMEOUT, lookup.lookup(normalize_host(d))).await {
            Ok(Ok(ips)) if !ips.is_empty() => ips,
            _ => return Err(format!("{d} could not be resolved from Aperture's container.")),
        },
    };
    let mut reject = None;
    if ips.iter().any(|ip| policy.check(*ip).map_err(|c| reject.get_or_insert(c)).is_ok()) {
        return Ok(url);
    }
    Err(format!("It points to a {}.", reject.map(class_reason).unwrap_or("disallowed address")))
}

/// Validates a user-entered URL for an internal purpose at save time: it must
/// parse, use http(s) and resolve to an allowed private address.
/// Otherwise a 400 `egress_blocked` with a user-facing message.
pub async fn validate_internal_url(purpose: Purpose, raw: &str) -> Result<Url, AppError> {
    let bad = |detail: String| AppError::new(StatusCode::BAD_REQUEST, "egress_blocked", format!("{} {detail}", purpose.blocked_message()));
    if purpose.is_external() {
        return Err(bad("This is not an internal service.".into()));
    }
    let policy = AddrPolicy { reach: Reach::Internal, allow_tailnet: tailnet_allowed(), allow_loopback: loopback_escape() };
    check_internal_url(raw, policy, &SystemLookup).await.map_err(|d| bad(format!("({d})")))
}

// ---------------------------------------------------------------- summary

/// `Health.egress` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct EgressStatus {
    /// Public hosts Aperture may currently contact.
    pub external: Vec<String>,
    /// Internal clients reach only private Docker-network addresses.
    pub internal_allowed: bool,
    /// Active internal purposes.
    pub internal: Vec<&'static str>,
    /// `APERTURE_EGRESS_ALLOW_TAILNET`.
    pub tailnet: bool,
    /// The selected AI provider (`anthropic` | `openai` | `gemini` | `local`), if any.
    pub ai_provider: Option<&'static str>,
    /// The selected AI provider's host (`local` for the internal provider).
    pub ai_host: Option<&'static str>,
    /// False while Ultra Secure Mode has internet access off (only Cloudflare Access
    /// signing keys remain reachable, in that auth mode).
    pub internet_access: bool,
    /// True when `APERTURE_ULTRA_SECURE` forces the mode (can't be turned off in settings).
    pub ultra_secure_locked: bool,
    /// Build fingerprint of the egress policy (compare with the release notes).
    pub fingerprint: &'static str,
}

/// Active purposes: each one is listed only while its feature is enabled/configured.
pub fn status(st: &AppState) -> EgressStatus {
    let mut external: Vec<String> = Vec::new();
    let net = internet_access();
    if net && crate::dcfc::resolve_key(&st.cfg, &st.secrets).is_some() {
        external.extend(Purpose::DcfcTracker.fixed_host().map(String::from));
    }
    if let Some(cf) = &st.cf {
        external.push(cf.cfg.team_domain.clone());
    }
    let mut internal: Vec<&'static str> = Vec::new();
    // Notifications: active while a target URL is configured (the test button sends even
    // when the background task is switched off).
    if crate::notify::resolve_url(&st.cfg, &st.secrets).is_some() {
        internal.push(Purpose::Notifications.as_str());
    }
    // TeslaMateApi: only with car control compiled in and enabled.
    if crate::control::status(&st.cfg).status == "enabled" {
        internal.push(Purpose::TeslaMateApi.as_str());
    }
    for p in PUBLIC_DATA {
        if net && public_data_enabled(p) {
            external.extend(p.fixed_host().map(String::from));
        }
    }
    // The mirror's config can change at run time (saved in Settings).
    match st.mirror.config() {
        Some(t) if t.external => {
            if net {
                external.push(t.host.clone());
            }
        }
        Some(_) => internal.push(Purpose::TeslaMateMirrorLocal.as_str()),
        None => {}
    }
    if let Some(p) = selected_fleet_provider().filter(|_| net) {
        external.push(p.host().to_string());
        external.extend(p.auth_host().map(String::from));
    }
    let ai = selected_ai_provider();
    match ai.map(Purpose::AiProvider) {
        Some(p) if p.is_external() => {
            if net {
                external.extend(p.fixed_host().map(String::from));
            }
        }
        Some(p) => internal.push(p.as_str()),
        None => {}
    }
    EgressStatus {
        external,
        internal_allowed: true,
        internal,
        tailnet: tailnet_allowed(),
        ai_provider: ai.map(AiProvider::as_str),
        ai_host: ai.map(|p| p.host().unwrap_or("local")),
        fingerprint: BUILD_FINGERPRINT,
        internet_access: net,
        ultra_secure_locked: ultra_secure_locked(),
    }
}

/// The startup line, e.g. `egress: external=[dcfctracker.com] internal=[] ai=none tailnet=off`.
pub fn log_startup(st: &AppState) {
    let s = status(st);
    let proxy = if settings().proxy.is_some() { " proxy=on" } else { "" };
    tracing::info!(
        "egress: internet={}{} external=[{}] internal=[{}] ai={} tailnet={}{proxy}",
        if s.internet_access { "on" } else { "off" },
        if s.ultra_secure_locked { "(ultra-secure, locked)" } else { "" },
        s.external.join(","),
        s.internal.join(","),
        s.ai_host.unwrap_or("none"),
        if s.tailnet { "on" } else { "off" }
    );
}

// ------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use axum::{Router, response::Redirect, routing::get};

    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// `100.b.c.d` (Tailscale / CGNAT range).
    fn cgnat(b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(100, b, c, d))
    }

    #[derive(Default)]
    struct FakeLookup(HashMap<String, Vec<IpAddr>>);

    impl FakeLookup {
        fn with(pairs: &[(&str, &[&str])]) -> Arc<Self> {
            Arc::new(Self(pairs.iter().map(|(h, ips)| (h.to_string(), ips.iter().map(|i| ip(i)).collect())).collect()))
        }
    }

    impl Lookup for FakeLookup {
        fn lookup(&self, host: String) -> LookupFuture {
            let r = self.0.get(&host).cloned().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such host"));
            Box::pin(async move { r })
        }
    }

    fn client(purpose: Purpose, hosts: &[&str], tailnet: bool, loopback: bool, lookup: Arc<FakeLookup>) -> EgressClient {
        build(Spec {
            purpose,
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            allow_tailnet: tailnet,
            allow_loopback: loopback,
            proxy: None,
            lookup,
            stream: false,
        })
        .unwrap()
    }

    fn internal_policy(tailnet: bool) -> AddrPolicy {
        AddrPolicy { reach: Reach::Internal, allow_tailnet: tailnet, allow_loopback: false }
    }
    const EXTERNAL: AddrPolicy = AddrPolicy { reach: Reach::External, allow_tailnet: false, allow_loopback: false };

    #[test]
    fn classification_table() {
        use IpClass::*;
        for (addr, want) in [
            ("10.0.0.1", Private),
            ("10.255.255.255", Private),
            ("172.16.0.1", Private),
            ("172.31.255.254", Private),
            ("172.15.0.1", Public),
            ("172.32.0.1", Public),
            ("192.168.1.10", Private),
            ("100.128.0.1", Public),
            ("127.0.0.1", Loopback),
            ("127.8.8.8", Loopback),
            ("169.254.169.254", Metadata),
            ("169.254.1.1", LinkLocal),
            ("0.0.0.0", Unspecified),
            ("0.1.2.3", Unspecified),
            ("224.0.0.1", Multicast),
            ("239.255.255.250", Multicast),
            ("255.255.255.255", Broadcast),
            ("240.0.0.1", Reserved),
            ("192.0.2.1", Reserved),
            ("198.51.100.7", Reserved),
            ("203.0.113.9", Reserved),
            ("8.8.8.8", Public),
            ("1.1.1.1", Public),
            ("::", Unspecified),
            ("::1", Loopback),
            ("fe80::1", LinkLocal),
            ("ff02::1", Multicast),
            ("fd12:3456::1", Private),
            ("fd00:ec2::254", Metadata),
            ("fc00::1", Reserved),
            ("2001:db8::1", Reserved),
            ("2606:4700::1111", Public),
            ("::ffff:10.0.0.1", Private),
            ("::ffff:8.8.8.8", Public),
            ("::ffff:127.0.0.1", Loopback),
            ("::ffff:169.254.169.254", Metadata),
            ("64:ff9b::10.0.0.1", Private),
            ("64:ff9b::8.8.8.8", Public),
        ] {
            assert_eq!(classify(ip(addr)), want, "{addr}");
        }
        // CGNAT literals are built from octets (the repo's secret scanner flags tailnet-looking IPs).
        assert_eq!(classify(cgnat(64, 0, 1)), Tailnet);
        assert_eq!(classify(cgnat(127, 255, 254)), Tailnet);
        assert_eq!(classify(cgnat(100, 100, 200)), Metadata);
    }

    #[test]
    fn policy_tables() {
        let int = internal_policy(false);
        for a in ["10.0.0.1", "172.20.0.5", "192.168.0.2", "fd00::5", "::ffff:10.0.0.1"] {
            assert!(int.check(ip(a)).is_ok(), "internal allows {a}");
            assert!(EXTERNAL.check(ip(a)).is_err(), "external blocks {a}");
        }
        for a in ["8.8.8.8", "::ffff:8.8.8.8", "2606:4700::1111"] {
            assert!(int.check(ip(a)).is_err(), "internal blocks {a}");
            assert!(EXTERNAL.check(ip(a)).is_ok(), "external allows {a}");
        }
        for a in ["127.0.0.1", "::1", "169.254.169.254", "fd00:ec2::254", "169.254.3.4", "fe80::1", "224.0.0.1", "0.0.0.0", "::"] {
            for p in [int, internal_policy(true), EXTERNAL, AddrPolicy { reach: Reach::Proxy, ..int }] {
                assert!(p.check(ip(a)).is_err(), "{a} always blocked ({:?})", p.reach);
            }
        }
    }

    #[test]
    fn tailnet_flag() {
        assert_eq!(internal_policy(false).check(cgnat(101, 102, 103)), Err(IpClass::Tailnet));
        assert!(internal_policy(true).check(cgnat(101, 102, 103)).is_ok());
        // The flag never opens the tailnet to external clients, nor the CGNAT metadata address.
        assert!(AddrPolicy { allow_tailnet: true, ..EXTERNAL }.check(cgnat(101, 102, 103)).is_err());
        assert!(internal_policy(true).check(cgnat(100, 100, 200)).is_err());

        let off = client(Purpose::Notifications, &[], false, false, Arc::default());
        let on = client(Purpose::Notifications, &[], true, false, Arc::default());
        let url = format!("http://{}:8080/topic", cgnat(101, 102, 103));
        assert!(off.get(&url).is_err());
        assert!(on.get(&url).is_ok());
    }

    #[test]
    fn settings_parse() {
        let s = |pairs: &[(&str, &str)]| {
            let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            Settings::from_lookup(|k| m.get(k).cloned())
        };
        assert!(!s(&[]).allow_tailnet && s(&[]).proxy.is_none() && s(&[]).error.is_none());
        assert!(s(&[("APERTURE_EGRESS_ALLOW_TAILNET", "1")]).allow_tailnet);
        assert!(!s(&[("APERTURE_EGRESS_ALLOW_TAILNET", "0")]).allow_tailnet);
        assert!(s(&[("APERTURE_EGRESS_ALLOW_TAILNET", "maybe")]).error.is_some());
        assert!(s(&[("APERTURE_EGRESS_PROXY", "http://egress-proxy:3128")]).proxy.is_some());
        let bad = s(&[("APERTURE_EGRESS_PROXY", "socks5://user:hunter2@egress-proxy:1080")]);
        assert!(bad.error.is_some_and(|e| !e.contains("hunter2")));
    }

    #[test]
    fn purposes_pick_the_right_kind() {
        assert!(external(Purpose::Notifications).is_err());
        assert!(external(Purpose::CloudflareJwks).is_err());
        assert!(internal(Purpose::DcfcTracker).is_err());
        assert_eq!(external(Purpose::DcfcTracker).unwrap().hosts(), ["dcfctracker.com"]);
        assert_eq!(cloudflare_jwks("Your-Team.cloudflareaccess.com").unwrap().hosts(), ["your-team.cloudflareaccess.com"]);
        for bad in ["evil.example.com", "cloudflareaccess.com", ".cloudflareaccess.com", "x.cloudflareaccess.com.evil.example", "a/b.cloudflareaccess.com"] {
            assert!(cloudflare_jwks(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_teslemetry_may_stream() {
        assert!(stream_capable(Purpose::TeslaFleet(FleetProvider::Teslemetry)));
        for p in [
            Purpose::TeslaFleet(FleetProvider::MyTeslaMate),
            Purpose::TeslaFleet(FleetProvider::TeslaNa),
            Purpose::DcfcTracker,
            Purpose::AiProvider(AiProvider::Anthropic),
            Purpose::Notifications,
        ] {
            assert!(!stream_capable(p), "{}", p.as_str());
            assert!(external_stream(p).is_err());
        }
    }

    #[test]
    fn fleet_provider_selection() {
        // Pure check: only the selected provider (and its own auth host) passes.
        use FleetProvider::*;
        for sel in FleetProvider::ALL {
            for p in FleetProvider::ALL {
                let ok = fleet_check(Purpose::TeslaFleet(p), Some(sel)).is_ok();
                assert_eq!(ok, p == sel, "api {} with {} selected", p.as_str(), sel.as_str());
                assert_eq!(fleet_check(Purpose::TeslaFleetAuth(p), Some(sel)).is_ok(), p == sel);
            }
            assert!(fleet_check(Purpose::TeslaFleet(sel), None).is_err(), "off by default");
        }
        assert_eq!(MyTeslaMate.host(), "api.myteslamate.com");
        assert_eq!(Teslemetry.host(), "api.teslemetry.com");
        assert_eq!(TeslaNa.host(), "fleet-api.prd.na.vn.cloud.tesla.com");
        assert_eq!(TeslaEu.host(), "fleet-api.prd.eu.vn.cloud.tesla.com");
        assert_eq!(TeslaCn.host(), "fleet-api.prd.cn.vn.cloud.tesla.cn");
        assert_eq!(TeslaNa.auth_host(), Some("fleet-auth.prd.vn.cloud.tesla.com"));
        assert_eq!(TeslaCn.auth_host(), Some("auth.tesla.cn"));
        assert_eq!(MyTeslaMate.auth_host(), None);
        assert_eq!(Teslemetry.auth_host(), None);
        for p in FleetProvider::ALL {
            assert!(Purpose::TeslaFleet(p).is_external());
            assert!(internet_check(Purpose::TeslaFleet(p), false).is_err(), "blocked in Ultra Secure Mode");
        }
    }

    #[test]
    fn ultra_secure_blocks_external() {
        // Pure check (the global switch is process-wide and other tests run in parallel).
        for p in [Purpose::DcfcTracker, Purpose::EcbFx, Purpose::NhtsaVpic, Purpose::AiProvider(AiProvider::Anthropic)] {
            assert!(internet_check(p, false).is_err(), "{} blocked", p.as_str());
            assert!(internet_check(p, true).is_ok());
        }
        assert!(internet_check(Purpose::CloudflareJwks, false).is_ok(), "sign-in keys stay reachable");
        for p in [Purpose::Notifications, Purpose::TeslaMateApi, Purpose::AiProvider(AiProvider::Local)] {
            assert!(internet_check(p, false).is_ok(), "internal {} unaffected", p.as_str());
        }
    }

    #[test]
    fn public_data_opt_in() {
        for p in PUBLIC_DATA {
            set_public_data_enabled(p, false);
            assert!(external(p).is_err(), "{} must be blocked while disabled", p.as_str());
            set_public_data_enabled(p, true);
            assert!(public_data_enabled(p));
            assert_eq!(external(p).unwrap().hosts(), [p.fixed_host().unwrap()]);
            set_public_data_enabled(p, false);
            assert!(!public_data_enabled(p));
        }
        assert_eq!(Purpose::NhtsaVpic.fixed_host(), Some("vpic.nhtsa.dot.gov"));
        assert_eq!(Purpose::NhtsaRecalls.fixed_host(), Some("api.nhtsa.gov"));
        assert_eq!(Purpose::EiaFuel.fixed_host(), Some("api.eia.gov"));
        assert_eq!(Purpose::EcbFx.fixed_host(), Some("www.ecb.europa.eu"));
        assert!(internal(Purpose::EiaFuel).is_err());
    }

    #[test]
    fn external_url_checks() {
        let c = client(Purpose::DcfcTracker, &["dcfctracker.com"], false, false, Arc::default());
        assert!(c.get("https://dcfctracker.com/api/v1/usage").is_ok());
        assert!(c.get("https://DCFCTRACKER.com/api/v1/usage").is_ok());
        for bad in [
            "https://evil.example.com/",
            "https://dcfctracker.com.evil.example/",
            "https://api.dcfctracker.com/",
            "http://dcfctracker.com/",
            "https://dcfctracker.com:8443/",
            "https://8.8.8.8/",
            "https://127.0.0.1/",
            "https://localhost/",
            "file:///etc/passwd",
        ] {
            assert!(c.get(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn internal_url_checks() {
        let c = client(Purpose::Notifications, &[], false, false, Arc::default());
        for ok in ["http://ntfy:80/topic", "https://hooks.home.arpa/x", "http://10.0.0.5:8080/", "http://[fd00::5]/", "http://172.18.0.4/"] {
            assert!(c.get(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://8.8.8.8/",
            "http://[::ffff:8.8.8.8]/",
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1:8080/",
            "http://localhost:8080/",
            "http://0.0.0.0/",
            "http://224.0.0.1/",
            "http://[fe80::1]/",
            "ftp://ntfy/",
        ] {
            assert!(c.get(bad).is_err(), "{bad}");
        }
    }

    async fn resolve(r: &GuardResolver, host: &str) -> Result<Vec<IpAddr>, String> {
        let name: Name = host.parse().unwrap();
        r.resolve(name).await.map(|a| a.map(|s| s.ip()).collect()).map_err(|e| e.to_string())
    }

    fn resolver(purpose: Purpose, names: Option<&[&str]>, policy: AddrPolicy, lookup: Arc<FakeLookup>) -> GuardResolver {
        GuardResolver {
            purpose,
            policy,
            names: names.map(|n| Arc::new(n.iter().map(|s| s.to_string()).collect())),
            proxy_host: None,
            lookup,
        }
    }

    #[tokio::test]
    async fn resolver_filters_addresses() {
        let lookup = FakeLookup::with(&[
            ("dcfctracker.com", &["8.8.8.8", "10.0.0.1", "127.0.0.1"]),
            ("rebound.example", &["127.0.0.1", "169.254.169.254"]),
            ("ntfy", &["10.0.0.5", "8.8.8.8"]),
            ("public.example", &["8.8.8.8"]),
            ("metadata.example", &["169.254.169.254"]),
        ]);
        let ext = resolver(Purpose::DcfcTracker, Some(&["dcfctracker.com", "rebound.example"]), EXTERNAL, lookup.clone());
        assert_eq!(resolve(&ext, "dcfctracker.com").await.unwrap(), vec![ip("8.8.8.8")]);
        // DNS rebinding to internal addresses: nothing left.
        assert!(resolve(&ext, "rebound.example").await.unwrap_err().contains("egress blocked"));
        // Not on the allowlist: never even looked up.
        assert!(resolve(&ext, "public.example").await.unwrap_err().contains("allowlist"));

        let int = resolver(Purpose::Notifications, None, internal_policy(false), lookup);
        assert_eq!(resolve(&int, "ntfy").await.unwrap(), vec![ip("10.0.0.5")]);
        assert!(resolve(&int, "public.example").await.is_err());
        assert!(resolve(&int, "metadata.example").await.unwrap_err().contains("metadata"));
        assert!(resolve(&int, "missing").await.is_err());
    }

    /// Loopback test server counting hits per path; `/redirect` → 302 to `/target`.
    async fn server() -> (u16, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let target_hits = Arc::new(AtomicUsize::new(0));
        let (h, t) = (hits.clone(), target_hits.clone());
        let app = Router::new()
            .route(
                "/topic",
                get(move || {
                    h.fetch_add(1, Ordering::SeqCst);
                    async { "ok" }
                }),
            )
            .route("/redirect", get(|| async { Redirect::to("/target") }))
            .route(
                "/target",
                get(move || {
                    t.fetch_add(1, Ordering::SeqCst);
                    async { "followed" }
                }),
            )
            .route("/big", get(|| async { "x".repeat(10_000) }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (port, hits, target_hits)
    }

    #[tokio::test]
    async fn resolver_enforced_at_connect_time() {
        let (port, hits, _) = server().await;
        let lookup = FakeLookup::with(&[("ntfy", &["127.0.0.1"]), ("public.example", &["8.8.8.8"])]);

        // Test escape hatch on: a Docker-style name resolving to the loopback server works.
        let c = client(Purpose::Notifications, &[], false, true, lookup.clone());
        let r = c.get(&format!("http://ntfy:{port}/topic")).unwrap().send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Default policy: the URL looks fine, but the resolver drops the loopback address.
        let c = client(Purpose::Notifications, &[], false, false, lookup.clone());
        let req = c.get(&format!("http://ntfy:{port}/topic")).unwrap();
        let err = req.send().await.unwrap_err();
        assert!(is_blocked(&err), "{err:?}");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "no connection was made");

        // A host name that resolves to a public address is rejected for internal clients.
        let err = c.get("http://public.example/topic").unwrap().send().await.unwrap_err();
        assert!(is_blocked(&err), "{err:?}");
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let (port, _, target_hits) = server().await;
        let c = client(Purpose::Notifications, &[], false, true, FakeLookup::with(&[("ntfy", &["127.0.0.1"])]));
        let r = c.get(&format!("http://ntfy:{port}/redirect")).unwrap().send().await.unwrap();
        assert!(r.status().is_redirection());
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn body_size_is_limited() {
        let (port, _, _) = server().await;
        let c = client(Purpose::TeslaMateApi, &[], false, true, FakeLookup::with(&[("teslamateapi", &["127.0.0.1"])]));
        let r = c.get(&format!("http://teslamateapi:{port}/big")).unwrap().send().await.unwrap();
        assert!(matches!(read_limited(r, 100).await, Err(EgressError::TooLarge(100))));
        let r = c.get(&format!("http://teslamateapi:{port}/big")).unwrap().send().await.unwrap();
        assert_eq!(read_limited(r, 20_000).await.unwrap().len(), 10_000);
    }

    #[tokio::test]
    async fn save_time_validation() {
        let mut lookup = FakeLookup::with(&[("ntfy", &["172.18.0.3"]), ("public.example", &["8.8.8.8"])]);
        Arc::get_mut(&mut lookup).unwrap().0.insert("ts-box".into(), vec![cgnat(90, 1, 2)]);
        let check = |raw: &'static str, tailnet: bool| {
            let lookup = lookup.clone();
            async move { check_internal_url(raw, internal_policy(tailnet), &*lookup).await }
        };
        assert!(check("http://ntfy:80/topic", false).await.is_ok());
        assert!(check("http://10.1.2.3:9000/hook", false).await.is_ok());
        assert!(check("http://ts-box/hook", true).await.is_ok());
        for bad in [
            "http://ts-box/hook",
            "http://public.example/hook",
            "https://8.8.8.8/hook",
            "http://169.254.169.254/",
            "http://127.0.0.1/",
            "http://unknown-host/",
            "ftp://ntfy/topic",
            "not a url",
        ] {
            assert!(check(bad, false).await.is_err(), "{bad}");
        }

        let e = validate_internal_url(Purpose::Notifications, "https://8.8.8.8/topic").await.unwrap_err();
        assert_eq!((e.status, e.code), (StatusCode::BAD_REQUEST, "egress_blocked"));
        assert!(e.message.starts_with(
            "Notifications can only be sent to services on your private Docker network (e.g. http://ntfy:80/topic)"
        ));
        assert!(validate_internal_url(Purpose::Notifications, "http://10.0.0.7/topic").await.is_ok());
    }

    #[test]
    fn ai_providers_and_selection() {
        // The only test that touches the global selection.
        use AiProvider::*;
        assert_eq!(
            AiProvider::ALL.map(|p| p.host()),
            [Some("api.anthropic.com"), Some("api.openai.com"), Some("generativelanguage.googleapis.com"), None]
        );
        assert!(Purpose::AiProvider(Anthropic).is_external() && !Purpose::AiProvider(Local).is_external());

        select_ai_provider(None);
        assert!(external(Purpose::AiProvider(Anthropic)).is_err(), "nothing selected");
        assert!(internal(Purpose::AiProvider(Local)).is_err(), "nothing selected");

        select_ai_provider(Some(OpenAi));
        let c = external(Purpose::AiProvider(OpenAi)).unwrap();
        assert_eq!(c.hosts(), ["api.openai.com"]);
        assert!(c.get("https://api.openai.com/v1/chat/completions").is_ok());
        assert!(c.get("https://api.anthropic.com/v1/messages").is_err(), "other provider's host");
        assert!(external(Purpose::AiProvider(Anthropic)).is_err(), "not selected");
        assert!(external(Purpose::AiProvider(Local)).is_err(), "local is internal only");

        select_ai_provider(Some(Gemini));
        assert!(c.get("https://api.openai.com/v1/chat/completions").is_err(), "deselected client stops sending");
        assert_eq!(external(Purpose::AiProvider(Gemini)).unwrap().hosts(), ["generativelanguage.googleapis.com"]);

        select_ai_provider(Some(Local));
        let l = internal(Purpose::AiProvider(Local)).unwrap();
        assert!(l.get("http://ollama:11434/api/chat").is_ok());
        assert!(l.get("https://8.8.8.8/v1/chat/completions").is_err());
        assert!(internal(Purpose::Notifications).is_ok(), "other internal purposes are unaffected");
        select_ai_provider(None);
    }

    #[test]
    fn fingerprint_matches_build() {
        assert_eq!(verify_fingerprint().unwrap(), BUILD_FINGERPRINT);
        assert_eq!(BUILD_FINGERPRINT.len(), 64);
        // Any allowlist change changes the fingerprint.
        let mut tampered = EXTERNAL_ALLOWLIST.to_vec();
        tampered.push(("ai_extra", "evil.example.com"));
        assert_ne!(fingerprint_of(SOURCE_SHA256, &tampered), BUILD_FINGERPRINT);
        assert_eq!(cf_access_suffix(), ".cloudflareaccess.com");
    }
}
