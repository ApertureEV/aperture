//! The allowlist file (`/etc/aperture-egress/allowlist.toml`, mounted read-only).
//!
//! It is read once at startup. Anything unexpected (unknown key, bad host,
//! wildcard other than `*.cloudflareaccess.com`, empty list, zero limit) is an
//! error and the proxy refuses to start: it fails closed.

use std::{fmt, path::Path, time::Duration};

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The only wildcard the allowlist accepts. It matches exactly one DNS label
/// (a Cloudflare Access team name), never a deeper subdomain.
pub const CF_ACCESS_WILDCARD: &str = "*.cloudflareaccess.com";
const CF_ACCESS_SUFFIX: &str = ".cloudflareaccess.com";

/// Refuse to read an allowlist bigger than this (it is a short list of hosts).
const MAX_FILE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    hosts: Vec<String>,
    #[serde(default)]
    limits: RawLimits,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLimits {
    max_connections: Option<usize>,
    idle_timeout_secs: Option<u64>,
    total_timeout_secs: Option<u64>,
    handshake_timeout_secs: Option<u64>,
    connect_timeout_secs: Option<u64>,
}

/// Per-connection limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Concurrent client connections; more are answered `503` and closed.
    pub max_connections: usize,
    /// No bytes in either direction for this long closes the tunnel.
    pub idle: Duration,
    /// Hard cap on a tunnel's lifetime.
    pub total: Duration,
    /// Time allowed for the CONNECT head and then for the TLS ClientHello.
    pub handshake: Duration,
    /// Time allowed to open the upstream TCP connection.
    pub connect: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_connections: 64,
            idle: Duration::from_secs(60),
            total: Duration::from_secs(600),
            handshake: Duration::from_secs(10),
            connect: Duration::from_secs(5),
        }
    }
}

/// One allowlist entry.
#[derive(Clone, PartialEq, Eq)]
pub enum HostRule {
    Exact(String),
    /// `*.cloudflareaccess.com`: `<one label>.cloudflareaccess.com`.
    CloudflareAccessTeam,
}

impl fmt::Debug for HostRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostRule::Exact(h) => f.write_str(h),
            HostRule::CloudflareAccessTeam => f.write_str(CF_ACCESS_WILDCARD),
        }
    }
}

impl HostRule {
    fn matches(&self, host: &str) -> bool {
        match self {
            HostRule::Exact(h) => h == host,
            HostRule::CloudflareAccessTeam => host
                .strip_suffix(CF_ACCESS_SUFFIX)
                .is_some_and(|label| !label.is_empty() && !label.contains('.')),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub rules: Vec<HostRule>,
    pub limits: Limits,
    /// Hex sha256 of the file's bytes, logged at startup.
    pub sha256: String,
}

/// Read-error text. On permission errors it names the UID and the mode the file needs.
fn read_error(path: &Path, e: &std::io::Error) -> String {
    let mut msg = format!("cannot read {}: {e}", path.display());
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        msg.push_str(&format!(
            " (this proxy runs as UID 65532 and needs read permission on {}; fix with: chmod 644 allowlist.toml)",
            path.display()
        ));
    }
    msg
}

impl Config {
    /// Reads and validates the allowlist file.
    pub fn load(path: &Path) -> Result<Config, String> {
        let meta = std::fs::metadata(path).map_err(|e| read_error(path, &e))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!("{} is larger than {MAX_FILE_BYTES} bytes", path.display()));
        }
        let bytes = std::fs::read(path).map_err(|e| read_error(path, &e))?;
        Config::parse(&bytes)
    }

    /// Parses and validates allowlist file contents.
    pub fn parse(bytes: &[u8]) -> Result<Config, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "allowlist is not UTF-8".to_string())?;
        let raw: RawConfig = toml::from_str(text).map_err(|e| format!("allowlist: {}", e.message()))?;
        if raw.hosts.is_empty() {
            return Err("allowlist: `hosts` is empty (nothing would be allowed; refusing to start)".into());
        }
        let mut rules = Vec::with_capacity(raw.hosts.len());
        for h in &raw.hosts {
            let rule = parse_rule(h)?;
            if !rules.contains(&rule) {
                rules.push(rule);
            }
        }
        let d = Limits::default();
        let l = raw.limits;
        let secs = |name: &str, v: Option<u64>, def: Duration, max: u64| -> Result<Duration, String> {
            match v {
                None => Ok(def),
                Some(s) if (1..=max).contains(&s) => Ok(Duration::from_secs(s)),
                Some(s) => Err(format!("allowlist: limits.{name} = {s} is out of range (1..={max})")),
            }
        };
        let limits = Limits {
            max_connections: match l.max_connections {
                None => d.max_connections,
                Some(n) if (1..=4096).contains(&n) => n,
                Some(n) => return Err(format!("allowlist: limits.max_connections = {n} is out of range (1..=4096)")),
            },
            idle: secs("idle_timeout_secs", l.idle_timeout_secs, d.idle, 3600)?,
            total: secs("total_timeout_secs", l.total_timeout_secs, d.total, 86_400)?,
            handshake: secs("handshake_timeout_secs", l.handshake_timeout_secs, d.handshake, 60)?,
            connect: secs("connect_timeout_secs", l.connect_timeout_secs, d.connect, 60)?,
        };
        Ok(Config { rules, limits, sha256: sha256_hex(bytes) })
    }

    /// Exact match against the allowlist. `host` must already be normalised by
    /// [`normalize_host`].
    pub fn allows(&self, host: &str) -> bool {
        self.rules.iter().any(|r| r.matches(host))
    }
}

fn parse_rule(entry: &str) -> Result<HostRule, String> {
    if entry == CF_ACCESS_WILDCARD {
        return Ok(HostRule::CloudflareAccessTeam);
    }
    if entry.contains('*') {
        return Err(format!(
            "allowlist: {entry:?}: the only wildcard allowed is {CF_ACCESS_WILDCARD:?}; list exact host names"
        ));
    }
    match normalize_host(entry) {
        Some(h) if h == entry => Ok(HostRule::Exact(h)),
        _ => Err(format!(
            "allowlist: {entry:?} is not a lowercase DNS host name (no scheme, port, path, IP address or trailing dot)"
        )),
    }
}

/// Validates a DNS host name and lowercases it. Returns `None` for IP literals,
/// trailing dots, empty labels, ports, or any character outside `[a-z0-9-.]`.
pub fn normalize_host(host: &str) -> Option<String> {
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    let h = host.to_ascii_lowercase();
    let labels: Vec<&str> = h.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    for l in &labels {
        if l.is_empty() || l.len() > 63 || l.starts_with('-') || l.ends_with('-') {
            return None;
        }
        if !l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return None;
        }
    }
    // An all-numeric last label means an IPv4 literal (or something like it).
    if labels.last().is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some(h)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(text: &str) -> Result<Config, String> {
        Config::parse(text.as_bytes())
    }

    #[test]
    fn permission_error_names_uid_and_fix() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let m = read_error(Path::new("/etc/aperture-egress/allowlist.toml"), &e);
        assert!(m.contains("allowlist.toml") && m.contains("65532") && m.contains("chmod 644"), "{m}");
        let e = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(!read_error(Path::new("x"), &e).contains("65532"));
    }

    #[test]
    fn exact_matching() {
        let c = cfg(r#"hosts = ["dcfctracker.com", "api.anthropic.com"]"#).unwrap();
        assert!(c.allows("dcfctracker.com"));
        assert!(c.allows("api.anthropic.com"));
        assert!(!c.allows("www.dcfctracker.com"));
        assert!(!c.allows("dcfctracker.com.example.com"));
        assert!(!c.allows("evil-dcfctracker.com"));
        assert!(!c.allows("anthropic.com"));
        assert!(!c.allows("example.com"));
    }

    #[test]
    fn cloudflare_wildcard_matches_one_label_only() {
        let c = cfg(r#"hosts = ["*.cloudflareaccess.com"]"#).unwrap();
        assert!(c.allows("your-team.cloudflareaccess.com"));
        assert!(!c.allows("cloudflareaccess.com"));
        assert!(!c.allows(".cloudflareaccess.com"));
        assert!(!c.allows("a.b.cloudflareaccess.com"));
        assert!(!c.allows("your-team.cloudflareaccess.com.example.com"));
        assert!(!c.allows("your-teamcloudflareaccess.com"));
    }

    #[test]
    fn other_wildcards_rejected() {
        for bad in ["*.example.com", "*.com", "*", "api.*.com", "*cloudflareaccess.com", "**.cloudflareaccess.com"] {
            assert!(cfg(&format!(r#"hosts = ["{bad}"]"#)).is_err(), "{bad}");
        }
    }

    #[test]
    fn bad_entries_rejected() {
        for bad in [
            "https://dcfctracker.com",
            "dcfctracker.com:443",
            "dcfctracker.com/",
            "dcfctracker.com.",
            "DCFCtracker.com",
            "localhost",
            "192.0.2.1",
            "[::1]",
            "",
            "a..b",
            "-a.example.com",
            "exa mple.com",
        ] {
            assert!(cfg(&format!(r#"hosts = ["{bad}"]"#)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn parse_errors_fail_closed() {
        // Not TOML.
        assert!(cfg("hosts = [dcfctracker.com").is_err());
        // Missing / empty list.
        assert!(cfg("").is_err());
        assert!(cfg("hosts = []").is_err());
        // Unknown keys (a typo must not silently widen or narrow anything).
        assert!(cfg("hosts = [\"example.com\"]\nallow_all = true").is_err());
        assert!(cfg("hosts = [\"example.com\"]\n[limits]\nmax_conns = 5").is_err());
        // Wrong types and out-of-range limits.
        assert!(cfg("hosts = \"example.com\"").is_err());
        assert!(cfg("hosts = [\"example.com\"]\n[limits]\nmax_connections = 0").is_err());
        assert!(cfg("hosts = [\"example.com\"]\n[limits]\nidle_timeout_secs = 0").is_err());
        // Not UTF-8.
        assert!(Config::parse(&[0xff, 0xfe]).is_err());
        // Missing file.
        assert!(Config::load(Path::new("/nonexistent/aperture-egress/allowlist.toml")).is_err());
    }

    #[test]
    fn limits_and_hash() {
        let text = "hosts = [\"example.com\", \"example.com\"]\n[limits]\nmax_connections = 8\nidle_timeout_secs = 30\n";
        let c = cfg(text).unwrap();
        assert_eq!(c.rules.len(), 1, "duplicates collapse");
        assert_eq!(c.limits.max_connections, 8);
        assert_eq!(c.limits.idle, Duration::from_secs(30));
        assert_eq!(c.limits.total, Limits::default().total);
        assert_eq!(c.sha256, sha256_hex(text.as_bytes()));
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn shipped_example_parses() {
        let c = Config::parse(include_bytes!("../allowlist.example.toml")).unwrap();
        assert!(c.allows("dcfctracker.com") && c.allows("your-team.cloudflareaccess.com"));
        assert_eq!(c.limits, Limits::default(), "example documents the defaults");
    }

    #[test]
    fn normalize() {
        assert_eq!(normalize_host("API.Anthropic.com").as_deref(), Some("api.anthropic.com"));
        assert_eq!(normalize_host("10.0.0.1"), None);
        assert_eq!(normalize_host("example.com."), None);
        assert_eq!(normalize_host("example_com.net"), None);
    }
}
