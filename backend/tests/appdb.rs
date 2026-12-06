//! Aperture's own database: the one-time copy of the legacy `aperture` schema out of
//! TeslaMate's database, and `drop-legacy-schema` (docs/API.md "Aperture's database").
//!
//! Uses two scratch databases on the test server (created and dropped here). Skipped unless
//! `TEST_DATABASE_URL` is set. Only fake values.

use aperture::appdb::{
    AppDb,
    legacy::{self, DropError, Dropped, Outcome},
};
use serde_json::{Value, json};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

async fn exec(p: &PgPool, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).execute(p).await.unwrap();
}

/// A fresh, empty database, dropped at the end.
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
        let db = format!("aperture_appdb_{suffix}_{}", std::process::id());
        exec(&admin, &format!("DROP DATABASE IF EXISTS {db}")).await;
        exec(&admin, &format!("CREATE DATABASE {db}")).await;
        Some(Self { admin, db, base })
    }

    async fn pool(&self) -> PgPool {
        PgPoolOptions::new().max_connections(3).connect_with(self.base.clone().database(&self.db)).await.unwrap()
    }

    async fn drop(self) {
        exec(&self.admin, &format!("DROP DATABASE {} WITH (FORCE)", self.db)).await;
    }
}

/// A legacy layout: Aperture's tables inside "TeslaMate's" database, with rows.
async fn seed_legacy(tm: &PgPool) {
    aperture::appdb::ensure_all_tables(&AppDb::shared(tm.clone())).await.unwrap();
    exec(tm, "DROP TABLE aperture.app_meta").await;
    // An older Aperture: a column added later is missing (its default applies after the copy).
    exec(tm, "ALTER TABLE aperture.price_suggestions DROP COLUMN converted_cost").await;
    exec(
        tm,
        r#"
        INSERT INTO aperture.settings (key, value) VALUES ('currency', '{"currency": "USD"}'), ('departure:1', '{"time": "07:15"}');
        INSERT INTO aperture.cost_sources (charge_id, source, cost) VALUES (3, 'manual', 12.35), (6, 'schedule', 6.82);
        INSERT INTO aperture.geofence_tariffs (geofence_id, schedule, enabled, enabled_at, saved_flat)
          VALUES (5, '{"timezone": "America/Los_Angeles"}', true, '2026-11-01T00:00:00Z', '{"billing_type": "per_kwh", "cost_per_unit": 0.31, "session_fee": null}');
        INSERT INTO aperture.price_suggestions (charge_id, station_id, station_name, distance_m, unit, rate, cost, price_basis, status)
          VALUES (2, 'st_demo', 'Demo Station', 12.5, 'kWh', 0.48, 9.99, 'history', 'pending');
        INSERT INTO aperture.ai_conversations (id, title, model) VALUES ('conv_demo', 'v1:ZmFrZS1lbnZlbG9wZQ', 'm');
        INSERT INTO aperture.ai_messages (conversation_id, turn_id, role, content, display)
          VALUES ('conv_demo', 't1', 'user', '"v1:ZmFrZS1jb250ZW50"', '"v1:ZmFrZS1kaXNwbGF5"'),
                 ('conv_demo', 't1', 'assistant', '"v1:ZmFrZS1yZXBseQ"', NULL);
        INSERT INTO aperture.command_log (car_id, via, command, result) VALUES (1, 'ui', 'honk_horn', 'ok'), (1, 'agent', 'flash_lights', 'failed');
        INSERT INTO aperture.fsd_samples (car_id, ts, miles, total_miles) VALUES (1, '2026-11-20T10:00:00Z', 12.5, 1000.25);
        "#,
    )
    .await;
}

async fn rows(p: &PgPool, table: &str, order: &str) -> Vec<Value> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(t) FROM aperture.{table} t ORDER BY {order}")))
        .fetch_all(p)
        .await
        .unwrap()
}

#[tokio::test]
async fn legacy_schema_is_copied_once_and_dropped_only_when_safe() {
    let Some(tm_db) = Scratch::new("tm").await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let app_db = Scratch::new("app").await.unwrap();
    let tm = tm_db.pool().await;
    let app = AppDb::separate(app_db.pool().await);
    seed_legacy(&tm).await;
    // A table this version does not know: not copied, and it blocks the drop.
    exec(&tm, "CREATE TABLE aperture.someday (id int); INSERT INTO aperture.someday VALUES (1)").await;

    // Before the copy: nothing to drop from.
    assert_eq!(legacy::drop_legacy(&tm, &app, true).await, Err(DropError::NotMigrated));
    assert_eq!(legacy::check_not_teslamate(&app).await, Ok(true));

    let Outcome::Copied(m) = legacy::migrate(&tm, &app).await.unwrap() else { panic!("expected a copy") };
    assert!(m.legacy_schema);
    assert_eq!(m.tables["settings"], 2);
    assert_eq!(m.tables["ai_messages"], 2);
    assert_eq!(m.tables["command_log"], 2);
    assert_eq!(m.tables["mcp_clients"], 0);
    assert_eq!(m.tables, m.inserted, "every row inserted");
    assert!(!m.tables.contains_key("someday"));

    // Same rows, values byte-for-byte (encrypted envelopes included).
    for (t, order) in [
        ("settings", "key"),
        ("cost_sources", "charge_id"),
        ("geofence_tariffs", "geofence_id"),
        ("ai_conversations", "id"),
        ("ai_messages", "id"),
        ("command_log", "id"),
        ("fsd_samples", "ts"),
    ] {
        assert_eq!(rows(&tm, t, order).await, rows(app.pg(), t, order).await, "aperture.{t}");
    }
    let content: Vec<String> = sqlx::query_scalar("SELECT content::text FROM aperture.ai_messages ORDER BY id").fetch_all(app.pg()).await.unwrap();
    assert_eq!(content, ["\"v1:ZmFrZS1jb250ZW50\"", "\"v1:ZmFrZS1yZXBseQ\""]);
    // A column the old schema lacked is there, NULL.
    let s: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM aperture.price_suggestions s").fetch_one(app.pg()).await.unwrap();
    assert_eq!((s["station_name"].clone(), s["converted_cost"].clone()), (json!("Demo Station"), Value::Null));
    // Sequences continue after the copied ids.
    let next: i64 = sqlx::query_scalar("INSERT INTO aperture.command_log (car_id, via, command, result) VALUES (1, 'ui', 'wake_up', 'ok') RETURNING id")
        .fetch_one(app.pg())
        .await
        .unwrap();
    assert_eq!(next, 3);
    sqlx::query("DELETE FROM aperture.command_log WHERE id = 3").execute(app.pg()).await.unwrap();

    // Idempotent: a second start copies nothing (even with new rows in the legacy schema).
    exec(&tm, "INSERT INTO aperture.settings (key, value) VALUES ('late', '1')").await;
    assert_eq!(legacy::migrate(&tm, &app).await.unwrap(), Outcome::AlreadyDone);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.settings").fetch_one(app.pg()).await.unwrap();
    assert_eq!(n, 2);
    let marker = legacy::read_marker(&app).await.unwrap().unwrap();
    assert_eq!(marker.tables, m.tables);

    // drop-legacy-schema: refused without --yes, on a count mismatch, and with unknown tables.
    assert_eq!(legacy::drop_legacy(&tm, &app, false).await, Err(DropError::NotConfirmed));
    assert_eq!(
        legacy::drop_legacy(&tm, &app, true).await,
        Err(DropError::UnknownTables(vec!["someday".into()])),
    );
    exec(&tm, "DROP TABLE aperture.someday").await;
    assert_eq!(
        legacy::drop_legacy(&tm, &app, true).await,
        Err(DropError::CountMismatch(vec![("settings".into(), 2, 3)])),
    );
    exec(&tm, "DELETE FROM aperture.settings WHERE key = 'late'").await;
    // A shared pool is never "Aperture's own database".
    assert_eq!(legacy::drop_legacy(&tm, &AppDb::shared(tm.clone()), true).await, Err(DropError::NotMigrated));
    let Ok(Dropped::Dropped(counts)) = legacy::drop_legacy(&tm, &app, true).await else { panic!("expected the drop") };
    assert_eq!(counts["ai_messages"], 2);
    let gone: bool = sqlx::query_scalar("SELECT to_regnamespace('aperture') IS NULL").fetch_one(&tm).await.unwrap();
    assert!(gone);
    assert_eq!(legacy::drop_legacy(&tm, &app, true).await, Ok(Dropped::NothingThere));
    // Aperture's copy is untouched.
    assert_eq!(rows(app.pg(), "settings", "key").await.len(), 2);

    tm.close().await;
    app.pg().close().await;
    tm_db.drop().await;
    app_db.drop().await;
}

#[tokio::test]
async fn no_legacy_schema_records_the_marker_and_a_teslamate_database_is_refused() {
    let Some(tm_db) = Scratch::new("tm2").await else { return eprintln!("TEST_DATABASE_URL not set; skipping") };
    let app_db = Scratch::new("app2").await.unwrap();
    let tm = tm_db.pool().await;
    let app = AppDb::separate(app_db.pool().await);

    let Outcome::Copied(m) = legacy::migrate(&tm, &app).await.unwrap() else { panic!() };
    assert!(!m.legacy_schema && m.tables.is_empty());
    assert_eq!(legacy::migrate(&tm, &app).await.unwrap(), Outcome::AlreadyDone);
    assert_eq!(legacy::drop_legacy(&tm, &app, true).await, Ok(Dropped::NothingThere));

    // APERTURE_DB_* pointing at TeslaMate's own database is refused at startup.
    exec(&tm, "CREATE TABLE schema_migrations (version bigint PRIMARY KEY, inserted_at timestamp)").await;
    assert!(legacy::check_not_teslamate(&AppDb::separate(tm.clone())).await.is_err());

    tm.close().await;
    app.pg().close().await;
    tm_db.drop().await;
    app_db.drop().await;
}
