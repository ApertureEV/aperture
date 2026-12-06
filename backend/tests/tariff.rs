//! Time-of-use pricing integration tests against the throwaway Postgres
//! (`scripts/test-db.sh up`). Skipped unless `TEST_DATABASE_URL` is set.
//! Fixtures (tests/fixtures/seed.sql): geofence 5 "Demo Garage" (flat 0.31/kWh)
//! with charge 6 (Sun 2026-11-22 20:00–23:00 PST, 11 kW) and charge 7
//! (Tue 2026-11-24 18:00–20:00 PST); geofence 3 holds the free Supercharger session.

mod common;

use std::{collections::HashMap, sync::Arc};

use aperture::{
    AppState,
    ai::{
        privacy::Privacy,
        tools::{Origin, ToolCtx},
    },
    build_router,
    config::Config,
    mqtt::LiveHub,
    settings::KvStore,
};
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
const GARAGE: i64 = 5;
const SUNDAY: i64 = 6;
const TUESDAY: i64 = 7;

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

async fn app(pool: PgPool) -> (Router, AppState) {
    let m: HashMap<String, String> =
        [("APERTURE_AUTH", "none"), ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let own = common::app_db(&pool).await;
    let kv = KvStore::init(Some(own.clone()), false).await;
    let st = AppState::with_app_db(cfg, Some(pool), Some(own), Arc::new(LiveHub::new()), kv);
    (build_router(st.clone()), st)
}

/// Aperture's own database of the test app.
fn own(st: &AppState) -> &PgPool {
    st.app_db.as_ref().unwrap().pg()
}

fn app_db(st: &AppState) -> &aperture::appdb::AppDb {
    st.app_db.as_ref().unwrap()
}

macro_rules! setup {
    () => {{
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        let guard = LOCK.lock().await;
        let (router, st) = app(pool.clone()).await;
        (router, st, pool, guard)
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
    (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
}

async fn ok(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Value {
    let (s, v) = call(app, method, uri, body).await;
    assert!(s.is_success(), "{uri}: {s} {v}");
    v
}

fn free_weekends() -> Value {
    json!({
        "timezone": "America/Los_Angeles",
        "default": {"type": "per_kwh", "price": 0.31},
        "rules": [{"name": "Free weekend", "start": {"day": "fri", "time": "21:00"}, "end": {"day": "sun", "time": "21:00"},
                   "months": null, "rate": {"type": "free"}, "priority": 0}],
        "session_fee": null
    })
}

async fn flat(pool: &PgPool, id: i64) -> (String, Option<f64>, Option<f64>) {
    sqlx::query_as("SELECT billing_type::text, cost_per_unit::float8, session_fee::float8 FROM geofences WHERE id = $1")
        .bind(id as i32)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn cost(pool: &PgPool, id: i64) -> Option<f64> {
    sqlx::query_scalar("SELECT cost::float8 FROM charging_processes WHERE id = $1").bind(id as i32).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn schedule_enable_price_and_restore() {
    let (app, st, pool, _g) = setup!();
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), Some(0.31), None));
    assert_eq!(cost(&pool, SUNDAY).await, Some(10.23), "TeslaMate's flat cost: 0.31 × 33 kWh");
    let (s, _) = call(&app, Method::GET, "/api/v1/geofences/5/tariff", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // preview: a whole LA week has 48 h free
    let p = ok(&app, Method::POST, "/api/v1/tariffs/preview", Some(json!({"schedule": free_weekends(), "from": "2026-11-23T08:00:00Z"}))).await;
    assert_eq!(p["hours"][0], json!({"rate": {"type": "per_kwh", "price": 0.31}, "hours": 120.0}));
    assert_eq!(p["hours"][1], json!({"rate": {"type": "free"}, "hours": 48.0}));
    assert_eq!(p["segments"][1]["rule"], "Free weekend");
    assert_eq!(p["segments"][1]["start"], "2026-11-28T05:00:00Z");

    // validation
    let mut bad = free_weekends();
    bad["timezone"] = json!("Mars/Base");
    let (s, v) = call(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": true, "schedule": bad}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = call(&app, Method::PUT, "/api/v1/geofences/99/tariff", Some(json!({"enabled": true, "schedule": free_weekends()}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // enable: flat tariff recorded and cleared on the geofence
    let t = ok(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": true, "schedule": free_weekends()}))).await;
    assert_eq!(t["enabled"], true);
    assert_eq!(t["saved_flat"], json!({"billing_type": "per_kwh", "cost_per_unit": 0.31, "session_fee": null}));
    assert!(t["enabled_at"].is_string());
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), None, None));
    let gf = ok(&app, Method::GET, "/api/v1/geofences", None).await;
    let garage = gf.as_array().unwrap().iter().find(|g| g["id"] == GARAGE).unwrap().clone();
    assert_eq!(garage["tariff"]["schedule"], free_weekends());

    // session detail: Sunday 20:00–21:00 free, 21:00–23:00 at 0.31
    let cd = ok(&app, Method::GET, "/api/v1/charges/6", None).await;
    let b = &cd["cost_breakdown"];
    assert_eq!(b["total"], 6.82, "{b}");
    assert_eq!(b["energy_kwh"], 33.0);
    let segs = b["segments"].as_array().unwrap();
    assert_eq!(segs.len(), 2);
    assert_eq!(segs[0]["rule"], "Free weekend");
    assert_eq!(segs[0]["start"], "2026-11-23T04:00:00Z");
    assert_eq!(segs[0]["end"], "2026-11-23T05:00:00Z");
    assert_eq!(segs[0]["energy_kwh"], 11.0);
    assert_eq!(segs[1]["rule"], Value::Null);
    assert_eq!(segs[1]["energy_kwh"], 22.0);
    assert_eq!(segs[1]["minutes"], 120.0);
    assert_eq!(cd["cost_source"], "teslamate", "flat cost still stored; the geofence is not priced any more");

    // dry run: only the Sunday session changes, with its segments
    let r = ok(&app, Method::POST, "/api/v1/geofences/5/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(r["mode"], "schedule");
    assert_eq!(r["charges_updated"], 1);
    assert_eq!(r["sample"][0]["charge_id"], SUNDAY);
    assert_eq!(r["sample"][0]["before"], 10.23);
    assert_eq!(r["sample"][0]["after"], 6.82);
    assert_eq!(r["sample"][0]["segments"].as_array().unwrap().len(), 2);
    assert_eq!(cost(&pool, SUNDAY).await, Some(10.23), "dry run must not write");

    // manual protection
    let c = ok(&app, Method::PATCH, "/api/v1/charges/7", Some(json!({"cost": 5.0}))).await;
    assert_eq!(c["cost_source"], "manual");
    let r = ok(&app, Method::POST, "/api/v1/geofences/5/recalculate-costs", Some(json!({"dry_run": false, "only_empty": false}))).await;
    assert_eq!(r["charges_updated"], 1);
    assert_eq!(r["skipped_manual"], 1);
    assert_eq!(cost(&pool, SUNDAY).await, Some(6.82));
    assert_eq!(cost(&pool, TUESDAY).await, Some(5.0), "manual cost kept");
    let c6 = ok(&app, Method::GET, "/api/v1/charges/6", None).await;
    assert_eq!(c6["cost_source"], "schedule");
    let r = ok(&app, Method::POST, "/api/v1/geofences/5/recalculate-costs", Some(json!({"dry_run": false, "only_empty": false, "overwrite_manual": true}))).await;
    assert_eq!(r["skipped_manual"], 0);
    assert_eq!(r["charges_updated"], 1);
    assert_eq!(cost(&pool, TUESDAY).await, Some(6.82), "Tuesday 2 h × 11 kW × 0.31");
    assert_eq!(ok(&app, Method::GET, "/api/v1/charges/7", None).await["cost_source"], "schedule");

    // background job: only sessions that end after the schedule was enabled
    sqlx::query("UPDATE charging_processes SET cost = NULL WHERE id = $1").bind(SUNDAY as i32).execute(&pool).await.unwrap();
    let rk = aperture::db::range_kind(&pool).await.unwrap();
    assert_eq!(aperture::tariff::store::price_pending(&pool, app_db(&st), rk).await.unwrap(), 0);
    sqlx::query("UPDATE aperture.geofence_tariffs SET enabled_at = '2026-11-01T00:00:00Z' WHERE geofence_id = 5").execute(own(&st)).await.unwrap();
    assert_eq!(aperture::tariff::store::price_pending(&pool, app_db(&st), rk).await.unwrap(), 1);
    assert_eq!(cost(&pool, SUNDAY).await, Some(6.82));
    assert_eq!(aperture::tariff::store::price_pending(&pool, app_db(&st), rk).await.unwrap(), 0, "never overwrites");

    // a geofence PUT while enabled keeps flat prices aside
    let put = json!({"name": "Demo Garage", "latitude": 37.7764, "longitude": -122.4346, "radius": 50,
        "billing_type": "per_kwh", "cost_per_unit": 0.4, "session_fee": 1.0});
    ok(&app, Method::PUT, "/api/v1/geofences/5", Some(put.clone())).await;
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), None, None));
    let t = ok(&app, Method::GET, "/api/v1/geofences/5/tariff", None).await;
    assert_eq!(t["saved_flat"], json!({"billing_type": "per_kwh", "cost_per_unit": 0.4, "session_fee": 1.0}));
    // a rename without prices (e.g. from Ion) does not wipe them
    let mut rename = put.clone();
    rename["cost_per_unit"] = Value::Null;
    rename["session_fee"] = Value::Null;
    ok(&app, Method::PUT, "/api/v1/geofences/5", Some(rename)).await;
    assert_eq!(ok(&app, Method::GET, "/api/v1/geofences/5/tariff", None).await["saved_flat"]["cost_per_unit"], 0.4);

    // disable: flat restored, schedule kept
    let t = ok(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": false, "schedule": free_weekends()}))).await;
    assert_eq!(t["enabled"], false);
    assert!(t["saved_flat"].is_null());
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), Some(0.4), Some(1.0)));
    assert!(ok(&app, Method::GET, "/api/v1/charges/6", None).await["cost_breakdown"].is_null());
    let r = ok(&app, Method::POST, "/api/v1/geofences/5/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(r["mode"], "flat");

    // enable again, then delete: restores the flat tariff
    ok(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": true, "schedule": free_weekends()}))).await;
    assert_eq!(flat(&pool, GARAGE).await.1, None);
    let (s, _) = call(&app, Method::DELETE, "/api/v1/geofences/5/tariff", None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), Some(0.4), Some(1.0)));
    let (s, _) = call(&app, Method::DELETE, "/api/v1/geofences/5/tariff", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // free Supercharging wins over a schedule
    let sc = json!({"timezone": "America/Los_Angeles", "default": {"type": "per_kwh", "price": 0.5}, "rules": [], "session_fee": 2.0});
    ok(&app, Method::PUT, "/api/v1/geofences/3/tariff", Some(json!({"enabled": true, "schedule": sc}))).await;
    let r = ok(&app, Method::POST, "/api/v1/geofences/3/recalculate-costs", Some(json!({"dry_run": true, "only_empty": false}))).await;
    assert_eq!(r["mode"], "schedule");
    assert_eq!(r["charges_updated"], 0);
    assert_eq!(r["total_cost_after"], 0.0);
    let sc_charge: i64 = sqlx::query_scalar("SELECT id::int8 FROM charging_processes WHERE geofence_id = 3").fetch_one(&pool).await.unwrap();
    let b = ok(&app, Method::GET, &format!("/api/v1/charges/{sc_charge}"), None).await;
    assert_eq!(b["cost_breakdown"]["free_supercharging"], true);
    assert_eq!(b["cost_breakdown"]["total"], 0.0);
    ok(&app, Method::DELETE, "/api/v1/geofences/3/tariff", None).await;
    assert_eq!(flat(&pool, 3).await.1, Some(0.48));

    // DCFC Tracker skips scheduled geofences (whose flat price is cleared)
    assert!(st.dcfc.ensure_schema(app_db(&st), false).await);
    let dcfc_candidate = || async { aperture::dcfc::store::candidates(&pool, app_db(&st), false, 10, Some(3)).await.unwrap().len() };
    assert_eq!(dcfc_candidate().await, 0, "priced geofence");
    ok(&app, Method::PUT, "/api/v1/geofences/4/tariff", Some(json!({"enabled": true, "schedule": free_weekends()}))).await;
    assert_eq!(flat(&pool, 4).await.1, None);
    assert_eq!(dcfc_candidate().await, 0, "scheduled geofence");
    sqlx::query("UPDATE aperture.geofence_tariffs SET enabled = false WHERE geofence_id = 4").execute(own(&st)).await.unwrap();
    assert_eq!(dcfc_candidate().await, 1, "same geofence without schedule or price");
    sqlx::query("UPDATE aperture.geofence_tariffs SET enabled = true WHERE geofence_id = 4").execute(own(&st)).await.unwrap();
    ok(&app, Method::DELETE, "/api/v1/geofences/4/tariff", None).await;
    assert_eq!(flat(&pool, 4).await, ("per_minute".into(), Some(0.26), Some(1.0)));

    // restore the fixture
    let mut orig = put;
    orig["cost_per_unit"] = json!(0.31);
    orig["session_fee"] = Value::Null;
    ok(&app, Method::PUT, "/api/v1/geofences/5", Some(orig)).await;
    sqlx::query("UPDATE charging_processes SET cost = round(0.31 * GREATEST(charge_energy_used, charge_energy_added), 2) WHERE geofence_id = 5")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM aperture.cost_sources WHERE charge_id IN (6, 7)").execute(own(&st)).await.unwrap();
}

#[tokio::test]
async fn deleting_a_geofence_deletes_its_schedule() {
    let (app, st, _pool, _g) = setup!();
    let g = ok(&app, Method::POST, "/api/v1/geofences", Some(json!({"name": "Temp", "latitude": 37.80, "longitude": -122.41,
        "radius": 40, "billing_type": "per_minute", "cost_per_unit": 0.2, "session_fee": null}))).await;
    let id = g["id"].as_i64().unwrap();
    ok(&app, Method::PUT, &format!("/api/v1/geofences/{id}/tariff"), Some(json!({"enabled": true, "schedule": free_weekends()}))).await;
    let (s, _) = call(&app, Method::DELETE, &format!("/api/v1/geofences/{id}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.geofence_tariffs WHERE geofence_id = $1").bind(id).fetch_one(own(&st)).await.unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn ion_schedule_proposal_is_apply_only() {
    let (app, st, pool, _g) = setup!();
    let c = ToolCtx {
        st: st.clone(),
        privacy: Privacy { precise: false },
        default_car: None,
        origin: Origin::Chat { conversation_id: "conv_tou_test".into() },
        call_id: None,
        currency: "USD".into(),
    };
    // read tool
    let out = st.ai.registry.call(&c, "get_geofence_schedules", json!({"geofence_id": GARAGE})).await.unwrap();
    assert_eq!(out.value["geofences"][0]["pricing"], "flat");
    assert_eq!(out.value["geofences"][0]["flat"]["cost_per_unit"], 0.31);

    let mut schedule = free_weekends();
    schedule["rules"][0]["rate"] = json!({"type": "free", "price": null});
    let out = st
        .ai
        .registry
        .call(&c, "propose_geofence_schedule", json!({"geofence_id": GARAGE, "enabled": true, "schedule": schedule, "reason": "free weekends"}))
        .await
        .unwrap();
    let p = out.proposal.unwrap();
    assert_eq!(p.kind, "geofence_schedule");
    assert_eq!(flat(&pool, GARAGE).await.1, Some(0.31), "a proposal writes nothing");
    // nothing to disable / invalid input
    let e = st.ai.registry.call(&c, "propose_geofence_schedule", json!({"geofence_id": 2, "enabled": false, "schedule": null, "reason": "x"})).await;
    assert!(e.is_err());

    let (s, v) = call(&app, Method::POST, &format!("/api/v1/ai/proposals/{}/apply", p.id), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "applied");
    assert_eq!(v["undoable"], false);
    assert_eq!(flat(&pool, GARAGE).await.1, None);
    let (s, v) = call(&app, Method::POST, &format!("/api/v1/ai/proposals/{}/undo", p.id), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");

    let out = st.ai.registry.call(&c, "get_geofence_schedules", json!({"geofence_id": GARAGE})).await.unwrap();
    assert_eq!(out.value["geofences"][0]["pricing"], "schedule");
    assert_eq!(out.value["geofences"][0]["flat"]["cost_per_unit"], 0.31, "the recorded flat tariff");

    // stale: the schedule changed between proposal and apply
    let out = st
        .ai
        .registry
        .call(&c, "propose_geofence_schedule", json!({"geofence_id": GARAGE, "enabled": false, "schedule": null, "reason": "back to flat"}))
        .await
        .unwrap();
    let pid = out.proposal.unwrap().id;
    ok(&app, Method::PUT, "/api/v1/geofences/5/tariff", Some(json!({"enabled": true, "schedule": {
        "timezone": "America/Los_Angeles", "default": {"type": "free"}, "rules": [], "session_fee": null}}))).await;
    let (s, v) = call(&app, Method::POST, &format!("/api/v1/ai/proposals/{pid}/apply"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "proposal_stale");

    // clean up: back to the fixture's flat tariff
    ok(&app, Method::DELETE, "/api/v1/geofences/5/tariff", None).await;
    assert_eq!(flat(&pool, GARAGE).await, ("per_kwh".into(), Some(0.31), None));
}
