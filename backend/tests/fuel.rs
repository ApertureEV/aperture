//! Fuel prices (EIA) and exchange rates (ECB): a local axum mock of both APIs
//! serving the fixtures in `tests/fixtures/{eia,ecb}`, reached through the egress
//! test seam (`egress::testing::allow_loopback`), against the throwaway Postgres.
//! DB tests are skipped unless `TEST_DATABASE_URL` is set. Only fake keys are used.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use aperture::{
    AppState, build_router,
    config::Config,
    egress::{self, Purpose},
    fuel,
    mqtt::LiveHub,
    settings::KvStore,
};
use axum::{
    Router,
    body::Body,
    extract::{Query, State},
    http::{Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

/// The egress switches are process-wide: tests in this file run one at a time.
static LOCK: Mutex<()> = Mutex::const_new(());
const KEY: &str = "eia_test_xxxxxxxxxxxx";
const WRONG_KEY: &str = "eia_test_wrongwrongwrong";
const EIA_FIXTURE: &str = include_str!("fixtures/eia/gnd-weekly.json");
const ECB_DAILY: &str = include_str!("fixtures/ecb/eurofxref-daily.xml");
const ECB_90D: &str = include_str!("fixtures/ecb/eurofxref-hist-90d.xml");

// ------------------------------------------------------------------ mock

#[derive(Default)]
struct Mock {
    eia_calls: AtomicU32,
    ecb_daily: AtomicU32,
    ecb_hist: AtomicU32,
}

async fn eia(State(m): State<Arc<Mock>>, Query(q): Query<HashMap<String, String>>) -> Response {
    m.eia_calls.fetch_add(1, Ordering::SeqCst);
    if q.get("api_key").map(String::as_str) != Some(KEY) {
        return (StatusCode::FORBIDDEN, axum::Json(json!({"error": "API_KEY_INVALID: an invalid api_key was supplied", "code": 403})))
            .into_response();
    }
    for (k, want) in [("frequency", "weekly"), ("data[0]", "value"), ("facets[duoarea][]", "NUS"), ("length", "5000")] {
        if q.get(k).map(String::as_str) != Some(want) {
            return (StatusCode::BAD_REQUEST, axum::Json(json!({"error": format!("bad {k}")}))).into_response();
        }
    }
    let body = match q.get("facets[product][]").map(String::as_str) {
        Some("EPMR") => EIA_FIXTURE.to_string(),
        // Premium: the same weeks, 0.80 $/gal higher.
        Some("EPMP") => EIA_FIXTURE
            .replace("\"EPMR\"", "\"EPMP\"")
            .replace("\"3.105\"", "\"3.905\"")
            .replace("\"3.071\"", "\"3.871\"")
            .replace(" 3.042,", " 3.842,")
            .replace("\"3.012\"", "\"3.812\""),
        _ => return (StatusCode::BAD_REQUEST, "product").into_response(),
    };
    ([("content-type", "application/json")], body).into_response()
}

async fn ecb_daily(State(m): State<Arc<Mock>>) -> Response {
    m.ecb_daily.fetch_add(1, Ordering::SeqCst);
    ([("content-type", "text/xml")], ECB_DAILY).into_response()
}

async fn ecb_hist(State(m): State<Arc<Mock>>) -> Response {
    m.ecb_hist.fetch_add(1, Ordering::SeqCst);
    ([("content-type", "text/xml")], ECB_90D).into_response()
}

async fn start_mock() -> (String, String, Arc<Mock>) {
    egress::testing::allow_loopback();
    let m = Arc::new(Mock::default());
    let app = Router::new()
        .route("/v2/petroleum/pri/gnd/data/", get(eia))
        .route("/ecb/eurofxref-daily.xml", get(ecb_daily))
        .route("/ecb/eurofxref-hist-90d.xml", get(ecb_hist))
        .route("/ecb/eurofxref-hist.xml", get(ecb_hist))
        .with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}/v2"), format!("http://{addr}/ecb"), m)
}

// ------------------------------------------------------------------ app

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn state(pool: Option<PgPool>, dir: &Path, eia: &str, ecb: &str, env: &[(&str, &str)]) -> AppState {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    m.insert("APERTURE_STATE_DIR".into(), dir.display().to_string());
    let _key = common::with_master_key(&mut m, dir);
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    // App settings in memory only; the fuel caches go to Aperture's test database.
    let own = match &pool {
        Some(p) => Some(common::app_db(p).await),
        None => None,
    };
    AppState::with_app_db(cfg, pool, own, Arc::new(LiveHub::new()), KvStore::memory_only()).with_fuel_base_urls(eia, ecb)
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

async fn put_settings(app: &Router, body: Value) -> Value {
    let (s, v, _) = call(app, Method::PUT, "/api/v1/insights/settings", Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

async fn reset(pool: &PgPool) {
    let own = common::app_db(pool).await;
    fuel::store::ensure_schema(&own).await.unwrap();
    sqlx::query("DELETE FROM aperture.fuel_prices").execute(own.pg()).await.unwrap();
    sqlx::query("DELETE FROM aperture.fx_rates").execute(own.pg()).await.unwrap();
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

// ------------------------------------------------------------------ tests

/// Both switches default to off; off means no client can be built and nothing is fetched.
#[tokio::test]
async fn toggles_off_block_clients() {
    let _g = LOCK.lock().await;
    let (eia_base, ecb_base, m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    common::write_legacy(dir.path(), &format!("APERTURE_EIA_API_KEY={KEY}\n"));
    let st = state(None, dir.path(), &eia_base, &ecb_base, &[]).await;
    let app = build_router(st.clone());

    let s = put_settings(&app, json!({})).await;
    assert_eq!((s["eia_enabled"].as_bool(), s["ecb_enabled"].as_bool()), (Some(false), Some(false)));
    assert!(!egress::public_data_enabled(Purpose::EiaFuel));
    assert!(!egress::public_data_enabled(Purpose::EcbFx));
    assert!(egress::external(Purpose::EiaFuel).is_err());
    assert!(egress::external(Purpose::EcbFx).is_err());
    let key = aperture::secrets_file::Secret::new(KEY);
    let e = st.fuel.fetch_eia(&key, fuel::eia::EiaArea::Us, fuel::classes::FuelGrade::Regular, chrono::NaiveDate::MIN).await.unwrap_err();
    assert!(e.contains("not enabled"), "{e}");
    assert!(!e.contains(KEY));
    assert!(st.fuel.fetch_ecb("eurofxref-daily.xml").await.is_err());
    assert_eq!(m.eia_calls.load(Ordering::SeqCst) + m.ecb_daily.load(Ordering::SeqCst), 0, "nothing reached the mock");

    // On: clients exist and reach the (mock) host.
    put_settings(&app, json!({"eia_enabled": true, "ecb_enabled": true})).await;
    assert!(egress::external(Purpose::EiaFuel).is_ok() && egress::external(Purpose::EcbFx).is_ok());
    let rows = st.fuel.fetch_eia(&key, fuel::eia::EiaArea::Us, fuel::classes::FuelGrade::Regular, chrono::NaiveDate::MIN).await.unwrap();
    assert_eq!(rows.len(), 4);
    let rates = st.fuel.fetch_ecb("eurofxref-daily.xml").await.unwrap();
    assert!(rates.iter().any(|r| r.currency == "USD"));

    // Off again: an existing setting change blocks the very next request.
    put_settings(&app, json!({"eia_enabled": false, "ecb_enabled": false})).await;
    assert!(egress::external(Purpose::EiaFuel).is_err() && egress::external(Purpose::EcbFx).is_err());
    let before = m.eia_calls.load(Ordering::SeqCst);
    assert!(st.fuel.fetch_eia(&key, fuel::eia::EiaArea::Us, fuel::classes::FuelGrade::Regular, chrono::NaiveDate::MIN).await.is_err());
    assert_eq!(m.eia_calls.load(Ordering::SeqCst), before);

    // Unknown enum values are rejected.
    let (s, _, _) = call(&app, Method::PUT, "/api/v1/insights/settings", Some(json!({"eia_area": "MARS"}))).await;
    assert!(s.is_client_error(), "{s}");
    let (s, _, _) = call(&app, Method::PUT, "/api/v1/insights/settings", Some(json!({"vehicle_mode": "class"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "class mode needs a class");
}

#[tokio::test]
async fn eia_key_is_write_only() {
    let _g = LOCK.lock().await;
    let (eia_base, ecb_base, _m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    let st = state(None, dir.path(), &eia_base, &ecb_base, &[]).await;
    let app = build_router(st);

    let (s, v, _) = call(&app, Method::GET, "/api/v1/insights/fuel", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["eia"]["key"]["configured"], false);
    assert_eq!(v["classes"].as_array().unwrap().len(), 5);
    assert_eq!(v["areas"][0]["id"], "NUS");
    assert_eq!(v["price"]["source"], "manual");

    for bad in ["short", "has spaces in it", "bad\nnewline-key"] {
        let (s, _, _) = call(&app, Method::PUT, "/api/v1/insights/fuel", Some(json!({"eia_api_key": bad}))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let (s, v, raw) = call(&app, Method::PUT, "/api/v1/insights/fuel", Some(json!({"eia_api_key": KEY}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(!raw.contains(KEY), "the key is never returned");
    assert_eq!(v["eia"]["key"]["configured"], true);
    assert_eq!(v["eia"]["key"]["source"], "settings");
    assert!(v["eia"]["key"]["last4"].is_null(), "last4 is never returned (#54)");
    let file = common::read_secrets(dir.path());
    assert!(file.contains(&format!("APERTURE_EIA_API_KEY={KEY}")));
    let (s, _, _) = call(&app, Method::PUT, "/api/v1/insights/fuel", Some(json!({"eia_api_key": KEY, "clear_eia_key": true}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, v, _) = call(&app, Method::PUT, "/api/v1/insights/fuel", Some(json!({"clear_eia_key": true}))).await;
    assert_eq!(v["eia"]["key"]["configured"], false);

    // Env wins and is read-only.
    let dir2 = tempfile::tempdir().unwrap();
    let app2 = build_router(state(None, dir2.path(), &eia_base, &ecb_base, &[("APERTURE_EIA_API_KEY", KEY)]).await);
    let (_, v, _) = call(&app2, Method::GET, "/api/v1/insights/fuel", None).await;
    assert_eq!(v["eia"]["key"]["source"], "env");
    let (s, v, _) = call(&app2, Method::PUT, "/api/v1/insights/fuel", Some(json!({"eia_api_key": KEY}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("key_set_via_env")));
}

#[tokio::test]
async fn eia_and_ecb_sync_and_savings() {
    let Some(pool) = pool().await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (eia_base, ecb_base, m) = start_mock().await;
    let dir = tempfile::tempdir().unwrap();
    common::write_legacy(dir.path(), &format!("APERTURE_EIA_API_KEY={WRONG_KEY}\n"));
    let st = state(Some(pool.clone()), dir.path(), &eia_base, &ecb_base, &[]).await;
    let own = st.app_db.clone().unwrap();
    let app = build_router(st.clone());

    // A rejected key: reported without the key, nothing cached.
    put_settings(&app, json!({"eia_enabled": true, "fuel_price_source": "eia", "fuel_grade": "regular"})).await;
    fuel::sync_once(&st, true).await.unwrap();
    let (_, v, raw) = call(&app, Method::GET, "/api/v1/insights/fuel?car_id=1", None).await;
    assert_eq!(v["eia"]["last_error"], "EIA rejected the API key");
    assert!(!raw.contains("wrongwrong"));
    assert_eq!(v["eia"]["weeks"], 0);
    assert_eq!(v["price"]["fallback_reason"], "no_data");

    // The right key: both grades are cached (history backfill from the first drive).
    call(&app, Method::PUT, "/api/v1/insights/fuel", Some(json!({"eia_api_key": KEY}))).await;
    let calls = m.eia_calls.load(Ordering::SeqCst);
    fuel::sync_once(&st, true).await.unwrap();
    assert_eq!(m.eia_calls.load(Ordering::SeqCst), calls + 2, "regular + premium");
    let (_, v, _) = call(&app, Method::GET, "/api/v1/insights/fuel?car_id=1", None).await;
    assert_eq!(v["eia"]["last_error"], Value::Null);
    assert_eq!(v["eia"]["weeks"], 4);
    assert_eq!(v["eia"]["latest"]["week"], "2026-11-23");
    assert_eq!(f(&v["eia"]["latest"]["usd_per_gal"]), 3.012);
    assert_eq!(v["vehicle"]["class_id"], "midsize_sedan_v6", "seed car is a Model 3");
    assert_eq!(v["vehicle"]["mode"], "auto");
    // At most once a day: a scheduled pass fetches nothing.
    let calls = m.eia_calls.load(Ordering::SeqCst);
    fuel::sync_once(&st, false).await.unwrap();
    assert_eq!(m.eia_calls.load(Ordering::SeqCst), calls);
    let premium = fuel::store::prices(&own, fuel::eia::EiaArea::Us, fuel::classes::FuelGrade::Premium, None).await.unwrap();
    assert_eq!(premium.last().unwrap().1, 3.812);

    // USD savings with weekly prices: every drive is priced with the EIA price of its week or "My price".
    let (_, sv, _) = call(&app, Method::GET, "/api/v1/cars/1/insights/savings", None).await;
    assert_eq!(sv["fuel"]["price_source"], "eia");
    assert_eq!(sv["fuel"]["vehicle"]["label"], "Midsize sedan (V6)");
    let km = f(&sv["distance_km"]);
    assert!((f(&sv["fuel"]["eia_km"]) + f(&sv["fuel"]["fallback_km"]) - km).abs() < 0.05, "{sv}");
    assert!(sv["ev_cost_complete"].is_boolean());

    // ECB: EUR currency + ECB on → rates cached, DCFC auto becomes available.
    call(&app, Method::PUT, "/api/v1/settings", Some(json!({"currency": "EUR"}))).await;
    let (_, d, _) = call(&app, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((d["auto_available"].as_bool(), d["fx_enabled"].as_bool()), (Some(false), Some(false)));
    put_settings(&app, json!({"ecb_enabled": true})).await;
    fuel::sync_once(&st, true).await.unwrap();
    assert!(m.ecb_hist.load(Ordering::SeqCst) + m.ecb_daily.load(Ordering::SeqCst) >= 1);
    let (_, v, _) = call(&app, Method::GET, "/api/v1/insights/fuel?car_id=1", None).await;
    assert_eq!(v["ecb"]["needed"], true);
    assert_eq!(v["ecb"]["latest"]["date"], "2026-11-27");
    assert!((f(&v["ecb"]["latest"]["rate"]) - 1.0 / 1.0563).abs() < 1e-9);
    let (_, d, _) = call(&app, Method::GET, "/api/v1/integrations/dcfc", None).await;
    assert_eq!((d["auto_available"].as_bool(), d["fx_enabled"].as_bool()), (Some(true), Some(true)));
    let series = fuel::store::usd_series(&own, "GBP", None).await.unwrap();
    assert!((series.last().unwrap().1 - 0.8341 / 1.0563).abs() < 1e-9);

    // EUR savings: EIA weeks converted with that day's ECB rate.
    sqlx::query("DELETE FROM aperture.fuel_prices").execute(own.pg()).await.unwrap();
    sqlx::query("DELETE FROM aperture.fx_rates").execute(own.pg()).await.unwrap();
    sqlx::query(
        "INSERT INTO aperture.fuel_prices (area, grade, week, usd_per_gal) \
         SELECT 'NUS', 'regular', d::date, 3.785411784 FROM generate_series('2020-01-06'::date, '2027-12-27'::date, '7 days') d",
    )
    .execute(own.pg())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO aperture.fx_rates (day, currency, per_eur) \
         SELECT d::date, 'USD', 2.0 FROM generate_series('2020-01-01'::date, '2027-12-31'::date, '1 day') d",
    )
    .execute(own.pg())
    .await
    .unwrap();
    let (_, sv, _) = call(&app, Method::GET, "/api/v1/cars/1/insights/savings", None).await;
    assert_eq!(sv["fuel"]["fallback_km"], 0.0, "{sv}");
    assert_eq!(f(&sv["fuel"]["avg_price_per_l"]), 0.5, "$1.00/L at 1 USD = 0.50 EUR");
    assert!((f(&sv["petrol_cost"]) - f(&sv["petrol_litres"]) * 0.5).abs() < 0.05);
    assert_eq!(sv["fuel"]["fx"]["currency"], "EUR");
    // Monthly report / Wrapped use the same maths.
    let (s, r, _) = call(&app, Method::GET, "/api/v1/cars/1/insights/recap?year=2026", None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["savings"]["fuel"]["price_source"], "eia");

    // ECB off: no conversion possible → EIA can't be used for EUR, "My price" instead.
    put_settings(&app, json!({"ecb_enabled": false})).await;
    let (_, sv, _) = call(&app, Method::GET, "/api/v1/cars/1/insights/savings", None).await;
    assert_eq!(f(&sv["fuel"]["eia_km"]), 0.0);
    let (_, v, _) = call(&app, Method::GET, "/api/v1/insights/fuel?car_id=1", None).await;
    assert_eq!(v["price"]["fallback_reason"], "no_fx");
    put_settings(&app, json!({"eia_enabled": false})).await;
    reset(&pool).await;
}
