//! DCFC Tracker integration tests: a local axum mock of the DCFC API (stations,
//! detail, `/usage`, 429 + Retry-After, 401) against the throwaway Postgres
//! (see `scripts/test-db.sh`). Skipped unless `TEST_DATABASE_URL` is set.
//! No real key is used anywhere: the mock accepts only `dcfc_test_xxxxxxxxxxxx`.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path as AxPath, Query, State},
    http::{HeaderMap, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());
const KEY: &str = "dcfc_test_xxxxxxxxxxxx";
const WRONG_KEY: &str = "dcfc_test_wrongwrongwrong";
/// Seeded DC session without a cost (tests/fixtures/seed.sql).
const CHARGE: i64 = 5;

// ------------------------------------------------------------------ mock

#[derive(Default)]
struct Mock {
    stations_calls: AtomicU32,
    detail_calls: AtomicU32,
    served_429: AtomicU32,
    /// Serve one 429 (Retry-After: 1) on the next /stations call.
    throttle_once: AtomicBool,
}

fn authed(h: &HeaderMap) -> Result<(), Box<Response>> {
    match h.get("authorization").and_then(|v| v.to_str().ok()) {
        Some(v) if v == format!("Bearer {KEY}") => Ok(()),
        Some(_) => Err(Box::new((StatusCode::UNAUTHORIZED, Json(json!({"error": {"code": "invalid_api_key", "message": "This API key is invalid or has been revoked."}}))).into_response())),
        None => Err(Box::new((StatusCode::UNAUTHORIZED, Json(json!({"error": {"code": "missing_api_key", "message": "missing"}}))).into_response())),
    }
}

fn quota_headers(remaining: u32) -> [(&'static str, String); 3] {
    [("x-ratelimit-limit", "3000".into()), ("x-ratelimit-remaining", remaining.to_string()), ("x-ratelimit-reset", "1796000000".into())]
}

fn station(id: &str, name: &str, network: &str, lat: f64, lng: f64, kw: f64) -> Value {
    json!({"id": id, "name": name, "network": network, "networkName": network, "lat": lat, "lng": lng,
           "connectorTypes": ["CCS"], "maxPowerKw": kw, "pricePerKwh": 0.64, "priceRate": "public",
           "url": format!("https://dcfctracker.com/stations/{id}")})
}

fn all_stations() -> Vec<Value> {
    vec![
        station("1001", "Demo Fast Plaza", "Electrify America", 37.77040, -122.38700, 350.0), // ~33 m
        station("1002", "Demo Garage", "EVgo", 37.77100, -122.38700, 100.0),                  // ~100 m
        station("1003", "Far Away Demo", "Electrify America", 37.77500, -122.38700, 350.0),   // ~545 m
    ]
}

async fn usage(headers: HeaderMap) -> Response {
    if let Err(r) = authed(&headers) {
        return *r;
    }
    Json(json!({"plan": "pro", "limit": 3000, "used": 42, "remaining": 2958, "resetsAt": "2026-12-01T00:00:00.000Z"})).into_response()
}

async fn stations(State(m): State<Arc<Mock>>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Err(r) = authed(&headers) {
        return *r;
    }
    if let Some(k) = q.keys().find(|k| !["south", "west", "north", "east", "limit", "page"].contains(&k.as_str())) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": {"code": "invalid_parameter", "message": format!("Unknown parameter: {k}.")}}))).into_response();
    }
    let f = |k: &str| q.get(k).and_then(|v| v.parse::<f64>().ok());
    let (Some(s), Some(w), Some(n), Some(e)) = (f("south"), f("west"), f("north"), f("east")) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": {"code": "invalid_parameter", "message": "bbox"}}))).into_response();
    };
    if m.throttle_once.swap(false, Ordering::SeqCst) {
        m.served_429.fetch_add(1, Ordering::SeqCst);
        return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "1")], Json(json!({"error": {"code": "rate_limited", "message": "busy"}}))).into_response();
    }
    let n_calls = m.stations_calls.fetch_add(1, Ordering::SeqCst);
    let data: Vec<Value> = all_stations()
        .into_iter()
        .filter(|st| {
            let (la, lo) = (st["lat"].as_f64().unwrap(), st["lng"].as_f64().unwrap());
            la >= s && la <= n && lo >= w && lo <= e
        })
        .collect();
    let total = data.len();
    (quota_headers(2900 - n_calls), Json(json!({"data": data, "pagination": {"page": 1, "limit": 100, "total": total, "hasMore": false}}))).into_response()
}

async fn detail(State(m): State<Arc<Mock>>, headers: HeaderMap, AxPath(id): AxPath<String>) -> Response {
    if let Err(r) = authed(&headers) {
        return *r;
    }
    m.detail_calls.fetch_add(1, Ordering::SeqCst);
    let Some(st) = all_stations().into_iter().find(|s| s["id"] == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({"error": {"code": "not_found", "message": "no such station"}}))).into_response();
    };
    (
        quota_headers(2800),
        Json(json!({
            "station": st,
            "timeZone": "America/Los_Angeles",
            "site": null,
            "pricing": {"unit": "kWh", "note": "demo", "tracks": [
                {"type": "public", "label": "Public", "flatRate": 0.64, "schedule": [{"from": "16:00", "to": "21:00", "rate": 0.72}]}
            ]},
            "priceHistory": [
                {"pricePerKwh": 0.48, "pricePerMin": null, "sessionFee": null, "capturedAt": "2026-09-01T00:00:00Z", "source": "demo", "sourceType": "network", "rate": "public", "connectorType": null},
                {"pricePerKwh": 0.56, "pricePerMin": null, "sessionFee": 1.0, "capturedAt": "2026-11-01T00:00:00Z", "source": "demo", "sourceType": "network", "rate": "public", "connectorType": "CCS"},
                {"pricePerKwh": 0.30, "pricePerMin": null, "sessionFee": null, "capturedAt": "2026-11-02T00:00:00Z", "source": "demo", "sourceType": "network", "rate": "public", "connectorType": "CHAdeMO"},
                {"pricePerKwh": 0.70, "pricePerMin": null, "sessionFee": null, "capturedAt": "2026-11-20T00:00:00Z", "source": "demo", "sourceType": "network", "rate": "public", "connectorType": "CCS"}
            ],
            "statusHistory": [],
            "hardwareHistory": null
        })),
    )
        .into_response()
}

async fn start_mock() -> (String, Arc<Mock>) {
    // The mock is plain http on loopback; let egress clients reach it (debug builds only).
    aperture::egress::testing::allow_loopback();
    let m = Arc::new(Mock::default());
    let app = Router::new()
        .route("/api/v1/usage", get(usage))
        .route("/api/v1/stations", get(stations))
        .route("/api/v1/stations/{id}", get(detail))
        .with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}/api/v1"), m)
}

// ------------------------------------------------------------------ app

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app(pool: &PgPool, state_dir: &Path, base: &str, env: &[(&str, &str)]) -> Router {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    m.insert("APERTURE_STATE_DIR".into(), state_dir.display().to_string());
    let _key = common::with_master_key(&mut m, state_dir);
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let own = common::app_db(pool).await;
    let kv = KvStore::init(Some(own.clone()), false).await;
    build_router(AppState::with_app_db(cfg, Some(pool.clone()), Some(own), Arc::new(LiveHub::new()), kv).with_dcfc_base_url(base))
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value, String) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let req = match body {
        Some(v) => b.header("content-type", "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, v, raw)
}

async fn reset(pool: &PgPool) {
    let own = common::app_db(pool).await;
    for q in [
        "DELETE FROM aperture.price_suggestions",
        "DELETE FROM aperture.dcfc_attempts",
        "DELETE FROM aperture.dcfc_searches",
        "DELETE FROM aperture.dcfc_stations",
        "DELETE FROM aperture.cost_sources",
        "DELETE FROM aperture.settings WHERE key IN ('dcfc', 'currency', 'insights')",
        "DELETE FROM aperture.fx_rates",
    ] {
        let _ = sqlx::query(q).execute(own.pg()).await;
    }
    sqlx::query("UPDATE charging_processes SET cost = NULL WHERE id = $1").bind(CHARGE as i32).execute(pool).await.unwrap();
}

async fn cost_of(pool: &PgPool) -> Option<f64> {
    sqlx::query_scalar("SELECT cost::float8 FROM charging_processes WHERE id = $1").bind(CHARGE as i32).fetch_one(pool).await.unwrap()
}

/// Expected cost from the CCS snapshot of 2026-11-01: 0.56 × max(used, added) + 1.00.
async fn expected_cost(pool: &PgPool) -> f64 {
    let (a, u): (f64, f64) = sqlx::query_as(
        "SELECT charge_energy_added::float8, charge_energy_used::float8 FROM charging_processes WHERE id = $1",
    )
    .bind(CHARGE as i32)
    .fetch_one(pool)
    .await
    .unwrap();
    ((0.56 * a.max(u) + 1.0) * 100.0).round() / 100.0
}

async fn sync_and_wait(app: &Router) -> Value {
    let (s, v, _) = call(app, Method::POST, "/api/v1/integrations/dcfc/sync", None).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (_, st, _) = call(app, Method::GET, "/api/v1/integrations/dcfc/status", None).await;
        if !st["running"].as_bool().unwrap() && !st["last_sync"].is_null() {
            return st;
        }
    }
    panic!("sync did not finish");
}

/// A legacy plaintext key: the next `app()` migrates it into `secrets.age`.
fn write_key(dir: &Path, key: &str) {
    common::write_legacy(dir, &format!("APERTURE_DCFC_API_KEY={key}\n"));
}

// ------------------------------------------------------------------ tests

#[tokio::test]
async fn key_handling() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, _m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    let a = app(&pool, dir.path(), &base, &[]).await;

    let (s, v, _) = call(&a, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["key"]["configured"], false);
    assert_eq!(v["key"]["source"], Value::Null);
    assert_eq!(v["key"]["writable"], true);
    assert_eq!(v["enabled"], false);
    assert_eq!(v["mode"], "suggest");
    let (s, v, _) = call(&a, Method::POST, "/api/v1/integrations/dcfc/test", None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("dcfc_not_configured")));

    // CSRF header required
    let req = Request::put("/api/v1/integrations/dcfc").header("content-type", "application/json")
        .body(Body::from(json!({"api_key": KEY}).to_string())).unwrap();
    assert_eq!(a.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // invalid keys never reach the file
    for bad in ["other_prefix_notakey1", "dcfc_test_x\nEVIL=1", "dcfc_test_x y z w"] {
        let (s, v, _) = call(&a, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": bad}))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    }
    assert!(!dir.path().join("secrets.age").exists());
    let (s, _, _) = call(&a, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": KEY, "clear_key": true}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // save: write-only, never echoed
    let (s, v, raw) = call(&a, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": KEY}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(!raw.contains(KEY), "key must never be returned");
    assert_eq!(v["key"], json!({"configured": true, "source": "settings", "last4": null, "writable": true, "state_dir": dir.path().display().to_string()}));
    assert_eq!(v["enabled"], true, "first key enables the integration");
    let file = dir.path().join("secrets.age");
    assert!(!String::from_utf8_lossy(&std::fs::read(&file).unwrap()).contains(KEY), "encrypted at rest");
    assert_eq!(common::read_secrets(dir.path()), format!("APERTURE_DCFC_API_KEY={KEY}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // not stored in the database
    let in_db: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.settings WHERE value::text LIKE '%dcfc_test%'").fetch_one(own.pg()).await.unwrap();
    assert_eq!(in_db, 0);

    // a fresh app loads it at startup
    let a2 = app(&pool, dir.path(), &base, &[]).await;
    let (_, v, raw) = call(&a2, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!(v["key"]["configured"], true);
    assert!(!raw.contains(KEY));

    // test via /usage
    let (s, v, raw) = call(&a2, Method::POST, "/api/v1/integrations/dcfc/test", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["plan"], "pro");
    assert_eq!(v["remaining"], 2958);
    assert!(!raw.contains(KEY));
    let (_, st, _) = call(&a2, Method::GET, "/api/v1/integrations/dcfc/status", None).await;
    assert_eq!(st["quota"]["remaining"], 2958);
    assert_eq!(st["configured"], true);

    // settings toggles
    let (s, v, _) = call(&a2, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"mode": "auto", "use_member_rate": true}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!((v["mode"].as_str(), v["effective_mode"].as_str(), v["use_member_rate"].as_bool()), (Some("auto"), Some("auto"), Some(true)));
    let (s, _, _) = call(&a2, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"mode": "sometimes"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    call(&a2, Method::PUT, "/api/v1/settings", Some(json!({"currency": "EUR"}))).await;
    let (_, v, _) = call(&a2, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((v["effective_mode"].as_str(), v["auto_available"].as_bool()), (Some("suggest"), Some(false)));

    // clear removes the file
    let (s, v, _) = call(&a2, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"clear_key": true}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["key"]["configured"], false);
    assert!(!file.exists());

    // env beats the file; env keys are read-only in the UI
    write_key(dir.path(), KEY);
    let env_app = app(&pool, dir.path(), &base, &[("APERTURE_DCFC_API_KEY", WRONG_KEY)]).await;
    let (_, v, raw) = call(&env_app, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((v["key"]["source"].as_str(), v["key"]["last4"].as_str()), (Some("env"), None));
    assert!(!raw.contains(WRONG_KEY));
    let (s, v, _) = call(&env_app, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": KEY}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("key_set_via_env")));
    // the env key is wrong → 401 from DCFC → 400 dcfc_invalid_key, no key in the message
    let (s, v, raw) = call(&env_app, Method::POST, "/api/v1/integrations/dcfc/test", None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("dcfc_invalid_key")));
    assert!(!raw.contains(WRONG_KEY));

    // unwritable state dir → 409 state_not_writable
    let ro = app(&pool, Path::new("/nonexistent-aperture-state"), &base, &[]).await;
    let (_, v, _) = call(&ro, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!(v["key"]["writable"], false);
    let (s, v, _) = call(&ro, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"api_key": KEY}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("state_not_writable")));
    assert!(v["error"]["message"].as_str().unwrap().contains("APERTURE_DCFC_API_KEY"));

    reset(&pool).await;
}

#[tokio::test]
async fn suggest_accept_reject_undo() {
    let Some(pool) = pool().await else { return };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    write_key(dir.path(), KEY);
    let a = app(&pool, dir.path(), &base, &[]).await;
    m.throttle_once.store(true, Ordering::SeqCst);

    let st = sync_and_wait(&a).await;
    assert_eq!(st["last_error"], Value::Null, "{st}");
    assert_eq!(st["last_result"]["processed"], 1, "only the uncosted DC session without a priced geofence: {st}");
    assert_eq!(st["last_result"]["suggested"], 1);
    assert_eq!(st["pending"], 1);
    assert_eq!(st["quota"]["remaining"], 2800);
    assert_eq!(m.served_429.load(Ordering::SeqCst), 1, "429 + Retry-After was honoured and retried");
    assert_eq!(m.stations_calls.load(Ordering::SeqCst), 1);
    assert_eq!(m.detail_calls.load(Ordering::SeqCst), 1, "best-ranked station only");
    assert_eq!(cost_of(&pool).await, None, "suggest mode never writes");

    let expected = expected_cost(&pool).await;
    let (s, sg, _) = call(&a, Method::GET, &format!("/api/v1/charges/{CHARGE}/price-suggestion"), None).await;
    assert_eq!(s, StatusCode::OK, "{sg}");
    assert_eq!(sg["station_id"], "1001");
    assert_eq!(sg["station_name"], "Demo Fast Plaza");
    assert_eq!(sg["network"], "Electrify America");
    assert_eq!(sg["station_url"], "https://dcfctracker.com/stations/1001");
    let d = sg["distance_m"].as_f64().unwrap();
    assert!((25.0..45.0).contains(&d), "{d}");
    assert_eq!((sg["unit"].as_str(), sg["rate"].as_f64(), sg["session_fee"].as_f64()), (Some("kWh"), Some(0.56), Some(1.0)));
    assert_eq!(sg["cost"].as_f64(), Some(expected));
    assert_eq!(sg["price_basis"], "history");
    assert_eq!(sg["price_captured_at"], "2026-11-01T00:00:00Z");
    assert_eq!(sg["status"], "pending");
    assert_eq!(sg["currency"], "USD");
    let (s, _, _) = call(&a, Method::GET, "/api/v1/charges/1/price-suggestion", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // list + detail carry the brief suggestion
    let (_, list, _) = call(&a, Method::GET, "/api/v1/cars/1/charges?kind=dc", None).await;
    let c = list["items"].as_array().unwrap().iter().find(|c| c["id"] == CHARGE).unwrap().clone();
    assert!(c["cost"].is_null() && c["cost_source"].is_null());
    assert_eq!(c["price_suggestion"], json!({"cost": expected, "rate": 0.56, "unit": "kWh", "station_name": "Demo Fast Plaza", "network": "Electrify America", "status": "pending", "converted": null}));

    // a second sync uses no requests (nothing new; caches)
    sync_and_wait(&a).await;
    assert_eq!(m.stations_calls.load(Ordering::SeqCst) + m.detail_calls.load(Ordering::SeqCst), 2);

    // accept → cost written, source dcfc
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/accept"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "accepted");
    assert_eq!(cost_of(&pool).await, Some(expected));
    let (_, c, _) = call(&a, Method::GET, &format!("/api/v1/charges/{CHARGE}"), None).await;
    assert_eq!((c["cost_source"].as_str(), c["price_suggestion"]["status"].as_str()), (Some("dcfc"), Some("accepted")));
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/reject"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("invalid_status")));

    // undo → NULL again
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/undo"), None).await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("undone")));
    assert_eq!(cost_of(&pool).await, None);

    // reject, then accept anyway
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/reject"), None).await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("rejected")));
    assert_eq!(cost_of(&pool).await, None);
    let (s, _, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/accept"), None).await;
    assert_eq!(s, StatusCode::OK);

    // undo refuses when the cost was changed since
    let (s, c, _) = call(&a, Method::PATCH, &format!("/api/v1/charges/{CHARGE}"), Some(json!({"cost": 12.5}))).await;
    assert_eq!((s, c["cost_source"].as_str()), (StatusCode::OK, Some("manual")));
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/undo"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("cost_changed")));
    assert_eq!(cost_of(&pool).await, Some(12.5));

    // accept refuses to overwrite an existing cost
    sqlx::query("UPDATE aperture.price_suggestions SET status = 'pending'").execute(own.pg()).await.unwrap();
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/accept"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("cost_already_set")));
    assert_eq!(cost_of(&pool).await, Some(12.5));

    reset(&pool).await;
}

#[tokio::test]
async fn auto_mode_and_errors() {
    let Some(pool) = pool().await else { return };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();

    // 401: the run stops, nothing is stored, the key is not in the error
    write_key(dir.path(), WRONG_KEY);
    let a = app(&pool, dir.path(), &base, &[]).await;
    let st = sync_and_wait(&a).await;
    assert!(st["last_error"].as_str().unwrap().contains("rejected the API key"), "{st}");
    assert!(!st.to_string().contains(WRONG_KEY));
    assert_eq!(st["pending"], 0);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.dcfc_attempts").fetch_one(own.pg()).await.unwrap();
    assert_eq!(n, 0, "auth errors are not counted as attempts");

    // auto mode (USD): the cost is written, marked auto, and can be undone
    write_key(dir.path(), KEY);
    let a = app(&pool, dir.path(), &base, &[]).await;
    let (s, _, _) = call(&a, Method::PUT, "/api/v1/integrations/dcfc", Some(json!({"enabled": true, "mode": "auto"}))).await;
    assert_eq!(s, StatusCode::OK);
    let st = sync_and_wait(&a).await;
    assert_eq!(st["last_result"]["auto_applied"], 1, "{st}");
    let expected = expected_cost(&pool).await;
    assert_eq!(cost_of(&pool).await, Some(expected));
    let (_, c, _) = call(&a, Method::GET, &format!("/api/v1/charges/{CHARGE}"), None).await;
    assert_eq!((c["cost_source"].as_str(), c["price_suggestion"]["status"].as_str()), (Some("dcfc"), Some("auto")));
    let (s, v, _) = call(&a, Method::POST, &format!("/api/v1/charges/{CHARGE}/price-suggestion/undo"), None).await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("undone")));
    assert_eq!(cost_of(&pool).await, None);
    assert!(m.detail_calls.load(Ordering::SeqCst) >= 1);

    // non-USD currency: auto falls back to suggest
    sqlx::query("DELETE FROM aperture.price_suggestions").execute(own.pg()).await.unwrap();
    sqlx::query("DELETE FROM aperture.dcfc_attempts").execute(own.pg()).await.unwrap();
    call(&a, Method::PUT, "/api/v1/settings", Some(json!({"currency": "EUR"}))).await;
    let st = sync_and_wait(&a).await;
    assert_eq!((st["last_result"]["suggested"].as_u64(), st["last_result"]["auto_applied"].as_u64()), (Some(1), Some(0)), "{st}");
    assert_eq!(cost_of(&pool).await, None);
    assert_eq!(m.stations_calls.load(Ordering::SeqCst), 1, "search cache reused");
    let (_, d, _) = call(&a, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((d["auto_available"].as_bool(), d["effective_mode"].as_str()), (Some(false), Some("suggest")));

    // non-USD currency with ECB conversion on: auto applies the cost converted at the session day's rate
    aperture::fuel::store::ensure_schema(&own).await.unwrap();
    sqlx::query(
        "INSERT INTO aperture.fx_rates (day, currency, per_eur) \
         SELECT d::date, 'USD', 1.25 FROM generate_series('2020-01-01'::date, '2027-12-31'::date, '1 day') d \
         ON CONFLICT DO NOTHING",
    )
    .execute(own.pg())
    .await
    .unwrap();
    let (s, v, _) = call(&a, Method::PUT, "/api/v1/insights/settings", Some(json!({"ecb_enabled": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, d, _) = call(&a, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((d["auto_available"].as_bool(), d["effective_mode"].as_str(), d["fx_enabled"].as_bool()), (Some(true), Some("auto"), Some(true)));
    sqlx::query("DELETE FROM aperture.price_suggestions").execute(own.pg()).await.unwrap();
    sqlx::query("DELETE FROM aperture.dcfc_attempts").execute(own.pg()).await.unwrap();
    let st = sync_and_wait(&a).await;
    assert_eq!(st["last_result"]["auto_applied"], 1, "{st}");
    let eur = ((expected * 0.8) * 100.0).round() / 100.0;
    assert_eq!(cost_of(&pool).await, Some(eur));
    let (_, sg, _) = call(&a, Method::GET, &format!("/api/v1/charges/{CHARGE}/price-suggestion"), None).await;
    assert_eq!(sg["cost"].as_f64(), Some(expected), "the USD price is kept");
    assert_eq!(sg["applied_cost"].as_f64(), Some(eur));
    assert_eq!(sg["converted"]["currency"], "EUR");
    assert_eq!(sg["converted"]["cost"].as_f64(), Some(eur));
    assert_eq!(sg["converted"]["rate"].as_f64(), Some(0.8));
    assert_eq!(sg["converted"]["source"], "ecb");
    assert_eq!(sg["converted"]["date"].as_str().map(str::len), Some(10));
    let (_, c, _) = call(&a, Method::GET, &format!("/api/v1/charges/{CHARGE}"), None).await;
    assert_eq!(c["cost_source"], "dcfc", "{c}");
    assert_eq!(c["price_suggestion"]["converted"]["cost"].as_f64(), Some(eur));

    reset(&pool).await;
}
