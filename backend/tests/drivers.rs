//! Driver profiles and clock-in/out assignments against the throwaway Postgres
//! (see `scripts/test-db.sh`). Skipped unless `TEST_DATABASE_URL` is set. Fake data only.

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
const CAR_A: i64 = 91;
const CAR_B: i64 = 92;

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app(pool: &PgPool, extra: &[(&str, &str)]) -> Router {
    let state_dir = tempfile::tempdir().unwrap().keep();
    let mut m: HashMap<String, String> = [
        ("APERTURE_AUTH", "none".to_string()),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles".to_string()),
        ("APERTURE_STATE_DIR", state_dir.display().to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    m.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let app = common::app_db(pool).await;
    let kv = KvStore::init(Some(app.clone()), false).await;
    build_router(AppState::with_app_db(cfg, Some(pool.clone()), Some(app), Arc::new(LiveHub::new()), kv))
}

async fn send(app: &Router, method: Method, uri: &str, body: Option<Value>, csrf: bool) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if csrf && method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let req = match body {
        Some(v) => b.header("content-type", "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    send(app, method, uri, body, true).await
}

async fn post(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, uri, Some(body)).await
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    call(app, Method::GET, uri, None).await
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or("")
}

async fn reset(pool: &PgPool) {
    let app = common::app_db(pool).await;
    for q in ["DELETE FROM aperture.driver_assignments", "DELETE FROM aperture.drivers"] {
        let _ = sqlx::query(q).execute(app.pg()).await; // tables may not exist before the first request
    }
    for id in [CAR_A, CAR_B] {
        sqlx::query("DELETE FROM cars WHERE id = $1").bind(id as i16).execute(pool).await.unwrap();
        sqlx::query("DELETE FROM car_settings WHERE id = $1").bind(id).execute(pool).await.unwrap();
        // One car_settings row per car (TeslaMate: cars.settings_id is unique).
        sqlx::query("INSERT INTO car_settings (id, free_supercharging) VALUES ($1, false)").bind(id).execute(pool).await.unwrap();
        sqlx::query(
            "INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, name, settings_id, display_priority, vin) \
             VALUES ($1, $2, $2, '3', 0.15, '2021-04-01 00:00:00', '2021-04-01 00:00:00', 'Demo', $4, 9, $3)",
        )
        .bind(id as i16)
        .bind(9_100_000 + id)
        .bind(format!("5YJ3E1EA0XF0000{id}"))
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn cleanup(pool: &PgPool) {
    let app = common::app_db(pool).await;
    let _ = sqlx::query("DELETE FROM aperture.driver_assignments").execute(app.pg()).await;
    let _ = sqlx::query("DELETE FROM aperture.drivers").execute(app.pg()).await;
    for id in [CAR_A, CAR_B] {
        sqlx::query("DELETE FROM cars WHERE id = $1").bind(id as i16).execute(pool).await.unwrap();
        sqlx::query("DELETE FROM car_settings WHERE id = $1").bind(id).execute(pool).await.unwrap();
    }
}

macro_rules! setup {
    () => {{
        let guard = LOCK.lock().await;
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let app = app(&pool, &[]).await;
        // Create the tables (first request), then clear leftovers.
        let _ = get(&app, "/api/v1/drivers").await;
        reset(&pool).await;
        (guard, pool, app)
    }};
}

async fn new_driver(app: &Router, name: &str) -> i64 {
    let (s, v) = post(app, "/api/v1/drivers", json!({"name": name})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_i64().unwrap()
}

#[tokio::test]
async fn driver_crud_and_validation() {
    let (_g, pool, app) = setup!();

    let (s, v) = post(&app, "/api/v1/drivers", json!({"name": "  Zed Demo ", "note": "night shift", "login": "zed@example.test"})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!((v["name"].as_str(), v["note"].as_str(), v["login"].as_str()), (Some("Zed Demo"), Some("night shift"), Some("zed@example.test")));
    assert_eq!(v["active"], true);
    assert!(v["current"].is_null());
    let zed = v["id"].as_i64().unwrap();
    let amy = new_driver(&app, "Amy Demo").await;

    // Active first, then by name; deactivated last.
    let (s, v) = call(&app, Method::PUT, &format!("/api/v1/drivers/{zed}"), Some(json!({"name": "Zed Demo", "active": false}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["active"].clone(), v["note"].clone()), (json!(false), Value::Null), "PUT replaces the profile");
    let (_, v) = get(&app, "/api/v1/drivers").await;
    let names: Vec<_> = v.as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Amy Demo", "Zed Demo"]);

    // Validation: unknown field, empty / blank / long name, long note, control chars, bad types.
    for body in [
        json!({"name": "A", "admin": true}),
        json!({"name": ""}),
        json!({"name": "   "}),
        json!({"name": "x".repeat(61)}),
        json!({"name": "A", "note": "x".repeat(501)}),
        json!({"name": "A", "login": "x".repeat(201)}),
        json!({"name": "bad\u{0007}name"}),
        json!({"name": "<script>alert(1);</script>"}),
        json!({"name": "A", "note": "a>b"}),
        json!({"name": "A", "login": "<x@example.test>"}),
        json!({"name": 5}),
        json!({}),
    ] {
        let (s, v) = post(&app, "/api/v1/drivers", body.clone()).await;
        assert_eq!((s, code(&v)), (StatusCode::BAD_REQUEST, "invalid_request"), "{body}");
    }
    let (s, _) = post(&app, "/api/v1/drivers", json!({"name": "x".repeat(60)})).await;
    assert_eq!(s, StatusCode::CREATED, "60 characters are fine");

    // Unknown ids.
    let (s, v) = call(&app, Method::PUT, "/api/v1/drivers/999999", Some(json!({"name": "Nope"}))).await;
    assert_eq!((s, code(&v)), (StatusCode::NOT_FOUND, "not_found"));
    let (s, _) = call(&app, Method::DELETE, "/api/v1/drivers/999999", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Delete.
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/drivers/{amy}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = get(&app, "/api/v1/drivers").await;
    assert!(v.as_array().unwrap().iter().all(|d| d["id"] != amy));
    cleanup(&pool).await;
}

#[tokio::test]
async fn clock_in_and_out() {
    let (_g, pool, app) = setup!();
    let d = new_driver(&app, "Amy Demo").await;

    let (s, v) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A, "note": "airport run"})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!((v["driver_id"].as_i64(), v["car_id"].as_i64(), v["source"].as_str()), (Some(d), Some(CAR_A), Some("teslamate")));
    assert!(v["end"].is_null());
    assert_eq!(v["note"], "airport run");
    assert_eq!(v["created_by"], "owner", "auth=none records a generic actor");

    // The driver shows as clocked in, and the car has a driver now.
    let (_, dr) = get(&app, "/api/v1/drivers").await;
    assert_eq!(dr[0]["current"]["car_id"], CAR_A);
    let (s, cd) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cd["driver"]["id"], d);
    assert_eq!(cd["assignment"]["id"], v["id"]);
    let (_, cd) = get(&app, &format!("/api/v1/cars/{CAR_B}/driver")).await;
    assert!(cd["driver"].is_null() && cd["assignment"].is_null());

    // Out (empty body is allowed).
    let (s, o) = post(&app, &format!("/api/v1/drivers/{d}/clock-out"), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{o}");
    assert!(o["end"].is_string());
    assert_eq!(o["id"], v["id"]);
    let (s, o) = post(&app, &format!("/api/v1/drivers/{d}/clock-out"), json!({})).await;
    assert_eq!((s, code(&o)), (StatusCode::CONFLICT, "not_clocked_in"));
    let (_, dr) = get(&app, "/api/v1/drivers").await;
    assert!(dr[0]["current"].is_null());

    // Clock-in validation and 404s.
    let (s, e) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A, "at": "2999-01-01T00:00:00Z"})).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"), "future");
    let (s, e) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A, "at": "not a date"})).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"));
    let (s, e) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A, "note": "<img src=x>"})).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"), "no < or > in notes");
    let (s, e) = post(&app, "/api/v1/drivers/assignments", json!({"driver_id": d, "car_id": CAR_A, "start": "2026-01-01T08:00:00Z", "end": "2026-01-01T09:00:00Z", "note": "a<b"})).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"), "no < or > in backfill notes");
    let (s, _) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": 987654})).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "unknown car");
    let (s, _) = post(&app, "/api/v1/drivers/999999/clock-in", json!({"car_id": CAR_A})).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "unknown driver");
    let (s, _) = post(&app, "/api/v1/drivers/999999/clock-out", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Clock-out before the clock-in time is refused (and leaves the shift open).
    let (s, _) = post(&app, &format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A})).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, e) = post(&app, &format!("/api/v1/drivers/{d}/clock-out"), json!({"at": "2000-01-01T00:00:00Z"})).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"));
    let (_, dr) = get(&app, "/api/v1/drivers").await;
    assert!(dr[0]["current"].is_object());

    // Inactive drivers cannot clock in.
    let x = new_driver(&app, "Inactive Demo").await;
    call(&app, Method::PUT, &format!("/api/v1/drivers/{x}"), Some(json!({"name": "Inactive Demo", "active": false}))).await;
    let (s, e) = post(&app, &format!("/api/v1/drivers/{x}/clock-in"), json!({"car_id": CAR_B})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "driver_inactive"));
    cleanup(&pool).await;
}

#[tokio::test]
async fn clock_in_conflicts() {
    let (_g, pool, app) = setup!();
    let amy = new_driver(&app, "Amy Demo").await;
    let bob = new_driver(&app, "Bob Demo").await;

    let (s, _) = post(&app, &format!("/api/v1/drivers/{amy}/clock-in"), json!({"car_id": CAR_A})).await;
    assert_eq!(s, StatusCode::CREATED);
    // Same driver again, on any car.
    for car in [CAR_A, CAR_B] {
        let (s, e) = post(&app, &format!("/api/v1/drivers/{amy}/clock-in"), json!({"car_id": car})).await;
        assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "driver_clocked_in"), "car {car}");
    }
    // Another driver on the busy car.
    let (s, e) = post(&app, &format!("/api/v1/drivers/{bob}/clock-in"), json!({"car_id": CAR_A})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "car_in_use"));
    // ... but fine on the other car.
    let (s, _) = post(&app, &format!("/api/v1/drivers/{bob}/clock-in"), json!({"car_id": CAR_B})).await;
    assert_eq!(s, StatusCode::CREATED);

    // After Amy clocks out, Bob can't take over in the past of her shift, only after it.
    let (_, o) = post(&app, &format!("/api/v1/drivers/{amy}/clock-out"), json!({})).await;
    let end = o["end"].as_str().unwrap().to_string();
    let (_, cd) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver")).await;
    assert!(cd["driver"].is_null(), "nobody on car A now: {cd}");
    let (_, bo) = post(&app, &format!("/api/v1/drivers/{bob}/clock-out"), json!({})).await;
    assert!(bo["end"].is_string());
    let (s, e) = post(&app, &format!("/api/v1/drivers/{bob}/clock-in"), json!({"car_id": CAR_A, "at": "2000-01-01T00:00:00Z"})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "car_in_use"), "an open shift from before Amy's would swallow hers (end {end})");
    cleanup(&pool).await;
}

#[tokio::test]
async fn backfill_overlaps_and_lookup() {
    let (_g, pool, app) = setup!();
    let amy = new_driver(&app, "Amy Demo").await;
    let bob = new_driver(&app, "Bob Demo").await;
    let asg = "/api/v1/drivers/assignments";

    let (s, a) = post(&app, asg, json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-01T08:00:00Z", "end": "2024-03-01T12:00:00Z", "note": "morning"})).await;
    assert_eq!(s, StatusCode::CREATED, "{a}");
    assert_eq!(a["end"], "2024-03-01T12:00:00Z");

    // Same car, overlapping; same driver, other car, overlapping; both are 409.
    let (s, e) = post(&app, asg, json!({"driver_id": bob, "car_id": CAR_A, "start": "2024-03-01T11:00:00Z", "end": "2024-03-01T13:00:00Z"})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "assignment_overlap"), "car overlap");
    let (s, e) = post(&app, asg, json!({"driver_id": amy, "car_id": CAR_B, "start": "2024-03-01T07:00:00Z", "end": "2024-03-01T09:00:00Z"})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "assignment_overlap"), "driver overlap");
    // Touching ends are fine (half-open intervals).
    let (s, _) = post(&app, asg, json!({"driver_id": bob, "car_id": CAR_A, "start": "2024-03-01T12:00:00Z", "end": "2024-03-01T14:00:00Z"})).await;
    assert_eq!(s, StatusCode::CREATED);

    // Validation.
    for body in [
        json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T10:00:00Z"}),
        json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T09:00:00Z"}),
        json!({"driver_id": amy, "car_id": CAR_A, "start": "x", "end": "2024-03-02T09:00:00Z"}),
        json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z"}),
        json!({"driver_id": 0, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T11:00:00Z"}),
        json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T11:00:00Z", "who": 1}),
    ] {
        let (s, e) = post(&app, asg, body.clone()).await;
        assert_eq!((s, code(&e)), (StatusCode::BAD_REQUEST, "invalid_request"), "{body}");
    }
    let (s, _) = post(&app, asg, json!({"driver_id": 999999, "car_id": CAR_A, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T11:00:00Z"})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = post(&app, asg, json!({"driver_id": amy, "car_id": 987654, "start": "2024-03-02T10:00:00Z", "end": "2024-03-02T11:00:00Z"})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Who had car A at a past instant?
    let (s, cd) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver?at=2024-03-01T09:30:00Z")).await;
    assert_eq!(s, StatusCode::OK, "{cd}");
    assert_eq!((cd["driver"]["id"].as_i64(), cd["assignment"]["note"].as_str()), (Some(amy), Some("morning")));
    assert_eq!(cd["at"], "2024-03-01T09:30:00Z");
    let (_, cd) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver?at=2024-03-01T12:00:00Z")).await;
    assert_eq!(cd["driver"]["id"].as_i64(), Some(bob), "end is exclusive, start inclusive");
    let (_, cd) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver?at=2024-03-01T07:59:00Z")).await;
    assert!(cd["driver"].is_null());
    let (s, _) = get(&app, "/api/v1/cars/987654/driver").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = get(&app, &format!("/api/v1/cars/{CAR_A}/driver?at=garbage")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Listing: newest start first, filters, window overlap, limit.
    let (s, l) = get(&app, &format!("{asg}?car_id={CAR_A}")).await;
    assert_eq!(s, StatusCode::OK, "{l}");
    let starts: Vec<_> = l["items"].as_array().unwrap().iter().map(|a| a["start"].as_str().unwrap().to_string()).collect();
    assert_eq!(starts, ["2024-03-01T12:00:00Z", "2024-03-01T08:00:00Z"]);
    let (_, l) = get(&app, &format!("{asg}?driver_id={amy}")).await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    let (_, l) = get(&app, &format!("{asg}?from=2024-03-01T12:30:00Z&to=2024-03-01T13:00:00Z")).await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1, "only Bob's overlaps that window: {l}");
    let (_, l) = get(&app, &format!("{asg}?from=2024-03-01T14:00:00Z")).await;
    assert!(l["items"].as_array().unwrap().is_empty(), "ending exactly at `from` does not overlap");
    let (_, l) = get(&app, &format!("{asg}?limit=1")).await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    for q in ["limit=0", "limit=501", "from=nope", "x=1"] {
        let (s, _) = get(&app, &format!("{asg}?{q}")).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{q}");
    }

    // Delete an assignment; its slot is free again.
    let (s, _) = call(&app, Method::DELETE, &format!("{asg}/{}", a["id"]), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&app, Method::DELETE, &format!("{asg}/{}", a["id"]), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = post(&app, asg, json!({"driver_id": amy, "car_id": CAR_A, "start": "2024-03-01T08:00:00Z", "end": "2024-03-01T12:00:00Z"})).await;
    assert_eq!(s, StatusCode::CREATED);
    cleanup(&pool).await;
}

#[tokio::test]
async fn delete_driver_with_assignments_is_refused() {
    let (_g, pool, app) = setup!();
    let d = new_driver(&app, "Amy Demo").await;
    let (s, a) = post(&app, "/api/v1/drivers/assignments", json!({"driver_id": d, "car_id": CAR_A, "start": "2024-03-01T08:00:00Z", "end": "2024-03-01T09:00:00Z"})).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, e) = call(&app, Method::DELETE, &format!("/api/v1/drivers/{d}"), None).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "driver_has_assignments"));
    // Deactivating works; deleting after removing the assignment works.
    let (s, _) = call(&app, Method::PUT, &format!("/api/v1/drivers/{d}"), Some(json!({"name": "Amy Demo", "active": false}))).await;
    assert_eq!(s, StatusCode::OK);
    call(&app, Method::DELETE, &format!("/api/v1/drivers/assignments/{}", a["id"]), None).await;
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/drivers/{d}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    cleanup(&pool).await;
}

#[tokio::test]
async fn writes_need_the_csrf_header() {
    let (_g, pool, app) = setup!();
    let d = new_driver(&app, "Amy Demo").await;
    for (m, uri, body) in [
        (Method::POST, "/api/v1/drivers".to_string(), json!({"name": "X"})),
        (Method::PUT, format!("/api/v1/drivers/{d}"), json!({"name": "X"})),
        (Method::DELETE, format!("/api/v1/drivers/{d}"), Value::Null),
        (Method::POST, format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A})),
        (Method::POST, format!("/api/v1/drivers/{d}/clock-out"), json!({})),
        (Method::POST, "/api/v1/drivers/assignments".to_string(), json!({})),
        (Method::DELETE, "/api/v1/drivers/assignments/1".to_string(), Value::Null),
    ] {
        let body = (!body.is_null()).then_some(body);
        let (s, v) = send(&app, m.clone(), &uri, body, false).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {uri}: {v}");
    }
    let (_, dr) = get(&app, "/api/v1/drivers").await;
    assert_eq!(dr.as_array().unwrap().len(), 1, "nothing was written");
    cleanup(&pool).await;
}

#[tokio::test]
async fn view_only_mode_blocks_writes_but_not_reads() {
    let (_g, pool, app) = setup!();
    let d = new_driver(&app, "Amy Demo").await;
    let ro = app_with(&pool, &[("APERTURE_VIEW_ONLY", "on")]).await;
    for (m, uri, body) in [
        (Method::POST, "/api/v1/drivers".to_string(), json!({"name": "X"})),
        (Method::PUT, format!("/api/v1/drivers/{d}"), json!({"name": "X"})),
        (Method::DELETE, format!("/api/v1/drivers/{d}"), Value::Null),
        (Method::POST, format!("/api/v1/drivers/{d}/clock-in"), json!({"car_id": CAR_A})),
        (Method::POST, "/api/v1/drivers/assignments".to_string(), json!({})),
    ] {
        let body = (!body.is_null()).then_some(body);
        let (s, v) = send(&ro, m.clone(), &uri, body, true).await;
        assert!(matches!(s, StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::FORBIDDEN), "{m} {uri}: {s} {v}");
    }
    let (s, v) = get(&ro, "/api/v1/drivers").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (s, _) = get(&ro, &format!("/api/v1/cars/{CAR_A}/driver")).await;
    assert_eq!(s, StatusCode::OK);
    cleanup(&pool).await;
}

async fn app_with(pool: &PgPool, extra: &[(&str, &str)]) -> Router {
    app(pool, extra).await
}
