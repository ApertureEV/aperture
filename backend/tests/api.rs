//! Integration tests against a throwaway Postgres seeded with
//! `tests/fixtures/{schema,seed}.sql` (see `scripts/test-db.sh`).
//! Skipped unless `TEST_DATABASE_URL` is set. Aperture's own tables go to
//! `TEST_APP_DATABASE_URL` (separate database); `TEST_DB_LAYOUT=legacy` keeps them in the
//! TeslaMate database (the legacy layout), and CI runs this file in both layouts.

mod common;

use std::{collections::HashMap, sync::Arc};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app_with(pool: PgPool, env: &[(&str, &str)]) -> Router {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.entry("APERTURE_AUTH".into()).or_insert("none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let app = common::app_db(&pool).await;
    let kv = KvStore::init(Some(app.clone()), false).await;
    build_router(AppState::with_app_db(cfg, Some(pool), Some(app), Arc::new(LiveHub::new()), kv))
}

macro_rules! setup {
    () => {{
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let guard = LOCK.lock().await;
        (app_with(pool.clone(), &[]).await, pool, guard)
    }};
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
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
    let v = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
    (status, v)
}

async fn get(app: &Router, uri: &str) -> Value {
    let (s, v) = call(app, Method::GET, uri, None).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {v}");
    v
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

fn assert_keys(v: &Value, expected: &[&str]) {
    let mut e: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
    e.sort();
    assert_eq!(keys(v), e, "{v}");
}

const PLACE: &[&str] = &["address", "geofence_id", "geofence_name", "latitude", "longitude"];
const DRIVE: &[&str] = &[
    "id", "car_id", "start_date", "end_date", "duration_min", "start", "end", "distance_km", "speed_max", "power_max",
    "power_min", "start_battery_level", "end_battery_level", "start_range_km", "end_range_km", "energy_kwh",
    "efficiency_wh_km", "outside_temp_avg", "inside_temp_avg", "ascent", "descent",
];
const CHARGE: &[&str] = &[
    "id", "car_id", "start_date", "end_date", "duration_min", "place", "kind", "fast_charger_brand", "energy_added_kwh",
    "energy_used_kwh", "charger_efficiency", "start_battery_level", "end_battery_level", "start_range_km",
    "end_range_km", "power_max_kw", "outside_temp_avg", "cost", "cost_per_kwh", "cost_source", "price_suggestion", "tesla_bill", "network",
];

#[tokio::test]
async fn read_endpoints() {
    let (app, _pool, _g) = setup!();

    let h = get(&app, "/api/v1/health").await;
    assert_eq!(h["db"], true);
    assert_eq!(h["status"], "ok");
    // The fixture's latest migration, or the real one when the teslamate-compat job seeds a
    // schema migrated by the TeslaMate image (it sets TEST_TESLAMATE_SCHEMA_VERSION).
    let schema_version =
        std::env::var("TEST_TESLAMATE_SCHEMA_VERSION").unwrap_or_else(|_| "20261102130000".into());
    assert_eq!(h["teslamate_schema_version"], schema_version.as_str());
    // No DCFC key, no Cloudflare mode: no external egress at all.
    assert_eq!(h["egress"]["external"], json!([]));
    assert_eq!(h["egress"]["internal"], json!([]));
    assert_eq!(h["egress"]["internal_allowed"], true);
    assert_eq!(h["egress"]["tailnet"], false);
    assert_eq!(h["egress"]["ai_provider"], Value::Null);
    assert_eq!(h["egress"]["fingerprint"], aperture::egress::BUILD_FINGERPRINT);

    let cars = get(&app, "/api/v1/cars").await;
    assert_eq!(cars.as_array().unwrap().len(), 1);
    let car = &cars[0];
    assert_keys(car, &[
        "id", "name", "model", "trim_badging", "vin", "efficiency", "exterior_color", "wheel_type",
        "free_supercharging", "battery_capacity_kwh", "source", "nickname", "note", "label",
    ]);
    assert_eq!(car["name"], "Demo");
    assert_eq!(car["free_supercharging"], true);
    let cap = car["battery_capacity_kwh"].as_f64().unwrap();
    assert!((60.0..80.0).contains(&cap), "{cap}");

    let st = get(&app, "/api/v1/cars/1/state").await;
    assert_eq!(st["car_id"], 1);
    assert_eq!(st["state"], "asleep");
    assert_eq!(st["display_name"], "Demo");
    assert!(st["latitude"].is_number());
    assert_eq!(st["version"], "2026.38.6 0000000000ab");
    assert!(st.as_object().unwrap().contains_key("active_route_km_to_arrival"));
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/99/state", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let sum = get(&app, "/api/v1/cars/1/summary").await;
    assert_keys(&sum, &["car_id", "odometer_km", "lifetime", "last_30d", "last_drive", "last_charge"]);
    assert_eq!(sum["lifetime"]["drives"], 4);
    assert_eq!(sum["lifetime"]["charges"], 7);
    assert!(sum["lifetime"]["efficiency_wh_km"].as_f64().unwrap() > 100.0);
    assert_keys(&sum["last_drive"], DRIVE);
    assert_eq!(sum["last_drive"]["id"], 4);

    // pagination
    let p1 = get(&app, "/api/v1/cars/1/drives?limit=3").await;
    assert_eq!(p1["items"].as_array().unwrap().len(), 3);
    assert_keys(&p1["items"][0], DRIVE);
    assert_keys(&p1["items"][0]["start"], PLACE);
    assert_eq!(p1["items"][0]["start"]["geofence_name"], "Supercharger SoMa");
    let cursor = p1["next_cursor"].as_str().unwrap();
    let p2 = get(&app, &format!("/api/v1/cars/1/drives?limit=3&cursor={cursor}")).await;
    assert_eq!(p2["items"].as_array().unwrap().len(), 1);
    assert_eq!(p2["items"][0]["id"], 1);
    assert!(p2["next_cursor"].is_null());
    let f = get(&app, "/api/v1/cars/1/drives?from=2026-11-01T00:00:00Z&to=2026-11-15").await;
    assert_eq!(f["items"].as_array().unwrap().len(), 1);
    let g = get(&app, "/api/v1/cars/1/drives?geofence_id=2").await;
    assert_eq!(g["items"].as_array().unwrap().len(), 2);
    let (s, e) = call(&app, Method::GET, "/api/v1/cars/1/drives?limit=501", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "invalid_request");
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/drives?from=yesterday", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let d = get(&app, "/api/v1/drives/2").await;
    assert_keys(&d, &[DRIVE, &["path"]].concat());
    let path = d["path"].as_array().unwrap();
    assert_eq!(path.len(), 120);
    assert_eq!(path[0].as_array().unwrap().len(), 7);
    assert!(path[0][2].as_i64().unwrap() > 1_700_000_000_000);
    assert!(d["energy_kwh"].as_f64().unwrap() > 0.0);
    assert_eq!(d["start"]["address"], "Ferry Building, San Francisco");
    let (s, _) = call(&app, Method::GET, "/api/v1/drives/999", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let ds = get(&app, "/api/v1/cars/1/drives/stats?bucket=month").await;
    assert_keys(&ds, &["totals", "buckets", "efficiency_by_temp", "efficiency_by_speed"]);
    assert_eq!(ds["totals"]["drives"], 4);
    assert_eq!(ds["buckets"].as_array().unwrap().len(), 2);
    assert_eq!(ds["buckets"][0]["start"], "2026-10-01T00:00:00Z");
    assert!(!ds["efficiency_by_temp"].as_array().unwrap().is_empty());
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/drives/stats?bucket=hour", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let ch = get(&app, "/api/v1/cars/1/charges").await;
    let items = ch["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    assert_keys(&items[0], CHARGE);
    let dc = get(&app, "/api/v1/cars/1/charges?kind=dc").await;
    assert_eq!(dc["items"].as_array().unwrap().len(), 3);
    let sc = dc["items"].as_array().unwrap().iter().find(|c| c["fast_charger_brand"] == "Tesla").unwrap();
    assert_eq!(sc["cost"], 0.0);
    assert_eq!(sc["kind"], "dc");
    assert_eq!(sc["cost_source"], "teslamate", "free Supercharging");
    let home = get(&app, "/api/v1/cars/1/charges?geofence_id=1").await;
    assert_eq!(home["items"][0]["kind"], "ac");
    assert_eq!(home["items"][0]["cost"], 9.85);
    assert_eq!(home["items"][0]["cost_source"], "geofence");
    assert!(home["items"][0]["price_suggestion"].is_null());
    let eff = home["items"][0]["charger_efficiency"].as_f64().unwrap();
    assert!((0.9..0.95).contains(&eff), "{eff}");

    let cd = get(&app, "/api/v1/charges/1").await;
    assert_keys(&cd, &[CHARGE, &["samples", "cost_breakdown"]].concat());
    assert!(cd["cost_breakdown"].is_null(), "no schedule on Home");
    assert_eq!(cd["samples"].as_array().unwrap().len(), 180);
    assert_eq!(cd["samples"][0].as_array().unwrap().len(), 6);

    let cs = get(&app, "/api/v1/cars/1/charges/stats?bucket=month").await;
    assert_keys(&cs, &["totals", "buckets", "by_location", "soc_start_histogram", "soc_end_histogram"]);
    assert_eq!(cs["totals"]["sessions"], 7);
    assert!(cs["totals"]["free_kwh"].as_f64().unwrap() > 30.0);
    assert!(cs["totals"]["ac_kwh"].as_f64().unwrap() > 30.0);
    assert!(cs["totals"]["dc_kwh"].as_f64().unwrap() > 60.0);
    assert_eq!(cs["totals"]["cost"], 26.9);
    assert_eq!(cs["by_location"].as_array().unwrap().len(), 6);

    let gf = get(&app, "/api/v1/geofences").await;
    let gf = gf.as_array().unwrap();
    assert_eq!(gf.len(), 5);
    assert_keys(&gf[0], &[
        "id", "name", "latitude", "longitude", "radius", "billing_type", "cost_per_unit", "session_fee",
        "inserted_at", "updated_at", "stats", "tariff", "origin",
    ]);
    assert!(gf[0]["tariff"].is_null());
    assert!(gf.iter().all(|g| g["origin"] == "teslamate"), "TeslaMate mode: every geofence is TeslaMate's");
    let home = gf.iter().find(|g| g["name"] == "Home").unwrap();
    assert_eq!(home["stats"]["charges"], 1);
    assert_eq!(home["stats"]["drives_start"], 2);
    assert_eq!(home["stats"]["drives_end"], 1);
    assert_eq!(home["cost_per_unit"], 0.3);
    assert_eq!(home["inserted_at"], "2026-01-01T00:00:00Z");

    let hm = get(&app, "/api/v1/cars/1/heatmap?resolution=9").await;
    assert_keys(&hm, &["resolution", "metric", "cells", "max_kwh", "max_wh_per_km", "drives", "bounds"]);
    assert_eq!(hm["resolution"], 9);
    assert_eq!(hm["metric"], "energy");
    assert_eq!(hm["drives"], 4);
    let cells = hm["cells"].as_array().unwrap();
    assert!(cells.len() > 10);
    assert_keys(&cells[0], &["h3", "kwh", "regen_kwh", "km", "wh_per_km", "samples"]);
    let regen: f64 = cells.iter().map(|c| c["regen_kwh"].as_f64().unwrap()).sum();
    assert!(regen > 0.0);
    let samples: u64 = cells.iter().map(|c| c["samples"].as_u64().unwrap()).sum();
    // 440 drive positions in 4 drives → 436 pairs, minus one 90 s gap
    assert_eq!(samples, 435);
    let b = hm["bounds"].as_array().unwrap();
    assert!(b[0].as_f64().unwrap() < -122.4 && b[1].as_f64().unwrap() > 37.7);
    let sel = get(&app, "/api/v1/cars/1/heatmap?drive_ids=1,2&resolution=7&metric=efficiency").await;
    assert_eq!(sel["drives"], 2);
    assert_eq!(sel["metric"], "efficiency");
    let none = get(&app, "/api/v1/cars/1/heatmap?drive_ids=999").await;
    assert!(none["bounds"].is_null());
    assert_eq!(none["cells"].as_array().unwrap().len(), 0);
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/heatmap?resolution=12", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/heatmap?drive_ids=1,x", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let mc = get(&app, "/api/v1/map/config").await;
    assert_eq!(mc, json!({"pmtiles_url": null, "attribution": null}));

    let me = get(&app, "/api/v1/auth/me").await;
    assert_eq!(me, json!({"user": null, "auth_mode": "none", "logout_url": null}));
}

#[tokio::test]
async fn csrf_and_headers() {
    let (app, _pool, _g) = setup!();
    let req = Request::builder().method("POST").uri("/api/v1/geofences/impact").header("content-type", "application/json")
        .body(Body::from("{}")).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let resp = app.clone().oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap()).await.unwrap();
    let h = resp.headers();
    assert!(h["content-security-policy"].to_str().unwrap().starts_with("default-src 'self'"));
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["referrer-policy"], "no-referrer");
    assert_eq!(h["cache-control"], "no-store");
    // SPA fallback
    let resp = app.clone().oneshot(Request::get("/drives/12").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
    let (s, v) = call(&app, Method::GET, "/api/v1/nope", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], "not_found");
    let (s, _) = call(&app, Method::GET, "/tiles/..%2Fsecret.pmtiles", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tailscale_auth() {
    let Some(pool) = pool().await else { return };
    let _g = LOCK.lock().await;
    let app = app_with(pool, &[("APERTURE_AUTH", "tailscale"), ("APERTURE_ALLOWED_USERS", "demo@example.com")]).await;
    let (s, v) = call(&app, Method::GET, "/api/v1/cars", None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error"]["code"], "unauthorized");
    let ok = Request::get("/api/v1/cars").header("Tailscale-User-Login", "demo@example.com").body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(ok).await.unwrap().status(), StatusCode::OK);
    let bad = Request::get("/api/v1/cars").header("Tailscale-User-Login", "other@example.com").body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(bad).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let me = Request::get("/api/v1/auth/me").header("Tailscale-User-Login", "demo@example.com").body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(me).await.unwrap();
    let v: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v, json!({"user": "demo@example.com", "auth_mode": "tailscale", "logout_url": null}));
    // health stays public
    let (s, _) = call(&app, Method::GET, "/api/v1/health", None).await;
    assert_eq!(s, StatusCode::OK);
}

async fn scalar(pool: &PgPool, sql: &'static str) -> Option<i32> {
    sqlx::query_scalar::<_, Option<i32>>(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn geofence_lifecycle() {
    let (app, pool, _g) = setup!();
    let park = json!({
        "name": "Park", "latitude": 37.7694, "longitude": -122.4862, "radius": 100,
        "billing_type": "per_kwh", "cost_per_unit": null, "session_fee": null
    });

    let (s, imp) = call(&app, Method::POST, "/api/v1/geofences/impact", Some(park.clone())).await;
    assert_eq!(s, StatusCode::OK);
    assert_keys(&imp, &["charges_matched", "drives_start_matched", "drives_end_matched", "overlaps", "charges_cost_recalculable"]);
    assert_eq!(imp["drives_end_matched"], 1);
    assert_eq!(imp["overlaps"], json!([]));
    assert_eq!(scalar(&pool, "SELECT end_geofence_id FROM drives WHERE id = 4").await, None, "impact must not write");

    // overlap with Home
    let near_home = json!({"name": "X", "latitude": 37.7795, "longitude": -122.4195, "radius": 50,
        "billing_type": "per_kwh", "cost_per_unit": null, "session_fee": null});
    let (_, imp) = call(&app, Method::POST, "/api/v1/geofences/impact", Some(near_home)).await;
    assert_eq!(imp["overlaps"][0]["name"], "Home");
    assert_eq!(imp["charges_matched"], 1);
    assert_eq!(imp["charges_cost_recalculable"], 0, "home charge already belongs to Home");

    // create: assigns drive 4's unassigned end
    let (s, a) = call(&app, Method::POST, "/api/v1/geofences", Some(park.clone())).await;
    assert!(s.is_success(), "{a}");
    let a_id = a["id"].as_i64().unwrap();
    assert_eq!(a["stats"]["drives_end"], 1);
    assert_eq!(scalar(&pool, "SELECT end_geofence_id FROM drives WHERE id = 4").await, Some(a_id as i32));

    // second fence at the same spot: drive already assigned, stays with A
    let (_, b) = call(&app, Method::POST, "/api/v1/geofences", Some(json!({
        "name": "Park big", "latitude": 37.7694, "longitude": -122.4862, "radius": 300,
        "billing_type": "per_minute", "cost_per_unit": 0.1, "session_fee": 0.5
    }))).await;
    let b_id = b["id"].as_i64().unwrap();
    assert_eq!(b["stats"]["drives_end"], 0);
    assert_eq!(b["billing_type"], "per_minute");

    // move A away: the drive moves to B (nearest other containing fence)
    let mut moved = park.clone();
    moved["latitude"] = json!(37.70);
    let (s, a2) = call(&app, Method::PUT, &format!("/api/v1/geofences/{a_id}"), Some(moved)).await;
    assert_eq!(s, StatusCode::OK, "{a2}");
    assert_eq!(a2["stats"]["drives_end"], 0);
    assert_eq!(scalar(&pool, "SELECT end_geofence_id FROM drives WHERE id = 4").await, Some(b_id as i32));

    // move A back: drive is assigned (to B), so A does not take it
    let (_, a3) = call(&app, Method::PUT, &format!("/api/v1/geofences/{a_id}"), Some(park.clone())).await;
    assert_eq!(a3["stats"]["drives_end"], 0);

    // delete B: drive is reassigned to A
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/geofences/{b_id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(scalar(&pool, "SELECT end_geofence_id FROM drives WHERE id = 4").await, Some(a_id as i32));

    // delete A: nothing contains the drive any more
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/geofences/{a_id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(scalar(&pool, "SELECT end_geofence_id FROM drives WHERE id = 4").await, None);
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/geofences/{a_id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // validation
    let (s, v) = call(&app, Method::POST, "/api/v1/geofences", Some(json!({"name": "", "latitude": 0, "longitude": 0,
        "radius": 10, "billing_type": "per_kwh", "cost_per_unit": null, "session_fee": null}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = call(&app, Method::POST, "/api/v1/geofences", Some(json!({"name": "x"}))).await;
    assert!(s.is_client_error());
    assert_eq!(get(&app, "/api/v1/geofences").await.as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn costs() {
    let (app, pool, _g) = setup!();
    let cost3 = || async { sqlx::query_scalar::<_, Option<f64>>("SELECT cost::float8 FROM charging_processes WHERE id = 3").fetch_one(&pool).await.unwrap() };

    // per_minute fence: 1.00 + 0.26 × 29 min = 8.54
    let (s, r) = call(&app, Method::POST, "/api/v1/geofences/4/recalculate-costs", Some(json!({"dry_run": true, "only_empty": true}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_keys(&r, &["dry_run", "mode", "charges_updated", "skipped_manual", "total_cost_before", "total_cost_after", "sample"]);
    assert_eq!(r["dry_run"], true);
    assert_eq!(r["mode"], "flat");
    assert_eq!(r["charges_updated"], 1);
    assert_eq!(r["skipped_manual"], 0);
    assert_eq!(r["total_cost_before"], Value::Null);
    assert_eq!(r["total_cost_after"], 8.54);
    assert_eq!(r["sample"][0], json!({"charge_id": 3, "start_date": "2026-11-18T12:00:00Z", "before": null, "after": 8.54, "segments": null}));
    assert_eq!(cost3().await, None, "dry run must not write");

    let (_, r) = call(&app, Method::POST, "/api/v1/geofences/4/recalculate-costs", Some(json!({"dry_run": false, "only_empty": true}))).await;
    assert_eq!(r["charges_updated"], 1);
    assert_eq!(cost3().await, Some(8.54));
    let (_, r) = call(&app, Method::POST, "/api/v1/geofences/4/recalculate-costs", Some(json!({"dry_run": true, "only_empty": true}))).await;
    assert_eq!(r["charges_updated"], 0);

    // free supercharging stays 0
    let (_, r) = call(&app, Method::POST, "/api/v1/geofences/3/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(r["charges_updated"], 0);
    assert_eq!(r["total_cost_after"], 0.0);
    // home matches TeslaMate's stored value
    let (_, r) = call(&app, Method::POST, "/api/v1/geofences/1/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(r["charges_updated"], 0);
    assert_eq!(r["total_cost_after"], 9.85);
    let (s, _) = call(&app, Method::POST, "/api/v1/geofences/99/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // manual edit
    let (s, c) = call(&app, Method::PATCH, "/api/v1/charges/3", Some(json!({"cost": 12.345}))).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    assert_keys(&c, CHARGE);
    assert_eq!(c["cost"], 12.35);
    assert_eq!(c["cost_source"], "manual");
    let (s, c) = call(&app, Method::PATCH, "/api/v1/charges/3", Some(json!({"cost": null}))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(c["cost"].is_null());
    assert!(c["cost_source"].is_null());
    let (s, _) = call(&app, Method::PATCH, "/api/v1/charges/3", Some(json!({"cost": -1}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, Method::PATCH, "/api/v1/charges/999", Some(json!({"cost": 1}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(cost3().await, None);
}

#[tokio::test]
async fn app_settings_and_departure() {
    let (app, pool, _g) = setup!();
    let s = get(&app, "/api/v1/settings").await;
    assert_eq!(s["teslamate"], json!({"unit_of_length": "km", "unit_of_temperature": "C", "preferred_range": "rated", "language": "en"}));
    assert_keys(&s["app"], &["currency", "heatmap_default_resolution", "theme"]);

    let (st, v) = call(&app, Method::PUT, "/api/v1/settings", Some(json!({"currency": "eur", "theme": "dark"}))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["app"]["currency"], "EUR");
    assert_eq!(v["app"]["theme"], "dark");
    let (st, _) = call(&app, Method::PUT, "/api/v1/settings", Some(json!({"heatmap_default_resolution": 4}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // persisted in aperture.settings: visible to a fresh app
    let app2 = app_with(pool.clone(), &[]).await;
    assert_eq!(get(&app2, "/api/v1/settings").await["app"]["currency"], "EUR");
    call(&app, Method::PUT, "/api/v1/settings", Some(json!({"currency": "USD", "theme": "system"}))).await;

    let d = get(&app, "/api/v1/cars/1/departure").await;
    assert_eq!(d, json!({"car_id": 1, "enabled": false, "time": "08:00", "days": [1,2,3,4,5], "timezone": "UTC", "target_soc": null, "precondition": false, "charge_ready": false}));
    let (st, d) = call(&app, Method::PUT, "/api/v1/cars/1/departure", Some(json!({
        "enabled": true, "time": "07:15", "days": [5, 1], "timezone": "America/Los_Angeles", "target_soc": 85, "precondition": true
    }))).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert_eq!(d["days"], json!([1, 5]));
    assert_eq!((d["precondition"].as_bool(), d["charge_ready"].as_bool()), (Some(true), Some(false)));
    let app2 = app_with(pool.clone(), &[]).await;
    assert_eq!(get(&app2, "/api/v1/cars/1/departure").await, d);
    let own = common::app_db(&pool).await;
    let raw: Value = sqlx::query_scalar("SELECT value FROM aperture.settings WHERE key = 'departure:1'").fetch_one(own.pg()).await.unwrap();
    assert_eq!(raw["time"], "07:15");
    for bad in [
        json!({"enabled": true, "time": "25:00", "days": [], "timezone": "UTC", "target_soc": null}),
        json!({"enabled": true, "time": "07:00", "days": [9], "timezone": "UTC", "target_soc": null}),
        json!({"enabled": true, "time": "07:00", "days": [], "timezone": "UTC", "target_soc": 0}),
    ] {
        let (st, _) = call(&app, Method::PUT, "/api/v1/cars/1/departure", Some(bad)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    let (st, _) = call(&app, Method::GET, "/api/v1/cars/42/departure", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    sqlx::query("DELETE FROM aperture.settings").execute(own.pg()).await.unwrap();
}

#[tokio::test]
async fn charging_networks() {
    let (app, _pool, _g) = setup!();
    let n = get(&app, "/api/v1/cars/1/charges/networks?bucket=month").await;
    assert_keys(&n, &["totals", "networks", "buckets"]);
    assert_keys(&n["totals"], &["sessions", "energy_added_kwh", "cost", "duration_min", "networks"]);
    assert_eq!(n["totals"]["sessions"], 7);
    let nets = n["networks"].as_array().unwrap();
    assert_eq!(n["totals"]["networks"], nets.len());
    let by = |k: &str| nets.iter().find(|x| x["key"] == k).unwrap_or_else(|| panic!("no {k}: {n}")).clone();
    let tesla = by("tesla");
    assert_keys(&tesla, &[
        "key", "name", "kind", "sessions", "priced_sessions", "free_sessions", "energy_added_kwh", "energy_used_kwh", "cost",
        "cost_per_kwh", "cost_per_session", "duration_min", "avg_duration_min", "avg_energy_kwh", "avg_power_kw", "power_max_kw",
        "avg_soc_start", "avg_soc_end", "share_cost", "share_energy", "first_date", "last_date", "stations",
    ]);
    assert_eq!((tesla["name"].as_str(), tesla["kind"].as_str(), tesla["sessions"].as_u64()), (Some("Tesla Supercharger"), Some("dc"), Some(1)));
    assert_eq!(tesla["free_sessions"], 1, "free Supercharging");
    let st = &tesla["stations"][0];
    assert_keys(st, &[
        "name", "geofence_id", "latitude", "longitude", "sessions", "energy_added_kwh", "cost", "cost_per_kwh", "duration_min",
        "avg_power_kw", "power_max_kw", "last_date",
    ]);
    assert_eq!(st["name"], "Supercharger SoMa");
    let home = by("home");
    assert_eq!((home["sessions"].as_u64(), home["kind"].as_str()), (Some(1), Some("ac")));
    assert_eq!(by("other_ac")["sessions"], 3, "unknown place + Demo Garage ×2");
    let sum: u64 = nets.iter().map(|x| x["sessions"].as_u64().unwrap()).sum();
    assert_eq!(sum, 7, "every seeded session has a network");
    let b = n["buckets"].as_array().unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[0]["start"], "2026-10-01T00:00:00Z");
    assert_eq!(b[0]["networks"][0]["key"], "home");

    // The list carries the network and filters by it.
    let ch = get(&app, "/api/v1/cars/1/charges?kind=dc").await;
    let sc = ch["items"].as_array().unwrap().iter().find(|c| c["fast_charger_brand"] == "Tesla").unwrap().clone();
    assert_eq!(sc["network"]["key"], "tesla");
    assert_eq!(sc["network"]["source"], "teslamate");
    let h = get(&app, "/api/v1/cars/1/charges?network=home").await;
    assert_eq!(h["items"].as_array().unwrap().len(), 1);
    assert_eq!(h["items"][0]["place"]["geofence_name"], "Home");
    assert_eq!(h["items"][0]["network"]["source"], "kind");
    let p1 = get(&app, "/api/v1/cars/1/charges?network=other_ac&limit=2").await;
    assert_eq!(p1["items"].as_array().unwrap().len(), 2);
    let cur = p1["next_cursor"].as_str().unwrap().to_string();
    let p2 = get(&app, &format!("/api/v1/cars/1/charges?network=other_ac&limit=2&cursor={cur}")).await;
    assert_eq!(p2["items"].as_array().unwrap().len(), 1);
    assert!(p2["next_cursor"].is_null());
    assert!(p1["items"][1]["start_date"].as_str() > p2["items"][0]["start_date"].as_str(), "newest first across pages");
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/charges?network=Bad-Key", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let d = get(&app, "/api/v1/charges/2").await;
    assert_eq!(d["network"]["key"], "tesla");

    // Curve.
    let c = get(&app, "/api/v1/cars/1/charges/networks/tesla/curve").await;
    assert_keys(&c, &["key", "name", "typical", "sessions", "trend"]);
    assert_eq!(c["name"], "Tesla Supercharger");
    let s = c["sessions"].as_array().unwrap();
    assert_eq!(s.len(), 1);
    assert_keys(&s[0], &[
        "charge_id", "start_date", "station", "soc_start", "soc_end", "power_max_kw", "energy_added_kwh", "outside_temp_avg", "points",
    ]);
    let pts = s[0]["points"].as_array().unwrap();
    assert!(pts.len() > 10, "{pts:?}");
    assert_eq!(pts[0][0], 44.0, "SoC 45 → bin 44");
    assert!(pts.windows(2).all(|w| w[0][0].as_f64() < w[1][0].as_f64()), "ascending soc");
    assert!(pts[0][1].as_f64().unwrap() > pts[pts.len() - 1][1].as_f64().unwrap(), "power tapers");
    assert_eq!(c["typical"].as_array().unwrap().len(), pts.len());
    assert_eq!(c["trend"].as_array().unwrap().len(), 1);
    assert_eq!(c["trend"][0]["start"], "2026-11-01T00:00:00Z");

    let e = get(&app, "/api/v1/cars/1/charges/networks/evgo/curve?from=2026-01-01&to=2026-02-01").await;
    assert_eq!(e["name"], "EVgo");
    assert!(e["sessions"].as_array().unwrap().is_empty() && e["typical"].as_array().unwrap().is_empty());
    let e = get(&app, "/api/v1/cars/1/charges/networks/zz_unknown/curve").await;
    assert_eq!(e["name"], "zz_unknown");
    for bad in ["Tesla", "a-b", "x%20y"] {
        let (s, v) = call(&app, Method::GET, &format!("/api/v1/cars/1/charges/networks/{bad}/curve"), None).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}: {v}");
    }
    let long = "a".repeat(41);
    let (s, _) = call(&app, Method::GET, &format!("/api/v1/cars/1/charges/networks/{long}/curve"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
