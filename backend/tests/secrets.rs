//! Secrets end to end, no database needed: `_FILE` variants, the age master key, saving keys
//! from Settings, and that no fake secret ever shows up in `Debug` output, API responses or
//! logs (TRACE, every crate) during a full request cycle. Only fake values are used.

mod common;

use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    sync::{Arc, Mutex as StdMutex, OnceLock},
};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore, vault::MasterKey};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use secrecy::ExposeSecret;
use serde_json::{Value, json};
use tower::ServiceExt;

const ANTHROPIC: &str = "sk-ant-test-filefilefilefilefile";
const OPENAI: &str = "sk-test-openaiopenaiopenai0000";
const DCFC: &str = "dcfc_test_leakleakleak";
const EIA: &str = "eiatestleakleakleak00";
const NOTIFY_TOPIC: &str = "http://10.0.0.7:8080/very-secret-topic";
const NOTIFY_TOKEN: &str = "tk_notifyleak0000";
const TESLEMETRY: &str = "test-teslemetry-leak-0000";
const SESSION: &str = "session-secret-leak-0123456789abcdef"; // gitleaks:allow (test literal)
const MQTT_PASS: &str = "mqtt-pass-leak-0000";
const DB_PASS: &str = "db-pass-leak-0000";

fn fakes() -> [&'static str; 10] {
    [ANTHROPIC, OPENAI, DCFC, EIA, "very-secret-topic", NOTIFY_TOKEN, TESLEMETRY, SESSION, MQTT_PASS, DB_PASS]
}

/// Serialises the tests of this binary: they change process-wide egress state (the selected AI
/// provider through `PUT /api/v1/ai/settings`, the Fleet provider) that the others read.
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

static LOGS: OnceLock<Arc<StdMutex<Vec<u8>>>> = OnceLock::new();

#[derive(Clone)]
struct Buf(Arc<StdMutex<Vec<u8>>>);
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Captures every log line (TRACE, all crates) of this test binary.
fn logs() -> Arc<StdMutex<Vec<u8>>> {
    LOGS.get_or_init(|| {
        let buf = Arc::new(StdMutex::new(Vec::new()));
        let b2 = buf.clone();
        let sub = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || Buf(b2.clone())).finish();
        let _ = tracing::subscriber::set_global_default(sub);
        buf
    })
    .clone()
}

fn log_text() -> String {
    String::from_utf8_lossy(&logs().lock().unwrap()).to_string()
}

fn assert_clean(what: &str, text: &str, extra: &[&str]) {
    for f in fakes().iter().chain(extra) {
        assert!(!text.contains(f), "{what} leaked a secret ({f})");
    }
    assert!(!text.contains("AGE-SECRET-KEY"), "{what} leaked the master key");
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value, String) {
    let mut req = Request::builder().method(method).uri(uri).header("x-aperture", "1");
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), raw)
}

fn base_env(state: &Path) -> HashMap<String, String> {
    [
        ("APERTURE_AUTH", "none"),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles"),
        ("APERTURE_STATE_DIR", &state.display().to_string()),
        // These tests save keys from Settings: the #54 opt-in (the env-only default is tested below).
        ("APERTURE_ALLOW_UI_SECRETS", "true"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

#[tokio::test]
async fn full_cycle_never_leaks_and_stores_encrypted() {
    let _g = LOCK.lock().await;
    logs();
    let state = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let file = |name: &str, content: &str| {
        let p = files.path().join(name);
        std::fs::write(&p, content).unwrap();
        p.display().to_string()
    };
    let mut env = base_env(state.path());
    env.insert("APERTURE_ANTHROPIC_API_KEY_FILE".into(), file("anthropic", &format!("{ANTHROPIC}\n")));
    env.insert("APERTURE_SESSION_SECRET_FILE".into(), file("session", &format!("{SESSION}\r\n")));
    env.insert("MQTT_HOST".into(), "mosquitto".into());
    env.insert("MQTT_USERNAME".into(), "teslamate".into());
    env.insert("MQTT_PASSWORD_FILE".into(), file("mqtt", MQTT_PASS));
    env.insert("DATABASE_HOST".into(), "database".into());
    env.insert("DATABASE_PASS".into(), DB_PASS.into());
    env.insert("APERTURE_TESLEMETRY_TOKEN".into(), TESLEMETRY.into());
    let _key = common::with_master_key(&mut env, state.path());
    let cfg = Config::from_lookup(|k| env.get(k).cloned()).unwrap();
    assert_clean("Config Debug", &format!("{cfg:?} {:?} {:?}", cfg.mqtt, cfg.master_key), &[]);
    let st = AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only());
    assert_clean("state Debug", &format!("{:?} {:?} {:?} {:?}", st.cfg, st.secrets, st.ai, st.cfg.ai_keys), &[]);
    let app = build_router(st.clone());

    // _FILE value: configured, source "file", never returned.
    let (s, v, raw) = call(&app, Method::GET, "/api/v1/ai/settings", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(raw.contains("\"source\":\"file\""), "{raw}");
    let mut responses = raw;

    // Save keys from Settings (opt-in): encrypted in secrets.age, never returned (not even last4).
    for (uri, body) in [
        ("/api/v1/integrations/dcfc", json!({"api_key": DCFC})),
        ("/api/v1/insights/fuel", json!({"eia_api_key": EIA})),
        ("/api/v1/integrations/notifications", json!({"url": NOTIFY_TOPIC, "token": NOTIFY_TOKEN})),
        ("/api/v1/ai/settings", json!({"provider": "openai", "api_key": OPENAI})),
    ] {
        let (s, v, raw) = call(&app, Method::PUT, uri, Some(body)).await;
        assert_eq!(s, StatusCode::OK, "{uri}: {v}");
        responses.push_str(&raw);
    }
    for uri in ["/api/v1/integrations/dcfc", "/api/v1/insights/fuel", "/api/v1/integrations/notifications", "/api/v1/ai/settings", "/api/v1/integrations/tesla", "/api/v1/security", "/api/v1/health", "/api/v1/settings"] {
        let (_, _, raw) = call(&app, Method::GET, uri, None).await;
        responses.push_str(&raw);
    }
    assert_clean("API responses", &responses, &[]);
    let (_, sec, _) = call(&app, Method::GET, "/api/v1/security", None).await;
    assert_eq!(sec["encryption"], json!({"at_rest": true, "master_key": "present", "scheme": "age", "plaintext_pending": false, "ion_history": true, "tesla_raw_json": true}));

    let on_disk = std::fs::read(state.path().join("secrets.age")).unwrap();
    assert_clean("secrets.age", &String::from_utf8_lossy(&on_disk), &[]);
    let plain = common::read_secrets(state.path());
    for v in [DCFC, EIA, NOTIFY_TOKEN, OPENAI] {
        assert!(plain.contains(v));
    }
    assert!(!plain.contains(ANTHROPIC), "_FILE values are not copied into secrets.age");
    assert!(!state.path().join("secrets.env").exists());

    // A fresh process with the same key sees the saved keys.
    let mut env2 = base_env(state.path());
    let _key2 = common::with_master_key(&mut env2, state.path());
    let st2 = AppState::new(Config::from_lookup(|k| env2.get(k).cloned()).unwrap(), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    assert_eq!(st2.secrets.get(aperture::secrets_file::DCFC_API_KEY).unwrap().expose_secret(), DCFC);

    assert_clean("logs", &log_text(), &[]);
}

#[tokio::test]
async fn without_master_key_settings_refuse_and_env_works() {
    let _g = LOCK.lock().await;
    logs();
    let state = tempfile::tempdir().unwrap();
    common::write_legacy(state.path(), &format!("APERTURE_DCFC_API_KEY={DCFC}\n"));
    let mut env = base_env(state.path());
    env.insert("APERTURE_MASTER_KEY_FILE".into(), "/nonexistent/aperture-test-master.key".into());
    env.insert("APERTURE_EIA_API_KEY".into(), EIA.into());
    let st = AppState::new(Config::from_lookup(|k| env.get(k).cloned()).unwrap(), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    let app = build_router(st);

    let (_, sec, _) = call(&app, Method::GET, "/api/v1/security", None).await;
    assert_eq!(sec["encryption"]["master_key"], "missing");
    assert_eq!(sec["encryption"]["at_rest"], false);
    assert_eq!(sec["encryption"]["plaintext_pending"], true);
    // The plaintext file is never read without a key.
    let (_, v, _) = call(&app, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!(v["key"]["configured"], false);
    // Env keys work.
    let (_, v, _) = call(&app, Method::GET, "/api/v1/insights/fuel", None).await;
    assert_eq!(v["eia"]["key"]["source"], "env");
    // Saving is refused with a clear code; nothing is written.
    let (s, v, raw) = call(&app, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": "dcfc_test_otherotherother"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("encryption_key_missing")), "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("keygen"));
    assert!(!raw.contains("otherother"));
    let (s, v, _) = call(&app, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "teslemetry", "token": TESLEMETRY}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("encryption_key_missing")), "{v}");
    assert!(!state.path().join("secrets.age").exists());
    assert!(state.path().join("secrets.env").exists(), "left for a later migration");
}

#[tokio::test]
async fn wrong_master_key_does_not_load_or_overwrite() {
    let _g = LOCK.lock().await;
    logs();
    let state = tempfile::tempdir().unwrap();
    let mut env = base_env(state.path());
    let _k = common::with_master_key(&mut env, state.path());
    let st = AppState::new(Config::from_lookup(|k| env.get(k).cloned()).unwrap(), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    st.secrets.set(aperture::secrets_file::DCFC_API_KEY, Some(DCFC)).unwrap();
    let before = std::fs::read(state.path().join("secrets.age")).unwrap();

    let other = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(other.path(), MasterKey::generate().identity_string().expose_secret()).unwrap();
    let mut env2 = base_env(state.path());
    env2.insert("APERTURE_MASTER_KEY_FILE".into(), other.path().display().to_string());
    let st2 = AppState::new(Config::from_lookup(|k| env2.get(k).cloned()).unwrap(), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    assert_eq!(st2.secrets.load_state(), aperture::secrets_file::LoadState::WrongKey);
    let app = build_router(st2);
    let (s, v, _) = call(&app, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": "dcfc_test_otherotherother"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("encryption_key_mismatch")), "{v}");
    assert_eq!(std::fs::read(state.path().join("secrets.age")).unwrap(), before, "never overwritten under another key");
}

/// #54: without APERTURE_ALLOW_UI_SECRETS no API writes a key or a Privacy & Security switch; keys
/// saved by an earlier version keep working read-only; other settings in the same PUTs still save.
#[tokio::test]
async fn env_only_by_default() {
    let _g = LOCK.lock().await;
    logs();
    let state = tempfile::tempdir().unwrap();
    let mut env = base_env(state.path());
    env.remove("APERTURE_ALLOW_UI_SECRETS");
    let _k = common::with_master_key(&mut env, state.path());
    let st = AppState::new(Config::from_lookup(|k| env.get(k).cloned()).unwrap(), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    assert!(!st.cfg.allow_ui_secrets);
    // A key saved in Settings by an earlier version.
    st.secrets.set(aperture::secrets_file::DCFC_API_KEY, Some(DCFC)).unwrap();
    let before = std::fs::read(state.path().join("secrets.age")).unwrap();
    let app = build_router(st);

    let (s, v, _) = call(&app, Method::GET, "/api/v1/settings", None).await;
    assert_eq!((s, &v["ui_secrets"]), (StatusCode::OK, &json!(false)), "{v}");
    let (_, v, _) = call(&app, Method::GET, "/api/v1/security", None).await;
    assert_eq!((&v["ui_secrets"], &v["internet_locked"]), (&json!(false), &json!(false)), "{v}");
    let (_, v, _) = call(&app, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!(
        (&v["key"]["configured"], &v["key"]["source"], &v["key"]["last4"]),
        (&json!(true), &json!("settings"), &Value::Null),
        "the earlier key still works, its last4 is not shown: {v}"
    );

    let mut responses = String::new();
    for (uri, body, var) in [
        ("/api/v1/integrations/dcfc", json!({"api_key": "dcfc_test_otherotherother"}), "APERTURE_DCFC_API_KEY"),
        ("/api/v1/integrations/dcfc", json!({"clear_key": true}), "APERTURE_DCFC_API_KEY"),
        ("/api/v1/insights/fuel", json!({"eia_api_key": EIA}), "APERTURE_EIA_API_KEY"),
        ("/api/v1/integrations/notifications", json!({"url": NOTIFY_TOPIC}), "APERTURE_NOTIFY_URL"),
        ("/api/v1/integrations/notifications", json!({"enabled": true, "token": NOTIFY_TOKEN}), "APERTURE_NOTIFY_TOKEN"),
        ("/api/v1/ai/settings", json!({"api_key": OPENAI}), "APERTURE_ANTHROPIC_API_KEY"),
        ("/api/v1/integrations/tesla", json!({"provider": "teslemetry", "token": TESLEMETRY}), "APERTURE_TESLEMETRY_TOKEN"),
        ("/api/v1/security", json!({"ultra_secure": true}), "APERTURE_ULTRA_SECURE"),
        ("/api/v1/security", json!({"internet_access": false}), "APERTURE_INTERNET_ACCESS"),
    ] {
        let (s, v, raw) = call(&app, Method::PUT, uri, Some(body)).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("env_only")), "{uri}: {v}");
        assert!(v["error"]["message"].as_str().unwrap().contains(var), "{uri}: names {var}: {v}");
        responses.push_str(&raw);
    }
    assert_clean("env_only responses", &responses, &["otherother"]);
    assert_eq!(std::fs::read(state.path().join("secrets.age")).unwrap(), before, "secrets.age untouched");
    let (_, v, _) = call(&app, Method::GET, "/api/v1/integrations/notifications", None).await;
    assert_eq!(v["enabled"], json!(false), "a refused PUT changes nothing: {v}");
    let (_, v, _) = call(&app, Method::GET, "/api/v1/security", None).await;
    assert_eq!((&v["ultra_secure"], &v["internet_access"]), (&json!(false), &json!(true)), "{v}");

    // Settings without a secret field still save.
    let (s, v, _) = call(&app, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"enabled": false, "mode": "suggest"}))).await;
    assert_eq!((s, &v["enabled"], &v["key"]["configured"]), (StatusCode::OK, &json!(false), &json!(true)), "{v}");
}
