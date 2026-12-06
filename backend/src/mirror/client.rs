//! HTTP access to the mirrored TeslaMateApi, only through the egress guard:
//! `Purpose::TeslaMateMirror` (the one `*.api.myteslamate.com` host fixed at startup, HTTPS:443,
//! blocked while internet access is off) or `Purpose::TeslaMateMirrorLocal` (a private
//! Docker-network service).
//!
//! The token travels only in the `Authorization` header: never in a URL, an error message or
//! a log line. Response bodies are never logged (TeslaMateApi echoes nothing secret, but drive
//! details are location history). At most 2 requests a second.

use std::time::{Duration, Instant};

use base64::Engine;
use reqwest::StatusCode;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    config::{TmapiAuth, TmapiConfig},
    egress::{self, EgressClient, EgressError, Purpose},
};

/// Lists, settings, status.
pub const MAX_BODY: usize = 8 * 1024 * 1024;
/// A drive's detail holds every GPS point of the drive (uncompressed size).
pub const MAX_DETAIL_BODY: usize = 64 * 1024 * 1024;
/// ≤ 2 requests/s.
pub const MIN_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq)]
pub enum MirrorError {
    /// The egress guard refused (Ultra Secure Mode, address not allowed).
    Blocked(String),
    /// 401/403: wrong user/token.
    Unauthorized(u16),
    /// 404 without a JSON body: MyTeslaMate's "TeslaMate API" add-on is off.
    AddonOff,
    /// HTTP 200 `{"error": "..."}` from TeslaMateApi (DB error, not found, no data).
    Api(String),
    /// Another HTTP status or an unparsable body.
    Upstream(String),
    /// Connect/timeout/TLS error.
    Network(String),
    /// Aperture's own database.
    Db(String),
}

impl std::fmt::Display for MirrorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MirrorError::Blocked(m) => write!(f, "blocked by Aperture's network policy: {m}"),
            MirrorError::Unauthorized(c) => write!(f, "TeslaMateApi rejected the credentials (HTTP {c}); check the user name and password/token"),
            MirrorError::AddonOff => f.write_str("TeslaMateApi add-on not enabled (HTTP 404 from the host)"),
            MirrorError::Api(m) => write!(f, "TeslaMateApi error: {m}"),
            MirrorError::Upstream(m) => write!(f, "TeslaMateApi: {m}"),
            MirrorError::Network(m) => write!(f, "could not reach TeslaMateApi: {m}"),
            MirrorError::Db(m) => write!(f, "database error: {m}"),
        }
    }
}

impl std::error::Error for MirrorError {}

impl From<sqlx::Error> for MirrorError {
    fn from(e: sqlx::Error) -> Self {
        MirrorError::Db(e.to_string())
    }
}

impl MirrorError {
    /// Whether the TeslaMateApi answered (so it is reachable), even if with an error.
    pub fn reached(&self) -> bool {
        matches!(self, MirrorError::Unauthorized(_) | MirrorError::AddonOff | MirrorError::Api(_) | MirrorError::Upstream(_))
    }
}

/// A request error without its URL.
fn net_error(e: &reqwest::Error) -> MirrorError {
    if egress::is_blocked(e) {
        return MirrorError::Blocked("the address is not allowed".into());
    }
    let what = if e.is_timeout() {
        "timed out"
    } else if e.is_connect() {
        "connection failed"
    } else if e.is_body() || e.is_decode() {
        "the response was cut off"
    } else {
        "request failed"
    };
    MirrorError::Network(what.into())
}

pub fn egress_error(e: EgressError) -> MirrorError {
    match e {
        EgressError::Blocked { reason, .. } => MirrorError::Blocked(reason),
        EgressError::Http(h) => net_error(&h),
        EgressError::TooLarge(n) => MirrorError::Upstream(format!("response larger than {n} bytes")),
        EgressError::Json(_) => MirrorError::Upstream("invalid JSON".into()),
        EgressError::Config(m) => MirrorError::Blocked(m),
    }
}

/// TeslaMateApi's error text, shortened and stripped of control characters.
fn short(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// The `Authorization` header value. Never logged.
pub fn auth_header(cfg: &TmapiConfig) -> String {
    let token = cfg.token.expose_secret();
    match cfg.auth {
        TmapiAuth::Bearer => format!("Bearer {token}"),
        TmapiAuth::Basic => {
            let user = cfg.user.as_deref().unwrap_or_default();
            format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{token}")))
        }
    }
}

/// One sync run's (or poll's) client.
pub struct Client<'a> {
    http: EgressClient,
    base: String,
    cfg: std::sync::Arc<TmapiConfig>,
    mirror: &'a super::Mirror,
}

impl<'a> Client<'a> {
    /// Builds the egress client for `cfg` (external: the selected MyTeslaMate host only;
    /// blocked while internet access is off).
    pub fn new(mirror: &'a super::Mirror, cfg: std::sync::Arc<TmapiConfig>, base: String) -> Result<Self, MirrorError> {
        let http = if cfg.external { egress::tmapi_mirror() } else { egress::internal(Purpose::TeslaMateMirrorLocal) }
            .map_err(egress_error)?;
        Ok(Self { http, base, cfg, mirror })
    }

    /// The dry run of `POST /api/v1/mirror/test`: `cfg` is not selected anywhere (a MyTeslaMate
    /// host goes through `egress::tmapi_probe`, which validates it); `scratch` is a throwaway
    /// [`super::Mirror`], so the outcome never shows in the real mirror's status.
    pub fn probe(scratch: &'a super::Mirror, cfg: std::sync::Arc<TmapiConfig>, base: String) -> Result<Self, MirrorError> {
        let http = if cfg.external { egress::tmapi_probe(&cfg.host) } else { egress::internal(Purpose::TeslaMateMirrorLocal) }
            .map_err(egress_error)?;
        Ok(Self { http, base, cfg, mirror: scratch })
    }

    async fn wait_turn(&self) {
        let mut last = self.mirror.throttle.lock().await;
        if let Some(t) = *last {
            let next = t + MIN_INTERVAL;
            let now = Instant::now();
            if next > now {
                tokio::time::sleep(next - now).await;
            }
        }
        *last = Some(Instant::now());
    }

    /// GET `path` (under `/api/v1`) and return `data`, parsed. `query` values are plain
    /// numbers/dates (never the token).
    pub async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, String)], max: usize) -> Result<T, MirrorError> {
        let v = self.get_value(path, query, max).await?;
        let data = v.get("data").cloned().unwrap_or(Value::Null);
        if data.is_null() {
            return Err(MirrorError::Upstream("response has no data".into()));
        }
        serde_json::from_value(data).map_err(|e| {
            // Field names only; never values (location history).
            tracing::debug!(path, error = %e, "unexpected TeslaMateApi response shape");
            MirrorError::Upstream("unexpected response shape".into())
        })
    }

    async fn get_value(&self, path: &str, query: &[(&str, String)], max: usize) -> Result<Value, MirrorError> {
        let r = self.request(path, query, max).await;
        self.mirror.note(r.as_ref().map(|_| ()));
        r
    }

    async fn request(&self, path: &str, query: &[(&str, String)], max: usize) -> Result<Value, MirrorError> {
        let mut url = url::Url::parse(&format!("{}/api/v1{path}", self.base)).map_err(|_| MirrorError::Blocked("invalid URL".into()))?;
        if !query.is_empty() {
            let mut q = url.query_pairs_mut();
            for (k, v) in query {
                q.append_pair(k, v);
            }
        }
        self.wait_turn().await;
        let req = self.http.get(url.as_str()).map_err(egress_error)?;
        let resp = req
            .header(reqwest::header::AUTHORIZATION, auth_header(&self.cfg))
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| net_error(&e))?;
        let status = resp.status();
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(MirrorError::Unauthorized(status.as_u16())),
            StatusCode::NOT_FOUND => {
                // TeslaMateApi's own 404 is JSON; MyTeslaMate's ingress answers without it.
                let body = egress::read_limited(resp, 64 * 1024).await.unwrap_or_default();
                return Err(match serde_json::from_slice::<Value>(&body) {
                    Ok(Value::Object(_)) => MirrorError::Upstream("not found (HTTP 404)".into()),
                    _ => MirrorError::AddonOff,
                });
            }
            s if !s.is_success() => return Err(MirrorError::Upstream(format!("HTTP {}", s.as_u16()))),
            _ => {}
        }
        let v: Value = egress::read_json(resp, max).await.map_err(egress_error)?;
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            return Err(MirrorError::Api(short(e.as_str().unwrap_or("unknown error"))));
        }
        Ok(v)
    }

    /// One request whose status the caller interprets (the geofence endpoints, `super::geofences`):
    /// returns the HTTP status and the JSON body (`Null` when the body is not JSON). Only network,
    /// policy and oversized-body errors are `Err`. Writes carry a JSON body and a 15 s timeout.
    pub async fn raw(&self, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<(u16, Value), MirrorError> {
        let r = self.raw_inner(method, path, body).await;
        self.mirror.note(r.as_ref().map(|_| ()));
        r
    }

    async fn raw_inner(&self, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<(u16, Value), MirrorError> {
        let url = url::Url::parse(&format!("{}/api/v1{path}", self.base)).map_err(|_| MirrorError::Blocked("invalid URL".into()))?;
        self.wait_turn().await;
        let mut req = self
            .http
            .request(method, url.as_str())
            .map_err(egress_error)?
            .header(reqwest::header::AUTHORIZATION, auth_header(&self.cfg))
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(b) = body {
            req = req
                .timeout(Duration::from_secs(15))
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(serde_json::to_vec(b).map_err(|_| MirrorError::Upstream("invalid request body".into()))?);
        }
        let resp = req.send().await.map_err(|e| net_error(&e))?;
        let status = resp.status().as_u16();
        let bytes = egress::read_limited(resp, MAX_BODY).await.map_err(egress_error)?;
        Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
    }
}

/// TeslaMateApi's `{"error": "..."}` text of a raw response, shortened (never echoed values beyond that).
pub fn error_text(v: &Value) -> Option<String> {
    v.get("error").and_then(Value::as_str).map(short)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets_file::Secret;

    #[test]
    fn auth_headers() {
        let mut c = TmapiConfig {
            base_url: "https://demo.api.myteslamate.com".into(),
            host: "demo.api.myteslamate.com".into(),
            external: true,
            auth: TmapiAuth::Basic,
            user: Some("demo".into()),
            token: Secret::new("fake-token-1234"),
        };
        // base64("demo:fake-token-1234")
        assert_eq!(auth_header(&c), "Basic ZGVtbzpmYWtlLXRva2VuLTEyMzQ=");
        c.auth = TmapiAuth::Bearer;
        assert_eq!(auth_header(&c), "Bearer fake-token-1234");
    }

    #[test]
    fn errors_never_contain_secrets_or_urls() {
        assert_eq!(short("No rows were returned!\n"), "No rows were returned!");
        assert!(MirrorError::AddonOff.to_string().contains("add-on not enabled"));
        assert!(MirrorError::Unauthorized(401).reached());
        assert!(!MirrorError::Network("timed out".into()).reached());
    }
}
