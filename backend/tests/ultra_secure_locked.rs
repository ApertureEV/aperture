//! `APERTURE_ULTRA_SECURE=on`: Ultra Secure Mode is locked for the life of the process and
//! Settings can't loosen it. Its own test binary, because the lock can't be undone.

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
async fn env_lock_cannot_be_turned_off() {
    let env: HashMap<String, String> = [
        ("APERTURE_AUTH", "none"),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles"),
        ("APERTURE_ULTRA_SECURE", "on"),
        // PUT /security must reach the lock check (#54 opt-in).
        ("APERTURE_ALLOW_UI_SECRETS", "true"),
        ("APERTURE_CAR_CONTROL", "on"),
        ("TESLAMATEAPI_URL", "http://127.0.0.1:9"),
        ("TESLAMATEAPI_TOKEN", "<API_TOKEN>"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let cfg = Config::from_lookup(|k| env.get(k).cloned()).unwrap();
    // SAFETY: the only test in this binary; nothing else touches the environment concurrently.
    unsafe { std::env::set_var("APERTURE_ULTRA_SECURE", "on") };
    assert!(aperture::egress::init_ultra_secure_from_env());
    let st = AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only());
    // A stored "everything on" is still overridden at startup.
    SecurityState::load_and_apply(&st.kv).await;
    assert!(!aperture::egress::internet_access());
    assert_eq!(aperture::control::runtime_block(), Some(aperture::control::RuntimeBlock::UltraSecure));
    let app = build_router(st);

    let (s, v) = call(&app, Method::GET, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!((v["locked"].as_bool(), v["ultra_secure"].as_bool()), (Some(true), Some(true)), "{v}");
    assert_eq!((v["effective"]["internet"].as_bool(), v["effective"]["vehicle_controls"].as_bool()), (Some(false), Some(false)));
    assert_eq!((v["car_control"].as_str(), v["car_control_reason"].as_str()), (Some("disabled"), Some("Ultra Secure Mode")));

    for body in [json!({"ultra_secure": false, "confirm": true}), json!({"internet_access": true}), json!({"vehicle_controls": true})] {
        let (s, v) = call(&app, Method::PUT, Some(body.clone())).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("ultra_secure_locked")), "{body}: {v}");
    }
    // Neither the egress switch nor the stored defaults can re-enable anything.
    assert!(!aperture::egress::set_internet_access(true));
    SecurityState::default().apply();
    assert!(!aperture::egress::internet_access());
    assert!(aperture::control::check_runtime().is_err());
}
