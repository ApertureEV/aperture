//! Audit log `aperture.command_log`: one row per command attempt, written
//! **before** the command is sent (`pending`) and completed afterwards. Falls
//! back to an in-memory ring (last [`MEMORY_ROWS`]) when the database is
//! missing or not writable.

use std::{collections::VecDeque, sync::Mutex};

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tokio::sync::OnceCell;

pub const MEMORY_ROWS: usize = 500;

use crate::appdb::COMMAND_LOG_DDL as DDL;

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct CommandLogEntry {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub car_id: i64,
    pub user: Option<String>,
    pub via: String,
    pub command: String,
    pub params: Value,
    /// `pending` | `ok` | `failed` (car refused) | `error` (not delivered).
    pub result: String,
    pub detail: Option<String>,
    pub duration_ms: Option<i32>,
}

pub struct CommandLogStore {
    pool: Option<PgPool>,
    no_migrate: bool,
    schema: OnceCell<bool>,
    memory: Mutex<(i64, VecDeque<CommandLogEntry>)>,
}

impl std::fmt::Debug for CommandLogStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandLogStore").field("db", &self.pool.is_some()).finish_non_exhaustive()
    }
}

impl CommandLogStore {
    /// `pool`: Aperture's own database (`aperture.command_log`).
    pub fn new(pool: Option<crate::appdb::AppDb>, no_migrate: bool) -> Self {
        Self { pool: pool.map(|a| a.pg().clone()), no_migrate, schema: OnceCell::new(), memory: Mutex::new((0, VecDeque::new())) }
    }

    /// The pool when the table is usable.
    async fn db(&self) -> Option<&PgPool> {
        let pool = self.pool.as_ref()?;
        let ok = *self
            .schema
            .get_or_init(|| async {
                let r = async {
                    if !self.no_migrate {
                        crate::db::run_ddl(pool, DDL).await?;
                    }
                    sqlx::query("SELECT 1 FROM aperture.command_log LIMIT 1").execute(pool).await.map(|_| ())
                };
                match r.await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "aperture.command_log is not usable; the command audit log is kept in memory");
                        false
                    }
                }
            })
            .await;
        ok.then_some(pool)
    }

    /// Writes the `pending` row; returns its id.
    pub async fn begin(&self, car_id: i64, user: Option<&str>, via: &str, command: &str, params: &Value) -> Result<i64, String> {
        if let Some(pool) = self.db().await {
            return sqlx::query_scalar::<_, i64>(
                "INSERT INTO aperture.command_log (car_id, user_name, via, command, params, result) \
                 VALUES ($1, $2, $3, $4, $5, 'pending') RETURNING id",
            )
            .bind(car_id)
            .bind(user)
            .bind(via)
            .bind(command)
            .bind(params)
            .fetch_one(pool)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "could not write the command audit row");
                "audit log unavailable".to_string()
            });
        }
        let mut m = self.memory.lock().map_err(|_| "audit log unavailable".to_string())?;
        m.0 += 1;
        let id = m.0;
        m.1.push_front(CommandLogEntry {
            id,
            at: Utc::now(),
            car_id,
            user: user.map(str::to_string),
            via: via.to_string(),
            command: command.to_string(),
            params: params.clone(),
            result: "pending".into(),
            detail: None,
            duration_ms: None,
        });
        m.1.truncate(MEMORY_ROWS);
        Ok(id)
    }

    pub async fn finish(&self, id: i64, result: &str, detail: Option<&str>, duration_ms: i32) {
        if let Some(pool) = self.db().await {
            if let Err(e) = sqlx::query("UPDATE aperture.command_log SET result = $2, detail = $3, duration_ms = $4 WHERE id = $1")
                .bind(id)
                .bind(result)
                .bind(detail)
                .bind(duration_ms)
                .execute(pool)
                .await
            {
                tracing::error!(error = %e, id, "could not complete the command audit row");
            }
            return;
        }
        if let Ok(mut m) = self.memory.lock()
            && let Some(row) = m.1.iter_mut().find(|r| r.id == id)
        {
            row.result = result.to_string();
            row.detail = detail.map(str::to_string);
            row.duration_ms = Some(duration_ms);
        }
    }

    pub async fn list(&self, car_id: Option<i64>, limit: i64) -> Result<Vec<CommandLogEntry>, sqlx::Error> {
        if let Some(pool) = self.db().await {
            let rows = sqlx::query(
                "SELECT id, at, car_id, user_name, via, command, params, result, detail, duration_ms \
                 FROM aperture.command_log WHERE ($1::int8 IS NULL OR car_id = $1) ORDER BY id DESC LIMIT $2",
            )
            .bind(car_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            return rows
                .iter()
                .map(|r| {
                    Ok(CommandLogEntry {
                        id: r.try_get("id")?,
                        at: r.try_get("at")?,
                        car_id: r.try_get("car_id")?,
                        user: r.try_get("user_name")?,
                        via: r.try_get("via")?,
                        command: r.try_get("command")?,
                        params: r.try_get("params")?,
                        result: r.try_get("result")?,
                        detail: r.try_get("detail")?,
                        duration_ms: r.try_get("duration_ms")?,
                    })
                })
                .collect();
        }
        let m = self.memory.lock().map(|m| m.1.clone()).unwrap_or_default();
        Ok(m.into_iter().filter(|r| car_id.is_none_or(|c| r.car_id == c)).take(limit.max(0) as usize).collect())
    }
}
