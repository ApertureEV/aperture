//! Vehicle profile integration tests: offline decode + spec + checks against the throwaway
//! Postgres (see `scripts/test-db.sh`), and the opt-in NHTSA clients against a local axum mock
//! (loopback is only reachable through the egress test seam, debug builds only).
//! Skipped unless `TEST_DATABASE_URL` is set.
//!
//! Only FAKE VINs are used: check digits are computed here and the serial is 000000, which is
//! never assigned to a real car.

mod common;

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use aperture::{
    AppState, build_router,
    config::Config,
    egress::{self, Purpose},
    mqtt::LiveHub,
    settings::KvStore,
    vehicle::{
        nhtsa::{Nhtsa, NhtsaError},
        vin,
    },
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{Method, Request, StatusCode},
    routing,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());
const CAR: i64 = 9;

/// A fake Model 3 Long Range AWD, 2021, Fremont: `5YJ3E1EB` + check digit + `MF000000`.
fn fake_vin() -> String {
    let draft = "5YJ3E1EB0MF000000";
    let cd = vin::compute_check_digit(draft).unwrap();
    let v = format!("5YJ3E1EB{cd}MF000000");
    assert!(vin::check_digit_ok(&v));
    v
}

// ------------------------------------------------------------------ mock

#[derive(Default)]
struct Mock {
    vpic: AtomicU32,
    recalls: AtomicU32,
    /// Every query string the recalls endpoint saw.
    recall_queries: std::sync::Mutex<Vec<HashMap<String, String>>>,
}

async fn vpic(State(m): State<Arc<Mock>>, Path(v): Path<String>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    m.vpic.fetch_add(1, Ordering::SeqCst);
    assert_eq!(q.get("format").map(String::as_str), Some("json"));
    Json(json!({"Count": 1, "SearchCriteria": format!("VIN:{v}"), "Results": [{
        "VIN": v, "Make": "TESLA", "Model": "Model 3", "ModelYear": "2021", "Trim": "Long Range AWD",
        "BodyClass": "Sedan/Saloon", "DriveType": "AWD/All-Wheel Drive", "PlantCity": "FREMONT",
        "PlantCountry": "UNITED STATES (USA)", "ElectrificationLevel": "BEV (Battery Electric Vehicle)",
        "BatteryType": "", "ErrorCode": "0"
    }]}))
}

async fn recalls(State(m): State<Arc<Mock>>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    m.recalls.fetch_add(1, Ordering::SeqCst);
    m.recall_queries.lock().unwrap().push(q);
    Json(json!({"Count": 2, "Message": "Results returned successfully", "results": [
        {"NHTSACampaignNumber": "22V000000", "ReportReceivedDate": "03/02/2022", "Component": "BACK OVER PREVENTION",
         "Summary": "Demo recall summary (fake).", "Consequence": "Demo consequence.", "Remedy": "Demo remedy.",
         "parkIt": false, "parkOutSide": false, "overTheAirUpdate": true},
        {"NHTSACampaignNumber": "23V000001", "ReportReceivedDate": "15/06/2023", "Component": "STEERING",
         "Summary": "Second demo recall (fake).", "parkIt": false, "parkOutSide": false}
    ]}))
}

async fn start_mock() -> (String, String, Arc<Mock>) {
    egress::testing::allow_loopback();
    let m = Arc::new(Mock::default());
    let app = Router::new()
        .route("/api/vehicles/DecodeVinValues/{vin}", routing::get(vpic))
        .route("/recalls/recallsByVehicle", routing::get(recalls))
        .with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}/api"), format!("http://{addr}"), m)
}

// ------------------------------------------------------------------ app

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app(pool: &PgPool, vpic_base: &str, recalls_base: &str) -> Router {
    let state_dir = tempfile::tempdir().unwrap().keep();
    let m: HashMap<String, String> = [
        ("APERTURE_AUTH", "none".to_string()),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles".to_string()),
        ("APERTURE_STATE_DIR", state_dir.display().to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let own = common::app_db(pool).await;
    let kv = KvStore::init(Some(own.clone()), false).await;
    build_router(
        AppState::with_app_db(cfg, Some(pool.clone()), Some(own), Arc::new(LiveHub::new()), kv).with_nhtsa_test_base_urls(vpic_base, recalls_base),
    )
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

async fn get(app: &Router, uri: &str) -> (Value, String) {
    let (s, v, raw) = call(app, Method::GET, uri, None).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {v}");
    (v, raw)
}

/// Fixture car 9 with a fake VIN; NHTSA caches and vehicle settings cleared.
async fn reset(pool: &PgPool) {
    let own = common::app_db(pool).await;
    for q in [
        "DELETE FROM aperture.vehicle_vin_decodes",
        "DELETE FROM aperture.vehicle_recalls",
        "DELETE FROM aperture.settings WHERE key = 'vehicle' OR key LIKE 'vehicle:%'",
    ] {
        let _ = sqlx::query(q).execute(own.pg()).await;
    }
    sqlx::query("DELETE FROM cars WHERE id = $1").bind(CAR as i16).execute(pool).await.unwrap();
    // cars.settings_id is unique in TeslaMate: the extra car gets its own car_settings row.
    sqlx::query("INSERT INTO car_settings (id) VALUES ($1) ON CONFLICT (id) DO NOTHING")
        .bind(CAR)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, vin, name, trim_badging, settings_id, \
         wheel_type, display_priority, marketing_name) \
         VALUES ($1, 9000009, 9000009, '3', 0.15, '2021-04-01 00:00:00', '2021-04-01 00:00:00', $2, 'Demo LR', '74D', $1, \
         'Pinwheel18', 9, 'Long Range')",
    )
    .bind(CAR as i16)
    .bind(fake_vin())
    .execute(pool)
    .await
    .unwrap();
}

async fn cleanup(pool: &PgPool) {
    sqlx::query("DELETE FROM cars WHERE id = $1").bind(CAR as i16).execute(pool).await.unwrap();
    let own = common::app_db(pool).await;
    let _ = sqlx::query("DELETE FROM aperture.settings WHERE key = 'vehicle' OR key LIKE 'vehicle:%'").execute(own.pg()).await;
    egress::set_public_data_enabled(Purpose::NhtsaVpic, false);
    egress::set_public_data_enabled(Purpose::NhtsaRecalls, false);
}

macro_rules! setup {
    () => {{
        let guard = LOCK.lock().await;
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        reset(&pool).await;
        (guard, pool)
    }};
}

// ------------------------------------------------------------------ tests

#[tokio::test]
async fn offline_profile_never_exposes_the_vin() {
    let (_g, pool) = setup!();
    let (vb, rb, mock) = start_mock().await;
    let app = app(&pool, &vb, &rb).await;
    let full = fake_vin();

    let (cars, raw) = get(&app, "/api/v1/cars").await;
    assert!(!raw.contains(&full) && !raw.contains("5YJ3E1EA0XF000000"), "Car.vin is masked");
    let demo = cars.as_array().unwrap().iter().find(|c| c["id"] == CAR).unwrap();
    assert_eq!(demo["vin"], "***********000000");

    let (r, raw) = get(&app, &format!("/api/v1/cars/{CAR}/vehicle")).await;
    assert!(!raw.contains(&full) && !raw.contains("5YJ3E1EB"), "no VIN in the report");
    let p = &r["profile"];
    assert_eq!(p["vin_masked"], "***********000000");
    assert_eq!(p["model_name"], "Model 3");
    assert_eq!(p["model_year"], 2021);
    assert_eq!(p["factory"], "Fremont, California, USA");
    assert_eq!(p["decode"]["check_digit_ok"], true);
    assert_eq!(p["decode"]["drive_unit"]["label"], "Dual motor – standard");
    assert_eq!(p["spec"]["id"], "m3-lr-awd-2021");
    assert_eq!(p["spec"]["confidence"], "approx");
    assert_eq!(p["chemistry"], "nca");
    assert_eq!(p["vehicle_class"], "sedan");
    assert_eq!(p["wheels"]["tyre_front"], "235/45R18");
    assert!(p["nhtsa"].is_null());
    assert_eq!(r["advice"]["daily_limit_pct"], 80);
    assert_eq!(r["settings"], json!({"nhtsa_vin_decode": false, "nhtsa_recalls": false}));
    assert!(r["nhtsa_error"].is_null());
    // Warranty from the earliest TeslaMate data (the car row: 2021-04-01).
    assert_eq!(r["warranty"]["delivery_source"], "teslamate");
    assert_eq!(r["warranty"]["delivery_date"], "2021-04-01");
    assert_eq!(r["warranty"]["battery"]["ends_on"], "2029-04-01");
    assert_eq!(r["warranty"]["battery"]["km"], 193121.0);
    assert_eq!(r["battery"]["nominal_capacity_kwh"], 77.0);

    // The seeded demo car (VIN year X = outside Tesla's range) has no spec: estimate fallback.
    let (b, _) = get(&app, "/api/v1/cars/1/insights/battery").await;
    assert_eq!(b["basis"], "estimate");
    assert!(b["nominal_capacity_kwh"].is_null());
    let (r1, _) = get(&app, "/api/v1/cars/1/vehicle").await;
    assert!(r1["profile"]["spec"].is_null());
    assert!(r1["warranty"].is_null());
    assert_eq!(r1["profile"]["decode"]["check_digit_ok"], false);

    // Off by default: no NHTSA traffic, recalls disabled.
    let (rec, _) = get(&app, &format!("/api/v1/cars/{CAR}/vehicle/recalls")).await;
    assert_eq!(rec["enabled"], false);
    assert_eq!(rec["items"], json!([]));
    assert_eq!(rec["model"], "Model 3");
    assert_eq!(mock.vpic.load(Ordering::SeqCst) + mock.recalls.load(Ordering::SeqCst), 0);

    // Delivery override.
    let (s, _, _) = call(&app, Method::PUT, &format!("/api/v1/cars/{CAR}/vehicle"), Some(json!({"delivery_date": "2021-02-30"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = call(&app, Method::PUT, &format!("/api/v1/cars/{CAR}/vehicle"), Some(json!({"vin": "x"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, r, _) = call(&app, Method::PUT, &format!("/api/v1/cars/{CAR}/vehicle"), Some(json!({"delivery_date": "2021-03-15"}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["delivery_override"], "2021-03-15");
    assert_eq!(r["warranty"]["delivery_source"], "override");
    assert_eq!(r["warranty"]["drive_unit"]["ends_on"], "2029-03-15");
    let (_, r, _) = call(&app, Method::PUT, &format!("/api/v1/cars/{CAR}/vehicle"), Some(json!({"delivery_date": null}))).await;
    assert_eq!(r["warranty"]["delivery_source"], "teslamate");
    let (s, _, _) = call(&app, Method::GET, "/api/v1/cars/999/vehicle", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The service function used by other features.
    let prof = aperture::vehicle::profile(&pool, Some(&common::app_db(&pool).await), CAR).await.unwrap().unwrap();
    assert_eq!(prof.vehicle_class, Some("sedan"));
    assert_eq!(prof.nominal_capacity_kwh(), Some(77.0));
    assert!(aperture::vehicle::profile(&pool, None, 999).await.unwrap().is_none());
    cleanup(&pool).await;
}

#[tokio::test]
async fn nhtsa_clients_are_blocked_until_enabled() {
    let (_g, pool) = setup!();
    let (vb, rb, mock) = start_mock().await;
    egress::set_public_data_enabled(Purpose::NhtsaVpic, false);
    egress::set_public_data_enabled(Purpose::NhtsaRecalls, false);
    let n = Nhtsa::new(&vb, &rb);
    assert_eq!(n.decode_vin(&fake_vin()).await.unwrap_err(), NhtsaError::Blocked);
    assert_eq!(n.recalls("Model 3", 2021).await.unwrap_err(), NhtsaError::Blocked);
    // Enabling one purpose does not open the other.
    egress::set_public_data_enabled(Purpose::NhtsaRecalls, true);
    assert_eq!(n.decode_vin(&fake_vin()).await.unwrap_err(), NhtsaError::Blocked);
    assert_eq!(n.recalls("Model 3", 2021).await.unwrap().len(), 2);
    egress::set_public_data_enabled(Purpose::NhtsaRecalls, false);
    assert_eq!(mock.vpic.load(Ordering::SeqCst), 0);
    assert_eq!(mock.recalls.load(Ordering::SeqCst), 1);
    // The production hosts are fixed: a client for a purpose can't reach another host.
    egress::set_public_data_enabled(Purpose::NhtsaVpic, true);
    let c = egress::external(Purpose::NhtsaVpic).unwrap();
    assert!(c.get("https://api.nhtsa.gov/recalls/recallsByVehicle").is_err());
    egress::set_public_data_enabled(Purpose::NhtsaVpic, false);
    assert!(egress::external(Purpose::NhtsaVpic).is_err(), "off again → blocked");
    assert!(c.get("https://vpic.nhtsa.dot.gov/api/").is_err(), "existing clients stop sending too");
    cleanup(&pool).await;
}

#[tokio::test]
async fn nhtsa_decode_and_recalls_via_settings() {
    let (_g, pool) = setup!();
    let (vb, rb, mock) = start_mock().await;
    let app = app(&pool, &vb, &rb).await;
    let full = fake_vin();

    let (s, v, _) = call(&app, Method::PUT, "/api/v1/vehicle/settings", Some(json!({"nhtsa_vin_decode": true, "nhtsa_recalls": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v, json!({"nhtsa_vin_decode": true, "nhtsa_recalls": true}));
    let (h, _) = get(&app, "/api/v1/health").await;
    let ext: Vec<&str> = h["egress"]["external"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(ext.contains(&"vpic.nhtsa.dot.gov") && ext.contains(&"api.nhtsa.gov"), "{ext:?}");

    let (r, raw) = get(&app, &format!("/api/v1/cars/{CAR}/vehicle")).await;
    assert!(!raw.contains(&full), "the NHTSA echo of the VIN is not returned");
    assert_eq!(mock.vpic.load(Ordering::SeqCst), 1);
    let n = &r["profile"]["nhtsa"];
    assert_eq!(n["model"], "Model 3");
    assert_eq!(n["drive_type"], "AWD/All-Wheel Drive");
    let checks = n["cross_check"].as_array().unwrap();
    assert!(checks.iter().all(|c| c["agree"] == true), "{checks:?}");
    assert!(r["nhtsa_error"].is_null());
    // Cached permanently, keyed by a hash: the VIN itself is not stored.
    get(&app, &format!("/api/v1/cars/{CAR}/vehicle")).await;
    assert_eq!(mock.vpic.load(Ordering::SeqCst), 1);
    let stored: String = sqlx::query_scalar("SELECT vin_sha256 || data::text FROM aperture.vehicle_vin_decodes").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert!(!stored.contains(&full) && !stored.contains("000000"));

    let (rec, _) = get(&app, &format!("/api/v1/cars/{CAR}/vehicle/recalls")).await;
    assert_eq!(rec["enabled"], true);
    assert_eq!(rec["items"].as_array().unwrap().len(), 2);
    assert_eq!(rec["items"][0]["campaign"], "23V000001", "newest first");
    assert_eq!(rec["items"][0]["report_date"], "2023-06-15");
    assert_eq!(rec["items"][1]["ota"], true);
    assert!(rec["error"].is_null());
    get(&app, &format!("/api/v1/cars/{CAR}/vehicle/recalls")).await;
    assert_eq!(mock.recalls.load(Ordering::SeqCst), 1, "cached for 24 h");
    // Recalls send make, model and year only.
    let q = mock.recall_queries.lock().unwrap().clone();
    assert_eq!(q.len(), 1);
    let mut keys: Vec<&String> = q[0].keys().collect();
    keys.sort();
    assert_eq!(keys, ["make", "model", "modelYear"]);
    assert_eq!(q[0]["make"], "TESLA");
    assert_eq!(q[0]["model"], "Model 3");
    assert_eq!(q[0]["modelYear"], "2021");

    // A stale cache is refreshed.
    sqlx::query("UPDATE aperture.vehicle_recalls SET fetched_at = now() - interval '25 hours'").execute(common::app_db(&pool).await.pg()).await.unwrap();
    get(&app, &format!("/api/v1/cars/{CAR}/vehicle/recalls")).await;
    assert_eq!(mock.recalls.load(Ordering::SeqCst), 2);

    // Switching off blocks immediately; the cached decode stays local.
    let (_, v, _) = call(&app, Method::PUT, "/api/v1/vehicle/settings", Some(json!({"nhtsa_recalls": false, "nhtsa_vin_decode": false}))).await;
    assert_eq!(v["nhtsa_recalls"], false);
    assert!(egress::external(Purpose::NhtsaVpic).is_err());
    assert!(egress::external(Purpose::NhtsaRecalls).is_err());
    let (rec, _) = get(&app, &format!("/api/v1/cars/{CAR}/vehicle/recalls")).await;
    assert_eq!(rec["enabled"], false);
    assert_eq!(mock.recalls.load(Ordering::SeqCst), 2);
    let (s, _, _) = call(&app, Method::PUT, "/api/v1/vehicle/settings", Some(json!({"nhtsa": true}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Enabled but the decode fails (cache cleared, mock unreachable): the error is short and VIN-free.
    sqlx::query("DELETE FROM aperture.vehicle_vin_decodes").execute(common::app_db(&pool).await.pg()).await.unwrap();
    let dead = app_dead(&pool).await;
    call(&dead, Method::PUT, "/api/v1/vehicle/settings", Some(json!({"nhtsa_vin_decode": true}))).await;
    let (r, raw) = get(&dead, &format!("/api/v1/cars/{CAR}/vehicle")).await;
    let err = r["nhtsa_error"].as_str().unwrap();
    assert!(err.starts_with("could not reach NHTSA"), "{err}");
    assert!(!raw.contains(&full) && !err.contains("http"));
    assert!(r["profile"]["nhtsa"].is_null());
    cleanup(&pool).await;
}

/// An app whose NHTSA endpoints point at a closed loopback port.
async fn app_dead(pool: &PgPool) -> Router {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    app(pool, &format!("http://{addr}/api"), &format!("http://{addr}")).await
}
