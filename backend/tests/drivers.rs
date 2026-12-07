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
async fn writes_need_the_csrf_header() {
    let (_g, pool, app) = setup!();
    let d = new_driver(&app, "Amy Demo").await;
    for (m, uri, body) in [
        (Method::POST, "/api/v1/drivers".to_string(), json!({"name": "X"})),
        (Method::PUT, format!("/api/v1/drivers/{d}"), json!({"name": "X"})),
        (Method::DELETE, format!("/api/v1/drivers/{d}"), Value::Null),
    ] {
        let body = (!body.is_null()).then_some(body);
        let (s, v) = send(&app, m.clone(), &uri, body, false).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {uri}: {v}");
    }
    let (_, dr) = get(&app, "/api/v1/drivers").await;
    assert_eq!(dr.as_array().unwrap().len(), 1, "nothing was written");
    cleanup(&pool).await;
}
