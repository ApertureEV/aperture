//! RivianMate adapter against a throwaway RivianMate-shaped database (`tests/fixtures/rivianmate`)
//! created next to the test database, read through a least-privilege role that cannot see
//! `rivian_account`. Skipped unless `TEST_DATABASE_URL` is set (see `scripts/test-db.sh`).
//! Only fake data; the role's password is generated at run time.

use std::{collections::HashMap, sync::Arc};

use aperture::{AppState, build_router, config::Config, connectivity::rivianmate::SyncError, mqtt::LiveHub, settings::KvStore};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection, PgPool, postgres::{PgConnectOptions, PgPoolOptions}};
use tower::ServiceExt;

const DB: &str = "rivianmate_fixture";
const ROLE: &str = "rivianmate_ro_test";

fn test_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL").ok()
}

fn password() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).unwrap();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Creates the RivianMate database + a read-only role; returns the role's connection URL.
async fn setup(admin_url: &str) -> String {
    let admin: PgConnectOptions = admin_url.parse().unwrap();
    let mut c = PgConnection::connect_with(&admin).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {DB} WITH (FORCE)"))).execute(&mut c).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {DB}"))).execute(&mut c).await.unwrap();
    let pw = password();
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = $1)").bind(ROLE).fetch_one(&mut c).await.unwrap();
    let verb = if exists { "ALTER" } else { "CREATE" };
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("{verb} ROLE {ROLE} LOGIN PASSWORD '{pw}'"))).execute(&mut c).await.unwrap();
    c.close().await.unwrap();

    let mut rm = PgConnection::connect_with(&admin.clone().database(DB)).await.unwrap();
    sqlx::raw_sql(include_str!("fixtures/rivianmate/schema.sql")).execute(&mut rm).await.unwrap();
    sqlx::raw_sql(include_str!("fixtures/rivianmate/seed.sql")).execute(&mut rm).await.unwrap();
    // The grants docs/RIVIANMATE.md asks for: SELECT on the data tables only.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "GRANT CONNECT ON DATABASE {DB} TO {ROLE}; GRANT USAGE ON SCHEMA public TO {ROLE}; \
         GRANT SELECT ON vehicles, drives, location_points, charging_sessions, charging_curve_points, state_fields, state_changes TO {ROLE};"
    )))
    .execute(&mut rm)
    .await
    .unwrap();
    rm.close().await.unwrap();
    format!("postgres://{ROLE}:{}@127.0.0.1:{}/{DB}", pw, admin.get_port())
}

async fn app_pool(url: &str) -> PgPool {
    let pool = PgPoolOptions::new().max_connections(5).connect(url).await.unwrap();
    for q in [
        "DROP TABLE IF EXISTS aperture.veh_charge_points, aperture.veh_positions, aperture.veh_drives, aperture.veh_charges, \
         aperture.veh_states, aperture.veh_battery, aperture.veh_sync, aperture.veh_vehicles",
    ] {
        let _ = sqlx::query(q).execute(&pool).await;
    }
    aperture::connectivity::avd::ensure_schema(&pool).await.unwrap();
    pool
}

fn state(pool: &PgPool, rm_url: Option<&str>) -> AppState {
    let state_dir = tempfile::tempdir().unwrap().keep();
    let mut m: HashMap<String, String> = [
        ("APERTURE_AUTH", "none".to_string()),
        ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles".to_string()),
        ("APERTURE_STATE_DIR", state_dir.display().to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    if let Some(u) = rm_url {
        m.insert("APERTURE_RIVIANMATE_DATABASE_URL".into(), u.into());
    }
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    AppState::new(cfg, Some(pool.clone()), Arc::new(LiveHub::new()), KvStore::memory_only())
}

async fn call(app: &Router, method: Method, uri: &str) -> (StatusCode, Value, String) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let resp = app.clone().oneshot(b.body(Body::empty()).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), raw)
}

fn provider<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["providers"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()
}

async fn count(pool: &PgPool, q: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(q.to_string())).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn rivianmate_mirror_end_to_end() {
    let Some(admin) = test_url() else {
        return eprintln!("TEST_DATABASE_URL not set; skipping");
    };
    let rm_url = setup(&admin).await;
    let pool = app_pool(&admin).await;

    // Not configured: listed, with the variable that configures it; sync refuses.
    let app = build_router(state(&pool, None));
    let (s, v, _) = call(&app, Method::GET, "/api/v1/connectivity").await;
    assert_eq!(s, StatusCode::OK);
    let p = provider(&v, "rivianmate");
    assert_eq!(p["status"], "not_configured");
    assert_eq!(p["setup_env"], "APERTURE_RIVIANMATE_DATABASE_URL");
    assert_eq!(provider(&v, "teslamate")["status"], "connected");
    assert_eq!(provider(&v, "lucidmate")["status"], "planned");
    let (s, v, _) = call(&app, Method::POST, "/api/v1/connectivity/rivianmate/sync").await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");

    // Configured: first sync mirrors everything.
    let st = state(&pool, Some(&rm_url));
    let rm = st.providers.rivianmate.clone().unwrap();
    rm.sync_once(&pool).await.expect("first sync");
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_vehicles WHERE source = 'rivianmate'").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_drives").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_positions").await, 4);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_charges").await, 2);
    // Best curve source per session, never the forecast.
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_charge_points WHERE charge_source_id = 1").await, 2);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_charge_points WHERE charge_source_id = 2").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_states").await, 3);

    let (odo, energy, vmax, addr): (f64, f64, f64, String) = sqlx::query_as(
        "SELECT end_odometer_km, energy_kwh, max_speed_kmh, start_address FROM aperture.veh_drives WHERE source_id = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((odo - 12018.4).abs() < 1e-6);
    assert!((energy - 7.71).abs() < 1e-3, "6% of 128.5 kWh: {energy}");
    assert!((vmax - 96.0).abs() < 1e-6);
    assert_eq!(addr, "Home, 100 Demo St, San Francisco, CA");
    let kinds: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT source_id, kind, network FROM aperture.veh_charges ORDER BY source_id").fetch_all(&pool).await.unwrap();
    assert_eq!(kinds, vec![(1, "dc".into(), Some("Rivian".into())), (2, "ac".into(), None)]);
    let last: (f64, f64, f64, f64) =
        sqlx::query_as("SELECT soc, range_km, capacity_kwh, odometer_km FROM aperture.veh_battery ORDER BY at DESC LIMIT 1").fetch_one(&pool).await.unwrap();
    assert_eq!(last, (76.0, 480.0, 128.5, 12018.4));

    // Re-sync is idempotent.
    rm.sync_once(&pool).await.expect("second sync");
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_drives").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_positions").await, 4);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_states").await, 3);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_charge_points").await, 3);

    // New rows in RivianMate arrive on the next sync; the open state span is extended, not duplicated.
    let admin_opts: PgConnectOptions = admin.parse().unwrap();
    let mut a = PgConnection::connect_with(&admin_opts.clone().database(DB)).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO drives (vehicle_id, started_at, ended_at, distance_km) VALUES ('01-demo-r1s', '2026-11-05 10:00:00+00', NULL, 3.2); \
         INSERT INTO state_changes (vehicle_seq, field_id, at, value) SELECT 1, id, '2026-11-05 09:59:00+00', 'ready' FROM state_fields WHERE name = 'powerState';",
    )
    .execute(&mut a)
    .await
    .unwrap();
    rm.sync_once(&pool).await.expect("third sync");
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_drives").await, 2);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_states").await, 4);
    assert_eq!(count(&pool, "SELECT count(*) FROM aperture.veh_states WHERE ended_at IS NULL").await, 1);

    // The report: connected, counts, vehicle without VIN, no credentials anywhere.
    let app = build_router(st.clone());
    let (s, v, raw) = call(&app, Method::GET, "/api/v1/connectivity").await;
    assert_eq!(s, StatusCode::OK);
    let p = provider(&v, "rivianmate");
    assert_eq!(p["status"], "connected", "{p}");
    assert_eq!(p["mode"], "mirror");
    assert_eq!(p["counts"]["drives"], 2);
    assert_eq!(p["vehicles"][0]["name"], "Demo R1S");
    assert!(p["host"].as_str().unwrap().ends_with(&format!("/{DB}")));
    assert!(!raw.contains("7PDSGABA0PN000000"), "no VIN in the report");
    assert!(!raw.contains(ROLE) && !raw.contains(&rm_url), "no user or password in the report");
    let (s, _, _) = call(&app, Method::POST, "/api/v1/connectivity/rivianmate/sync").await;
    assert_eq!(s, StatusCode::ACCEPTED);

    // Schema drift: a column Aperture reads disappears → a clear error naming it, nothing written.
    sqlx::raw_sql("ALTER TABLE charging_sessions DROP COLUMN pack_kwh").execute(&mut a).await.unwrap();
    match rm.sync_once(&pool).await {
        Err(SyncError::Schema(m)) => assert_eq!(m, vec!["charging_sessions.pack_kwh".to_string()]),
        other => panic!("expected a schema error, got {other:?}"),
    }
    let (_, v, _) = call(&app, Method::GET, "/api/v1/connectivity").await;
    let p = provider(&v, "rivianmate");
    assert_eq!(p["status"], "error");
    assert_eq!(p["schema_missing"][0], "charging_sessions.pack_kwh");
    assert!(p["last_error"].as_str().unwrap().contains("charging_sessions.pack_kwh"));

    // Wrong password: a short error without connection details.
    let bad = rm_url.replace(&format!("{ROLE}:"), &format!("{ROLE}:x"));
    let st_bad = state(&pool, Some(&bad));
    let e = st_bad.providers.rivianmate.clone().unwrap().sync_once(&pool).await.unwrap_err().to_string();
    assert!(e.contains("sign-in refused"), "{e}");
    assert!(!e.contains("127.0.0.1"), "{e}");

    a.close().await.unwrap();
    let mut c = PgConnection::connect_with(&admin_opts).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {DB} WITH (FORCE)"))).execute(&mut c).await.unwrap();
}
