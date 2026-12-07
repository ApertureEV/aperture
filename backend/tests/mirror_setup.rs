//! First-run setup and the mirror config saved in Settings (docs/API.md "Data source:
//! MyTeslaMate (TeslaMateApi mirror)", "Configuration"): test, save, switch to mirror mode
//! without a restart, env wins, change instance (reset), disconnect, View-only, CSRF, Ultra
//! Secure Mode. A local axum mock TeslaMateApi (reached through the egress guard's loopback test
//! seam) and a scratch database as Aperture's own. The flow test is skipped unless
//! `TEST_DATABASE_URL` is set. Only fake values: instances "demo" / "other", car "Demo", the
//! all-zero demo VIN, an obviously fake password.

mod common;

use std::{collections::HashMap, sync::Arc};

use aperture::{
    AppState, appdb::AppDb, build_router, config::Config, egress, mirror, mqtt::LiveHub, settings::KvStore,
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path as AxPath, Query},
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

// Test credentials are generated per run (never literals in the repo).
static PASSWORD: std::sync::LazyLock<String> = std::sync::LazyLock::new(random_secret);
static NEW_PASSWORD: std::sync::LazyLock<String> = std::sync::LazyLock::new(random_secret);
static WRONG_PASSWORD: std::sync::LazyLock<String> = std::sync::LazyLock::new(random_secret);

fn random_secret() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("random test secret");
    b.iter().map(|x| format!("{x:02x}")).collect()
}
const VIN: &str = "5YJ3E1EA0XF000000";

// ------------------------------------------------------------------ mock TeslaMateApi

/// Basic auth `<user>:<password>`; the user picks the instance ("demo" → car 1 "Demo",
/// "other" → car 2 "Other"). Any other password → 401 (MyTeslaMate's gateway).
async fn api(h: HeaderMap, AxPath(path): AxPath<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    use base64::Engine;
    let auth = h.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
    let decoded = auth
        .strip_prefix("Basic ")
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let Some((user, pw)) = decoded.split_once(':') else { return StatusCode::UNAUTHORIZED.into_response() };
    if pw != PASSWORD.as_str() && pw != NEW_PASSWORD.as_str() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (id, name) = if user == "other" { (2, "Other") } else { (1, "Demo") };
    let car = json!({"car_id": id, "car_name": name});
    let first = q.get("page").is_none_or(|p| p == "1");
    let data = match path.as_str() {
        "globalsettings" => json!({"settings": {
            "setting_id": 1, "account_info": {"inserted_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"},
            "teslamate_units": {"unit_of_length": "mi", "unit_of_temperature": "F"},
            "teslamate_webgui": {"preferred_range": "rated", "language": "en"}}}),
        "cars" => json!({"cars": [{
            "car_id": id, "name": name,
            "car_details": {"eid": 1000 + id, "vid": 2000 + id, "vin": VIN, "model": "3", "trim_badging": "74D", "efficiency": 0.153},
            "car_exterior": {"exterior_color": "MidnightSilver", "spoiler_type": "None", "wheel_type": "Pinwheel18"},
            "car_settings": {"suspend_min": 21, "suspend_after_idle_min": 15, "req_not_unlocked": false,
                             "free_supercharging": false, "use_streaming_api": true}}]}),
        p if p.ends_with("/drives") => {
            let drives = if first {
                json!([{"drive_id": 100 + id, "start_date": "2026-11-12T09:00:00-08:00", "end_date": "2026-11-12T09:30:00-08:00",
                        "start_address": "Demo Home, San Francisco", "end_address": "Ferry Building, San Francisco",
                        "odometer_details": {"odometer_start": 1000.0, "odometer_end": 1010.0, "odometer_distance": 10.0},
                        "duration_min": 30, "speed_max": 62, "power_max": 120, "power_min": -40,
                        "battery_details": {"start_battery_level": 80, "end_battery_level": 76},
                        "range_rated": {"start_range": 240.0, "end_range": 230.0}}])
            } else {
                Value::Null
            };
            json!({"car": car, "drives": drives, "units": {"unit_of_length": "mi", "unit_of_temperature": "F"}})
        }
        p if p.ends_with("/charges") => json!({"car": car, "charges": null, "units": {}}),
        p if p.ends_with("/updates") => json!({"car": car, "updates": null}),
        p if p.contains("/drives/") => return Json(json!({"error": "Unable to load drive."})).into_response(),
        _ => return (StatusCode::NOT_FOUND, Json(json!({"code": "PAGE_NOT_FOUND"}))).into_response(),
    };
    Json(json!({ "data": data })).into_response()
}

async fn start_mock() -> String {
    egress::testing::allow_loopback();
    let app = Router::new().route("/api/v1/{*path}", get(api));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    format!("http://{addr}")
}

// ------------------------------------------------------------------ app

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
        let db = format!("aperture_setup_{}", std::process::id());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {db}"))).execute(&admin).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {db}"))).execute(&admin).await.unwrap();
        Some(Self { admin, db, base })
    }
    fn url(&self) -> String {
        let mut u = url::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        u.set_path(&format!("/{}", self.db));
        u.to_string()
    }
    async fn pool(&self) -> PgPool {
        PgPoolOptions::new().max_connections(5).connect_with(self.base.clone().database(&self.db)).await.unwrap()
    }
    async fn drop(self) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE {} WITH (FORCE)", self.db))).execute(&self.admin).await.unwrap();
    }
}

fn config(env: &[(&str, &str)], state_dir: Option<&std::path::Path>) -> Config {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // The test turns Ultra Secure Mode on from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    m.entry("APERTURE_RATE_LIMIT_STRICT_BURST".into()).or_insert_with(|| "1000".into());
    let _key = state_dir.map(|d| {
        m.insert("APERTURE_STATE_DIR".into(), d.display().to_string());
        common::with_master_key(&mut m, d)
    });
    Config::from_lookup(|k| m.get(k).cloned()).unwrap()
}

/// Like `main` on a first run: no TeslaMate database, Aperture's own (shared layout).
async fn first_run_state(pool: &PgPool, url: &str, dir: &std::path::Path, base: &str) -> AppState {
    let cfg = config(&[("APERTURE_DB_URL", url)], Some(dir));
    assert!(cfg.db.is_none() && cfg.app_db.is_some());
    let app = AppDb::shared(pool.clone());
    let kv = KvStore::init(Some(app.clone()), false).await;
    AppState::with_app_db(cfg, None, Some(app), Arc::new(LiveHub::new()), kv).with_mirror_test_base_url(base)
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    call_csrf(app, method, uri, body, true).await
}

async fn call_csrf(app: &Router, method: Method, uri: &str, body: Option<Value>, csrf: bool) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET && csrf {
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

fn input(instance: &str, password: &str) -> Value {
    json!({"url": format!("https://{instance}.api.myteslamate.com"), "auth": "basic", "user": null, "token": password})
}

// ------------------------------------------------------------------ tests

/// The whole flow in one test: the egress switches (internet access, the selected MyTeslaMate
/// host, loopback) are process-wide.
#[tokio::test]
async fn first_run_save_switch_change_disconnect() {
    let Some(s) = Scratch::new().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let pool = s.pool().await;
    let url = s.url();
    let dir = tempfile::tempdir().unwrap();
    let base = start_mock().await;
    let st = first_run_state(&pool, &url, dir.path(), &base).await;
    let app = build_router(st.clone());

    // ---- first run: nothing configured; the TeslaMate data is not there yet.
    let (code, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v, json!({"state": "unconfigured", "can_configure_mirror": true, "encryption": true, "view_only": false}));
    let (_, h) = call(&app, Method::GET, "/api/v1/health", None).await;
    assert_eq!(h["source"], "teslamate");
    let (code, _) = call(&app, Method::GET, "/api/v1/cars", None).await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
    let (_, m) = call(&app, Method::GET, "/api/v1/mirror", None).await;
    assert!(m["config_source"].is_null() && m["provider"].is_null() && m["host"].is_null(), "{m}");

    // ---- test: CSRF, validation, egress, wrong password, then success. Nothing is stored.
    let good = input("demo", PASSWORD.as_str());
    let (code, v) = call_csrf(&app, Method::POST, "/api/v1/mirror/test", Some(good.clone()), false).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("csrf")));
    for bad in [
        json!({"url": "https://demo.api.myteslamate.com/api/v1", "auth": "basic", "token": PASSWORD.as_str()}),
        json!({"url": "http://demo.api.myteslamate.com", "auth": "basic", "token": PASSWORD.as_str()}),
        json!({"url": "https://a.b.api.myteslamate.com", "auth": "basic", "token": PASSWORD.as_str()}),
        json!({"url": "https://demo.api.myteslamate.com", "auth": "basic", "token": "short"}),
        json!({"url": "https://demo.api.myteslamate.com", "auth": "basic", "token": PASSWORD.as_str(), "extra": 1}),
        json!({"url": "http://teslamateapi:8080", "auth": "basic", "token": PASSWORD.as_str()}),
    ] {
        let (code, v) = call(&app, Method::POST, "/api/v1/mirror/test", Some(bad.clone())).await;
        assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{bad}");
        assert!(!v.to_string().contains(PASSWORD.as_str()));
    }
    // A self-hosted TeslaMateApi must be on the private network.
    let public = json!({"url": "http://8.8.8.8:8080", "auth": "bearer", "token": PASSWORD.as_str()});
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/test", Some(public)).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("egress_blocked")), "{v}");

    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/test", Some(input("demo", WRONG_PASSWORD.as_str()))).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!((v["ok"].as_bool(), v["error_code"].as_str()), (Some(false), Some("unauthorized")), "{v}");
    assert_eq!(v["provider"], "myteslamate");
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/test", Some(good.clone())).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        v,
        json!({"ok": true, "provider": "myteslamate", "cars": [{"id": 1, "name": "Demo"}],
               "units": {"length": "mi", "temperature": "F"}, "error": null, "error_code": null})
    );
    assert!(egress::selected_tmapi_host().is_none(), "the dry run selects no host");
    assert!(st.kv.get("tmapi").await.is_none() && !dir.path().join("secrets.age").exists(), "the dry run stores nothing");
    let (_, m) = call(&app, Method::GET, "/api/v1/mirror", None).await;
    assert!(m["reachable"].is_null(), "the dry run leaves the status alone: {m}");

    // ---- Ultra Secure Mode blocks MyTeslaMate: the test reports it, saving refuses.
    let (code, _) = call(&app, Method::PUT, "/api/v1/security", Some(json!({"ultra_secure": true}))).await;
    assert_eq!(code, StatusCode::OK);
    let (_, v) = call(&app, Method::POST, "/api/v1/mirror/test", Some(good.clone())).await;
    assert_eq!((v["ok"].as_bool(), v["error_code"].as_str()), (Some(false), Some("blocked")), "{v}");
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(good.clone())).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("mirror_test_failed")), "{v}");
    assert!(st.db().is_none() && !st.mirror.enabled());
    let (code, _) = call(&app, Method::PUT, "/api/v1/security", Some(json!({"ultra_secure": false, "confirm": true}))).await;
    assert_eq!(code, StatusCode::OK);

    // ---- View-only mode blocks every mirror write.
    let (code, _) = call(&app, Method::PUT, "/api/v1/security", Some(json!({"view_only": true}))).await;
    assert_eq!(code, StatusCode::OK);
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!(v["view_only"], true);
    for (m, uri, body) in [
        (Method::POST, "/api/v1/mirror/test", Some(good.clone())),
        (Method::PUT, "/api/v1/mirror/config", Some(good.clone())),
        (Method::DELETE, "/api/v1/mirror/config", None),
    ] {
        let (code, v) = call(&app, m.clone(), uri, body).await;
        assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("view_only")), "{m} {uri}");
    }
    let (code, _) = call(&app, Method::PUT, "/api/v1/security", Some(json!({"view_only": false, "confirm": true}))).await;
    assert_eq!(code, StatusCode::OK);

    // ---- save: switches to mirror mode without a restart.
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(good.clone())).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["source"], "teslamateapi");
    assert_eq!((v["provider"].as_str(), v["config_source"].as_str()), (Some("myteslamate"), Some("settings")));
    assert_eq!((v["host"].as_str(), v["user"].as_str(), v["auth"].as_str()), (Some("demo.api.myteslamate.com"), Some("demo"), Some("basic")));
    assert!(v["token_last4"].is_null(), "never part of a secret (#54)");
    assert!(!v.to_string().contains(PASSWORD.as_str()));
    assert_eq!(egress::selected_tmapi_host().as_deref(), Some("demo.api.myteslamate.com"));
    assert!(common::read_secrets(dir.path()).contains(&format!("APERTURE_TMAPI_TOKEN={}", PASSWORD.as_str())));
    let saved = st.kv.get("tmapi").await.unwrap();
    assert_eq!(saved, json!({"url": "https://demo.api.myteslamate.com", "auth": "basic", "user": "demo"}));
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!((v["state"].as_str(), v["can_configure_mirror"].as_bool()), (Some("myteslamate"), Some(true)));
    let (_, h) = call(&app, Method::GET, "/api/v1/health", None).await;
    assert_eq!(h["source"], "teslamateapi");
    assert!(h["egress"]["external"].as_array().unwrap().iter().any(|x| x == "demo.api.myteslamate.com"), "{h}");
    // The sync task picks the config up (run here directly), and the normal API serves the copy.
    mirror::run_once(&st).await.unwrap();
    let (code, v) = call(&app, Method::GET, "/api/v1/cars", None).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!((v[0]["id"].as_i64(), v[0]["name"].as_str()), (Some(1), Some("Demo")));
    let (code, v) = call(&app, Method::GET, "/api/v1/cars/1/drives", None).await;
    assert_eq!((code, v["items"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)), "{v}");

    // Aperture-only rows that a reset must keep: a geofence and an app setting.
    sqlx::query("INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at) VALUES (7, 'Home', 37.7694, -122.4862, 50, now(), now())")
        .execute(&pool)
        .await
        .unwrap();
    let (code, _) = call(&app, Method::PUT, "/api/v1/settings", Some(json!({"currency": "EUR"}))).await;
    assert_eq!(code, StatusCode::OK);

    // ---- same instance, new password: no reset needed, data kept.
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(input("demo", NEW_PASSWORD.as_str()))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert!(v["token_last4"].is_null() && !v.to_string().contains(NEW_PASSWORD.as_str()));
    assert_eq!(v["counts"]["cars"], 1);

    // ---- another instance: refused while the mirror holds data, then with reset.
    let other = input("other", PASSWORD.as_str());
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(other.clone())).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("mirror_not_empty")), "{v}");
    assert_eq!(egress::selected_tmapi_host().as_deref(), Some("demo.api.myteslamate.com"), "nothing changed");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM drives").fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1);
    // A run in progress blocks the switch.
    let held = st.mirror.try_start().unwrap();
    let mut with_reset = other.clone();
    with_reset["reset"] = json!(true);
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(with_reset.clone())).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("busy")), "{v}");
    drop(held);
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(with_reset)).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!((v["host"].as_str(), v["counts"]["cars"].as_i64()), (Some("other.api.myteslamate.com"), Some(0)));
    assert_eq!(egress::selected_tmapi_host().as_deref(), Some("other.api.myteslamate.com"));
    let geofences: i64 = sqlx::query_scalar("SELECT count(*) FROM geofences").fetch_one(&pool).await.unwrap();
    assert_eq!(geofences, 1, "Aperture-only geofences are kept");
    let (_, set) = call(&app, Method::GET, "/api/v1/settings", None).await;
    assert_eq!(set["app"]["currency"], "EUR", "Aperture's own tables are kept");
    mirror::run_once(&st).await.unwrap();
    let ids: Vec<i16> = sqlx::query_scalar("SELECT id FROM cars ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(ids, [2], "only the new instance's car");

    // ---- a restart with the saved config: mirror mode at once (same database, state dir, key).
    let st2 = first_run_state(&pool, &url, dir.path(), &base).await;
    assert!(st2.db().is_none());
    mirror::setup::load_on_startup(&st2).await;
    assert!(st2.db().is_some());
    let app2 = build_router(st2.clone());
    let (_, v) = call(&app2, Method::GET, "/api/v1/mirror", None).await;
    assert_eq!((v["host"].as_str(), v["config_source"].as_str()), (Some("other.api.myteslamate.com"), Some("settings")), "{v}");

    // ---- disconnect: forgets the config, keeps the data.
    let (code, v) = call(&app, Method::DELETE, "/api/v1/mirror/config", None).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert!(v["config_source"].is_null() && v["host"].is_null(), "{v}");
    assert_eq!(v["source"], "teslamate");
    assert!(egress::selected_tmapi_host().is_none());
    let left = if dir.path().join("secrets.age").exists() { common::read_secrets(dir.path()) } else { String::new() };
    assert!(!left.contains("APERTURE_TMAPI_TOKEN"));
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!(v["state"], "unconfigured");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM cars").fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1, "the mirrored data stays");
    let (code, v) = call(&app, Method::POST, "/api/v1/mirror/sync", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    let (code, v) = call(&app, Method::DELETE, "/api/v1/mirror/config", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    // Saving the same instance again resumes without a reset.
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(other)).await;
    assert_eq!((code, v["counts"]["cars"].as_i64()), (StatusCode::OK, Some(1)), "{v}");

    pool.close().await;
    s.drop().await;
}

/// `APERTURE_TMAPI_*` wins: shown read-only (`config_source` env / file), never changed by the UI.
#[tokio::test]
async fn env_config_wins() {
    let env = [
        ("APERTURE_SOURCE", "teslamateapi"),
        ("APERTURE_TMAPI_URL", "http://teslamateapi:8080"),
        ("APERTURE_TMAPI_AUTH", "bearer"),
        ("APERTURE_TMAPI_TOKEN", PASSWORD.as_str()),
    ];
    let st = AppState::new(config(&env, None), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    let app = build_router(st);
    let (_, v) = call(&app, Method::GET, "/api/v1/mirror", None).await;
    assert_eq!((v["config_source"].as_str(), v["provider"].as_str()), (Some("env"), Some("teslamateapi")), "{v}");
    assert!(v["user"].is_null());
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!((v["state"].as_str(), v["can_configure_mirror"].as_bool()), (Some("teslamateapi"), Some(false)));
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(input("demo", PASSWORD.as_str()))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("set_via_env")), "{v}");
    let (code, v) = call(&app, Method::DELETE, "/api/v1/mirror/config", None).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("set_via_env")), "{v}");

    // The token from APERTURE_TMAPI_TOKEN_FILE: source "file".
    let f = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(f.path(), format!("{}\n", PASSWORD.as_str())).unwrap();
    let path = f.path().display().to_string();
    let env = [env[0], env[1], env[2], ("APERTURE_TMAPI_TOKEN_FILE", path.as_str())];
    let st = AppState::new(config(&env, None), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    let (_, v) = call(&build_router(st), Method::GET, "/api/v1/mirror", None).await;
    assert_eq!(v["config_source"], "file");
}

/// Self-hosted TeslaMate (`DATABASE_*`) can't be switched from the UI; without Aperture's own
/// database there is nowhere to keep a mirror; without a master key nothing is saved.
#[tokio::test]
async fn cannot_configure_without_prerequisites() {
    let tm = config(&[("DATABASE_HOST", "database")], None);
    let st = AppState::new(tm, None, Arc::new(LiveHub::new()), KvStore::memory_only());
    let app = build_router(st);
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!((v["state"].as_str(), v["can_configure_mirror"].as_bool()), (Some("teslamate"), Some(false)));
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(input("demo", PASSWORD.as_str()))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("teslamate_mode")), "{v}");

    let st = AppState::new(config(&[], None), None, Arc::new(LiveHub::new()), KvStore::memory_only());
    let app = build_router(st);
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!(v, json!({"state": "unconfigured", "can_configure_mirror": false, "encryption": false, "view_only": false}));
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(input("demo", PASSWORD.as_str()))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("no_app_database")), "{v}");

    // Aperture's database (never connected here) but no master key.
    let cfg = config(&[("APERTURE_DB_URL", "postgres://aperture@127.0.0.1:9/aperture")], None);
    let app_db = AppDb::shared(PgPoolOptions::new().connect_lazy_with(cfg.app_db.clone().unwrap()));
    let st = AppState::with_app_db(cfg, None, Some(app_db), Arc::new(LiveHub::new()), KvStore::memory_only());
    let app = build_router(st);
    let (_, v) = call(&app, Method::GET, "/api/v1/setup", None).await;
    assert_eq!((v["can_configure_mirror"].as_bool(), v["encryption"].as_bool()), (Some(true), Some(false)));
    let (code, v) = call(&app, Method::PUT, "/api/v1/mirror/config", Some(input("demo", PASSWORD.as_str()))).await;
    assert_eq!((code, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("encryption_key_missing")), "{v}");
}

/// The test and save routes use the strict per-client rate limit (like login and Ion chat).
#[tokio::test]
async fn mirror_test_is_rate_limited() {
    let cfg = config(&[("APERTURE_RATE_LIMIT_STRICT_PER_MIN", "2"), ("APERTURE_RATE_LIMIT_STRICT_BURST", "2")], None);
    let app = build_router(AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only()));
    let bad = json!({"url": "ftp://x", "auth": "basic", "token": PASSWORD.as_str()});
    let mut codes = vec![];
    for _ in 0..3 {
        codes.push(call(&app, Method::POST, "/api/v1/mirror/test", Some(bad.clone())).await.0);
    }
    assert_eq!(codes, [StatusCode::BAD_REQUEST, StatusCode::BAD_REQUEST, StatusCode::TOO_MANY_REQUESTS]);
}
