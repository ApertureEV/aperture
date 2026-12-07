//! Vehicle profiles (`PUT /cars/:id/profile`) and garage statistics (`/garage/*`) against the
//! throwaway Postgres (see `scripts/test-db.sh`). Skipped unless `TEST_DATABASE_URL` is set.
//!
//! The seed has one car (id 1); these tests add a second, unnamed car (id 31) with a few drives and
//! charges inside the test and remove it again (cascading), so other test files are unaffected.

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
const CAR2: i64 = 31;

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app(pool: PgPool) -> Router {
    let mut m: HashMap<String, String> = HashMap::new();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let app = common::app_db(&pool).await;
    let kv = KvStore::init(Some(app.clone()), false).await;
    build_router(AppState::with_app_db(cfg, Some(pool), Some(app), Arc::new(LiveHub::new()), kv))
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
    (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
}

async fn get(app: &Router, uri: &str) -> Value {
    let (s, v) = call(app, Method::GET, uri, None).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {v}");
    v
}

async fn put(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::PUT, uri, Some(body)).await
}

async fn cleanup(pool: &PgPool) {
    // Cascades to positions, drives and charging_processes.
    sqlx::query("DELETE FROM car_settings WHERE id = $1").bind(CAR2).execute(pool).await.unwrap();
    // The profile table exists once the app has run once.
    let app = common::app_db(pool).await;
    let _ = sqlx::query("DELETE FROM aperture.vehicle_profiles WHERE car_id = ANY($1)").bind(vec![1_i64, CAR2]).execute(app.pg()).await;
}

/// A second car without a name: efficiency 0.2 kWh/km, no free Supercharging, 3 drives, 2 charges.
async fn add_second_car(pool: &PgPool) {
    cleanup(pool).await;
    for q in [
        "INSERT INTO car_settings (id, free_supercharging) VALUES (31, false)",
        "INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, vin, name, settings_id, display_priority) \
         VALUES (31, 3100001, 3200001, 'Y', 0.2, '2026-01-01', '2026-01-01', '5YJ3E1EA0XF000031', NULL, 31, 2)",
        "INSERT INTO positions (id, date, latitude, longitude, car_id, odometer) \
         VALUES (310001, now() - interval '2 days', 37.78, -122.41, 31, 12345.6)",
    ] {
        sqlx::query(q).execute(pool).await.unwrap();
    }
    for (i, days) in [(1, 1), (2, 5), (3, 90)] {
        sqlx::query(
            "INSERT INTO drives (start_date, end_date, distance, duration_min, start_rated_range_km, end_rated_range_km, \
             start_ideal_range_km, end_ideal_range_km, outside_temp_avg, speed_max, car_id) \
             VALUES (now() - make_interval(days => $1), now() - make_interval(days => $1) + interval '30 minutes', \
             $2, 30, 300, $3, 300, $3, 15, 100, 31)",
        )
        .bind(days)
        .bind(20.0 * i as f64)
        .bind(300.0 - 25.0 * i as f64)
        .execute(pool)
        .await
        .unwrap();
    }
    for (kwh, cost, days) in [(30.0_f64, Some(9.0_f64), 3), (12.0, None, 60)] {
        sqlx::query(
            "INSERT INTO charging_processes (start_date, end_date, charge_energy_added, charge_energy_used, cost, duration_min, \
             start_battery_level, end_battery_level, start_rated_range_km, end_rated_range_km, car_id, position_id) \
             VALUES (now() - make_interval(days => $1), now() - make_interval(days => $1) + interval '40 minutes', \
             $2, $2 + 1, $3, 40, 40, 70, 150, 250, 31, 310001)",
        )
        .bind(days)
        .bind(kwh)
        .bind(cost)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

#[tokio::test]
async fn profiles() {
    let Some(pool) = pool().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let _g = LOCK.lock().await;
    add_second_car(&pool).await;
    let app = app(pool.clone()).await;

    // Defaults: no profile, label falls back to the name, then to "Car {id}".
    let cars = get(&app, "/api/v1/cars").await;
    assert_eq!(cars.as_array().unwrap().len(), 2);
    let c1 = &cars[0];
    assert_eq!((c1["source"].as_str(), c1["nickname"].clone(), c1["note"].clone()), (Some("teslamate"), Value::Null, Value::Null));
    assert_eq!(c1["label"], "Demo");
    assert_eq!(cars[1]["id"], CAR2);
    assert_eq!(cars[1]["label"], "Car 31");

    // Round trip: trimmed, newline kept in the note.
    let (s, v) = put(&app, "/api/v1/cars/1/profile", json!({"nickname": "  Steve's  ", "note": "Lease ends 2027-06\nsecond line "})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["nickname"], "Steve's");
    assert_eq!(v["note"], "Lease ends 2027-06\nsecond line");
    assert_eq!(v["label"], "Steve's");
    assert_eq!(v["name"], "Demo");
    let cars = get(&app, "/api/v1/cars").await;
    assert_eq!(cars[0]["nickname"], "Steve's");
    assert_eq!(cars[0]["label"], "Steve's");
    assert_eq!(cars[1]["nickname"], Value::Null, "profiles are per car");

    // Empty string and null clear a field; label falls back to the name again.
    let (s, v) = put(&app, "/api/v1/cars/1/profile", json!({"nickname": "   ", "note": null})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["nickname"].clone(), v["note"].clone()), (Value::Null, Value::Null));
    assert_eq!(v["label"], "Demo");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.vehicle_profiles WHERE car_id = 1").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(rows, 0, "an empty profile removes its row");

    // Nickname only, on the unnamed car.
    let (_, v) = put(&app, "/api/v1/cars/31/profile", json!({"nickname": "Wife's", "note": null})).await;
    assert_eq!(v["label"], "Wife's");

    // Validation.
    let long_nick = "x".repeat(41);
    let long_note = "y".repeat(501);
    for body in [
        json!({"nickname": long_nick, "note": null}),
        json!({"nickname": null, "note": long_note}),
        json!({"nickname": "a\tb", "note": null}),
        json!({"nickname": "a\nb", "note": null}),
        json!({"nickname": null, "note": "a\u{7}b"}),
        json!({"nickname": null, "note": "a\tb"}),
        json!({"nickname": null, "note": null, "extra": 1}),
        json!({"nickname": 5, "note": null}),
        // No < or > (stored-XSS probes; same rule as geofence names).
        json!({"nickname": "<script>alert(1);</script>", "note": null}),
        json!({"nickname": "Jim's >", "note": null}),
        json!({"nickname": null, "note": "a<b"}),
    ] {
        let (s, v) = put(&app, "/api/v1/cars/1/profile", body.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{body} -> {v}");
        assert_eq!(v["error"]["code"], "invalid_request");
    }
    let (s, v) = put(&app, "/api/v1/cars/1/profile", json!({"nickname": "Mom & Dad's", "note": "Lease \"A\" ends 2027"})).await;
    assert_eq!(s, StatusCode::OK, "other punctuation is fine: {v}");
    // Exactly at the limits is fine (40 chars, 500 chars, multibyte counted as characters).
    let (s, v) = put(&app, "/api/v1/cars/1/profile", json!({"nickname": "é".repeat(40), "note": "n".repeat(500)})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = put(&app, "/api/v1/cars/999/profile", json!({"nickname": "x", "note": null})).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, _) = put(&app, "/api/v1/cars/0/profile", json!({"nickname": "x", "note": null})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // The TeslaMate row is untouched.
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM cars WHERE id = 1").fetch_one(&pool).await.unwrap();
    assert_eq!(name.as_deref(), Some("Demo"));

    cleanup(&pool).await;
}

#[tokio::test]
async fn garage_summary_and_stats() {
    let Some(pool) = pool().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let _g = LOCK.lock().await;
    add_second_car(&pool).await;
    let app = app(pool.clone()).await;

    // Summary over every car == sum of the per-car endpoints.
    let all = get(&app, "/api/v1/garage/summary").await;
    assert_eq!(all["car_ids"], json!([1, CAR2]));
    let s1 = get(&app, "/api/v1/cars/1/summary").await;
    let s2 = get(&app, &format!("/api/v1/cars/{CAR2}/summary")).await;
    assert_eq!(s2["lifetime"]["drives"], 3);
    assert_eq!(s2["lifetime"]["charges"], 2);
    assert_eq!(s2["last_30d"]["drives"], 2);
    assert_eq!(all["cars"].as_array().unwrap().len(), 2);
    for (i, s) in [&s1, &s2].into_iter().enumerate() {
        let c = &all["cars"][i];
        assert_eq!(c["car_id"], s["car_id"]);
        assert_eq!(c["odometer_km"], s["odometer_km"]);
        assert_eq!(c["lifetime"], s["lifetime"], "car {i}");
        assert_eq!(c["last_30d"], s["last_30d"], "car {i}");
    }
    assert_eq!(all["cars"][1]["odometer_km"], 12345.6);
    for (scope, ints, floats) in [
        ("lifetime", &["drives", "charges"][..], &["distance_km", "energy_used_kwh", "energy_added_kwh", "cost"][..]),
        ("last_30d", &["drives"][..], &["distance_km", "energy_added_kwh", "cost"][..]),
    ] {
        for k in ints {
            assert_eq!(all[scope][k].as_i64(), Some(s1[scope][k].as_i64().unwrap() + s2[scope][k].as_i64().unwrap()), "{scope}.{k}");
        }
        for k in floats {
            let want = f(&s1[scope][k]) + f(&s2[scope][k]);
            assert!((f(&all[scope][k]) - want).abs() < 0.02, "{scope}.{k}: {} vs {want}", all[scope][k]);
        }
    }
    // Distance-weighted efficiency: every drive of car 2 is 25 km of range per 20 km at 0.2 kWh/km = 250 Wh/km.
    assert_eq!(s2["lifetime"]["efficiency_wh_km"], 250.0);
    let (e1, e2) = (f(&s1["lifetime"]["efficiency_wh_km"]), 250.0);
    let (d1, d2) = (f(&s1["lifetime"]["distance_km"]), f(&s2["lifetime"]["distance_km"]));
    let combined = f(&all["lifetime"]["efficiency_wh_km"]);
    let expect = (e1 * d1 + e2 * d2) / (d1 + d2);
    assert!((combined - expect).abs() < 1.5, "{combined} vs {expect}");

    // Filtering: order follows Car[], duplicates ignored.
    let only2 = get(&app, &format!("/api/v1/garage/summary?car_ids={CAR2}")).await;
    assert_eq!(only2["car_ids"], json!([CAR2]));
    assert_eq!(only2["lifetime"], s2["lifetime"]);
    assert_eq!(only2["last_30d"], s2["last_30d"]);
    let both = get(&app, &format!("/api/v1/garage/summary?car_ids={CAR2},1,{CAR2}")).await;
    assert_eq!(both["car_ids"], json!([1, CAR2]));
    assert_eq!(both["lifetime"], all["lifetime"]);

    // Errors.
    let (s, v) = call(&app, Method::GET, "/api/v1/garage/summary?car_ids=1,999", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    for bad in ["1,,2", "abc", "0", "-1", "1;2", "1,2,"] {
        let (s, v) = call(&app, Method::GET, &format!("/api/v1/garage/summary?car_ids={bad}"), None).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}: {v}");
        assert_eq!(v["error"]["code"], "invalid_request");
    }
    let many = (1..=101).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let (s, _) = call(&app, Method::GET, &format!("/api/v1/garage/drives/stats?car_ids={many}"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, Method::GET, "/api/v1/garage/summary?nope=1", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Drive stats: one car equals the per-car endpoint; the set is the merge.
    let g = get(&app, &format!("/api/v1/garage/drives/stats?car_ids={CAR2}&bucket=week")).await;
    let mut p = get(&app, &format!("/api/v1/cars/{CAR2}/drives/stats?bucket=week")).await;
    assert_eq!(g["car_ids"], json!([CAR2]));
    assert_eq!(g["by_car"].as_array().unwrap().len(), 1);
    assert_eq!(g["by_car"][0]["car_id"], CAR2);
    assert_eq!(g["by_car"][0]["drives"], 3);
    assert_eq!(g["by_car"][0]["efficiency_wh_km"], 250.0);
    let mut gg = g.clone();
    gg.as_object_mut().unwrap().remove("car_ids");
    gg.as_object_mut().unwrap().remove("by_car");
    p.as_object_mut().unwrap().remove("car_ids");
    assert_eq!(gg, p);
    let ga = get(&app, "/api/v1/garage/drives/stats").await;
    let p1 = get(&app, "/api/v1/cars/1/drives/stats").await;
    assert_eq!(ga["car_ids"], json!([1, CAR2]));
    assert_eq!(ga["totals"]["drives"].as_u64().unwrap(), p1["totals"]["drives"].as_u64().unwrap() + 3);
    assert_eq!(ga["by_car"][0]["drives"], p1["totals"]["drives"]);
    let sum: f64 = ga["by_car"].as_array().unwrap().iter().map(|c| f(&c["distance_km"])).sum();
    assert!((f(&ga["totals"]["distance_km"]) - sum).abs() < 0.02);
    let windowed = get(&app, &format!("/api/v1/garage/drives/stats?car_ids={CAR2}&from=2000-01-01")).await;
    assert_eq!(windowed["totals"]["drives"], 3);

    // Charge stats.
    let g = get(&app, &format!("/api/v1/garage/charges/stats?car_ids={CAR2}")).await;
    let mut p = get(&app, &format!("/api/v1/cars/{CAR2}/charges/stats")).await;
    assert_eq!(g["by_car"][0]["sessions"], 2);
    assert_eq!(g["by_car"][0]["energy_added_kwh"], 42.0);
    assert_eq!(g["by_car"][0]["cost"], 9.0);
    assert_eq!(g["by_car"][0]["avg_cost_per_kwh"], 0.3);
    let mut gg = g.clone();
    gg.as_object_mut().unwrap().remove("car_ids");
    gg.as_object_mut().unwrap().remove("by_car");
    p.as_object_mut().unwrap().remove("car_ids");
    assert_eq!(gg, p);
    let ga = get(&app, "/api/v1/garage/charges/stats").await;
    let p1 = get(&app, "/api/v1/cars/1/charges/stats").await;
    assert_eq!(ga["car_ids"], json!([1, CAR2]));
    assert_eq!(ga["totals"]["sessions"].as_u64().unwrap(), p1["totals"]["sessions"].as_u64().unwrap() + 2);
    assert_eq!(ga["by_car"][0]["sessions"], p1["totals"]["sessions"]);
    let (s, _) = call(&app, Method::GET, "/api/v1/garage/charges/stats?car_ids=1,999", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    cleanup(&pool).await;
}
