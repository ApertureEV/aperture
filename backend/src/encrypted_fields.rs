//! The DB columns encrypted at the application level (docs/API.md "Secrets & encryption"):
//! startup migration of plaintext rows and `aperture rekey`.

use serde_json::Value;
use sqlx::Row;

use crate::vault::{FieldCipher, VaultError, is_envelope_json};

/// One encrypted column. Every fragment is a trusted constant (used in `sqlf!`).
pub struct Column {
    pub table: &'static str,
    pub id: &'static str,
    /// SQL type of `id` (keyset pagination parameter cast).
    pub id_type: &'static str,
    /// First keyset value (below every id).
    pub id_start: &'static str,
    pub column: &'static str,
    /// `jsonb` (envelope stored as a JSON string) or `text`.
    pub json: bool,
    /// Associated data: binds a value to its column.
    pub aad: &'static str,
}

pub const AI_TITLE: Column = Column {
    table: "aperture.ai_conversations",
    id: "id",
    id_type: "text",
    id_start: "",
    column: "title",
    json: false,
    aad: "aperture.ai_conversations.title",
};
pub const AI_CONTENT: Column = Column {
    table: "aperture.ai_messages",
    id: "id",
    id_type: "int8",
    id_start: "-1",
    column: "content",
    json: true,
    aad: "aperture.ai_messages.content",
};
pub const AI_DISPLAY: Column = Column {
    table: "aperture.ai_messages",
    id: "id",
    id_type: "int8",
    id_start: "-1",
    column: "display",
    json: true,
    aad: "aperture.ai_messages.display",
};
pub const TESLA_RAW: Column = Column {
    table: "aperture.tesla_charging_sessions",
    id: "id",
    id_type: "text",
    id_start: "",
    column: "raw",
    json: true,
    aad: crate::fleet::store::RAW_AAD,
};

/// Every encrypted column.
pub const COLUMNS: [&Column; 4] = [&AI_TITLE, &AI_CONTENT, &AI_DISPLAY, &TESLA_RAW];

const BATCH: i64 = 200;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub rewritten: u64,
    pub skipped: u64,
}

fn value_of(c: &Column, r: &sqlx::postgres::PgRow) -> Result<Value, sqlx::Error> {
    if c.json { r.try_get::<Value, _>("v") } else { r.try_get::<String, _>("v").map(Value::String) }
}

/// Visits every non-NULL value of `c` (keyset pagination by id) and writes back the values
/// `f` returns `Some` for, one transaction per batch.
async fn rewrite(pool: &crate::appdb::AppDb, c: &Column, mut f: impl FnMut(&Value) -> Result<Option<Value>, VaultError>) -> Result<Stats, sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL").bind(c.table).fetch_one(pool.pg()).await?;
    if !exists {
        return Ok(Stats::default());
    }
    let mut last = c.id_start.to_string();
    let mut stats = Stats::default();
    loop {
        let select = crate::sqlf!(
            "SELECT {id}::text AS id, {col} AS v FROM {t} WHERE {col} IS NOT NULL AND {id} > $1::{ty} ORDER BY {id} LIMIT $2",
            id = c.id,
            col = c.column,
            t = c.table,
            ty = c.id_type
        );
        let rows = sqlx::query(select).bind(&last).bind(BATCH).fetch_all(pool.pg()).await?;
        let Some(tail) = rows.last() else { break };
        last = tail.try_get("id")?;
        let mut tx = pool.pg().begin().await?;
        for r in &rows {
            let id: String = r.try_get("id")?;
            let v = value_of(c, r)?;
            match f(&v) {
                Ok(Some(new)) => {
                    let update = crate::sqlf!("UPDATE {t} SET {col} = $1 WHERE {id} = $2::{ty}", t = c.table, col = c.column, id = c.id, ty = c.id_type);
                    let q = sqlx::query(update);
                    let q = if c.json { q.bind(new) } else { q.bind(new.as_str().unwrap_or_default().to_string()) };
                    q.bind(&id).execute(&mut *tx).await?;
                    stats.rewritten += 1;
                }
                Ok(None) => stats.skipped += 1,
                Err(e) => return Err(sqlx::Error::Decode(Box::new(e))),
            }
        }
        tx.commit().await?;
        if (rows.len() as i64) < BATCH {
            break;
        }
    }
    Ok(stats)
}

fn is_envelope_value(c: &Column, v: &Value) -> bool {
    if c.json { is_envelope_json(v) } else { v.as_str().is_some_and(crate::vault::is_envelope) }
}

fn seal_value(f: &FieldCipher, c: &Column, v: &Value) -> Result<Value, VaultError> {
    if c.json { f.seal_json(c.aad, v) } else { f.seal_str(c.aad, v.as_str().unwrap_or_default()).map(Value::String) }
}

fn open_value(f: &FieldCipher, c: &Column, v: &Value) -> Result<Value, VaultError> {
    if c.json { f.open_json(c.aad, v) } else { f.open_str(c.aad, v.as_str().unwrap_or_default()).map(Value::String) }
}

/// Encrypts every plaintext value (startup, once a master key is present). Idempotent.
pub async fn encrypt_plaintext(pool: &crate::appdb::AppDb, f: &FieldCipher) -> Result<Stats, sqlx::Error> {
    let mut total = Stats::default();
    for c in COLUMNS {
        let s = rewrite(pool, c, |v| if is_envelope_value(c, v) { Ok(None) } else { seal_value(f, c, v).map(Some) }).await?;
        total.rewritten += s.rewritten;
        total.skipped += s.skipped;
    }
    Ok(total)
}

/// Re-encrypts every value from `old` to `new` (`aperture rekey`). Values already readable
/// with `new` are skipped, so an interrupted run can be repeated. Fails on a value neither
/// key can read (nothing of that batch is written).
pub async fn rekey(pool: &crate::appdb::AppDb, old: &FieldCipher, new: &FieldCipher) -> Result<Stats, sqlx::Error> {
    let mut total = Stats::default();
    for c in COLUMNS {
        let s = rewrite(pool, c, |v| {
            if !is_envelope_value(c, v) {
                // Plaintext left over: encrypt it under the new key.
                return seal_value(new, c, v).map(Some);
            }
            if open_value(new, c, v).is_ok() {
                return Ok(None);
            }
            let plain = open_value(old, c, v)?;
            seal_value(new, c, &plain).map(Some)
        })
        .await?;
        total.rewritten += s.rewritten;
        total.skipped += s.skipped;
    }
    Ok(total)
}

/// Startup: encrypts plaintext rows when the master key is present (logs only).
pub async fn migrate_on_startup(pool: crate::appdb::AppDb, key: std::sync::Arc<crate::vault::MasterKey>) {
    match encrypt_plaintext(&pool, key.fields()).await {
        Ok(s) if s.rewritten > 0 => tracing::warn!(rows = s.rewritten, "encrypted existing Ion history / Tesla raw JSON rows"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "could not encrypt existing plaintext rows; will retry on the next start"),
    }
}
