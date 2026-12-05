//! Geofence sync with a TeslaMateApi that serves the (proposed, unreleased) geofence endpoints
//! (docs/API.md "Data source: MyTeslaMate" → Geofences): a local axum mock implementing
//! `GET/POST /api/v1/geofences`, `GET/PUT/DELETE /api/v1/geofences/:id` with the write gate
//! (`ENABLE_GEOFENCE_WRITES` off → 403), against a scratch mirror database.
//! Skipped unless `TEST_DATABASE_URL` is set. Fake values only: car "Demo", the all-zero demo
//! VIN, San Francisco coordinates; the token is generated at run time.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, LazyLock, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicI64, AtomicU16, Ordering},
    },
};

use aperture::{AppState, build_router, config::Config, mirror, mirror::store, mqtt::LiveHub, settings::KvStore};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path as AxPath, State},
    http::{Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tower::ServiceExt;

const VIN: &str = "5YJ3E1EA0XF000000";
const HOME: (f64, f64) = (37.7694, -122.4862);
const FERRY: (f64, f64) = (37.7955, -122.3937);
const WRITES_OFF: &str = "geofence writes are disabled (set ENABLE_GEOFENCE_WRITES=true)";

static TOKEN: LazyLock<String> = LazyLock::new(|| {
    let mut b = [0u8; 12];
    getrandom::fill(&mut b).expect("random test token");
    format!("test-{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
});

// ------------------------------------------------------------------ mock TeslaMateApi

struct Up {
    /// The TeslaMateApi has the geofence routes.
    supported: AtomicBool,
    /// `ENABLE_GEOFENCE_WRITES=true`.
    writes: AtomicBool,
    /// Every endpoint answers 404 without a body (MyTeslaMate's add-on switched off).
    addon_off: AtomicBool,
    /// The next write fails with this status (0 = none).
    fail_next: AtomicU16,
    next_id: AtomicI64,
    geofences: StdMutex<BTreeMap<i64, Value>>,
    /// Writes received: (method, path, body).
    writes_seen: StdMutex<Vec<(String, String, Value)>>,
}

impl Up {
    fn new() -> Self {
        Self {
            supported: AtomicBool::new(false),
            writes: AtomicBool::new(false),
            addon_off: AtomicBool::new(false),
            fail_next: AtomicU16::new(0),
            next_id: AtomicI64::new(100),
            geofences: StdMutex::new(BTreeMap::new()),
            writes_seen: StdMutex::new(Vec::new()),
        }
    }

    fn put(&self, id: i64, name: &str, (lat, lon): (f64, f64), radius: i64, cost: Option<f64>) {
        self.geofences.lock().unwrap().insert(id, fence(id, name, lat, lon, radius, cost));
    }

    fn get(&self, id: i64) -> Option<Value> {
        self.geofences.lock().unwrap().get(&id).cloned()
    }

    fn last_write(&self) -> (String, String, Value) {
        self.writes_seen.lock().unwrap().last().cloned().expect("a write")
    }

    fn n_writes(&self) -> usize {
        self.writes_seen.lock().unwrap().len()
    }
}

fn fence(id: i64, name: &str, lat: f64, lon: f64, radius: i64, cost: Option<f64>) -> Value {
    json!({"geofence_id": id, "name": name, "latitude": lat, "longitude": lon, "radius": radius,
           "billing_type": "per_kwh", "cost_per_unit": cost, "session_fee": null,
           "inserted_at": "2026-11-01T09:00:00Z", "updated_at": "2026-11-01T09:00:00Z"})
}

fn ok(data: Value) -> Response {
    Json(json!({ "data": data })).into_response()
}

fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn units() -> Value {
    json!({"unit_of_length": "km", "unit_of_temperature": "C"})
}

fn drive() -> Value {
    json!({"drive_id": 101, "start_date": "2026-11-12T09:00:00Z", "end_date": "2026-11-12T09:30:00Z",
           "start_address": "Demo Home", "end_address": "Ferry Building",
           "odometer_details": {"odometer_start": 1000.0, "odometer_end": 1010.0, "odometer_distance": 10.0},
           "duration_min": 30, "speed_max": 80, "power_max": 100, "power_min": -30,
           "range_ideal": {"start_range": 400.0, "end_range": 390.0}, "range_rated": {"start_range": 380.0, "end_range": 370.0},
           "outside_temp_avg": 15.0, "inside_temp_avg": 20.0})
}

fn position(id: i64, date: &str, (lat, lon): (f64, f64)) -> Value {
    json!({"detail_id": id, "date": date, "latitude": lat, "longitude": lon, "speed": 30, "power": 10, "odometer": 1000.0,
           "battery_level": 80, "usable_battery_level": 80, "elevation": 10, "climate_info": {}, "battery_info": {}})
}

fn charge() -> Value {
    json!({"charge_id": 201, "start_date": "2026-11-12T10:00:00Z", "end_date": "2026-11-12T11:00:00Z", "address": "Demo Home",
           "charge_energy_added": 20.0, "charge_energy_used": 21.0, "cost": 0, "duration_min": 60,
           "battery_details": {"start_battery_level": 40, "end_battery_level": 80},
           "range_ideal": {"start_range": 150.0, "end_range": 300.0}, "range_rated": {"start_range": 140.0, "end_range": 290.0},
           "outside_temp_avg": 12.0, "odometer": 1010.0, "latitude": HOME.0, "longitude": HOME.1})
}

async fn api(State(m): State<Arc<Up>>, method: Method, AxPath(path): AxPath<String>, body: Bytes) -> Response {
    if m.addon_off.load(Ordering::SeqCst) {
        return (StatusCode::NOT_FOUND, "").into_response();
    }
    let car = json!({"car_id": 1, "car_name": "Demo"});
    if let Some(rest) = path.strip_prefix("geofences") {
        if !m.supported.load(Ordering::SeqCst) {
            return (StatusCode::NOT_FOUND, "404 page not found").into_response();
        }
        return geofences(&m, method, rest.trim_start_matches('/'), &body);
    }
    match path.as_str() {
        "globalsettings" => ok(json!({"settings": {"setting_id": 1, "account_info": {},
            "teslamate_units": {"unit_of_length": "km", "unit_of_temperature": "C"},
            "teslamate_webgui": {"preferred_range": "rated", "language": "en"}, "teslamate_urls": {}}})),
        "cars" => ok(json!({"cars": [{"car_id": 1, "name": "Demo",
            "car_details": {"eid": 1001, "vid": 2001, "vin": VIN, "model": "3", "trim_badging": "74D", "efficiency": 0.153},
            "car_exterior": {}, "car_settings": {}, "teslamate_details": {}, "teslamate_stats": {}}]})),
        "cars/1/drives" => ok(json!({"car": car, "drives": [drive()], "units": units()})),
        "cars/1/drives/101" => {
            let mut d = drive();
            d["drive_details"] = json!([position(5001, "2026-11-12T09:00:00Z", HOME), position(5002, "2026-11-12T09:30:00Z", FERRY)]);
            ok(json!({"car": car, "drive": d, "units": units()}))
        }
        "cars/1/charges" => ok(json!({"car": car, "charges": [charge()], "units": units()})),
        "cars/1/charges/201" => {
            let mut c = charge();
            c["charge_details"] = json!([]);
            ok(json!({"car": car, "charge": c, "units": units()}))
        }
        "cars/1/updates" => ok(json!({"car": car, "updates": null})),
        _ => (StatusCode::NOT_FOUND, Json(json!({"code": "PAGE_NOT_FOUND"}))).into_response(),
    }
}

/// The contract's geofence endpoints (writes gated, create → 201, list by name then id).
fn geofences(m: &Up, method: Method, id: &str, body: &[u8]) -> Response {
    if method == Method::GET {
        let all = m.geofences.lock().unwrap();
        if id.is_empty() {
            let mut list: Vec<Value> = all.values().cloned().collect();
            list.sort_by(|a, b| (a["name"].as_str(), a["geofence_id"].as_i64()).cmp(&(b["name"].as_str(), b["geofence_id"].as_i64())));
            return ok(json!({"geofences": list}));
        }
        return match id.parse::<i64>().ok().and_then(|i| all.get(&i).cloned()) {
            Some(g) => ok(json!({"geofence": g})),
            None => err(StatusCode::NOT_FOUND, "geofence not found"),
        };
    }
    let parsed: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    m.writes_seen.lock().unwrap().push((method.to_string(), id.to_string(), parsed.clone()));
    if !m.writes.load(Ordering::SeqCst) {
        return err(StatusCode::FORBIDDEN, WRITES_OFF);
    }
    match m.fail_next.swap(0, Ordering::SeqCst) {
        0 => {}
        413 => return (StatusCode::PAYLOAD_TOO_LARGE, "request body too large").into_response(),
        s => return err(StatusCode::from_u16(s).unwrap(), "database error"),
    }
    let gid: Option<i64> = id.parse().ok().filter(|i| *i > 0 && *i <= i64::from(i32::MAX));
    let mut all = m.geofences.lock().unwrap();
    match (method.as_str(), gid) {
        ("POST", None) if id.is_empty() => {
            let new = m.next_id.fetch_add(1, Ordering::SeqCst);
            let mut g = parsed;
            g["geofence_id"] = json!(new);
            g["inserted_at"] = json!("2026-12-01T10:00:00Z");
            g["updated_at"] = json!("2026-12-01T10:00:00Z");
            all.insert(new, g.clone());
            (StatusCode::CREATED, Json(json!({"data": {"geofence": g}}))).into_response()
        }
        ("PUT", Some(i)) => match all.get_mut(&i) {
            Some(g) => {
                for (k, v) in parsed.as_object().cloned().unwrap_or_default() {
                    g[k] = v;
                }
                g["updated_at"] = json!("2026-12-02T10:00:00Z");
                ok(json!({"geofence": g.clone()}))
            }
            None => err(StatusCode::NOT_FOUND, "geofence not found"),
        },
        ("DELETE", Some(i)) => match all.remove(&i) {
            Some(_) => ok(json!({"geofence_id": i})),
            None => err(StatusCode::NOT_FOUND, "geofence not found"),
        },
        _ => err(StatusCode::NOT_FOUND, "geofence not found"),
    }
}

async fn start_mock() -> (String, Arc<Up>) {
    aperture::egress::testing::allow_loopback();
    let m = Arc::new(Up::new());
    let app = Router::new().route("/api/v1/{*path}", any(api)).with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), m)
}

// ------------------------------------------------------------------ database + app

async fn exec(p: &PgPool, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).execute(p).await.unwrap();
}

struct Scratch {
    admin: PgPool,
    db: String,
    base: PgConnectOptions,
}

impl Scratch {
    async fn new() -> Option<Self> {
        let url = std::env::var("TEST_DATABASE_URL").ok()?;
        let base: PgConnectOptions = url.parse().unwrap();
        let admin = PgPoolOptions::new().max_connections(1).connect_with(base.clone().database("postgres")).await.unwrap();
        let db = format!("aperture_mirror_geo_{}", std::process::id());
        exec(&admin, &format!("DROP DATABASE IF EXISTS {db}")).await;
        exec(&admin, &format!("CREATE DATABASE {db}")).await;
        Some(Self { admin, db, base })
    }

    async fn pool(&self) -> PgPool {
        PgPoolOptions::new().max_connections(5).connect_with(self.base.clone().database(&self.db)).await.unwrap()
    }

    async fn drop(self) {
        exec(&self.admin, &format!("DROP DATABASE {} WITH (FORCE)", self.db)).await;
    }
}

async fn state(pool: &PgPool, base: &str) -> AppState {
    let token = TOKEN.clone();
    let env: HashMap<String, String> = [
        ("APERTURE_AUTH", "none"),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles"),
        ("APERTURE_SOURCE", "teslamateapi"),
        ("APERTURE_TMAPI_URL", "http://teslamateapi:8080"),
        ("APERTURE_TMAPI_AUTH", "bearer"),
        ("APERTURE_TMAPI_TOKEN", token.as_str()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let cfg = Config::from_lookup(|k| env.get(k).cloned()).unwrap();
    let kv = KvStore::init(Some(aperture::appdb::AppDb::shared(pool.clone())), false).await;
    AppState::new(cfg, Some(pool.clone()), Arc::new(LiveHub::new()), kv).with_mirror_test_base_url(base)
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn input(name: &str, (lat, lon): (f64, f64), radius: f64, cost: Option<f64>) -> Value {
    json!({"name": name, "latitude": lat, "longitude": lon, "radius": radius, "billing_type": "per_kwh",
           "cost_per_unit": cost, "session_fee": null})
}

fn schedule() -> Value {
    json!({"timezone": "America/Los_Angeles", "default": {"type": "per_kwh", "price": 0.25}, "rules": [], "session_fee": null})
}

/// (drive 101 start, drive 101 end, charge 201) geofence ids.
async fn assigned(pool: &PgPool) -> (Option<i32>, Option<i32>, Option<i32>) {
    let (s, e): (Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT start_geofence_id, end_geofence_id FROM drives WHERE id = 101").fetch_one(pool).await.unwrap();
    let c: Option<i32> = sqlx::query_scalar("SELECT geofence_id FROM charging_processes WHERE id = 201").fetch_one(pool).await.unwrap();
    (s, e, c)
}

/// (name, radius, cost_per_unit) of a local geofence.
async fn local(pool: &PgPool, id: i64) -> Option<(String, f64, Option<f64>)> {
    sqlx::query_as("SELECT name, radius::float8, cost_per_unit::float8 FROM geofences WHERE id = $1").bind(id).fetch_optional(pool).await.unwrap()
}

async fn geofence_mode(app: &Router) -> Value {
    call(app, Method::GET, "/api/v1/mirror", None).await.1["geofences"].clone()
}

async fn list(app: &Router) -> Vec<Value> {
    let (code, v) = call(app, Method::GET, "/api/v1/geofences", None).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    v.as_array().unwrap().clone()
}

fn find(list: &[Value], id: i64) -> Value {
    list.iter().find(|g| g["id"] == id).cloned().unwrap_or_else(|| panic!("geofence {id} in {list:?}"))
}

// ------------------------------------------------------------------ the test

/// One test for the whole flow: the egress switch and the mock are process-wide.
#[tokio::test]
async fn geofence_sync_end_to_end() {
    let Some(s) = Scratch::new().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let pool = s.pool().await;
    let (base, up) = start_mock().await;
    store::prepare_database(&pool, "teslamateapi").await.unwrap();
    let st = state(&pool, &base).await;
    let app = build_router(st.clone());

    // ---- 1. No geofence endpoints (a released TeslaMateApi): Aperture-only, as before.
    let sum = mirror::run_once(&st).await.unwrap();
    assert_eq!((sum.drives, sum.charges, sum.geofences), (1, 1, 0));
    assert_eq!(geofence_mode(&app).await, "aperture_only");
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences", Some(input("Ferry Building", FERRY, 60.0, None))).await;
    assert_eq!(code, StatusCode::CREATED, "{v}");
    assert_eq!((v["id"].as_i64(), v["origin"].as_str()), (Some(1), Some("aperture")));
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences", Some(input("Office", (37.79, -122.40), 40.0, None))).await;
    assert_eq!((code, v["id"].as_i64()), (StatusCode::CREATED, Some(2)), "{v}");
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1/tariff", Some(json!({"enabled": true, "schedule": schedule()}))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    st.kv.put("parking", json!({"hidden_geofence_ids": [1, 2], "min_stay_minutes": 5.0})).await;
    assert_eq!(assigned(&pool).await, (None, Some(1), None), "drive 101 ends at the Ferry Building");
    assert_eq!(up.n_writes(), 0, "nothing is sent upstream in aperture_only mode");

    // ---- 2. Add-on off (404 without a body everywhere): the run fails at /globalsettings;
    // the state is not mistaken for "no geofence endpoints" or anything else.
    up.supported.store(true, Ordering::SeqCst);
    up.addon_off.store(true, Ordering::SeqCst);
    assert!(mirror::run_once(&st).await.is_err());
    assert_eq!(geofence_mode(&app).await, "aperture_only");
    up.addon_off.store(false, Ordering::SeqCst);

    // ---- 3. Endpoints present, writes off: synced_read_only. TeslaMate's id 1 collides with the
    // Aperture-only Ferry Building, which is renumbered to max(local 2, upstream 5) + 1 = 6.
    up.put(1, "Home", HOME, 50, Some(0.32));
    up.put(5, "Gym", (37.76, -122.45), 30, None);
    let sum = mirror::run_once(&st).await.unwrap();
    assert_eq!(sum.geofences, 2);
    assert_eq!(sum.renumbered_geofences, vec![(1, 6)]);
    assert_eq!(geofence_mode(&app).await, "synced_read_only");
    let l = list(&app).await;
    assert_eq!(l.len(), 4);
    assert_eq!((find(&l, 1)["name"].as_str(), find(&l, 1)["origin"].as_str()), (Some("Home"), Some("teslamate")));
    assert_eq!((find(&l, 6)["name"].as_str(), find(&l, 6)["origin"].as_str()), (Some("Ferry Building"), Some("aperture")));
    assert_eq!(find(&l, 6)["tariff"]["enabled"], true, "the schedule moved with the renumbered geofence");
    assert_eq!(find(&l, 6)["tariff"]["geofence_id"], 6);
    assert_eq!(find(&l, 2)["origin"], "aperture");
    assert_eq!(find(&l, 5)["origin"], "teslamate");
    assert_eq!(assigned(&pool).await, (Some(1), Some(6), Some(1)), "references moved; Home assigned like TeslaMate would");
    assert_eq!(st.kv.get("parking").await.unwrap()["hidden_geofence_ids"], json!([6, 2]), "parking setting follows (cache too)");
    let seq_next: i64 = sqlx::query_scalar("SELECT nextval('geofences_id_seq')").fetch_one(&pool).await.unwrap();
    assert!(seq_next > 6, "sequence past max(id)");

    // ---- 4. Read-only: TeslaMate geofences refuse, Aperture-only ones stay editable.
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1", Some(input("Home sweet home", HOME, 50.0, Some(0.32)))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("geofences_read_only")), "{v}");
    assert_eq!(local(&pool, 1).await.unwrap().0, "Home");
    let (code, v) = call(&app, Method::DELETE, "/api/v1/geofences/5", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("geofences_read_only")));
    assert!(local(&pool, 5).await.is_some());
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1/tariff", Some(json!({"enabled": true, "schedule": schedule()}))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("geofences_read_only")), "would clear the flat price upstream");
    assert_eq!(local(&pool, 1).await.unwrap().2, Some(0.32));
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/2", Some(input("Office HQ", (37.79, -122.40), 40.0, None))).await;
    assert_eq!((code, v["name"].as_str(), v["origin"].as_str()), (StatusCode::OK, Some("Office HQ"), Some("aperture")));
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences/2/copy-to-teslamate", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("geofences_read_only")));
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences", Some(input("Cafe", (37.80, -122.41), 30.0, None))).await;
    assert_eq!((code, v["origin"].as_str()), (StatusCode::CREATED, Some("aperture")), "{v}");
    let cafe = v["id"].as_i64().unwrap();
    assert!(cafe > 6);
    assert_eq!(up.get(1).unwrap()["name"], "Home", "upstream untouched");

    // ---- 5. Writes turned on upstream: the next sync's probe sees it.
    up.writes.store(true, Ordering::SeqCst);
    mirror::run_once(&st).await.unwrap();
    assert_eq!(geofence_mode(&app).await, "synced");
    // MyTeslaMate's add-on switched off answers 404 everywhere: not mistaken for "no endpoints".
    up.addon_off.store(true, Ordering::SeqCst);
    assert!(mirror::run_once(&st).await.is_err());
    assert_eq!(geofence_mode(&app).await, "synced");
    assert_eq!(list(&app).await.len(), 5, "nothing deleted");
    up.addon_off.store(false, Ordering::SeqCst);

    // ---- 6. Update through the API: upstream first, the local row matches TeslaMate's answer.
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1", Some(input("Home sweet home", HOME, 80.0, Some(0.30)))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let (m, path, body) = up.last_write();
    assert_eq!((m.as_str(), path.as_str()), ("PUT", "1"));
    assert_eq!((body["name"].as_str(), body["radius"].as_i64(), body["cost_per_unit"].as_f64()), (Some("Home sweet home"), Some(80), Some(0.30)));
    assert_eq!(up.get(1).unwrap()["radius"], 80);
    assert_eq!(local(&pool, 1).await.unwrap(), ("Home sweet home".to_string(), 80.0, Some(0.30)));
    assert_eq!((v["origin"].as_str(), v["stats"]["charges"].as_i64()), (Some("teslamate"), Some(1)));

    // ---- 7. Tariff enable writes the cleared cost upstream; disable restores it.
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1/tariff", Some(json!({"enabled": true, "schedule": schedule()}))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["saved_flat"]["cost_per_unit"], 0.30);
    let (_, _, body) = up.last_write();
    assert!(body["cost_per_unit"].is_null() && body.as_object().unwrap().contains_key("cost_per_unit"), "{body}");
    assert!(up.get(1).unwrap()["cost_per_unit"].is_null());
    assert_eq!(local(&pool, 1).await.unwrap().2, None);
    let n = up.n_writes();
    let (code, _) = call(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": true, "schedule": schedule()}))).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(up.n_writes(), n, "an unpriced geofence's fields don't change: nothing sent");
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1/tariff", Some(json!({"enabled": false, "schedule": schedule()}))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(up.get(1).unwrap()["cost_per_unit"], 0.30);
    assert_eq!(local(&pool, 1).await.unwrap().2, Some(0.30));

    // ---- 8. Upstream failures (500 DB error, 413) change nothing locally.
    up.fail_next.store(500, Ordering::SeqCst);
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1", Some(input("Renamed", HOME, 80.0, Some(0.30)))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("teslamate_api_error")), "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("HTTP 500"));
    assert_eq!(local(&pool, 1).await.unwrap().0, "Home sweet home");
    let before = list(&app).await.len();
    up.fail_next.store(413, Ordering::SeqCst);
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences", Some(input("Library", (37.78, -122.41), 30.0, None))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("teslamate_api_error")), "{v}");
    assert_eq!(list(&app).await.len(), before);
    up.fail_next.store(500, Ordering::SeqCst);
    let (code, _) = call(&app, Method::DELETE, "/api/v1/geofences/5", None).await;
    assert_eq!(code, StatusCode::BAD_GATEWAY);
    assert!(local(&pool, 5).await.is_some(), "a failed upstream delete keeps the local row");
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/1", Some(input("Too big", HOME, 6000.0, None))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "TeslaMate's radius limit");

    // ---- 9. Create through the API: TeslaMate's id (201) is adopted.
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences", Some(input("Library", (37.78, -122.41), 30.0, Some(0.2)))).await;
    assert_eq!(code, StatusCode::CREATED, "{v}");
    assert_eq!((v["id"].as_i64(), v["origin"].as_str()), (Some(100), Some("teslamate")));
    assert_eq!(up.get(100).unwrap()["name"], "Library");
    assert_eq!(local(&pool, 100).await.unwrap(), ("Library".to_string(), 30.0, Some(0.2)));

    // ---- 10. Copy to TeslaMate: the Aperture-only Office (id 2) becomes TeslaMate's 101.
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences/2/copy-to-teslamate", None).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!((v["id"].as_i64(), v["origin"].as_str(), v["name"].as_str()), (Some(101), Some("teslamate"), Some("Office HQ")));
    assert!(local(&pool, 2).await.is_none());
    assert_eq!(up.get(101).unwrap()["name"], "Office HQ");
    assert_eq!(st.kv.get("parking").await.unwrap()["hidden_geofence_ids"], json!([6, 101]));
    let (code, v) = call(&app, Method::POST, "/api/v1/geofences/101/copy-to-teslamate", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("already_in_teslamate")));

    // ---- 11. Delete through the API.
    let (code, _) = call(&app, Method::DELETE, "/api/v1/geofences/5", None).await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    assert!(up.get(5).is_none() && local(&pool, 5).await.is_none());
    let (code, _) = call(&app, Method::DELETE, &format!("/api/v1/geofences/{cafe}"), None).await;
    assert_eq!(code, StatusCode::NO_CONTENT, "Aperture-only geofences are deleted locally");
    assert_eq!(up.last_write().0, "DELETE");
    assert_eq!(up.last_write().1, "5", "…without a request upstream");

    // ---- 12. Read sync: upstream deleted Home and added Home 2 around it; the schedule row of a
    // deleted geofence goes too, and the drives/charges follow TeslaMate's rule.
    exec(&pool, "INSERT INTO aperture.geofence_tariffs (geofence_id, schedule, enabled) VALUES (1, '{}'::jsonb, false) ON CONFLICT DO NOTHING").await;
    up.geofences.lock().unwrap().remove(&1);
    up.put(102, "Home 2", HOME, 120, None);
    mirror::run_once(&st).await.unwrap();
    assert!(local(&pool, 1).await.is_none());
    assert_eq!(assigned(&pool).await, (Some(102), Some(6), Some(102)));
    let orphan: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.geofence_tariffs WHERE geofence_id = 1").fetch_one(&pool).await.unwrap();
    assert_eq!(orphan, 0);
    // Moved upstream: the Ferry Building end stays (Aperture-only), Home 2 shrinks away from the charge.
    {
        let mut all = up.geofences.lock().unwrap();
        all.insert(102, fence(102, "Home 2", HOME.0 + 0.01, HOME.1, 50, None));
    }
    mirror::run_once(&st).await.unwrap();
    assert_eq!(assigned(&pool).await, (None, Some(6), None), "rows that left the moved circle are released");

    // ---- 13. Writes switched off again: a real write's 403 flips the mode at once.
    up.writes.store(false, Ordering::SeqCst);
    let (code, v) = call(&app, Method::PUT, "/api/v1/geofences/100", Some(input("Library 2", (37.78, -122.41), 30.0, None))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("geofences_read_only")));
    assert_eq!(geofence_mode(&app).await, "synced_read_only");
    assert_eq!(local(&pool, 100).await.unwrap().0, "Library");

    // ---- 14. A TeslaMateApi without the endpoints again: back to Aperture-only, nothing deleted.
    up.supported.store(false, Ordering::SeqCst);
    mirror::run_once(&st).await.unwrap();
    assert_eq!(geofence_mode(&app).await, "aperture_only");
    let l = list(&app).await;
    assert!(l.iter().all(|g| g["origin"] == "aperture"), "{l:?}");
    assert!(l.iter().any(|g| g["id"] == 100));

    pool.close().await;
    s.drop().await;
}
