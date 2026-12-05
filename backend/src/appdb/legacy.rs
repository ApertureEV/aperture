//! One-time move of the legacy `aperture` schema (inside TeslaMate's database) into
//! Aperture's own database, and `aperture drop-legacy-schema`.
//!
//! * Runs at startup in `teslamate` mode with `APERTURE_DB_*` set, while Aperture's database
//!   has no `aperture.app_meta` row [`MARKER`].
//! * Every known table's rows are copied in dependency order, in **one** transaction on
//!   Aperture's side, from **one** read-only snapshot of TeslaMate's side. Values are copied
//!   as stored (encrypted fields stay the same envelopes, under the same master key).
//!   A row whose key already exists in Aperture's database is kept (`ON CONFLICT DO NOTHING`).
//! * The marker records the legacy row count of every table. Nothing in TeslaMate's database
//!   is ever changed by the copy; `drop-legacy-schema` drops the old schema only with `--yes`
//!   and only while every legacy table still has exactly the recorded number of rows.

use std::collections::BTreeMap;

use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row};

use super::AppDb;

/// `aperture.app_meta` key of the migration marker.
pub const MARKER: &str = "migrated_from_teslamate";

/// Every `aperture.*` table of `teslamate` mode, in dependency order (parents first).
pub const TABLES: &[&str] = &[
    "settings",
    "geofence_tariffs",
    "cost_sources",
    "dcfc_stations",
    "dcfc_searches",
    "price_suggestions",
    "dcfc_attempts",
    "tesla_charging_sessions",
    "fsd_samples",
    "fuel_prices",
    "fx_rates",
    "vehicle_vin_decodes",
    "vehicle_recalls",
    "vehicle_profiles",
    "drivers",
    "driver_assignments",
    "ai_conversations",
    "ai_messages",
    "ai_proposals",
    "ai_audit",
    "ai_usage",
    "mcp_clients",
    "command_log",
];

/// Tables with a `bigserial id` whose sequence must continue after the copied rows.
const SERIAL_TABLES: &[&str] = &["ai_messages", "ai_audit", "ai_usage", "command_log", "drivers", "driver_assignments"];

/// Rows inserted per statement.
const BATCH: usize = 500;

/// The marker's value.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Marker {
    pub at: chrono::DateTime<chrono::Utc>,
    /// Whether TeslaMate's database had an `aperture` schema at all.
    pub legacy_schema: bool,
    /// Rows per legacy table at the time of the copy.
    pub tables: BTreeMap<String, i64>,
    /// Rows actually inserted (lower than `tables` only where a key already existed).
    pub inserted: BTreeMap<String, i64>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The marker was already there: nothing to do.
    AlreadyDone,
    /// Copied (possibly zero rows); the marker is now recorded.
    Copied(Marker),
}

pub async fn read_marker(app: &AppDb) -> Result<Option<Marker>, sqlx::Error> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('aperture.app_meta') IS NOT NULL").fetch_one(app.pg()).await? {
        return Ok(None);
    }
    let v: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM aperture.app_meta WHERE key = $1").bind(MARKER).fetch_optional(app.pg()).await?;
    Ok(v.map(|v| serde_json::from_value(v).unwrap_or_default()))
}

/// Tables of the `aperture` schema in TeslaMate's database (empty when there is none).
async fn legacy_tables(conn: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'aperture' AND c.relkind IN ('r', 'p') ORDER BY 1",
    )
    .fetch_all(conn)
    .await
}

async fn columns(conn: &mut PgConnection, table: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns \
         WHERE table_schema = 'aperture' AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(conn)
    .await
}

fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Refuses an `APERTURE_DB_*` that points at TeslaMate's own database: Aperture's database
/// must not have TeslaMate's tables (the mirror's own copy excepted). `Ok(false)`: not
/// reachable right now (checked again at the next start).
pub async fn check_not_teslamate(app: &AppDb) -> Result<bool, String> {
    let Ok((tm, mirror)) = sqlx::query_as::<_, (bool, bool)>(
        "SELECT to_regclass('public.schema_migrations') IS NOT NULL, to_regclass('aperture.mirror_meta') IS NOT NULL",
    )
    .fetch_one(app.pg())
    .await
    else {
        return Ok(false);
    };
    if tm && !mirror {
        return Err("APERTURE_DB_* points at a TeslaMate database (it has TeslaMate's schema_migrations). \
             Give Aperture its own, empty database (docs/API.md \"Aperture's database\")"
            .into());
    }
    Ok(true)
}

/// Copies the legacy schema into Aperture's database once (see the module docs).
pub async fn migrate(tm: &PgPool, app: &AppDb) -> Result<Outcome, sqlx::Error> {
    for q in super::APP_META_DDL {
        sqlx::query(*q).execute(app.pg()).await?;
    }
    if read_marker(app).await?.is_some() {
        return Ok(Outcome::AlreadyDone);
    }
    super::ensure_all_tables(app).await?;

    // One consistent, read-only snapshot of the legacy schema.
    let mut src = tm.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY").execute(&mut *src).await?;
    let present = legacy_tables(&mut src).await?;
    let mut marker = Marker { at: chrono::Utc::now(), legacy_schema: !present.is_empty(), ..Default::default() };
    let unknown: Vec<&String> = present.iter().filter(|t| !TABLES.contains(&t.as_str())).collect();
    if !unknown.is_empty() {
        tracing::warn!(tables = ?unknown, "legacy aperture schema has tables this version does not know; they are not copied");
    }

    let mut dst = app.pg().begin().await?;
    // Our own advisory lock: two instances starting at once copy only once.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('aperture.migrate_from_teslamate'))").execute(&mut *dst).await?;
    let done: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aperture.app_meta WHERE key = $1)").bind(MARKER).fetch_one(&mut *dst).await?;
    if done {
        return Ok(Outcome::AlreadyDone);
    }
    for &table in TABLES {
        if !present.iter().any(|t| t == table) {
            continue;
        }
        let src_cols = columns(&mut src, table).await?;
        let dst_cols = columns(&mut dst, table).await?;
        let cols: Vec<&String> = dst_cols.iter().filter(|c| src_cols.contains(c)).collect();
        if cols.is_empty() {
            continue;
        }
        let list = cols.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", ");
        let t = format!("aperture.{}", ident(table));
        let insert = format!(
            "INSERT INTO {t} ({list}) SELECT {list} FROM jsonb_populate_recordset(NULL::{t}, $1::jsonb) ON CONFLICT DO NOTHING"
        );
        let mut read = 0i64;
        let mut inserted = 0i64;
        let mut batch: Vec<serde_json::Value> = Vec::with_capacity(BATCH);
        {
            let select = format!("SELECT to_jsonb(s) AS r FROM {t} s");
            let mut rows = sqlx::query(sqlx::AssertSqlSafe(select)).fetch(&mut *src);
            while let Some(row) = rows.try_next().await? {
                batch.push(row.try_get("r")?);
                read += 1;
                if batch.len() == BATCH {
                    let v = serde_json::Value::Array(std::mem::take(&mut batch));
                    inserted += sqlx::query(sqlx::AssertSqlSafe(insert.clone())).bind(v).execute(&mut *dst).await?.rows_affected() as i64;
                }
            }
        }
        if !batch.is_empty() {
            let v = serde_json::Value::Array(batch);
            inserted += sqlx::query(sqlx::AssertSqlSafe(insert.clone())).bind(v).execute(&mut *dst).await?.rows_affected() as i64;
        }
        if SERIAL_TABLES.contains(&table) {
            let q = format!(
                "SELECT setval(pg_get_serial_sequence('{t}', 'id'), GREATEST((SELECT max(id) FROM {t}), 1), (SELECT max(id) FROM {t}) IS NOT NULL)"
            );
            sqlx::query(sqlx::AssertSqlSafe(q)).execute(&mut *dst).await?;
        }
        marker.tables.insert(table.to_string(), read);
        marker.inserted.insert(table.to_string(), inserted);
    }
    src.rollback().await?;
    let value = serde_json::to_value(&marker).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query("INSERT INTO aperture.app_meta (key, value) VALUES ($1, $2)").bind(MARKER).bind(value).execute(&mut *dst).await?;
    dst.commit().await?;
    Ok(Outcome::Copied(marker))
}

/// Startup: [`migrate`] with logging. Errors are logged (and retried on the next start).
pub async fn migrate_on_startup(tm: &PgPool, app: &AppDb) {
    match migrate(tm, app).await {
        Ok(Outcome::AlreadyDone) => {}
        Ok(Outcome::Copied(m)) if !m.legacy_schema => {
            tracing::info!("Aperture's database: no legacy aperture schema in TeslaMate's database, nothing to copy")
        }
        Ok(Outcome::Copied(m)) => {
            let rows: i64 = m.inserted.values().sum();
            tracing::warn!(
                rows,
                tables = m.tables.len(),
                "copied Aperture's data from TeslaMate's database (schema aperture) into Aperture's own database. \
                 The old schema is no longer used; once you have checked Aperture, remove it with \
                 `aperture drop-legacy-schema --yes` (docs/API.md \"Aperture's database\")"
            );
        }
        Err(e) => tracing::error!(
            error = %e,
            "could not copy Aperture's data from TeslaMate's database (schema aperture) into Aperture's own database; \
             will retry on the next start. Aperture runs on its own database meanwhile"
        ),
    }
}

#[derive(Debug, PartialEq)]
pub enum DropError {
    /// `--yes` was not given.
    NotConfirmed,
    /// Aperture's database has no migration marker.
    NotMigrated,
    /// Row counts differ from the ones recorded at the copy (table, recorded, now).
    CountMismatch(Vec<(String, i64, i64)>),
    /// Tables the copy did not know (they would be lost).
    UnknownTables(Vec<String>),
    Db(String),
}

impl std::fmt::Display for DropError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DropError::NotConfirmed => write!(f, "refusing to drop anything without --yes"),
            DropError::NotMigrated => write!(f, "Aperture's database has no record of the copy; start Aperture with APERTURE_DB_* first"),
            DropError::CountMismatch(v) => {
                write!(f, "row counts differ from the copy, nothing dropped:")?;
                for (t, was, now) in v {
                    write!(f, " aperture.{t} copied {was} rows, now has {now};")?;
                }
                Ok(())
            }
            DropError::UnknownTables(v) => write!(f, "the legacy schema has tables Aperture did not copy ({}); nothing dropped", v.join(", ")),
            DropError::Db(e) => write!(f, "database error: {e}"),
        }
    }
}

impl From<sqlx::Error> for DropError {
    fn from(e: sqlx::Error) -> Self {
        DropError::Db(e.to_string())
    }
}

/// What `drop-legacy-schema` did.
#[derive(Debug, PartialEq)]
pub enum Dropped {
    /// There was no `aperture` schema in TeslaMate's database.
    NothingThere,
    /// Dropped, with the rows each table had.
    Dropped(BTreeMap<String, i64>),
}

/// Drops the `aperture` schema from TeslaMate's database, only when confirmed, after the copy,
/// and while every legacy table has exactly the row count recorded at the copy.
pub async fn drop_legacy(tm: &PgPool, app: &AppDb, yes: bool) -> Result<Dropped, DropError> {
    if !yes {
        return Err(DropError::NotConfirmed);
    }
    if !app.is_separate() {
        return Err(DropError::NotMigrated);
    }
    let marker = read_marker(app).await?.ok_or(DropError::NotMigrated)?;
    let mut tx = tm.begin().await?;
    let present = legacy_tables(&mut tx).await?;
    let has_schema: bool = sqlx::query_scalar("SELECT to_regnamespace('aperture') IS NOT NULL").fetch_one(&mut *tx).await?;
    if !has_schema {
        return Ok(Dropped::NothingThere);
    }
    let unknown: Vec<String> = present.iter().filter(|t| !marker.tables.contains_key(*t)).cloned().collect();
    if !unknown.is_empty() {
        return Err(DropError::UnknownTables(unknown));
    }
    let mut counts = BTreeMap::new();
    let mut mismatch = Vec::new();
    for t in &present {
        let q = format!("aperture.{}", ident(t));
        // No writes slip in between the count and the drop.
        sqlx::query(sqlx::AssertSqlSafe(format!("LOCK TABLE {q} IN SHARE MODE"))).execute(&mut *tx).await?;
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {q}"))).fetch_one(&mut *tx).await?;
        let was = marker.tables.get(t).copied().unwrap_or(-1);
        if n != was {
            mismatch.push((t.clone(), was, n));
        }
        counts.insert(t.clone(), n);
    }
    // Every copied table must also exist in Aperture's database with at least the inserted rows' table.
    for t in marker.tables.keys() {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL").bind(format!("aperture.{t}")).fetch_one(app.pg()).await?;
        if !exists {
            mismatch.push((t.clone(), marker.tables[t], -1));
        }
    }
    if !mismatch.is_empty() {
        return Err(DropError::CountMismatch(mismatch));
    }
    sqlx::query("DROP SCHEMA aperture CASCADE").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Dropped::Dropped(counts))
}
