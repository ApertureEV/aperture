//! `APERTURE_INTERNET_ACCESS=off` (#54): internet access for external purposes is forced off for the
//! life of the process and Settings can't turn it back on. Its own test binary, because the lock
//! can't be undone.

use std::{collections::HashMap, sync::Arc};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore, ultra_secure::SecurityState};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(app: &Router, method: Method, body: Option<Value>) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri("/api/v1/security");
    if method != Method::GET {
        b = b.header("x-aperture", "1").header("content-type", "application/json");
    }
    let req = b.body(body.map(|v| Body::from(v.to_string())).unwrap_or_else(Body::empty)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (s, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn internet_env_lock_cannot_be_turned_on() {
    let env: HashMap<String, String> = [
        ("APERTURE_AUTH", "none"),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles"),
        ("APERTURE_INTERNET_ACCESS", "off"),
        // PUT /security must reach the lock check.
        ("APERTURE_ALLOW_UI_SECRETS", "true"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let cfg = Config::from_lookup(|k| env.get(k).cloned()).unwrap();
    assert!(!cfg.internet_access);
    aperture::ultra_secure::lock_internet_off();
    let st = AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only());
    // A stored "internet on" is still overridden at startup; vehicle controls are not affected.
    SecurityState::load_and_apply(&st.kv).await;
    assert!(!aperture::egress::internet_access());
    assert_eq!(aperture::control::runtime_block(), None);
    let app = build_router(st);

    let (s, v) = call(&app, Method::GET, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!((v["internet_locked"].as_bool(), v["locked"].as_bool()), (Some(true), Some(false)), "{v}");
    assert_eq!(v["effective"]["internet"].as_bool(), Some(false), "{v}");

    let (s, v) = call(&app, Method::PUT, Some(json!({"internet_access": true}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("internet_locked")), "{v}");
    // Tightening still works (opt-in); applying any stored state never re-enables the internet.
    let (s, _) = call(&app, Method::PUT, Some(json!({"ultra_secure": true}))).await;
    assert_eq!(s, StatusCode::OK);
    SecurityState::default().apply();
    assert!(!aperture::egress::internet_access());
    assert_eq!(aperture::control::runtime_block(), None, "vehicle controls are not affected");
}
