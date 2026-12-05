//! Tesla Fleet connection tests: one local axum mock playing MyTeslaMate, Teslemetry and the
//! Tesla Fleet API + token endpoint (reached through the egress guard's loopback test seam),
//! against the throwaway Postgres (see `scripts/test-db.sh`). Skipped unless
//! `TEST_DATABASE_URL` is set. Only obviously fake tokens are used; the VIN is the fixture's
//! all-zero demo VIN.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore};
use axum::{
    Form, Json, Router,
    body::Body,
    extract::{Path as AxPath, Query, State},
    http::{HeaderMap, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());
const VIN: &str = "5YJ3E1EA0XF000000";
const MTM_TOKEN: &str = "test-mtm-token-0000-aaaa";
const TLM_TOKEN: &str = "test-teslemetry-token-0000-bbbb";
const CLIENT_ID: &str = "00000000-0000-0000-0000-000000000000";
const REFRESH_0: &str = "test-refresh-token-0000";
/// Seeded free Tesla Supercharger session (geofence "Supercharger SoMa", cost 0).
const SC_CHARGE: i64 = 2;
/// Seeded drive on 2026-11-12 17:00 UTC (70 samples, 4 s apart).
const DRIVE: i64 = 3;

// ------------------------------------------------------------------ mock

#[derive(Default)]
struct Mock {
    history_calls: AtomicU32,
    refresh_calls: AtomicU32,
    config_calls: AtomicU32,
    /// Refresh tokens Tesla would still accept (single use).
    valid_refresh: StdMutex<Vec<String>>,
    access: StdMutex<Vec<String>>,
    throttle: AtomicBool,
    sc_kwh: StdMutex<f64>,
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get("authorization")?.to_str().ok()?.strip_prefix("Bearer ").map(str::to_string)
}

fn authed(m: &Mock, h: &HeaderMap) -> Result<(), Box<Response>> {
    let Some(t) = bearer(h) else { return Err(Box::new((StatusCode::UNAUTHORIZED, Json(json!({"error": "missing"}))).into_response())) };
    if t == MTM_TOKEN || t == TLM_TOKEN || m.access.lock().unwrap().contains(&t) {
        Ok(())
    } else {
        Err(Box::new((StatusCode::UNAUTHORIZED, Json(json!({"error": "invalid_token"}))).into_response()))
    }
}

async fn vehicles(State(m): State<Arc<Mock>>, h: HeaderMap) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    Json(json!({"response": [{"id": 1, "vin": VIN, "display_name": "Demo"}, {"id": 2, "vin": "5YJ3E1EA0XF00000X"}], "count": 2})).into_response()
}

fn bills(kwh: f64) -> Vec<Value> {
    vec![
        // The Supercharger session: matches seeded charge 2.
        json!({"sessionId": 9001, "vin": VIN, "siteLocationName": "San Francisco, CA - Sample Avenue",
               "chargeStartDateTime": "2026-11-12T09:10:30-08:00", "chargeStopDateTime": "2026-11-12T09:31:00-08:00",
               "country": "USA", "countryCode": "US", "state": "CA", "postalCode": "94103", "billingType": "IMMEDIATE",
               "fees": [{"feeType": "CHARGING", "currencyCode": "USD", "pricingType": "PAYMENT", "uom": "kwh",
                         "rateBase": 0.48, "usageBase": kwh, "totalDue": 19.68},
                        {"feeType": "PARKING", "currencyCode": "USD", "pricingType": "NO_CHARGE", "uom": "min",
                         "rateBase": 0.0, "usageBase": 0, "totalDue": 0.0}],
               "invoices": [{"fileName": "demo.pdf", "contentId": "demo-content", "invoiceType": "IMMEDIATE"}]}),
        // Another car's VIN.
        json!({"sessionId": 9002, "vin": "5YJ3E1EA0XF00000X", "siteLocationName": "Elsewhere",
               "chargeStartDateTime": "2026-11-13T10:00:00Z", "fees": [{"feeType": "CHARGING", "currencyCode": "USD", "uom": "kwh", "usageBase": 10, "totalDue": 5.0}]}),
        // No TeslaMate session at that time.
        json!({"sessionId": 9003, "vin": VIN, "siteLocationName": "Nowhere", "chargeStartDateTime": "2026-11-14T10:00:00Z",
               "chargeStopDateTime": "2026-11-14T10:20:00Z", "fees": [{"feeType": "CHARGING", "currencyCode": "USD", "uom": "kwh", "usageBase": 20, "totalDue": 9.0}]}),
        // An item the parser does not understand (no id): skipped, logged by key names only.
        json!({"vin": VIN, "something": "else"}),
    ]
}

async fn history(State(m): State<Arc<Mock>>, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    if m.throttle.swap(false, Ordering::SeqCst) {
        return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "120")], Json(json!({"error": "rate"}))).into_response();
    }
    m.history_calls.fetch_add(1, Ordering::SeqCst);
    for k in ["vin", "startTime", "endTime", "pageNo", "pageSize", "sortBy", "sortOrder"] {
        if !q.contains_key(k) {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": format!("missing {k}")}))).into_response();
        }
    }
    if q["vin"] != VIN {
        return Json(json!({"response": {"data": [], "totalResults": 0, "hasMoreData": false}})).into_response();
    }
    let all = bills(*m.sc_kwh.lock().unwrap());
    // Two pages of two items.
    let page: usize = q["pageNo"].parse().unwrap_or(1);
    let items: Vec<Value> = all.iter().skip((page - 1) * 2).take(2).cloned().collect();
    Json(json!({"response": {"data": items, "totalResults": all.len(), "hasMoreData": page * 2 < all.len()}})).into_response()
}

async fn token(State(m): State<Arc<Mock>>, Form(f): Form<HashMap<String, String>>) -> Response {
    m.refresh_calls.fetch_add(1, Ordering::SeqCst);
    if f.get("grant_type").map(String::as_str) != Some("refresh_token") || f.get("client_id").map(String::as_str) != Some(CLIENT_ID) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_request"}))).into_response();
    }
    let rt = f.get("refresh_token").cloned().unwrap_or_default();
    let mut valid = m.valid_refresh.lock().unwrap();
    let Some(pos) = valid.iter().position(|t| *t == rt) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "login_required"}))).into_response();
    };
    valid.remove(pos); // single use
    let n = m.refresh_calls.load(Ordering::SeqCst);
    let new_rt = format!("test-refresh-token-{n:04}");
    let at = format!("test-access-token-{n:04}");
    valid.push(new_rt.clone());
    m.access.lock().unwrap().push(at.clone());
    Json(json!({"access_token": at, "refresh_token": new_rt, "expires_in": 28800, "token_type": "Bearer"})).into_response()
}

async fn config(State(m): State<Arc<Mock>>, h: HeaderMap, AxPath(vin): AxPath<String>, Json(b): Json<Value>) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    m.config_calls.fetch_add(1, Ordering::SeqCst);
    assert_eq!(vin, VIN);
    assert_eq!(b["fields"]["SelfDrivingMilesSinceReset"]["minimum_delta"], 1);
    Json(json!({"response": {"updated_vehicles": 1}})).into_response()
}

async fn record(State(m): State<Arc<Mock>>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    assert_eq!(b["fields"]["SelfDrivingMilesSinceReset"]["interval_seconds"], 60);
    Json(json!({"response": {"fields": b["fields"], "not_streamed": [], "trips": false}})).into_response()
}

async fn telemetry_history(State(m): State<Arc<Mock>>, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    assert_eq!(q.get("fields").map(String::as_str), Some("SelfDrivingMilesSinceReset;MilesSinceReset"));
    if q.get("cursor").is_some_and(|c| c == "3") {
        return Json(json!({"response": [], "next_cursor": 3})).into_response();
    }
    let rec = |at: &str, f: &str, v: f64| json!({"recorded_at": at, "data": {f: {"value": v, "createdAt": at}}});
    Json(json!({"response": [
        rec("2026-11-12T16:00:00Z", "SelfDrivingMilesSinceReset", 100.0),
        rec("2026-11-12T16:00:00Z", "MilesSinceReset", 5000.0),
        rec("2026-11-12T17:02:00Z", "SelfDrivingMilesSinceReset", 101.0),
        rec("2026-11-12T17:04:00Z", "SelfDrivingMilesSinceReset", 102.0),
        rec("2026-11-12T17:05:00Z", "MilesSinceReset", 5003.0),
    ], "next_cursor": 3}))
    .into_response()
}

async fn sse(State(m): State<Arc<Mock>>, h: HeaderMap, AxPath(vin): AxPath<String>) -> Response {
    if let Err(r) = authed(&m, &h) {
        return *r;
    }
    assert_eq!(vin, VIN);
    let body = "event: state\ndata: {\"createdAt\":\"2026-11-20T18:00:00Z\",\"vin\":\"5YJ3E1EA0XF000000\",\"state\":\"online\"}\n\n\
                event: data\ndata: {\"createdAt\":\"2026-11-20T18:03:00Z\",\"vin\":\"5YJ3E1EA0XF000000\",\"cursor\":11,\"data\":{\"SelfDrivingMilesSinceReset\":103}}\n\n\
                : keepalive\n\n\
                event: data\ndata: {\"createdAt\":\"2026-11-20T18:06:00Z\",\"vin\":\"5YJ3E1EA0XF000000\",\"cursor\":12,\"data\":{\"SelfDrivingMilesSinceReset\":104,\"MilesSinceReset\":5010}}\n\n";
    ([("content-type", "text/event-stream")], body).into_response()
}

async fn start_mock() -> (String, Arc<Mock>) {
    aperture::egress::testing::allow_loopback();
    let m = Arc::new(Mock::default());
    *m.valid_refresh.lock().unwrap() = vec![REFRESH_0.to_string()];
    let app = Router::new()
        .route("/api/1/vehicles", get(vehicles))
        .route("/api/1/dx/charging/history", get(history))
        .route("/oauth2/v3/token", post(token))
        .route("/api/config/{vin}", patch(config))
        .route("/api/config/{vin}/record", patch(record))
        .route("/api/1/vehicles/{vin}/telemetry/history", get(telemetry_history))
        .route("/sse/{vin}", get(sse))
        .with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), m)
}

// ------------------------------------------------------------------ app

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn state(pool: &PgPool, dir: &Path, base: &str, env: &[(&str, &str)]) -> AppState {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    m.insert("APERTURE_STATE_DIR".into(), dir.display().to_string());
    let _key = common::with_master_key(&mut m, dir);
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let own = common::app_db(pool).await;
    let kv = KvStore::init(Some(own.clone()), false).await;
    AppState::with_app_db(cfg, Some(pool.clone()), Some(own), Arc::new(LiveHub::new()), kv).with_fleet_test_base_urls(base, base)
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
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), raw)
}

async fn reset(pool: &PgPool) {
    let own = common::app_db(pool).await;
    for q in [
        "DELETE FROM aperture.tesla_charging_sessions",
        "DELETE FROM aperture.fsd_samples",
        "DELETE FROM aperture.cost_sources WHERE charge_id = 2",
        "DELETE FROM aperture.settings WHERE key IN ('fleet', 'fleet_sync', 'fleet_calls', 'fleet_fsd_cursor:1', 'insights', 'currency')",
    ] {
        let _ = sqlx::query(q).execute(own.pg()).await;
    }
    sqlx::query("UPDATE charging_processes SET cost = 0 WHERE id = $1").bind(SC_CHARGE as i32).execute(pool).await.unwrap();
}

async fn sc_kwh(pool: &PgPool) -> f64 {
    sqlx::query_scalar("SELECT charge_energy_used::float8 FROM charging_processes WHERE id = $1").bind(SC_CHARGE as i32).fetch_one(pool).await.unwrap()
}

async fn sync_and_wait(app: &Router, body: Option<Value>) -> Value {
    let (s, v, _) = call(app, Method::POST, "/api/v1/integrations/tesla/sync", body).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    for _ in 0..150 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (_, st, _) = call(app, Method::GET, "/api/v1/integrations/tesla/status", None).await;
        if !st["running"].as_bool().unwrap() && !st["last_sync"].is_null() && (st["fsd"]["available"] == false || !st["fsd"]["history_synced_at"].is_null() || !st["fsd"]["last_error"].is_null()) {
            return st;
        }
    }
    let (_, st, _) = call(app, Method::GET, "/api/v1/integrations/tesla/status", None).await;
    panic!("sync did not finish: {st}");
}

async fn charge(app: &Router) -> Value {
    call(app, Method::GET, &format!("/api/v1/charges/{SC_CHARGE}"), None).await.1
}

// ------------------------------------------------------------------ tests

#[tokio::test]
async fn settings_tokens_and_no_leaks() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, _m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    let a = build_router(state(&pool, dir.path(), &base, &[]).await);

    let (s, v, _) = call(&a, Method::GET, "/api/v1/integrations/tesla", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["provider"], "none");
    assert_eq!(v["token"]["configured"], false);
    assert_eq!(v["providers"].as_array().unwrap().len(), 6);
    assert_eq!(v["providers"][1]["host"], "api.myteslamate.com");
    assert_eq!(v["providers"][2]["fsd_miles"], true);
    assert_eq!(v["internet_access"], true);
    // A token needs a provider; test needs a configuration.
    let (s, v, _) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"token": TLM_TOKEN}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, v, _) = call(&a, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("tesla_not_configured")));
    // Bad values.
    for bad in [json!({"provider": "owner_api"}), json!({"daily_call_cap": 1}), json!({"token": "bad token"}), json!({"nope": 1})] {
        let (s, _, raw) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(bad.clone())).await;
        assert!(s.is_client_error(), "{bad}");
        assert!(!raw.contains("bad token"), "an invalid token is never echoed");
    }

    // Save a Teslemetry token: only last4 comes back, the file is 0600, nothing leaks.
    let (s, v, raw) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "teslemetry", "token": TLM_TOKEN}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["token"]["configured"], true);
    assert_eq!(v["token"]["source"], "settings");
    assert!(v["token"]["last4"].is_null(), "last4 is never returned (#54)");
    assert!(!raw.contains(TLM_TOKEN));
    let file = dir.path().join("secrets.age");
    assert_eq!(common::read_secrets(dir.path()), format!("APERTURE_TESLEMETRY_TOKEN={TLM_TOKEN}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let (s, v, raw) = call(&a, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["vehicles"].as_u64(), v["matched_cars"].as_u64()), (Some(2), Some(1)));
    assert!(!raw.contains(TLM_TOKEN) && !raw.contains(VIN), "test result never echoes tokens or VINs");
    for path in ["/api/v1/integrations/tesla", "/api/v1/integrations/tesla/status", "/api/v1/health"] {
        let (_, _, raw) = call(&a, Method::GET, path, None).await;
        assert!(!raw.contains(TLM_TOKEN), "{path} leaked the token");
    }
    let (_, h, _) = call(&a, Method::GET, "/api/v1/health", None).await;
    assert!(h["egress"]["external"].as_array().unwrap().iter().any(|x| x == "api.teslemetry.com"), "{h}");

    // A wrong token: the error never contains it.
    // (A plaintext secrets.env dropped in later is migrated at startup and wins.)
    std::thread::sleep(std::time::Duration::from_millis(20));
    common::write_legacy(dir.path(), "APERTURE_TESLEMETRY_TOKEN=test-wrong-token-0000\n");
    let a2 = build_router(state(&pool, dir.path(), &base, &[]).await);
    let (s, v, raw) = call(&a2, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("tesla_invalid_token")), "{v}");
    assert!(!raw.contains("test-wrong-token-0000"));

    // Env wins and is read-only from Settings.
    let a3 = build_router(state(&pool, dir.path(), &base, &[("APERTURE_TESLEMETRY_TOKEN", TLM_TOKEN)]).await);
    let (_, v, _) = call(&a3, Method::GET, "/api/v1/integrations/tesla", None).await;
    assert_eq!(v["token"]["source"], "env");
    let (s, v, _) = call(&a3, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"clear_token": true}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("key_set_via_env")));

    // Clearing removes the line.
    let (s, _, _) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"clear_token": true}))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!file.exists());
    reset(&pool).await;
}

#[tokio::test]
async fn myteslamate_import_matching_and_precedence() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    *m.sc_kwh.lock().unwrap() = sc_kwh(&pool).await;
    let dir = tempfile::tempdir().unwrap();
    let a = build_router(state(&pool, dir.path(), &base, &[]).await);
    let (s, v, _) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "myteslamate", "token": MTM_TOKEN, "backfill_from": "2026-10-01"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");

    let st = sync_and_wait(&a, None).await;
    assert_eq!(st["last_error"], Value::Null, "{st}");
    assert_eq!(st["last_result"]["fetched"], 3, "{st}");
    assert_eq!(st["last_result"]["applied"], 1, "{st}");
    assert_eq!(st["sessions"]["total"], 3);
    assert_eq!(st["backfill_done"], true);
    assert_eq!(m.history_calls.load(Ordering::SeqCst), 2, "two pages");
    assert!(st["calls_today"].as_u64().unwrap() >= 2);
    let c = charge(&a).await;
    assert_eq!(c["cost"], 19.68, "{c}");
    assert_eq!(c["cost_source"], "tesla");
    assert_eq!(c["tesla_bill"]["status"], "applied");
    assert_eq!(c["tesla_bill"]["site_name"], "San Francisco, CA - Sample Avenue");
    assert_eq!(c["tesla_bill"]["currency"], "USD");

    let (_, l, raw) = call(&a, Method::GET, "/api/v1/integrations/tesla/sessions", None).await;
    assert!(!raw.contains(VIN), "VINs are never returned");
    let by_id: HashMap<String, Value> = l["items"].as_array().unwrap().iter().map(|x| (x["id"].as_str().unwrap().to_string(), x.clone())).collect();
    assert_eq!(by_id["9001"]["charge_id"], SC_CHARGE);
    assert_eq!(by_id["9001"]["has_invoice"], true);
    assert!(by_id["9001"]["score"].as_f64().unwrap() > 0.8);
    assert_eq!(by_id["9002"]["status"], "no_car");
    assert_eq!(by_id["9003"]["status"], "unmatched");
    let raw_db: Value = sqlx::query_scalar("SELECT raw FROM aperture.tesla_charging_sessions WHERE id = '9001'").fetch_one(own.pg()).await.unwrap();
    // Stored encrypted (v1 envelope); decrypts to the raw JSON without the VIN.
    assert!(raw_db.as_str().is_some_and(|v| v.starts_with("v1:")), "raw JSON is encrypted at rest");
    assert!(!raw_db.to_string().contains("siteLocationName"));
    let raw_db = common::master_key(dir.path()).fields().open_json(aperture::fleet::store::RAW_AAD, &raw_db).unwrap();
    assert!(raw_db.get("vin").is_none() && raw_db.get("fees").is_some(), "raw JSON kept without the VIN");

    // Re-sync is idempotent; DCFC Tracker never prices this session.
    let st = sync_and_wait(&a, None).await;
    assert_eq!((st["last_result"]["new"].as_u64(), st["sessions"]["applied"].as_u64()), (Some(0), Some(1)), "{st}");
    let dcfc: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.price_suggestions WHERE charge_id = 2").fetch_one(own.pg()).await.unwrap_or(0);
    assert_eq!(dcfc, 0);

    // A manual cost wins…
    let (s, _, _) = call(&a, Method::PATCH, &format!("/api/v1/charges/{SC_CHARGE}"), Some(json!({"cost": 25.0}))).await;
    assert_eq!(s, StatusCode::OK);
    sqlx::query("UPDATE aperture.tesla_charging_sessions SET status = 'unmatched' WHERE id = '9001'").execute(own.pg()).await.unwrap();
    let (s, r, _) = call(&a, Method::POST, "/api/v1/integrations/tesla/rematch", None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let c = charge(&a).await;
    assert_eq!((c["cost"].as_f64(), c["cost_source"].as_str(), c["tesla_bill"]["status"].as_str()), (Some(25.0), Some("manual"), Some("skipped_manual")), "{c}");
    // …unless the user chooses otherwise.
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"overwrite_manual": true}))).await;
    call(&a, Method::POST, "/api/v1/integrations/tesla/rematch", None).await;
    let c = charge(&a).await;
    assert_eq!((c["cost"].as_f64(), c["cost_source"].as_str()), (Some(19.68), Some("tesla")), "{c}");
    let prev: (Option<f64>, Option<String>) = sqlx::query_as("SELECT prev_cost::float8, prev_source FROM aperture.tesla_charging_sessions WHERE id = '9001'")
        .fetch_one(own.pg())
        .await
        .unwrap();
    assert_eq!(prev, (Some(0.0), Some("teslamate".into())), "the first cost it replaced is kept");

    // A geofence recalculation leaves the Tesla cost alone.
    let (s, r, _) = call(&a, Method::POST, "/api/v1/geofences/3/recalculate-costs", Some(json!({"dry_run": false, "only_empty": false}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(charge(&a).await["cost"], 19.68);

    // A 429 stops the run and backs off.
    m.throttle.store(true, Ordering::SeqCst);
    let st = sync_and_wait(&a, Some(json!({"backfill": true}))).await;
    assert!(st["last_error"].as_str().unwrap().contains("rate limit"), "{st}");
    assert!(!st["retry_after"].is_null());
    reset(&pool).await;
}

#[tokio::test]
async fn currency_needs_fx_then_converts() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    *m.sc_kwh.lock().unwrap() = sc_kwh(&pool).await;
    let dir = tempfile::tempdir().unwrap();
    let a = build_router(state(&pool, dir.path(), &base, &[]).await);
    // App currency EUR, ECB off: the USD bill can't be applied.
    let (s, _, _) = call(&a, Method::PUT, "/api/v1/settings", Some(json!({"currency": "EUR"}))).await;
    assert_eq!(s, StatusCode::OK);
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "myteslamate", "token": MTM_TOKEN, "backfill_from": "2026-10-01"}))).await;
    sync_and_wait(&a, None).await;
    let c = charge(&a).await;
    assert_eq!((c["cost"].as_f64(), c["tesla_bill"]["status"].as_str()), (Some(0.0), Some("needs_fx")), "{c}");
    // ECB on with a rate for the session day: converted through USD.
    aperture::fuel::store::ensure_schema(&own).await.unwrap();
    sqlx::query("DELETE FROM aperture.fx_rates").execute(own.pg()).await.unwrap();
    sqlx::query("INSERT INTO aperture.fx_rates (day, currency, per_eur) VALUES ('2026-11-11', 'USD', 1.08)").execute(own.pg()).await.unwrap();
    let (s, _, _) = call(&a, Method::PUT, "/api/v1/insights/settings", Some(json!({"ecb_enabled": true}))).await;
    assert_eq!(s, StatusCode::OK);
    call(&a, Method::POST, "/api/v1/integrations/tesla/rematch", None).await;
    let c = charge(&a).await;
    let want = (19.68 / 1.08 * 100.0_f64).round() / 100.0;
    assert_eq!((c["cost"].as_f64(), c["cost_source"].as_str()), (Some(want), Some("tesla")), "{c}");
    assert_eq!(c["tesla_bill"]["fx"]["from"], "USD");
    assert_eq!(c["tesla_bill"]["fx"]["to"], "EUR");
    assert_eq!(c["tesla_bill"]["fx"]["date"], "2026-11-11");
    sqlx::query("DELETE FROM aperture.fx_rates").execute(own.pg()).await.unwrap();
    reset(&pool).await;
}

#[tokio::test]
async fn tesla_direct_refresh_rotation() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    *m.sc_kwh.lock().unwrap() = sc_kwh(&pool).await;
    let dir = tempfile::tempdir().unwrap();
    let st = state(&pool, dir.path(), &base, &[]).await;
    let a = build_router(st.clone());
    let (s, v, _) = call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "tesla_na", "token": REFRESH_0, "backfill_from": "2026-10-01"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["token"]["last4"].is_null(), "last4 is never returned (#54)");
    // No client id yet.
    let (s, v, _) = call(&a, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!(v["error"]["code"], "tesla_not_configured", "{s} {v}");
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"client_id": CLIENT_ID}))).await;

    let (s, v, raw) = call(&a, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(!raw.contains("test-access-token") && !raw.contains("test-refresh-token"));
    assert_eq!(m.refresh_calls.load(Ordering::SeqCst), 1);
    // The rotated refresh token was saved (atomically, replacing the used one).
    let file = common::read_secrets(dir.path());
    assert_eq!(file, "APERTURE_TESLA_REFRESH_TOKEN=test-refresh-token-0001\n");

    // Concurrent callers after the access token is dropped: one refresh (the mutex), all succeed.
    st.fleet.reset().await;
    let s = aperture::fleet::settings::FleetSettings::load(&st.kv).await;
    let ctx = aperture::fleet::client::Ctx { fleet: &st.fleet, cfg: &st.cfg, secrets: &st.secrets, kv: &st.kv, settings: &s };
    let calls = (0..4).map(|_| ctx.json(Method::GET, "/api/1/vehicles", None));
    for r in futures_util::future::join_all(calls).await {
        assert!(r.is_ok(), "{r:?}");
    }
    assert_eq!(m.refresh_calls.load(Ordering::SeqCst), 2, "one refresh for four concurrent calls");
    assert!(common::read_secrets(dir.path()).contains("test-refresh-token-0002"));

    // A sync with the cached access token: no further refresh; the bill is imported.
    let stt = sync_and_wait(&a, None).await;
    assert_eq!(stt["last_result"]["applied"], 1, "{stt}");
    assert_eq!(m.refresh_calls.load(Ordering::SeqCst), 2);
    // A fresh process (restart) reads the rotated token, not the used one.
    let st2 = state(&pool, dir.path(), &base, &[]).await;
    let a2 = build_router(st2);
    let (s, v, _) = call(&a2, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(m.refresh_calls.load(Ordering::SeqCst), 3);
    reset(&pool).await;
}

#[tokio::test]
async fn teslemetry_fsd_attribution_sse_and_tools() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let own = common::app_db(&pool).await;
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    *m.sc_kwh.lock().unwrap() = sc_kwh(&pool).await;
    let dir = tempfile::tempdir().unwrap();
    let st = state(&pool, dir.path(), &base, &[]).await;
    let a = build_router(st.clone());
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "teslemetry", "token": TLM_TOKEN, "backfill_from": "2026-10-01"}))).await;

    // Before any sample: not available.
    let (s, v, _) = call(&a, Method::GET, &format!("/api/v1/drives/{DRIVE}/fsd"), None).await;
    assert_eq!((s, v["available"].as_bool()), (StatusCode::OK, Some(false)), "{v}");
    let (s, _, _) = call(&a, Method::GET, "/api/v1/drives/999999/fsd", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let stt = sync_and_wait(&a, None).await;
    assert_eq!(stt["fsd"]["available"], true, "{stt}");
    assert_eq!(stt["fsd"]["last_error"], Value::Null, "{stt}");
    assert_eq!(m.config_calls.load(Ordering::SeqCst), 1, "streaming config written once");
    assert_eq!(stt["fsd"]["samples"], 4, "{stt}");

    let (_, d, _) = call(&a, Method::GET, &format!("/api/v1/drives/{DRIVE}/fsd"), None).await;
    assert_eq!(d["available"], true, "{d}");
    assert_eq!(d["increments"], 2);
    assert_eq!(d["fsd_km"], 3.22);
    assert_eq!(d["denominator"], "telemetry");
    assert_eq!(d["driven_km"], 4.83);
    assert_eq!(d["pct"], 66.7);
    let segs = d["segments"].as_array().unwrap();
    assert!(!segs.is_empty(), "{d}");
    assert!(segs.iter().all(|s| s["end_ms"].as_i64() > s["start_ms"].as_i64()));

    let (_, sum, _) = call(&a, Method::GET, "/api/v1/cars/1/insights/fsd", None).await;
    assert_eq!(sum["available"], true, "{sum}");
    assert_eq!(sum["fsd_km"], 3.22);
    assert_eq!(sum["months"][0]["month"], "2026-11-01T00:00:00Z");
    assert_eq!(sum["drives"][0]["drive_id"], 4, "newest first");
    assert_eq!(sum["drives"][1]["drive_id"], DRIVE);
    let (s, _, _) = call(&a, Method::GET, "/api/v1/cars/99/insights/fsd", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Live samples over SSE (one connection), stored with the vehicle time; cursor returned.
    let s = aperture::fleet::settings::FleetSettings::load(&st.kv).await;
    let ctx = aperture::fleet::client::Ctx { fleet: &st.fleet, cfg: &st.cfg, secrets: &st.secrets, kv: &st.kv, settings: &s };
    let got = Arc::new(StdMutex::new(Vec::new()));
    let g2 = got.clone();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let cursor = aperture::fleet::teslemetry::stream_once(&ctx, VIN, None, &stop, |d| {
        let g = g2.clone();
        let own = own.clone();
        async move {
            aperture::fleet::store::insert_samples(&own, 1, &d.readings, "stream").await.unwrap();
            g.lock().unwrap().extend(d.readings);
        }
    })
    .await
    .unwrap();
    assert_eq!(cursor, Some(12));
    assert_eq!(got.lock().unwrap().len(), 3);
    let (_, d4, _) = call(&a, Method::GET, "/api/v1/drives/4/fsd", None).await;
    assert_eq!(d4["fsd_km"], 3.22, "two 1-mile steps during drive 4: {d4}");

    // Ion tools (read-only), always labelled as an approximation.
    let tools = aperture::ai::tools::Registry::build(aperture::ai::tools::RegistryOptions::default());
    let tctx = aperture::ai::tools::ToolCtx {
        st: st.clone(),
        privacy: aperture::ai::privacy::Privacy::coarse(),
        default_car: Some(1),
        origin: aperture::ai::tools::Origin::Chat { conversation_id: "conv_test".into() },
        call_id: None,
        currency: "USD".into(),
    };
    let out = tools.call(&tctx, "get_fsd_summary", json!({"car_id": 1, "period": "2026-11"})).await.unwrap().value;
    assert_eq!(out["available"], true);
    assert!(out["note"].as_str().unwrap().contains("approximation"));
    let out = tools.call(&tctx, "list_tesla_charges", json!({"status": null, "limit": null})).await.unwrap().value;
    assert_eq!(out["connected"], true);
    reset(&pool).await;
}

#[tokio::test]
async fn ultra_secure_blocks_everything() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    let a = build_router(state(&pool, dir.path(), &base, &[]).await);
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "teslemetry", "token": TLM_TOKEN}))).await;

    // Restores internet access even if an assertion below panics, so a failure here can't
    // cascade into the other tests of this binary (they run after it under LOCK).
    struct InternetOff;
    impl Drop for InternetOff {
        fn drop(&mut self) {
            aperture::egress::set_internet_access(true);
        }
    }
    aperture::egress::set_internet_access(false);
    let _restore = InternetOff;
    let (s, v, _) = call(&a, Method::POST, "/api/v1/integrations/tesla/test", None).await;
    let (_, settings, _) = call(&a, Method::GET, "/api/v1/integrations/tesla", None).await;
    let (_, status, _) = call(&a, Method::GET, "/api/v1/integrations/tesla/status", None).await;
    let st = sync_and_wait(&a, None).await;
    let (_, h, _) = call(&a, Method::GET, "/api/v1/health", None).await;
    aperture::egress::set_internet_access(true);

    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("egress_blocked")), "{v}");
    assert_eq!(settings["internet_access"], false);
    assert!(status["blocked"].as_str().unwrap().contains("Ultra Secure"), "{status}");
    assert!(st["last_error"].as_str().unwrap().contains("Ultra Secure"), "{st}");
    assert!(!h["egress"]["external"].as_array().unwrap().iter().any(|x| x == "api.teslemetry.com"));
    assert_eq!(m.history_calls.load(Ordering::SeqCst), 0, "nothing reached the provider");

    // Switching the provider off deselects it in the guard too.
    call(&a, Method::PUT, "/api/v1/integrations/tesla", Some(json!({"provider": "none"}))).await;
    assert_eq!(aperture::egress::selected_fleet_provider(), None);
    reset(&pool).await;
}
