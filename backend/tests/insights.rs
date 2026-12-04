//! Integration tests for the Insights pack and notifications, against the
//! `teslamate_insights` database (`tests/fixtures/seed_insights.sql`, loaded by
//! `scripts/test-db.sh`). DB tests are skipped unless `TEST_DATABASE_URL` is set.

mod common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex as StdMutex},
};

use aperture::{
    AppState, build_router,
    config::Config,
    insights::{self, InsightSettings, Period},
    mqtt::LiveHub,
    notify::{Notification, NotifyEvent, Provider, Sender},
    secrets_file::Secret,
    settings::KvStore,
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    let (base, _) = url.rsplit_once('/')?;
    let url = format!("{base}/teslamate_insights");
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect teslamate_insights"))
}

async fn app_with(pool: Option<PgPool>, state_dir: &str) -> Router {
    let mut m: HashMap<String, String> = [
        ("APERTURE_AUTH", "none"),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles"),
        ("APERTURE_STATE_DIR", state_dir),
        // These tests save the notification URL/token from Settings: the #54 opt-in.
        ("APERTURE_ALLOW_UI_SECRETS", "true"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let _key = common::with_master_key(&mut m, std::path::Path::new(state_dir));
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    // In-memory app settings: tests never write into the fixture's aperture schema.
    let kv = KvStore::memory_only();
    build_router(AppState::new(cfg, pool, Arc::new(LiveHub::new()), kv))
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

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

macro_rules! setup {
    () => {{
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let guard = LOCK.lock().await;
        (app_with(Some(pool.clone()), "/nonexistent-aperture-state").await, pool, guard)
    }};
}

#[tokio::test]
async fn battery_health_endpoint() {
    let (app, pool, _g) = setup!();
    let b = get(&app, "/api/v1/cars/1/insights/battery").await;
    assert_eq!(b["samples"], 13);
    assert_eq!(b["months"].as_array().unwrap().len(), 11);
    assert_eq!(f(&b["baseline_range_at_100_km"]), 500.0);
    assert_eq!(f(&b["current_range_at_100_km"]), 480.0);
    assert_eq!(f(&b["baseline_capacity_kwh"]), 80.0);
    assert_eq!(f(&b["current_capacity_kwh"]), 76.8);
    assert_eq!(f(&b["health_pct"]), 96.0);
    assert_eq!(f(&b["degradation_pct"]), 4.0);
    assert_eq!(b["points"].as_array().unwrap().len(), 13);
    assert_eq!(b["months"][0]["month"], "2026-01-01T00:00:00Z");
    // the service function is callable without HTTP
    let direct = insights::battery_health(&pool, Some(&aperture::appdb::AppDb::shared(pool.clone())), 1).await.unwrap();
    assert_eq!(direct.health_pct, Some(96.0));
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/99/insights/battery", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn vampire_and_breakdown() {
    let (app, _pool, _g) = setup!();
    let v = get(&app, "/api/v1/cars/1/insights/vampire?from=2026-11-10&to=2026-12-01").await;
    let t = &v["totals"];
    assert_eq!(t["periods"], 5);
    assert_eq!(f(&t["range_lost_km"]), 24.0);
    assert_eq!(f(&t["soc_lost"]), 5.0);
    assert_eq!(f(&t["energy_kwh"]), 3.84);
    assert!(f(&t["per_day_kwh"]) > 0.0);
    let periods = v["periods"].as_array().unwrap();
    // newest first; the 99 h wait before the road trip is the oldest
    let first = periods.last().unwrap();
    assert_eq!(first["start"], "2026-11-10T05:00:00Z");
    assert_eq!(f(&first["hours"]), 99.0);
    assert_eq!(f(&first["soc_lost"]), 2.0);
    assert!(f(&first["asleep_pct"]) > 90.0, "{first}");

    let e = get(&app, "/api/v1/cars/1/insights/energy?from=2026-11-10&to=2026-12-01").await;
    assert_eq!(f(&e["charged_kwh"]), 98.0);
    assert_eq!(f(&e["added_kwh"]), 90.0);
    assert_eq!(f(&e["charging_loss_kwh"]), 8.0);
    assert_eq!(f(&e["driving_kwh"]), 56.06);
    assert_eq!(f(&e["idle_kwh"]), 3.84);
    assert!((f(&e["idle_awake_kwh"]) + f(&e["idle_asleep_kwh"]) - 3.84).abs() < 0.011);
    assert_eq!(f(&e["other_kwh"]), 30.1);
    let (s, _) = call(&app, Method::GET, "/api/v1/cars/1/insights/vampire?from=nope", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn trips_list_and_detail() {
    let (app, pool, _g) = setup!();
    let list = get(&app, "/api/v1/cars/1/trips").await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{list}");
    // newest first: the 180 km drive home, then the road trip with the DC stop
    let (back, out) = (&items[0], &items[1]);
    assert_eq!(f(&back["distance_km"]), 180.0);
    assert_eq!(back["dc_stops"], 0);
    assert_eq!(out["drives"], 2);
    assert_eq!(out["dc_stops"], 1);
    assert_eq!(f(&out["distance_km"]), 200.0);
    assert_eq!(f(&out["cost"]), 9.5);
    assert_eq!(f(&out["charged_kwh"]), 18.0);
    assert_eq!(out["end"]["address"], "Monterey, Monterey");
    assert_eq!(out["farthest"]["address"], "Monterey, Monterey");
    assert_eq!(out["start"]["geofence_name"], "Home");

    let id = out["id"].as_i64().unwrap();
    let d = get(&app, &format!("/api/v1/trips/{id}")).await;
    let kinds: Vec<&str> = d["legs"].as_array().unwrap().iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, vec!["drive", "charge", "drive"]);
    assert_eq!(d["legs"][1]["charge"]["kind"], "dc");
    assert_eq!(d["path"].as_array().unwrap().len(), 20);
    assert_eq!(d["path"][0].as_array().unwrap().len(), 7);
    // the second drive does not start a trip
    let (s, _) = call(&app, Method::GET, &format!("/api/v1/trips/{}", id + 1), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // A tighter path budget is honoured (streamed + strided), keeping the ends.
    let ids: Vec<i64> = out["drive_ids"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
    let p = insights::trips::trip_path(&pool, &ids, 6).await.unwrap();
    assert!(p.len() <= 8, "{}", p.len());
    assert_eq!(p.last().unwrap().0, 36.6002);

    // A lower distance bar turns the errands into a trip too (pure service call).
    let s = InsightSettings { trip_min_km: 15.0, ..Default::default() };
    assert_eq!(insights::list_trips(&pool, 1, None, None, &s).await.unwrap().len(), 3);
}

#[tokio::test]
async fn recap_and_savings() {
    let (app, _pool, _g) = setup!();
    // The figures below use the custom 8 L/100 km comparison (the default is the auto class).
    let (st, v) = call(&app, Method::PUT, "/api/v1/insights/settings", Some(json!({"vehicle_mode": "custom"}))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r = get(&app, "/api/v1/cars/1/insights/recap?month=2026-11").await;
    assert_eq!(r["period"], "month");
    assert_eq!(r["label"], "2026-11");
    assert_eq!(r["drives"], 5);
    assert_eq!(r["days_driven"], 3);
    assert_eq!(f(&r["distance_km"]), 400.0);
    assert_eq!(r["charging_sessions"], 3);
    assert_eq!(f(&r["cost"]), 33.2);
    assert_eq!(f(&r["dc_kwh"]), 18.0);
    assert_eq!(r["buckets"].as_array().unwrap().len(), 30);
    assert_eq!(f(&r["longest_trip"]["distance_km"]), 200.0);
    assert_eq!(f(&r["longest_drive"]["distance_km"]), 180.0);
    assert!(r["most_efficient_drive"].is_object());
    assert_eq!(r["top_places"][0]["name"], "Home");
    assert_eq!(r["top_places"][0]["visits"], 2);
    let s = &r["savings"];
    assert_eq!(f(&s["petrol_litres"]), 32.0);
    assert_eq!(f(&s["petrol_cost"]), 57.6);
    assert_eq!(f(&s["saved"]), 24.4);
    assert_eq!(f(&s["ev_co2_kg"]), 39.2);
    assert_eq!(f(&s["co2_saved_kg"]), 34.7);

    let y = get(&app, "/api/v1/cars/1/insights/recap?year=2026").await;
    assert_eq!(y["buckets"].as_array().unwrap().len(), 12);
    assert_eq!(y["charging_sessions"], 13);

    let (s, e) = call(&app, Method::GET, "/api/v1/cars/1/insights/recap?year=2026&month=2026-11", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");

    // Settings change the comparison.
    let (s, v) = call(&app, Method::PUT, "/api/v1/insights/settings", Some(json!({"petrol_price_per_l": 2.0}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["trip_gap_hours"], 4.0);
    let sv = get(&app, "/api/v1/cars/1/insights/savings?from=2026-11-01&to=2026-12-01").await;
    assert_eq!(f(&sv["petrol_cost"]), 64.0);
    assert_eq!(f(&sv["settings"]["petrol_price_per_l"]), 2.0);
    let (s, _) = call(&app, Method::PUT, "/api/v1/insights/settings", Some(json!({"trip_gap_hours": 100}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let direct = insights::recap(&_pool, Some(&aperture::appdb::AppDb::shared(_pool.clone())), &KvStore::memory_only(), 1, Period::Month { year: 2026, month: 11 }, &InsightSettings::default()).await.unwrap();
    assert_eq!(direct.drives, 5);
}

// ------------------------------------------------------------ notifications

#[tokio::test]
async fn notification_settings_never_leak_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(None, dir.path().to_str().unwrap()).await;
    let v = get(&app, "/api/v1/integrations/notifications").await;
    assert_eq!(v["enabled"], false);
    assert_eq!(v["target"]["configured"], false);
    assert_eq!(v["events"]["charge_complete"], true);

    // Egress rule: public internet targets are refused.
    let (s, e) = call(&app, Method::PUT, "/api/v1/integrations/notifications", Some(json!({"url": "https://8.8.8.8/my-topic"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "egress_blocked");
    assert!(!e.to_string().contains("my-topic"));
    let (s, e) = call(&app, Method::PUT, "/api/v1/integrations/notifications", Some(json!({"url": "http://169.254.169.254/t"}))).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("egress_blocked")));
    let (s, e) = call(&app, Method::PUT, "/api/v1/integrations/notifications", Some(json!({"url": "http://user:pw@10.0.0.7/t"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");

    let (s, v) = call(
        &app,
        Method::PUT,
        "/api/v1/integrations/notifications",
        Some(json!({"url": "http://10.0.0.7:8080/hidden-topic-name", "token": "tk_xxxxxxxxxxxx", "events": {"sentry_triggered": false}})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let text = v.to_string();
    assert!(!text.contains("hidden-topic-name") && !text.contains("tk_xxxxxxxxxxxx"), "{text}");
    assert_eq!(v["target"]["host"], "10.0.0.7:8080");
    assert_eq!(v["target"]["source"], "settings");
    assert!(v["token"]["last4"].is_null(), "last4 is never returned (#54)");
    assert_eq!(v["enabled"], true, "saving the first URL enables notifications");
    assert_eq!(v["events"]["sentry_triggered"], false);
    let file = common::read_secrets(dir.path());
    assert!(file.contains("APERTURE_NOTIFY_URL=http://10.0.0.7:8080/hidden-topic-name"));

    // Notifications are listed as an internal egress purpose while a URL is configured.
    let h = get(&app, "/api/v1/health").await;
    assert!(h["egress"]["internal"].as_array().unwrap().iter().any(|p| p == "notifications"), "{h}");

    let (s, v) = call(&app, Method::PUT, "/api/v1/integrations/notifications", Some(json!({"clear_url": true, "clear_token": true}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["target"]["configured"], false);
    let (s, e) = call(&app, Method::POST, "/api/v1/integrations/notifications/test", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"]["code"], "notify_not_configured");
}

#[tokio::test]
async fn sender_formats_ntfy_and_webhook() {
    type Seen = Arc<StdMutex<Vec<(HeaderMap, String)>>>;
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    let mock = Router::new().route(
        "/{*rest}",
        axum::routing::post(move |h: HeaderMap, body: String| {
            let s = s2.clone();
            async move {
                s.lock().unwrap().push((h, body));
                StatusCode::OK
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });

    let n = Notification {
        event: NotifyEvent::ChargeComplete,
        car_id: 1,
        car_name: Some("Demo".into()),
        title: "Charge complete".into(),
        message: "Charged to 80% (+15.0 kWh).".into(),
        at: chrono::Utc::now(),
    };
    // The sender itself is not the policy gate (save-time validation + egress guard are), so a loopback mock works here.
    let sender = Sender::new();
    // A public target is refused by the egress client before any connection; the error never echoes the URL.
    let public = sender.send(Provider::Ntfy, &Secret::new("https://8.8.8.8/secret-topic"), None, &n).await.unwrap_err();
    assert!(matches!(public, aperture::notify::SendError::Blocked(_)), "{public:?}");
    assert!(!public.to_string().contains("secret-topic"));
    aperture::egress::testing::allow_loopback();
    let url = Secret::new(format!("http://{addr}/topic"));
    let token = Secret::new("tk_xxxxxxxxxxxx");
    assert_eq!(sender.send(Provider::Ntfy, &url, Some(&token), &n).await, Ok(200));
    assert_eq!(sender.send(Provider::Webhook, &url, None, &n).await, Ok(200));
    server.abort();

    let seen = seen.lock().unwrap();
    let (h, body) = &seen[0];
    assert_eq!(h["title"], "Demo: Charge complete");
    assert_eq!(h["authorization"], "Bearer tk_xxxxxxxxxxxx");
    assert_eq!(body, "Charged to 80% (+15.0 kWh).");
    let (h, body) = &seen[1];
    assert_eq!(h["content-type"], "application/json");
    assert!(h.get("authorization").is_none());
    let j: Value = serde_json::from_str(body).unwrap();
    assert_eq!(j["event"], "charge_complete");
    assert_eq!(j["car_name"], "Demo");
}
