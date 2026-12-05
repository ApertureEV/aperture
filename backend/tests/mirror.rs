//! TeslaMateApi mirror (docs/API.md "Data source: TeslaMateApi mirror"): a local axum mock
//! TeslaMateApi serving fake data in miles/°F (reached through the egress guard's loopback
//! test seam), against scratch databases created from `src/mirror/schema.sql`.
//! Skipped unless `TEST_DATABASE_URL` is set. Only fake values: car "Demo", the all-zero demo
//! VIN, San Francisco coordinates, an obviously fake token.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicU32, Ordering},
    },
};

use aperture::{
    AppState, build_router,
    config::Config,
    db::schema_check::{self, SchemaStatus},
    mirror::{self, store},
    mqtt::LiveHub,
    settings::KvStore,
};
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
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tower::ServiceExt;

const VIN: &str = "5YJ3E1EA0XF000000";
const TOKEN: &str = "test-tmapi-token-0000";
const UNITS: &str = r#"{"unit_of_length":"mi","unit_of_temperature":"F"}"#;

// ------------------------------------------------------------------ mock TeslaMateApi

#[derive(Default)]
struct Mock {
    /// Every `Authorization` header received.
    auth: StdMutex<Vec<String>>,
    /// Path → calls.
    calls: StdMutex<HashMap<String, u32>>,
    /// `startDate` values sent to the drives list.
    start_dates: StdMutex<Vec<String>>,
    /// 0 normal, 1 = every endpoint answers HTTP 200 `{"error"}`, 2 = 404 without a body.
    mode: AtomicU32,
}

impl Mock {
    fn count(&self, path: &str) -> u32 {
        self.calls.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

fn units() -> Value {
    serde_json::from_str(UNITS).unwrap()
}

fn drive(id: i64, start: &str, end: &str) -> Value {
    json!({
        "drive_id": id, "start_date": start, "end_date": end,
        "start_address": "Demo Home, San Francisco", "end_address": "Ferry Building, San Francisco",
        "odometer_details": {"odometer_start": 1000.0, "odometer_end": 1010.0, "odometer_distance": 10.0},
        "duration_min": 30, "duration_str": "00:30", "speed_max": 62, "speed_avg": 20.0, "power_max": 120, "power_min": -40,
        "battery_details": {"start_usable_battery_level": 80, "start_battery_level": 80, "end_usable_battery_level": 76,
                            "end_battery_level": 76, "reduced_range": false, "is_sufficiently_precise": true},
        "range_ideal": {"start_range": 250.0, "end_range": 240.0, "range_diff": 10.0},
        "range_rated": {"start_range": 240.0, "end_range": 230.0, "range_diff": 10.0},
        "outside_temp_avg": 68.0, "inside_temp_avg": 70.0, "energy_consumed_net": 2.5, "consumption_net": 250.0
    })
}

fn position(id: i64, date: &str, lat: f64, lon: f64, elevation: i64) -> Value {
    json!({
        "detail_id": id, "date": date, "latitude": lat, "longitude": lon, "speed": 31, "power": 12, "odometer": 1000.0,
        "battery_level": 80, "usable_battery_level": 80, "elevation": elevation,
        "climate_info": {"inside_temp": 70.0, "outside_temp": 50.0, "is_climate_on": true, "fan_status": 3,
                         "driver_temp_setting": 70.0, "passenger_temp_setting": 70.0,
                         "is_rear_defroster_on": false, "is_front_defroster_on": false},
        "battery_info": {"est_battery_range": 200.0, "ideal_battery_range": 250.0, "rated_battery_range": 240.0,
                         "battery_heater": false, "battery_heater_on": false, "battery_heater_no_power": null}
    })
}

fn charge() -> Value {
    json!({
        "charge_id": 201, "start_date": "2026-11-12T09:10:00-08:00", "end_date": "2026-11-12T09:40:00-08:00",
        "address": "Supercharger SoMa", "charge_energy_added": 30.5, "charge_energy_used": 32.0, "cost": 0,
        "duration_min": 30, "duration_str": "00:30",
        "battery_details": {"start_battery_level": 20, "end_battery_level": 80},
        "range_ideal": {"start_range": 50.0, "end_range": 200.0}, "range_rated": {"start_range": 45.0, "end_range": 190.0},
        "outside_temp_avg": 50.0, "odometer": 1010.0, "latitude": 37.7793, "longitude": -122.4193
    })
}

fn charge_point(id: i64, date: &str, soc: i64, kwh: f64) -> Value {
    json!({
        "detail_id": id, "date": date, "battery_level": soc, "usable_battery_level": soc, "charge_energy_added": kwh,
        "not_enough_power_to_heat": null,
        "charger_details": {"charger_actual_current": 300, "charger_phases": 0, "charger_pilot_current": 0,
                            "charger_power": 120, "charger_voltage": 400},
        "battery_info": {"ideal_battery_range": 60.0, "rated_battery_range": 55.0, "battery_heater": false,
                         "battery_heater_on": false, "battery_heater_no_power": null},
        "conn_charge_cable": "IEC", "fast_charger_info": {"fast_charger_present": true, "fast_charger_brand": "Tesla",
                                                          "fast_charger_type": "Supercharger"},
        "outside_temp": 50.0
    })
}

fn ok(data: Value) -> Response {
    Json(json!({ "data": data })).into_response()
}

async fn api(State(m): State<Arc<Mock>>, h: HeaderMap, AxPath(path): AxPath<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    m.auth.lock().unwrap().push(h.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string());
    *m.calls.lock().unwrap().entry(path.clone()).or_default() += 1;
    match m.mode.load(Ordering::SeqCst) {
        1 => return Json(json!({"error": "Unable to load settings."})).into_response(),
        2 => return (StatusCode::NOT_FOUND, "").into_response(),
        _ => {}
    }
    let car = json!({"car_id": 1, "car_name": "Demo"});
    let page: u32 = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    match path.as_str() {
        "globalsettings" => ok(json!({"settings": {
            "setting_id": 1, "account_info": {"inserted_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"},
            "teslamate_units": {"unit_of_length": "mi", "unit_of_temperature": "F"},
            "teslamate_webgui": {"preferred_range": "rated", "language": "en"},
            "teslamate_urls": {"base_url": "https://example.invalid", "grafana_url": ""}}})),
        "cars" => ok(json!({"cars": [{
            "car_id": 1, "name": "Demo",
            "car_details": {"eid": 1001, "vid": 2001, "vin": VIN, "model": "3", "trim_badging": "74D", "efficiency": 0.153},
            "car_exterior": {"exterior_color": "MidnightSilver", "spoiler_type": "None", "wheel_type": "Pinwheel18"},
            "car_settings": {"suspend_min": 21, "suspend_after_idle_min": 15, "req_not_unlocked": false,
                             "free_supercharging": false, "use_streaming_api": true},
            "teslamate_details": {"inserted_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"},
            "teslamate_stats": {"total_charges": 1, "total_drives": 2, "total_updates": 1}}]})),
        "cars/1/drives" => {
            if let Some(s) = q.get("startDate") {
                m.start_dates.lock().unwrap().push(s.clone());
            }
            let drives = if page == 1 {
                json!([drive(102, "2026-11-12T10:00:00-08:00", "2026-11-12T10:30:00-08:00"),
                       drive(101, "2026-11-12T09:00:00-08:00", "2026-11-12T09:30:00-08:00")])
            } else {
                Value::Null
            };
            ok(json!({"car": car, "drives": drives, "units": units()}))
        }
        "cars/1/drives/101" => {
            let mut d = drive(101, "2026-11-12T09:00:00-08:00", "2026-11-12T09:30:00-08:00");
            d["drive_details"] = json!([
                position(5001, "2026-11-12T09:00:00-08:00", 37.7694, -122.4862, 10),
                position(5002, "2026-11-12T09:15:00-08:00", 37.7749, -122.4194, 25),
                position(5003, "2026-11-12T09:30:00-08:00", 37.7955, -122.3937, 5),
            ]);
            ok(json!({"car": car, "drive": d, "units": units()}))
        }
        // TeslaMateApi cannot load this one (a NULL it cannot scan): HTTP 200 + error.
        "cars/1/drives/102" => Json(json!({"error": "Unable to load drive."})).into_response(),
        "cars/1/charges" => {
            let charges = if page == 1 { json!([charge()]) } else { Value::Null };
            ok(json!({"car": car, "charges": charges, "units": units()}))
        }
        "cars/1/charges/201" => {
            let mut c = charge();
            c["charge_details"] = json!([
                charge_point(9001, "2026-11-12T09:11:00-08:00", 21, 0.5),
                charge_point(9002, "2026-11-12T09:39:00-08:00", 80, 30.5),
            ]);
            ok(json!({"car": car, "charge": c, "units": units()}))
        }
        "cars/1/updates" => {
            let updates = if page == 1 {
                json!([{"update_id": 301, "start_date": "2026-11-01T02:00:00-07:00", "end_date": "2026-11-01T02:30:00-07:00", "version": "2026.38.4 abcdef123456"}])
            } else {
                Value::Null
            };
            ok(json!({"car": car, "updates": updates}))
        }
        "cars/1/status" => ok(json!({"car": car, "status": {
            "display_name": "Demo", "state": "asleep", "state_since": "2026-11-12T22:00:00-08:00", "odometer": 1010.0,
            "car_status": {"healthy": true, "locked": true, "sentry_mode": false},
            "car_geodata": {"geofence": "Home", "location": {"latitude": 37.7694, "longitude": -122.4862}},
            "car_versions": {"version": "2026.38.4", "update_available": false, "update_version": ""},
            "driving_details": {"active_route": {"destination": ""}, "shift_state": "", "power": 0, "speed": 0},
            "climate_details": {"inside_temp": 68.0, "outside_temp": 50.0},
            "battery_details": {"rated_battery_range": 200.0, "battery_level": 80, "usable_battery_level": 80},
            "charging_details": {"plugged_in": false, "scheduled_charging_start_time": "0001-01-01T00:00:00Z"},
            "tpms_details": {"tpms_pressure_fl": 42.0}}, "units": {"unit_of_length": "mi", "unit_of_temperature": "F", "unit_of_pressure": "psi"}})),
        _ => (StatusCode::NOT_FOUND, Json(json!({"code": "PAGE_NOT_FOUND", "message": "Page not found"}))).into_response(),
    }
}

async fn start_mock() -> (String, Arc<Mock>) {
    aperture::egress::testing::allow_loopback();
    let m = Arc::new(Mock::default());
    let app = Router::new().route("/api/v1/{*path}", get(api)).with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), m)
}

// ------------------------------------------------------------------ databases

async fn exec(p: &PgPool, sql: String) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(p).await.unwrap();
}

/// A fresh, empty database for this test, dropped at the end.
struct Scratch {
    admin: PgPool,
    db: String,
    base: PgConnectOptions,
}

impl Scratch {
    async fn new(suffix: &str) -> Option<Self> {
        let url = std::env::var("TEST_DATABASE_URL").ok()?;
        let base: PgConnectOptions = url.parse().unwrap();
        let admin = PgPoolOptions::new().max_connections(1).connect_with(base.clone().database("postgres")).await.unwrap();
        let db = format!("aperture_mirror_{suffix}_{}", std::process::id());
        exec(&admin, format!("DROP DATABASE IF EXISTS {db}")).await;
        exec(&admin, format!("CREATE DATABASE {db}")).await;
        Some(Self { admin, db, base })
    }

    async fn pool(&self) -> PgPool {
        PgPoolOptions::new().max_connections(5).connect_with(self.base.clone().database(&self.db)).await.unwrap()
    }

    async fn drop(self) {
        exec(&self.admin, format!("DROP DATABASE {} WITH (FORCE)", self.db)).await;
    }
}

// ------------------------------------------------------------------ app

async fn state(pool: Option<&PgPool>, env: &[(&str, &str)], base: Option<&str>) -> AppState {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let kv = KvStore::init(pool.cloned().map(aperture::appdb::AppDb::shared), false).await;
    let st = AppState::new(cfg, pool.cloned(), Arc::new(LiveHub::new()), kv);
    match base {
        Some(b) => st.with_mirror_test_base_url(b),
        None => st,
    }
}

async fn call(app: &Router, method: Method, uri: &str) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let resp = app.clone().oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.02, "{a} != {b}");
}

const SELF_HOSTED_BEARER: &[(&str, &str)] = &[
    ("APERTURE_SOURCE", "teslamateapi"),
    ("APERTURE_TMAPI_URL", "http://teslamateapi:8080"),
    ("APERTURE_TMAPI_AUTH", "bearer"),
    ("APERTURE_TMAPI_TOKEN", TOKEN),
];

// ------------------------------------------------------------------ tests

/// The whole flow in one test: the egress switches and the mock are process-wide.
#[tokio::test]
async fn mirror_end_to_end() {
    let Some(s) = Scratch::new("e2e").await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let pool = s.pool().await;
    let (base, mock) = start_mock().await;

    // Empty database: everything created; then a no-op. TeslaMate's schema check passes.
    assert_eq!(store::prepare_database(&pool, "teslamateapi").await.unwrap(), store::Prepared::Created);
    assert_eq!(store::prepare_database(&pool, "teslamateapi").await.unwrap(), store::Prepared::Existing);
    let r = schema_check::check(&pool, true).await.unwrap();
    assert_eq!(r.status, SchemaStatus::Ok, "{}", schema_check::render(&r));
    assert_eq!(r.teslamate_schema_version.as_deref(), Some("20261102130000"));

    // An Aperture-only geofence around drive 101's end point (docs/API.md: assigned after each sync).
    exec(&pool, "INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at) \
                 VALUES (2, 'Ferry Building', 37.7955, -122.3937, 50, now(), now())".into()).await;

    // ---- first sync (self-hosted, bearer)
    let st = state(Some(&pool), SELF_HOSTED_BEARER, Some(&base)).await;
    let sum = mirror::run_once(&st).await.unwrap();
    let auto: (Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT start_geofence_id, end_geofence_id FROM drives WHERE id = 101").fetch_one(&pool).await.unwrap();
    assert_eq!(auto, (None, Some(2)), "mirrored rows get the geofence that contains them");
    assert_eq!((sum.cars, sum.drives, sum.charges, sum.updates), (1, 2, 1, 1));
    assert_eq!((sum.details, sum.detail_errors), (2, 1), "drive 102's detail fails upstream");
    let auths = mock.auth.lock().unwrap().clone();
    assert!(!auths.is_empty() && auths.iter().all(|a| a == &format!("Bearer {TOKEN}")), "{auths:?}");
    assert!(mock.start_dates.lock().unwrap().is_empty(), "the first run backfills everything");

    // Settings and car.
    let (len, temp): (String, String) =
        sqlx::query_as("SELECT unit_of_length::text, unit_of_temperature::text FROM settings").fetch_one(&pool).await.unwrap();
    assert_eq!((len.as_str(), temp.as_str()), ("mi", "F"), "display units kept as TeslaMate's settings");
    let (name, vin, eff): (String, String, f64) =
        sqlx::query_as("SELECT name, vin, efficiency FROM cars WHERE id = 1").fetch_one(&pool).await.unwrap();
    assert_eq!((name.as_str(), vin.as_str()), ("Demo", VIN));
    close(eff, 0.153);

    // Drives: metric, UTC, ids kept, positions + start/end position + addresses.
    type DriveRow = (chrono::NaiveDateTime, f64, f64, f64, f64, f64, Option<i32>, Option<i32>, f64, f64);
    let r: DriveRow = sqlx::query_as(
        "SELECT start_date, distance, speed_max::float8, outside_temp_avg::float8, start_rated_range_km::float8, start_km, \
           start_position_id, end_position_id, ascent::float8, descent::float8 FROM drives WHERE id = 101",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(r.0.to_string(), "2026-11-12 17:00:00");
    close(r.1, 16.09);
    close(r.2, 100.0);
    close(r.3, 20.0);
    close(r.4, 386.24);
    close(r.5, 1609.34);
    assert_eq!((r.6, r.7), (Some(5001), Some(5003)));
    assert_eq!((r.8, r.9), (15.0, 20.0));
    let (n, speed, temp): (i64, f64, f64) = sqlx::query_as(
        "SELECT count(*), max(speed)::float8, max(outside_temp)::float8 FROM positions WHERE drive_id = 101",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 3);
    close(speed, 50.0);
    close(temp, 10.0);
    let addrs: i64 = sqlx::query_scalar("SELECT count(*) FROM addresses").fetch_one(&pool).await.unwrap();
    assert_eq!(addrs, 3, "one row per distinct address string");

    // Charge: cost 0 = NULL, its own position, the curve.
    let (cost, pos, used, end_range): (Option<f64>, i32, f64, f64) = sqlx::query_as(
        "SELECT cost::float8, position_id, charge_energy_used::float8, end_rated_range_km::float8 FROM charging_processes WHERE id = 201",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((cost, pos), (None, -201));
    close(used, 32.0);
    close(end_range, 305.78);
    let (n, phases, brand): (i64, Option<i16>, Option<String>) = sqlx::query_as(
        "SELECT count(*), max(charger_phases), max(fast_charger_brand) FROM charges WHERE charging_process_id = 201",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((n, phases, brand.as_deref()), (2, None, Some("Tesla")));
    let upd: (String, chrono::NaiveDateTime) = sqlx::query_as("SELECT version, start_date FROM updates WHERE id = 301").fetch_one(&pool).await.unwrap();
    assert_eq!(upd.1.to_string(), "2026-11-01 09:00:00");

    // ---- Aperture sets cost and geofences; a second sync keeps them and refetches no detail.
    exec(&pool, "INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at) \
                 VALUES (1, 'Home', 37.7694, -122.4862, 50, now(), now())".into()).await;
    exec(&pool, "UPDATE charging_processes SET cost = 12.50, geofence_id = 1 WHERE id = 201; \
                 UPDATE drives SET start_geofence_id = 1, end_geofence_id = 1 WHERE id = 101".into()).await;
    let sum = mirror::run_once(&st).await.unwrap();
    assert_eq!((sum.details, sum.detail_errors), (0, 1), "only the failing detail is retried");
    assert_eq!((mock.count("cars/1/drives/101"), mock.count("cars/1/charges/201")), (1, 1));
    assert_eq!(mock.count("cars/1/drives/102"), 2);
    assert_eq!(mock.start_dates.lock().unwrap().as_slice(), ["2026-11-11T18:00:00Z"], "synced_through − 1 day");
    let (cost, gf): (Option<f64>, Option<i32>) =
        sqlx::query_as("SELECT cost::float8, geofence_id FROM charging_processes WHERE id = 201").fetch_one(&pool).await.unwrap();
    assert_eq!((cost, gf), (Some(12.5), Some(1)));
    let gfs: (Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT start_geofence_id, end_geofence_id FROM drives WHERE id = 101").fetch_one(&pool).await.unwrap();
    assert_eq!(gfs, (Some(1), Some(1)));
    // A third failure gives up on drive 102; the backfill then counts as complete.
    mirror::run_once(&st).await.unwrap();
    mirror::run_once(&st).await.unwrap();
    assert_eq!(mock.count("cars/1/drives/102"), 3);

    // ---- the normal API serves the mirrored data
    let app = build_router(st.clone());
    let (code, v) = call(&app, Method::GET, "/api/v1/cars/1/drives").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let d101 = items.iter().find(|d| d["id"] == 101).unwrap();
    close(d101["distance_km"].as_f64().unwrap(), 16.09);
    assert_eq!(d101["start_date"], "2026-11-12T17:00:00Z");
    assert_eq!(d101["start"]["address"], "Demo Home, San Francisco");
    assert_eq!(d101["start"]["geofence_name"], "Home");
    assert_eq!(d101["start_battery_level"], 80.0);
    let (code, v) = call(&app, Method::GET, "/api/v1/drives/101").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["path"].as_array().unwrap().len(), 3);
    let (code, v) = call(&app, Method::GET, "/api/v1/charges/201").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["cost"], 12.5);
    assert_eq!(v["samples"].as_array().unwrap().len(), 2);
    let (code, v) = call(&app, Method::GET, "/api/v1/cars").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v[0]["name"], "Demo");
    assert_ne!(v[0]["vin"], VIN, "VIN masked");

    // Mirror status and Health.
    let (code, v) = call(&app, Method::GET, "/api/v1/mirror").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["source"], "teslamateapi");
    assert_eq!(v["host"], "teslamateapi");
    assert_eq!(v["auth"], "bearer");
    assert!(v["token_last4"].is_null(), "never part of a secret (#54)");
    assert_eq!(v["reachable"], true);
    assert!(v["blocked_reason"].is_null());
    assert_eq!(v["counts"], json!({"cars": 1, "drives": 2, "drives_with_path": 1, "charges": 1, "charges_with_curve": 1, "updates": 1}));
    assert_eq!(v["backfill_complete"], true);
    assert!(!v.to_string().contains(TOKEN));
    let (_, h) = call(&app, Method::GET, "/api/v1/health").await;
    assert_eq!(h["source"], "teslamateapi");

    // Sync now: 202, and 409 while a run holds the lock.
    let held = st.mirror.try_start().unwrap();
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/sync").await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("busy")));
    drop(held);
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/sync").await;
    assert_eq!(code, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["syncing"], true);
    for _ in 0..100 {
        if !st.mirror.is_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // ---- live: /status → the live hub (metric) and `states`.
    assert_eq!(mirror::live::poll_once(&st).await.unwrap(), 1);
    let live = st.live.get(1).await.unwrap();
    assert_eq!(live.state.as_deref(), Some("asleep"));
    close(live.odometer.unwrap(), 1625.43);
    close(live.inside_temp.unwrap(), 20.0);
    close(live.tpms_pressure_fl.unwrap(), 2.9);
    assert_eq!(live.geofence.as_deref(), Some("Home"));
    let states: Vec<(String, chrono::NaiveDateTime)> =
        sqlx::query_as("SELECT state::text, start_date FROM states WHERE car_id = 1").fetch_all(&pool).await.unwrap();
    assert_eq!(states.len(), 1);
    assert_eq!((states[0].0.as_str(), states[0].1.to_string().as_str()), ("asleep", "2026-11-13 06:00:00"));
    mirror::live::poll_once(&st).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM states").fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1, "no new row without a state change");

    // ---- TeslaMateApi errors: HTTP 200 {"error"} and the add-on being off.
    mock.mode.store(1, Ordering::SeqCst);
    let e = mirror::run_once(&st).await.unwrap_err();
    assert!(e.to_string().contains("Unable to load settings."), "{e}");
    let (_, v) = call(&app, Method::GET, "/api/v1/mirror").await;
    assert_eq!(v["reachable"], true);
    assert!(v["last_error"].as_str().unwrap().contains("Unable to load settings."));
    mock.mode.store(2, Ordering::SeqCst);
    let e = mirror::run_once(&st).await.unwrap_err();
    assert!(e.to_string().contains("add-on not enabled"), "{e}");
    mock.mode.store(0, Ordering::SeqCst);

    // ---- Basic auth: base64(user:token), never the token in the URL.
    mock.auth.lock().unwrap().clear();
    let basic = state(
        Some(&pool),
        &[
            ("APERTURE_SOURCE", "teslamateapi"),
            ("APERTURE_TMAPI_URL", "http://teslamateapi:8080"),
            ("APERTURE_TMAPI_AUTH", "basic"),
            ("APERTURE_TMAPI_USER", "demo"),
            ("APERTURE_TMAPI_TOKEN", TOKEN),
        ],
        Some(&base),
    )
    .await;
    mirror::run_once(&basic).await.unwrap();
    // base64("demo:test-tmapi-token-0000")
    let expected = "Basic ZGVtbzp0ZXN0LXRtYXBpLXRva2VuLTAwMDA=";
    assert!(mock.auth.lock().unwrap().iter().all(|a| a == expected));

    // ---- MyTeslaMate (external): blocked by Ultra Secure Mode, reachable again after.
    aperture::egress::select_tmapi_host("demo.api.myteslamate.com").unwrap();
    let ext = state(
        Some(&pool),
        &[
            ("APERTURE_SOURCE", "teslamateapi"),
            ("APERTURE_TMAPI_URL", "https://demo.api.myteslamate.com"),
            ("APERTURE_TMAPI_TOKEN", TOKEN),
        ],
        Some(&base),
    )
    .await;
    aperture::egress::set_internet_access(false);
    let e = mirror::run_once(&ext).await.unwrap_err();
    assert!(matches!(e, mirror::client::MirrorError::Blocked(_)), "{e}");
    let v = serde_json::to_value(mirror::status(&ext).await).unwrap();
    assert!(v["blocked_reason"].as_str().unwrap().contains("Ultra Secure Mode"), "{v}");
    assert_eq!(v["reachable"], false);
    assert_eq!(v["auth"], "basic");
    aperture::egress::set_internet_access(true);
    mock.auth.lock().unwrap().clear();
    mirror::run_once(&ext).await.unwrap();
    // Default user = the instance label.
    assert!(mock.auth.lock().unwrap().iter().all(|a| a == "Basic ZGVtbzp0ZXN0LXRtYXBpLXRva2VuLTAwMDA="));
    assert!(mirror::status(&ext).await.blocked_reason.is_none());

    pool.close().await;
    s.drop().await;
}

/// A database with TeslaMate's `schema_migrations` but no mirror marker is refused.
#[tokio::test]
async fn refuses_a_teslamate_database() {
    let Some(s) = Scratch::new("refuse").await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let pool = s.pool().await;
    let sql = std::fs::read_to_string(format!("{}/tests/fixtures/schema.sql", env!("CARGO_MANIFEST_DIR"))).unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    exec(&pool, "INSERT INTO schema_migrations (version, inserted_at) VALUES (20261102130000, now())".into()).await;
    let e = store::prepare_database(&pool, "teslamateapi").await.unwrap_err();
    assert!(e.to_string().contains("Refusing"), "{e}");
    // Nothing was written.
    let meta: bool = sqlx::query_scalar("SELECT to_regclass('aperture.mirror_meta') IS NOT NULL").fetch_one(&pool).await.unwrap();
    assert!(!meta);
    pool.close().await;
    s.drop().await;
}

/// `teslamate` mode: the status only names the source; sync does not exist.
#[tokio::test]
async fn teslamate_mode_has_no_mirror() {
    let st = state(None, &[], None).await;
    let app = build_router(st);
    let (code, v) = call(&app, Method::GET, "/api/v1/mirror").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["source"], "teslamate");
    assert!(v["host"].is_null() && v["auth"].is_null() && v["token_last4"].is_null());
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/sync").await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    let (_, h) = call(&app, Method::GET, "/api/v1/health").await;
    assert_eq!(h["source"], "teslamate");
}

/// `src/mirror/schema.sql` carries TeslaMate's layout verbatim from the CI-verified fixture,
/// and its `schema_migrations` row is the fixture's latest migration.
#[test]
fn mirror_schema_matches_fixture() {
    let fixture = std::fs::read_to_string(format!("{}/tests/fixtures/schema.sql", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let start = fixture.find("CREATE EXTENSION").unwrap();
    let end = fixture.find("-- TeslaMate keeps API tokens").unwrap();
    assert!(store::SCHEMA_SQL.contains(&fixture[start..end]), "copy tests/fixtures/schema.sql into src/mirror/schema.sql");
    let latest: String = fixture.split("migrations, up to ").nth(1).unwrap().chars().take_while(char::is_ascii_digit).collect();
    assert_eq!(latest.len(), 14);
    assert!(store::SCHEMA_SQL.contains(&format!("VALUES ({latest}, now())")), "schema_migrations row = {latest}");
}
