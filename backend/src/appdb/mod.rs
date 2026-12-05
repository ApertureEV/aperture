//! Aperture's own database: every table in the `aperture` schema (settings, tariffs, cost
//! sources, DCFC/Fleet/AI/fuel/vehicle stores, command log, mirror bookkeeping).
//!
//! Three layouts (docs/API.md "Aperture's database"):
//!
//! * **separate** (`teslamate` mode with `APERTURE_DB_*`): the `aperture` schema lives in
//!   Aperture's own Postgres; TeslaMate's database only receives the edits TeslaMate's own UI
//!   can make (geofences, `charging_processes.cost/geofence_id`, `drives.*_geofence_id`).
//! * **legacy** (`teslamate` mode without `APERTURE_DB_*`): the `aperture` schema inside
//!   TeslaMate's database, as before. Deprecated.
//! * **mirror** (`teslamateapi` mode): one database (Aperture's) holds the TeslaMate-shaped
//!   mirror tables and the `aperture` schema.
//!
//! Code that touches both sides never joins across them: it queries TeslaMate's pool and
//! [`AppDb`] separately and merges in Rust. Writes that touch both use [`Tx2`], which is one
//! transaction when both sides share a database (legacy, mirror) and two otherwise.

pub mod legacy;

use sqlx::{PgConnection, PgPool, Postgres, Transaction};

/// Aperture's own database (the `aperture` schema). A distinct type so a TeslaMate pool can
/// never be passed where Aperture's tables are meant (and vice versa).
#[derive(Clone, Debug)]
pub struct AppDb {
    pool: PgPool,
    separate: bool,
}

impl AppDb {
    /// Aperture's own database, separate from TeslaMate's.
    pub fn separate(pool: PgPool) -> Self {
        Self { pool, separate: true }
    }

    /// The same database as the TeslaMate data (legacy layout, mirror mode).
    pub fn shared(pool: PgPool) -> Self {
        Self { pool, separate: false }
    }

    /// The underlying pool, for queries on `aperture.*` tables only.
    pub fn pg(&self) -> &PgPool {
        &self.pool
    }

    /// Whether this is a different database than the TeslaMate data.
    pub fn is_separate(&self) -> bool {
        self.separate
    }
}

/// Which side commits first in [`Tx2::commit`] (only matters with two databases).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitOrder {
    /// Aperture's side first: for writes that move a value out of TeslaMate's database into
    /// Aperture's (e.g. a geofence's flat tariff into `saved_flat`), and for provenance rows
    /// (`cost_sources`) that read paths only trust while they match TeslaMate's value.
    AppFirst,
    /// TeslaMate's side first: the change is visible in TeslaMate before Aperture records it.
    TmFirst,
}

/// A write that touches TeslaMate's tables and Aperture's. With a shared database it is one
/// transaction (atomic, as before); with two databases it is two transactions committed in
/// the order the caller picks, so a crash between the commits leaves a state the reader
/// paths and background jobs tolerate (see each caller's comment).
pub struct Tx2 {
    tm: Transaction<'static, Postgres>,
    app: Option<Transaction<'static, Postgres>>,
    app_pool: Option<PgPool>,
}

impl Tx2 {
    pub async fn begin(tm: &PgPool, app: &AppDb) -> Result<Self, sqlx::Error> {
        let tm_tx = tm.begin().await?;
        let (app_tx, app_pool) = if app.separate { (Some(app.pool.begin().await?), Some(app.pool.clone())) } else { (None, None) };
        Ok(Self { tm: tm_tx, app: app_tx, app_pool })
    }

    /// TeslaMate's side.
    pub fn tm(&mut self) -> &mut PgConnection {
        &mut self.tm
    }

    /// Aperture's side (the same transaction when the database is shared).
    pub fn app(&mut self) -> &mut PgConnection {
        match &mut self.app {
            Some(t) => t,
            None => &mut self.tm,
        }
    }

    /// Whether the two sides are separate transactions.
    pub fn is_split(&self) -> bool {
        self.app.is_some()
    }

    /// Two databases: commits Aperture's side now and starts a new transaction for it (a
    /// step that must be durable before TeslaMate's side changes). No-op when shared.
    pub async fn checkpoint_app(&mut self) -> Result<(), sqlx::Error> {
        if let (Some(t), Some(p)) = (self.app.take(), &self.app_pool) {
            t.commit().await?;
            self.app = Some(p.begin().await?);
        }
        Ok(())
    }

    pub async fn commit(self, order: CommitOrder) -> Result<(), sqlx::Error> {
        let Some(app) = self.app else { return self.tm.commit().await };
        match order {
            CommitOrder::AppFirst => {
                app.commit().await?;
                self.tm.commit().await
            }
            CommitOrder::TmFirst => {
                self.tm.commit().await?;
                app.commit().await
            }
        }
    }

    pub async fn rollback(self) -> Result<(), sqlx::Error> {
        if let Some(app) = self.app {
            app.rollback().await?;
        }
        self.tm.rollback().await
    }
}

/// `aperture.app_meta`: one JSON value per key (separate layout only).
pub const APP_META_DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.app_meta (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())",
];

/// `aperture.command_log` (car-control builds write it; every build can hold a copied one).
pub const COMMAND_LOG_DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.command_log (
        id bigserial PRIMARY KEY,
        at timestamptz NOT NULL DEFAULT now(),
        car_id bigint NOT NULL,
        user_name text,
        via text NOT NULL,
        command text NOT NULL,
        params jsonb NOT NULL DEFAULT '{}'::jsonb,
        result text NOT NULL CHECK (result IN ('pending', 'ok', 'failed', 'error')),
        detail text,
        duration_ms integer)",
    "CREATE INDEX IF NOT EXISTS command_log_at_idx ON aperture.command_log (at DESC)",
];

/// Every `aperture.*` table definition Aperture uses in `teslamate` mode, in dependency
/// order (the data migration creates them all before copying).
pub async fn ensure_all_tables(app: &AppDb) -> Result<(), sqlx::Error> {
    for q in APP_META_DDL {
        sqlx::query(*q).execute(app.pg()).await?;
    }
    crate::settings::ensure_schema(app).await?;
    crate::tariff::store::ensure_schema(app).await?;
    crate::dcfc::store::ensure_schema(app).await?;
    crate::fleet::store::ensure_schema(app).await?;
    crate::fuel::store::ensure_schema(app).await?;
    crate::vehicle::nhtsa::ensure_schema(app).await?;
    crate::ai::store::ensure_schema(app).await?;
    crate::garage::ensure_schema(app).await?;
    crate::drivers::store::ensure_schema(app.pg()).await?;
    for q in COMMAND_LOG_DDL {
        sqlx::query(*q).execute(app.pg()).await?;
    }
    Ok(())
}
