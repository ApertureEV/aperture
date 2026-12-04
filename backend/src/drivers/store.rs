//! `aperture.drivers` and `aperture.driver_assignments` (schema `aperture`, never TeslaMate's).
//!
//! Overlap invariants (a car has at most one driver at any instant, a driver is on at most one
//! car at any instant) are checked and written inside one transaction that holds a
//! transaction-scoped advisory lock, so concurrent writers serialize without needing the
//! `btree_gist` extension. An open assignment (`end_at IS NULL`) runs to infinity.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Row, Transaction};

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.drivers (
        id bigserial PRIMARY KEY,
        name text NOT NULL,
        note text,
        login text,
        active boolean NOT NULL DEFAULT true,
        created_at timestamptz NOT NULL DEFAULT now(),
        updated_at timestamptz NOT NULL DEFAULT now())",
    "CREATE TABLE IF NOT EXISTS aperture.driver_assignments (
        id bigserial PRIMARY KEY,
        driver_id int8 NOT NULL REFERENCES aperture.drivers(id),
        source text NOT NULL DEFAULT 'teslamate',
        car_id int8 NOT NULL,
        start_at timestamptz NOT NULL,
        end_at timestamptz NULL,
        note text,
        created_by text NOT NULL,
        created_at timestamptz NOT NULL DEFAULT now(),
        CHECK (end_at IS NULL OR end_at > start_at))",
    "CREATE INDEX IF NOT EXISTS driver_assignments_car_start ON aperture.driver_assignments (car_id, start_at)",
    "CREATE INDEX IF NOT EXISTS driver_assignments_driver_start ON aperture.driver_assignments (driver_id, start_at)",
];

pub async fn ensure_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    for q in DDL {
        sqlx::query(*q).execute(pool).await?;
    }
    Ok(())
}

/// Arbitrary constant key of the advisory lock that serializes assignment writes.
const LOCK_KEY: i64 = 0x4150_4452_5631; // "APDRV1"

#[derive(Debug, Clone)]
pub struct DriverRow {
    pub id: i64,
    pub name: String,
    pub note: Option<String>,
    pub login: Option<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct AssignmentRow {
    pub id: i64,
    pub driver_id: i64,
    pub car_id: i64,
    pub source: String,
    pub start_at: DateTime<Utc>,
    pub end_at: Option<DateTime<Utc>>,
    pub note: Option<String>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for DriverRow {
    fn from_row(r: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: r.try_get("id")?,
            name: r.try_get("name")?,
            note: r.try_get("note")?,
            login: r.try_get("login")?,
            active: r.try_get("active")?,
            created_at: r.try_get("created_at")?,
            updated_at: r.try_get("updated_at")?,
        })
    }
}

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for AssignmentRow {
    fn from_row(r: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: r.try_get("id")?,
            driver_id: r.try_get("driver_id")?,
            car_id: r.try_get("car_id")?,
            source: r.try_get("source")?,
            start_at: r.try_get("start_at")?,
            end_at: r.try_get("end_at")?,
            note: r.try_get("note")?,
            created_by: r.try_get("created_by")?,
            created_at: r.try_get("created_at")?,
        })
    }
}

const DRIVER_COLS:&str = "id, name, note, login, active, created_at, updated_at";
const ASSIGNMENT_COLS: &str = "id, driver_id, car_id, source, start_at, end_at, note, created_by, created_at";

/// Why a transactional write was refused.
#[derive(Debug)]
pub enum Refusal {
    NoDriver,
    DriverInactive,
    DriverClockedIn,
    CarInUse,
    Overlap,
    HasAssignments,
    NotClockedIn,
    /// `at` is not after the assignment's start.
    EndBeforeStart,
}

pub enum StoreError {
    Refused(Refusal),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        StoreError::Db(e)
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

fn refuse<T>(r: Refusal) -> StoreResult<T> {
    Err(StoreError::Refused(r))
}

async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(LOCK_KEY).execute(&mut **tx).await?;
    Ok(())
}

async fn driver_active(tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar("SELECT active FROM aperture.drivers WHERE id = $1").bind(id).fetch_optional(&mut **tx).await
}

// ------------------------------------------------------------------ drivers

/// Active drivers first, then by name.
pub async fn list_drivers(pool: &PgPool) -> Result<Vec<DriverRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!("SELECT {DRIVER_COLS} FROM aperture.drivers ORDER BY active DESC, lower(name), id")).fetch_all(pool).await
}

pub async fn get_driver(pool: &PgPool, id: i64) -> Result<Option<DriverRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!("SELECT {DRIVER_COLS} FROM aperture.drivers WHERE id = $1")).bind(id).fetch_optional(pool).await
}

pub async fn insert_driver(pool: &PgPool, name: &str, note: Option<&str>, login: Option<&str>, active: bool) -> Result<DriverRow, sqlx::Error> {
    sqlx::query_as(crate::sqlf!("INSERT INTO aperture.drivers (name, note, login, active) VALUES ($1, $2, $3, $4) RETURNING {DRIVER_COLS}"))
        .bind(name)
        .bind(note)
        .bind(login)
        .bind(active)
        .fetch_one(pool)
        .await
}

pub async fn update_driver(
    pool: &PgPool,
    id: i64,
    name: &str,
    note: Option<&str>,
    login: Option<&str>,
    active: bool,
) -> Result<Option<DriverRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!(
        "UPDATE aperture.drivers SET name = $2, note = $3, login = $4, active = $5, updated_at = now() WHERE id = $1 RETURNING {DRIVER_COLS}"
    ))
    .bind(id)
    .bind(name)
    .bind(note)
    .bind(login)
    .bind(active)
    .fetch_optional(pool)
    .await
}

/// Deletes a driver without assignments (`Refused(HasAssignments)` otherwise); `Ok(false)` when unknown.
pub async fn delete_driver(pool: &PgPool, id: i64) -> StoreResult<bool> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let has: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aperture.driver_assignments WHERE driver_id = $1)")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if has {
        return refuse(Refusal::HasAssignments);
    }
    let n = sqlx::query("DELETE FROM aperture.drivers WHERE id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    Ok(n > 0)
}

// ------------------------------------------------------------------ assignments

/// Open assignments (clocked in), any driver.
pub async fn open_assignments(pool: &PgPool) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!("SELECT {ASSIGNMENT_COLS} FROM aperture.driver_assignments WHERE end_at IS NULL")).fetch_all(pool).await
}

pub async fn open_assignment_of(pool: &PgPool, driver_id: i64) -> Result<Option<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!("SELECT {ASSIGNMENT_COLS} FROM aperture.driver_assignments WHERE driver_id = $1 AND end_at IS NULL"))
        .bind(driver_id)
        .fetch_optional(pool)
        .await
}

/// Does `col` (`car_id` or `driver_id`) = `id` have an assignment overlapping `[start, end)`
/// (`end = None` is infinity)? `col` is one of two internal constants.
async fn overlaps(tx: &mut Transaction<'_, Postgres>, col: &str, id: i64, start: DateTime<Utc>, end: Option<DateTime<Utc>>) -> Result<bool, sqlx::Error> {
    debug_assert!(col == "car_id" || col == "driver_id");
    sqlx::query_scalar(crate::sqlf!(
        "SELECT EXISTS (SELECT 1 FROM aperture.driver_assignments WHERE {col} = $1 \
         AND start_at < COALESCE($3::timestamptz, 'infinity'::timestamptz) AND COALESCE(end_at, 'infinity'::timestamptz) > $2)"
    ))
    .bind(id)
    .bind(start)
    .bind(end)
    .fetch_one(&mut **tx)
    .await
}

#[allow(clippy::too_many_arguments)]
async fn insert_assignment(
    tx: &mut Transaction<'_, Postgres>,
    driver_id: i64,
    car_id: i64,
    source: &str,
    start: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
    note: Option<&str>,
    created_by: &str,
) -> Result<AssignmentRow, sqlx::Error> {
    sqlx::query_as(crate::sqlf!(
        "INSERT INTO aperture.driver_assignments (driver_id, car_id, source, start_at, end_at, note, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {ASSIGNMENT_COLS}"
    ))
    .bind(driver_id)
    .bind(car_id)
    .bind(source)
    .bind(start)
    .bind(end)
    .bind(note)
    .bind(created_by)
    .fetch_one(&mut **tx)
    .await
}

pub async fn clock_in(
    pool: &PgPool,
    driver_id: i64,
    car_id: i64,
    source: &str,
    at: DateTime<Utc>,
    note: Option<&str>,
    created_by: &str,
) -> StoreResult<AssignmentRow> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    match driver_active(&mut tx, driver_id).await? {
        None => return refuse(Refusal::NoDriver),
        Some(false) => return refuse(Refusal::DriverInactive),
        Some(true) => {}
    }
    let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aperture.driver_assignments WHERE driver_id = $1 AND end_at IS NULL)")
        .bind(driver_id)
        .fetch_one(&mut *tx)
        .await?;
    if open {
        return refuse(Refusal::DriverClockedIn);
    }
    if overlaps(&mut tx, "car_id", car_id, at, None).await? {
        return refuse(Refusal::CarInUse);
    }
    if overlaps(&mut tx, "driver_id", driver_id, at, None).await? {
        return refuse(Refusal::Overlap);
    }
    let row = insert_assignment(&mut tx, driver_id, car_id, source, at, None, note, created_by).await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn clock_out(pool: &PgPool, driver_id: i64, at: Option<DateTime<Utc>>) -> StoreResult<AssignmentRow> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    if driver_active(&mut tx, driver_id).await?.is_none() {
        return refuse(Refusal::NoDriver);
    }
    let open: Option<AssignmentRow> =
        sqlx::query_as(crate::sqlf!("SELECT {ASSIGNMENT_COLS} FROM aperture.driver_assignments WHERE driver_id = $1 AND end_at IS NULL FOR UPDATE"))
            .bind(driver_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(open) = open else { return refuse(Refusal::NotClockedIn) };
    let end = at.unwrap_or_else(Utc::now);
    if end <= open.start_at {
        return refuse(Refusal::EndBeforeStart);
    }
    let row = sqlx::query_as(crate::sqlf!("UPDATE aperture.driver_assignments SET end_at = $2 WHERE id = $1 RETURNING {ASSIGNMENT_COLS}"))
        .bind(open.id)
        .bind(end)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row)
}

#[allow(clippy::too_many_arguments)]
pub async fn backfill(
    pool: &PgPool,
    driver_id: i64,
    car_id: i64,
    source: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    note: Option<&str>,
    created_by: &str,
) -> StoreResult<AssignmentRow> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    if driver_active(&mut tx, driver_id).await?.is_none() {
        return refuse(Refusal::NoDriver);
    }
    if overlaps(&mut tx, "car_id", car_id, start, Some(end)).await? || overlaps(&mut tx, "driver_id", driver_id, start, Some(end)).await? {
        return refuse(Refusal::Overlap);
    }
    let row = insert_assignment(&mut tx, driver_id, car_id, source, start, Some(end), note, created_by).await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn delete_assignment(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM aperture.driver_assignments WHERE id = $1").bind(id).execute(pool).await?.rows_affected() > 0)
}

/// Assignments overlapping `[from, to)`, newest start first.
pub async fn list_assignments(
    pool: &PgPool,
    driver_id: Option<i64>,
    car_id: Option<i64>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    limit: i64,
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!(
        "SELECT {ASSIGNMENT_COLS} FROM aperture.driver_assignments \
         WHERE ($1::int8 IS NULL OR driver_id = $1) AND ($2::int8 IS NULL OR car_id = $2) \
         AND ($3::timestamptz IS NULL OR COALESCE(end_at, 'infinity'::timestamptz) > $3) \
         AND ($4::timestamptz IS NULL OR start_at < $4) \
         ORDER BY start_at DESC, id DESC LIMIT $5"
    ))
    .bind(driver_id)
    .bind(car_id)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// The assignment of `car_id` covering instant `at`.
pub async fn assignment_at(pool: &PgPool, car_id: i64, at: DateTime<Utc>) -> Result<Option<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(crate::sqlf!(
        "SELECT {ASSIGNMENT_COLS} FROM aperture.driver_assignments \
         WHERE car_id = $1 AND start_at <= $2 AND COALESCE(end_at, 'infinity'::timestamptz) > $2 LIMIT 1"
    ))
    .bind(car_id)
    .bind(at)
    .fetch_optional(pool)
    .await
}
