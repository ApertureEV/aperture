//! TeslaMate schema check (docs/API.md "TeslaMate schema check") against a scratch database
//! built from `tests/fixtures/{schema,seed}.sql`, then broken on purpose.
//! Skipped unless `TEST_DATABASE_URL` is set.

use std::{collections::HashMap, sync::Arc};

use aperture::{
    AppState, build_router,
    config::Config,
    db::schema_check::{self, SchemaFeature, SchemaProblemKind, SchemaStatus},
    mqtt::LiveHub,
    settings::KvStore,
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tower::ServiceExt;

async fn exec(p: &PgPool, sql: String) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(p).await.unwrap();
}

/// A fresh database (and a SELECT-only role) for this test, dropped on success.
struct Scratch {
    admin: PgPool,
    db: String,
    role: String,
    base: PgConnectOptions,
}

impl Scratch {
    async fn new() -> Option<Self> {
        let url = std::env::var("TEST_DATABASE_URL").ok()?;
        let base: PgConnectOptions = url.parse().unwrap();
        let admin = PgPoolOptions::new().max_connections(1).connect_with(base.clone().database("postgres")).await.unwrap();
        let id = std::process::id();
        let (db, role) = (format!("aperture_schema_{id}"), format!("aperture_ro_{id}"));
        exec(&admin, format!("DROP DATABASE IF EXISTS {db}")).await;
        exec(&admin, format!("DROP ROLE IF EXISTS {role}")).await;
        exec(&admin, format!("CREATE DATABASE {db}")).await;
        exec(&admin, format!("CREATE ROLE {role} LOGIN PASSWORD '{role}'")).await;
        let s = Self { admin, db, role, base };
        let p = s.owner().await;
        for f in ["schema.sql", "seed.sql"] {
            let sql = std::fs::read_to_string(format!("{}/tests/fixtures/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&p).await.unwrap();
        }
        exec(&p, format!("GRANT USAGE ON SCHEMA public TO {}; GRANT SELECT ON ALL TABLES IN SCHEMA public TO {}", s.role, s.role)).await;
        p.close().await;
        Some(s)
    }

    async fn owner(&self) -> PgPool {
        PgPoolOptions::new().max_connections(2).connect_with(self.base.clone().database(&self.db)).await.unwrap()
    }

    async fn read_only(&self) -> PgPool {
        let o = self.base.clone().database(&self.db).username(&self.role).password(&self.role);
        PgPoolOptions::new().max_connections(2).connect_with(o).await.unwrap()
    }

    async fn drop(self) {
        exec(&self.admin, format!("DROP DATABASE {} WITH (FORCE)", self.db)).await;
        exec(&self.admin, format!("DROP ROLE {}", self.role)).await;
    }
}

#[tokio::test]
async fn detects_mismatch_and_maps_errors() {
    let Some(s) = Scratch::new().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };
    let pool = s.owner().await;

    // The fixture is TeslaMate's current schema: nothing missing.
    let r = schema_check::check(&pool, true).await.unwrap();
    assert_eq!(r.status, SchemaStatus::Ok, "{}", schema_check::render(&r));
    assert!(r.teslamate_schema_version.is_some());

    // A SELECT-only role: reads are fine, the writes Aperture makes are reported...
    let ro = s.read_only().await;
    let r = schema_check::check(&ro, true).await.unwrap();
    let privs: Vec<&str> = r.problems.iter().filter(|p| p.kind == SchemaProblemKind::Privilege).map(|p| p.object.as_str()).collect();
    assert_eq!(privs, ["INSERT geofences", "UPDATE geofences", "DELETE geofences", "UPDATE drives", "UPDATE charging_processes"]);
    assert_eq!(r.affected, [SchemaFeature::Costs, SchemaFeature::Geofences]);
    // ...but not in View-only mode.
    assert_eq!(schema_check::check(&ro, false).await.unwrap().status, SchemaStatus::Ok);
    ro.close().await;

    // A future TeslaMate renames a column and drops an extension.
    exec(&pool, "ALTER TABLE drives RENAME COLUMN distance TO distance_km; DROP EXTENSION earthdistance CASCADE".into()).await;
    let r = schema_check::check(&pool, true).await.unwrap();
    assert_eq!(r.status, SchemaStatus::Mismatch);
    let objects: Vec<&str> = r.problems.iter().map(|p| p.object.as_str()).collect();
    assert_eq!(objects, ["drives.distance", "earthdistance"]);
    assert_eq!(r.affected, [SchemaFeature::Drives, SchemaFeature::Geofences, SchemaFeature::Map, SchemaFeature::Insights]);

    // The API: an undefined column is 503 schema_mismatch (not a generic db_error), and
    // Settings carries the report.
    let m: HashMap<&str, &str> = [("APERTURE_AUTH", "none"), ("APERTURE_TILES_DIR", "/nonexistent-aperture-tiles")].into();
    let cfg = Config::from_lookup(|k| m.get(k).map(|v| v.to_string())).unwrap();
    let kv = KvStore::init(Some(aperture::appdb::AppDb::shared(pool.clone())), false).await;
    let st = AppState::new(cfg, Some(pool.clone()), Arc::new(LiveHub::new()), kv);
    st.schema.set(r).await;
    let app = build_router(st);
    let get = |uri: &'static str| {
        let app = app.clone();
        async move {
            let resp = app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
            let status = resp.status();
            let b = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&b).unwrap_or(Value::Null))
        }
    };
    let (status, v) = get("/api/v1/cars/1/drives").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(v["error"]["code"], "schema_mismatch");
    let (status, v) = get("/api/v1/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["teslamate_schema"]["status"], "mismatch");
    assert_eq!(v["teslamate_schema"]["problems"][0]["kind"], "column");
    let (_, v) = get("/api/v1/health").await;
    assert_eq!(v["teslamate_schema"], "mismatch");

    pool.close().await;
    s.drop().await;
}
