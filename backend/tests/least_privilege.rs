//! Regression tests for the least-privilege deploy (`deploy/sql/aperture-role.sql`): a login role
//! named `aperture` that owns a pre-created `aperture` schema and has no CREATE on the database.
//!
//! Two bugs hit exactly that setup:
//! - Postgres' default `search_path` is `"$user", public`, so for the `aperture` role an
//!   unqualified `settings` resolved to Aperture's own `aperture.settings` instead of TeslaMate's
//!   `public.settings` ("column preferred_range does not exist" on drives, charges, vehicle).
//! - `CREATE SCHEMA IF NOT EXISTS aperture` needs CREATE on the database even when the schema
//!   exists, so Ion, TOU tariffs, fuel prices etc. could not create their tables.
//!
//! Skipped unless `TEST_DATABASE_URL` (a superuser on the throwaway cluster) is set.

use std::collections::HashMap;

use aperture::{config::Config, db, settings::KvStore};
use sqlx::{PgPool, postgres::{PgConnectOptions, PgPoolOptions}};

const DB: &str = "teslamate_least_priv";
// Throwaway credentials for the local test cluster only.
const ROLE_PW: &str = "aperture_test";

async fn admin(url: &str, database: &str) -> PgPool {
    let opts: PgConnectOptions = url.parse::<PgConnectOptions>().unwrap().database(database);
    PgPoolOptions::new().max_connections(1).connect_with(opts).await.expect("connect as test superuser")
}

#[tokio::test]
async fn aperture_role_reads_teslamate_settings_and_creates_its_tables() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        return eprintln!("TEST_DATABASE_URL not set; skipping");
    };

    // Fresh database shaped like a TeslaMate install, with the documented role setup.
    let root = admin(&url, "postgres").await;
    sqlx::query("DROP DATABASE IF EXISTS teslamate_least_priv WITH (FORCE)").execute(&root).await.unwrap();
    sqlx::query("CREATE DATABASE teslamate_least_priv").execute(&root).await.unwrap();
    sqlx::raw_sql(
        "DO $$ BEGIN
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'aperture') THEN
             CREATE ROLE aperture LOGIN PASSWORD 'aperture_test';
           END IF;
         END $$",
    )
    .execute(&root)
    .await
    .unwrap();
    root.close().await;

    let tm = admin(&url, DB).await;
    sqlx::raw_sql(include_str!("fixtures/schema.sql")).execute(&tm).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO settings (inserted_at, updated_at, unit_of_length, unit_of_temperature, preferred_range, language)
           VALUES (now(), now(), 'mi', 'F', 'ideal', 'en');
         REVOKE CREATE ON DATABASE teslamate_least_priv FROM PUBLIC;
         GRANT CONNECT ON DATABASE teslamate_least_priv TO aperture;
         GRANT USAGE ON SCHEMA public TO aperture;
         GRANT SELECT ON ALL TABLES IN SCHEMA public TO aperture;
         CREATE SCHEMA IF NOT EXISTS aperture AUTHORIZATION aperture;",
    )
    .execute(&tm)
    .await
    .unwrap();
    tm.close().await;

    // Connect the way the app does: options built by Config.
    let base: PgConnectOptions = url.parse().unwrap();
    let m: HashMap<String, String> = [
        ("DATABASE_HOST", base.get_host().to_string()),
        ("DATABASE_PORT", base.get_port().to_string()),
        ("DATABASE_NAME", DB.to_string()),
        ("DATABASE_USER", "aperture".to_string()),
        ("DATABASE_PASS", ROLE_PW.to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let pool = PgPoolOptions::new().max_connections(2).connect_with(cfg.db.clone().unwrap()).await.unwrap();

    // Startup order as in production: Aperture's KV store creates `aperture.settings` first.
    let kv = KvStore::init(Some(aperture::appdb::AppDb::shared(pool.clone())), false).await;
    drop(kv);
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('aperture.settings') IS NOT NULL").fetch_one(&pool).await.unwrap();
    assert!(exists, "aperture.settings should be created in the pre-created schema");

    // TeslaMate's settings must still be the ones read.
    let s = db::teslamate_settings(&pool).await.expect("read public.settings");
    assert_eq!(s.unit_of_length, "mi");
    assert_eq!(s.preferred_range, "ideal");
    assert!(matches!(db::range_kind(&pool).await.unwrap(), db::RangeKind::Ideal));

    // Feature tables are created without CREATE on the database.
    aperture::ai::store::ensure_schema(&aperture::appdb::AppDb::shared(pool.clone())).await.expect("AI tables");
    aperture::tariff::store::ensure_schema(&aperture::appdb::AppDb::shared(pool.clone())).await.expect("tariff tables");
    aperture::fuel::store::ensure_schema(&aperture::appdb::AppDb::shared(pool.clone())).await.expect("fuel tables");

    pool.close().await;
}
