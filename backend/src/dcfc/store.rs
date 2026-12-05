//! Aperture-owned tables for the DCFC integration (schema `aperture`, in Aperture's database),
//! plus the only TeslaMate write it makes: `charging_processes.cost`, and only when
//! it is still NULL (apply) or still equal to the value we wrote (undo). The two databases
//! are never joined: Aperture's rows are read first and passed to TeslaMate's query as arrays.

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};

use super::model::{Station, StationDetail};
use crate::{
    appdb::{AppDb, CommitOrder, Tx2},
    db::charges::ChargeSummary,
    fuel::fx::FxConverted,
    time::Ts,
};

pub const CACHE_TTL_HOURS: i64 = 24;
/// Sessions retried at most this many times (nightly).
pub const MAX_ATTEMPTS: i32 = 5;

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.dcfc_stations (
        id text PRIMARY KEY,
        summary jsonb,
        detail jsonb,
        summary_at timestamptz,
        detail_at timestamptz)",
    "CREATE TABLE IF NOT EXISTS aperture.dcfc_searches (
        key text PRIMARY KEY,
        station_ids text[] NOT NULL,
        fetched_at timestamptz NOT NULL)",
    "CREATE TABLE IF NOT EXISTS aperture.price_suggestions (
        charge_id bigint PRIMARY KEY,
        station_id text NOT NULL,
        station_name text NOT NULL,
        network text,
        station_url text,
        distance_m double precision NOT NULL,
        unit text NOT NULL CHECK (unit IN ('kWh', 'minute')),
        rate double precision NOT NULL,
        session_fee double precision,
        cost numeric(14,2) NOT NULL,
        member_rate boolean NOT NULL DEFAULT false,
        price_basis text NOT NULL CHECK (price_basis IN ('history', 'current')),
        price_captured_at timestamptz,
        applied_cost numeric(14,2),
        status text NOT NULL CHECK (status IN ('pending', 'accepted', 'rejected', 'auto', 'undone')),
        created_at timestamptz NOT NULL DEFAULT now(),
        updated_at timestamptz NOT NULL DEFAULT now())",
    "CREATE INDEX IF NOT EXISTS price_suggestions_status_idx ON aperture.price_suggestions (status)",
    "CREATE TABLE IF NOT EXISTS aperture.dcfc_attempts (
        charge_id bigint PRIMARY KEY,
        attempts int NOT NULL,
        last_attempt_at timestamptz NOT NULL,
        outcome text NOT NULL)",
    "CREATE TABLE IF NOT EXISTS aperture.cost_sources (
        charge_id bigint PRIMARY KEY,
        source text NOT NULL,
        cost numeric(14,2))",
    // ECB conversion of the USD cost into the app currency (see docs/API.md `FxConverted`).
    "ALTER TABLE aperture.price_suggestions ADD COLUMN IF NOT EXISTS fx_currency text",
    "ALTER TABLE aperture.price_suggestions ADD COLUMN IF NOT EXISTS fx_rate double precision",
    "ALTER TABLE aperture.price_suggestions ADD COLUMN IF NOT EXISTS fx_date date",
    "ALTER TABLE aperture.price_suggestions ADD COLUMN IF NOT EXISTS converted_cost numeric(14,2)",
];

pub async fn ensure_schema(pool: &AppDb) -> Result<(), sqlx::Error> {
    for q in DDL {
        sqlx::query(*q).execute(pool.pg()).await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ sessions

/// A DC session that needs a price.
#[derive(Clone, Debug)]
pub struct SessionRow {
    pub id: i64,
    pub start: DateTime<Utc>,
    pub end: Option<DateTime<Utc>>,
    pub duration_min: Option<f64>,
    pub energy_added_kwh: Option<f64>,
    pub energy_used_kwh: Option<f64>,
    pub lat: f64,
    pub lng: f64,
    pub brand: Option<String>,
    pub charger_type: Option<String>,
    pub peak_kw: Option<f64>,
}

/// DC sessions (fast charger present, or no AC phases) that are finished, have
/// `cost IS NULL`, no priced geofence, and no suggestion yet. `retry` selects
/// sessions that failed before (up to [`MAX_ATTEMPTS`], last try ≥ 20 h ago);
/// otherwise only sessions never tried. Newest first.
pub async fn candidates(pool: &PgPool, app: &AppDb, retry: bool, limit: i64, only: Option<i64>) -> Result<Vec<SessionRow>, sqlx::Error> {
    // Aperture's side first (its own database): what to leave out, and which sessions were tried.
    let mut conn = app.pg().acquire().await?;
    let tariffs = crate::tariff::store::table_exists(&mut conn).await?;
    let tesla = crate::fleet::store::table_exists(&mut conn).await?;
    // Sessions with a Tesla bill (any status) get their price from Tesla, not DCFC Tracker;
    // sessions that already have a suggestion are done.
    let mut excluded: Vec<i64> =
        sqlx::query_scalar("SELECT charge_id FROM aperture.price_suggestions").fetch_all(&mut *conn).await?;
    if tesla {
        excluded.extend(
            sqlx::query_scalar::<_, i64>("SELECT DISTINCT charge_id FROM aperture.tesla_charging_sessions WHERE charge_id IS NOT NULL")
                .fetch_all(&mut *conn)
                .await?,
        );
    }
    // Geofences with an enabled time-of-use schedule are priced by Aperture, not DCFC Tracker.
    let scheduled: Vec<i64> = if tariffs {
        sqlx::query_scalar("SELECT geofence_id FROM aperture.geofence_tariffs WHERE enabled").fetch_all(&mut *conn).await?
    } else {
        Vec::new()
    };
    // Earlier attempts: every tried session, and those due for a retry.
    let attempts: Vec<(i64, bool)> = sqlx::query_as(
        "SELECT charge_id, (attempts < $1 AND last_attempt_at < now() - interval '20 hours') FROM aperture.dcfc_attempts",
    )
    .bind(MAX_ATTEMPTS)
    .fetch_all(&mut *conn)
    .await?;
    drop(conn);
    let tried: Vec<i64> = attempts.iter().map(|a| a.0).collect();
    let due: Vec<i64> = attempts.iter().filter(|a| a.1).map(|a| a.0).collect();
    let attempt_cond = match (only, retry) {
        (Some(_), _) => "true",
        (None, false) => "NOT (cp.id::int8 = ANY($5))",
        (None, true) => "cp.id::int8 = ANY($6)",
    };
    let sql = crate::sqlf!(
        "SELECT cp.id::int8 AS id, cp.start_date, cp.end_date, cp.duration_min::float8 AS duration_min, \
         cp.charge_energy_added::float8 AS added, cp.charge_energy_used::float8 AS used, \
         p.latitude::float8 AS lat, p.longitude::float8 AS lng, \
         agg.brand, agg.ftype, agg.power_max \
         FROM charging_processes cp \
         JOIN positions p ON p.id = cp.position_id \
         LEFT JOIN geofences g ON g.id = cp.geofence_id \
         JOIN LATERAL ( \
           SELECT count(*) AS n, bool_or(ch.fast_charger_present) AS fc, max(ch.charger_phases) AS phases, \
                  mode() WITHIN GROUP (ORDER BY ch.fast_charger_brand) AS brand, \
                  mode() WITHIN GROUP (ORDER BY ch.fast_charger_type) AS ftype, \
                  max(ch.charger_power)::float8 AS power_max \
           FROM charges ch WHERE ch.charging_process_id = cp.id AND ch.charger_power > 0 \
         ) agg ON true \
         WHERE cp.cost IS NULL AND cp.end_date IS NOT NULL \
           AND agg.n > 0 AND (agg.fc OR COALESCE(agg.phases, 0) = 0) \
           AND (g.id IS NULL OR (g.cost_per_unit IS NULL AND g.session_fee IS NULL)) \
           AND (cp.geofence_id IS NULL OR NOT (cp.geofence_id::int8 = ANY($4))) \
           AND NOT (cp.id::int8 = ANY($2)) \
           AND p.latitude IS NOT NULL AND p.longitude IS NOT NULL \
           AND ($3::int8 IS NULL OR cp.id = $3) \
           AND $5::int8[] IS NOT NULL AND $6::int8[] IS NOT NULL \
           AND {attempt_cond} \
         ORDER BY cp.start_date DESC LIMIT $1"
    );
    let rows = sqlx::query(sql)
        .bind(limit)
        .bind(&excluded)
        .bind(only)
        .bind(&scheduled)
        .bind(&tried)
        .bind(&due)
        .fetch_all(pool)
        .await?;
    rows.iter()
        .map(|r| {
            Ok(SessionRow {
                id: r.try_get("id")?,
                start: r.try_get::<NaiveDateTime, _>("start_date")?.and_utc(),
                end: r.try_get::<Option<NaiveDateTime>, _>("end_date")?.map(|d| d.and_utc()),
                duration_min: r.try_get("duration_min")?,
                energy_added_kwh: r.try_get("added")?,
                energy_used_kwh: r.try_get("used")?,
                lat: r.try_get("lat")?,
                lng: r.try_get("lng")?,
                brand: r.try_get("brand")?,
                charger_type: r.try_get("ftype")?,
                peak_kw: r.try_get("power_max")?,
            })
        })
        .collect()
}

pub async fn record_attempt(pool: &AppDb, charge_id: i64, outcome: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.dcfc_attempts (charge_id, attempts, last_attempt_at, outcome) VALUES ($1, 1, now(), $2) \
         ON CONFLICT (charge_id) DO UPDATE SET attempts = aperture.dcfc_attempts.attempts + 1, \
         last_attempt_at = now(), outcome = EXCLUDED.outcome",
    )
    .bind(charge_id)
    .bind(outcome)
    .execute(pool.pg())
    .await?;
    Ok(())
}

// ------------------------------------------------------------------- caches

pub async fn cached_search(pool: &AppDb, key: &str) -> Result<Option<Vec<Station>>, sqlx::Error> {
    let ids: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT station_ids FROM aperture.dcfc_searches WHERE key = $1 AND fetched_at > now() - make_interval(hours => $2)",
    )
    .bind(key)
    .bind(CACHE_TTL_HOURS as i32)
    .fetch_optional(pool.pg())
    .await?;
    let Some(ids) = ids else { return Ok(None) };
    let rows: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT summary FROM aperture.dcfc_stations WHERE id = ANY($1) AND summary IS NOT NULL")
            .bind(&ids)
            .fetch_all(pool.pg())
            .await?;
    if rows.len() != ids.len() {
        return Ok(None);
    }
    Ok(Some(rows.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()))
}

pub async fn store_search(pool: &AppDb, key: &str, stations: &[Station]) -> Result<(), sqlx::Error> {
    let mut tx = pool.pg().begin().await?;
    for s in stations {
        sqlx::query(
            "INSERT INTO aperture.dcfc_stations (id, summary, summary_at) VALUES ($1, $2, now()) \
             ON CONFLICT (id) DO UPDATE SET summary = EXCLUDED.summary, summary_at = now()",
        )
        .bind(&s.id)
        .bind(serde_json::to_value(s).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    }
    let ids: Vec<&str> = stations.iter().map(|s| s.id.as_str()).collect();
    sqlx::query(
        "INSERT INTO aperture.dcfc_searches (key, station_ids, fetched_at) VALUES ($1, $2, now()) \
         ON CONFLICT (key) DO UPDATE SET station_ids = EXCLUDED.station_ids, fetched_at = now()",
    )
    .bind(key)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn cached_detail(pool: &AppDb, id: &str) -> Result<Option<StationDetail>, sqlx::Error> {
    let v: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT detail FROM aperture.dcfc_stations WHERE id = $1 AND detail IS NOT NULL \
         AND detail_at > now() - make_interval(hours => $2)",
    )
    .bind(id)
    .bind(CACHE_TTL_HOURS as i32)
    .fetch_optional(pool.pg())
    .await?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}

pub async fn store_detail(pool: &AppDb, d: &StationDetail) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.dcfc_stations (id, detail, detail_at) VALUES ($1, $2, now()) \
         ON CONFLICT (id) DO UPDATE SET detail = EXCLUDED.detail, detail_at = now()",
    )
    .bind(&d.station.id)
    .bind(serde_json::to_value(d).unwrap_or_default())
    .execute(pool.pg())
    .await?;
    Ok(())
}

// -------------------------------------------------------------- suggestions

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = PriceSuggestionStatus)]
pub enum Status {
    Pending,
    Accepted,
    Rejected,
    Auto,
    Undone,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Accepted => "accepted",
            Status::Rejected => "rejected",
            Status::Auto => "auto",
            Status::Undone => "undone",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "accepted" => Status::Accepted,
            "rejected" => Status::Rejected,
            "auto" => Status::Auto,
            "undone" => Status::Undone,
            _ => Status::Pending,
        }
    }
    pub fn applied(self) -> bool {
        matches!(self, Status::Accepted | Status::Auto)
    }
}

/// `PriceSuggestion` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct PriceSuggestion {
    pub charge_id: i64,
    pub station_id: String,
    pub station_name: String,
    pub network: Option<String>,
    pub station_url: Option<String>,
    pub distance_m: f64,
    pub unit: String,
    pub rate: f64,
    pub session_fee: Option<f64>,
    pub cost: f64,
    pub currency: &'static str,
    pub member_rate: bool,
    pub price_basis: String,
    pub price_captured_at: Option<Ts>,
    pub applied_cost: Option<f64>,
    pub converted: Option<FxConverted>,
    pub status: Status,
    pub created_at: Ts,
    pub updated_at: Ts,
}

/// The short form embedded in `ChargeSummary.price_suggestion`.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct SuggestionBrief {
    pub cost: f64,
    pub rate: f64,
    pub unit: String,
    pub station_name: String,
    pub network: Option<String>,
    pub status: Status,
    pub converted: Option<FxConverted>,
}

pub struct NewSuggestion {
    pub charge_id: i64,
    pub station_id: String,
    pub station_name: String,
    pub network: Option<String>,
    pub station_url: Option<String>,
    pub distance_m: f64,
    pub unit: &'static str,
    pub rate: f64,
    pub session_fee: Option<f64>,
    pub cost: f64,
    pub member_rate: bool,
    pub price_basis: &'static str,
    pub price_captured_at: Option<DateTime<Utc>>,
    /// The USD cost in the app currency (ECB), when converted.
    pub converted: Option<FxConverted>,
}

impl NewSuggestion {
    /// The value written to the session: the converted cost when present, else the USD cost.
    pub fn applied_value(&self) -> f64 {
        self.converted.as_ref().map(|c| c.cost).unwrap_or(self.cost)
    }
}

/// Reads the `fx_*` / `converted_cost` columns of a row.
fn read_converted(r: &sqlx::postgres::PgRow) -> Option<FxConverted> {
    let currency: Option<String> = r.try_get("fx_currency").ok().flatten();
    let rate: Option<f64> = r.try_get("fx_rate").ok().flatten();
    let date: Option<chrono::NaiveDate> = r.try_get("fx_date").ok().flatten();
    let cost: Option<f64> = r.try_get("converted_cost").ok().flatten();
    Some(FxConverted { currency: currency?, cost: cost?, rate: rate?, date: date?, source: "ecb" })
}

const SELECT: &str = "SELECT charge_id, station_id, station_name, network, station_url, distance_m, unit, rate, session_fee, \
     cost::float8 AS cost, member_rate, price_basis, price_captured_at, applied_cost::float8 AS applied_cost, status, \
     fx_currency, fx_rate, fx_date, converted_cost::float8 AS converted_cost, \
     created_at, updated_at FROM aperture.price_suggestions";

fn read(r: &sqlx::postgres::PgRow) -> Result<PriceSuggestion, sqlx::Error> {
    Ok(PriceSuggestion {
        charge_id: r.try_get("charge_id")?,
        station_id: r.try_get("station_id")?,
        station_name: r.try_get("station_name")?,
        network: r.try_get("network")?,
        station_url: r.try_get("station_url")?,
        distance_m: r.try_get("distance_m")?,
        unit: r.try_get("unit")?,
        rate: r.try_get("rate")?,
        session_fee: r.try_get("session_fee")?,
        cost: r.try_get("cost")?,
        currency: "USD",
        member_rate: r.try_get("member_rate")?,
        price_basis: r.try_get("price_basis")?,
        price_captured_at: r.try_get::<Option<DateTime<Utc>>, _>("price_captured_at")?.map(Ts),
        applied_cost: r.try_get("applied_cost")?,
        converted: read_converted(r),
        status: Status::parse(r.try_get::<String, _>("status")?.as_str()),
        created_at: Ts(r.try_get("created_at")?),
        updated_at: Ts(r.try_get("updated_at")?),
    })
}

pub async fn get(pool: &AppDb, charge_id: i64) -> Result<Option<PriceSuggestion>, sqlx::Error> {
    let sql = crate::sqlf!("{SELECT} WHERE charge_id = $1");
    sqlx::query(sql).bind(charge_id).fetch_optional(pool.pg()).await?.as_ref().map(read).transpose()
}

/// Inserts a suggestion. With `auto`, also writes the cost in the same
/// transaction — only if the session's cost is still NULL. Returns the stored
/// status, or `None` when auto-apply found a cost already set (nothing stored).
///
/// Two databases: TeslaMate's cost commits first. A crash in between leaves a priced
/// session without a suggestion row; it is no longer a candidate (its cost is set), so
/// nothing is priced twice.
pub async fn insert(pool: &PgPool, app: &AppDb, s: &NewSuggestion, auto: bool) -> Result<Option<Status>, sqlx::Error> {
    let mut tx = Tx2::begin(pool, app).await?;
    let status = if auto {
        let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2 AND cost IS NULL")
            .bind(s.applied_value())
            .bind(s.charge_id)
            .execute(tx.tm())
            .await?;
        if r.rows_affected() != 1 {
            tx.rollback().await?;
            return Ok(None);
        }
        Status::Auto
    } else {
        Status::Pending
    };
    sqlx::query(
        "INSERT INTO aperture.price_suggestions (charge_id, station_id, station_name, network, station_url, distance_m, \
         unit, rate, session_fee, cost, member_rate, price_basis, price_captured_at, applied_cost, status, \
         fx_currency, fx_rate, fx_date, converted_cost) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::numeric, $11, $12, $13, $14::numeric, $15, $16, $17, $18, $19::numeric) \
         ON CONFLICT (charge_id) DO NOTHING",
    )
    .bind(s.charge_id)
    .bind(&s.station_id)
    .bind(&s.station_name)
    .bind(&s.network)
    .bind(&s.station_url)
    .bind(s.distance_m)
    .bind(s.unit)
    .bind(s.rate)
    .bind(s.session_fee)
    .bind(s.cost)
    .bind(s.member_rate)
    .bind(s.price_basis)
    .bind(s.price_captured_at)
    .bind(auto.then_some(s.applied_value()))
    .bind(status.as_str())
    .bind(s.converted.as_ref().map(|c| c.currency.clone()))
    .bind(s.converted.as_ref().map(|c| c.rate))
    .bind(s.converted.as_ref().map(|c| c.date))
    .bind(s.converted.as_ref().map(|c| c.cost))
    .execute(tx.app())
    .await?;
    tx.commit(CommitOrder::TmFirst).await?;
    Ok(Some(status))
}

#[derive(Debug, PartialEq, Eq)]
pub enum ActionError {
    NotFound,
    /// The current status does not allow this action.
    WrongStatus(Status),
    /// Accept: the session already has a cost.
    CostAlreadySet,
    /// Undo: the cost was changed since we applied it.
    CostChanged,
}

/// Accept: writes the suggested cost if the session's cost is still NULL.
pub async fn accept(pool: &PgPool, app: &AppDb, charge_id: i64) -> Result<Result<PriceSuggestion, ActionError>, sqlx::Error> {
    let mut tx = Tx2::begin(pool, app).await?;
    if let Err(e) = accept_in(&mut tx, charge_id).await? {
        return Ok(Err(e));
    }
    tx.commit(ACCEPT_COMMIT_ORDER).await?;
    Ok(get(app, charge_id).await?.ok_or(ActionError::NotFound))
}

/// Two databases, accept: TeslaMate's cost first. A crash in between leaves the cost set and
/// the suggestion `pending`; accepting again answers "cost already set", rejecting works.
/// (The other order could leave an `accepted` suggestion whose cost was never written.)
pub const ACCEPT_COMMIT_ORDER: CommitOrder = CommitOrder::TmFirst;

/// Two databases, undo: the suggestion first. A crash in between leaves it `undone` with the
/// cost still set, which the user can clear or edit; the other order could leave an
/// `accepted` suggestion whose cost is already gone (neither undo nor accept would work).
pub const UNDO_COMMIT_ORDER: CommitOrder = CommitOrder::AppFirst;

/// [`accept`] inside a caller's transaction. Returns the written cost.
pub async fn accept_in(tx: &mut Tx2, charge_id: i64) -> Result<Result<f64, ActionError>, sqlx::Error> {
    let row: Option<(String, f64)> =
        sqlx::query_as(
            "SELECT status, COALESCE(converted_cost, cost)::float8 FROM aperture.price_suggestions WHERE charge_id = $1 FOR UPDATE",
        )
            .bind(charge_id)
            .fetch_optional(tx.app())
            .await?;
    let Some((status, cost)) = row else { return Ok(Err(ActionError::NotFound)) };
    let status = Status::parse(&status);
    if !matches!(status, Status::Pending | Status::Rejected | Status::Undone) {
        return Ok(Err(ActionError::WrongStatus(status)));
    }
    let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2 AND cost IS NULL")
        .bind(cost)
        .bind(charge_id)
        .execute(tx.tm())
        .await?;
    if r.rows_affected() != 1 {
        return Ok(Err(ActionError::CostAlreadySet));
    }
    sqlx::query(
        "UPDATE aperture.price_suggestions SET status = 'accepted', applied_cost = COALESCE(converted_cost, cost), \
         updated_at = now() WHERE charge_id = $1",
    )
    .bind(charge_id)
    .execute(tx.app())
    .await?;
    Ok(Ok(cost))
}

pub async fn reject(pool: &AppDb, charge_id: i64) -> Result<Result<PriceSuggestion, ActionError>, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE aperture.price_suggestions SET status = 'rejected', updated_at = now() WHERE charge_id = $1 AND status IN ('pending', 'undone')",
    )
    .bind(charge_id)
    .execute(pool.pg())
    .await?;
    let cur = get(pool, charge_id).await?;
    Ok(match (r.rows_affected(), cur) {
        (_, None) => Err(ActionError::NotFound),
        (1, Some(s)) => Ok(s),
        (_, Some(s)) => Err(ActionError::WrongStatus(s.status)),
    })
}

/// Undo an accepted/auto price: cost back to NULL, only if it still equals the applied value.
pub async fn undo(pool: &PgPool, app: &AppDb, charge_id: i64) -> Result<Result<PriceSuggestion, ActionError>, sqlx::Error> {
    let mut tx = Tx2::begin(pool, app).await?;
    if let Err(e) = undo_in(&mut tx, charge_id).await? {
        return Ok(Err(e));
    }
    tx.commit(UNDO_COMMIT_ORDER).await?;
    Ok(get(app, charge_id).await?.ok_or(ActionError::NotFound))
}

/// [`undo`] inside a caller's transaction.
pub async fn undo_in(tx: &mut Tx2, charge_id: i64) -> Result<Result<(), ActionError>, sqlx::Error> {
    let row: Option<(String, Option<f64>)> =
        sqlx::query_as("SELECT status, applied_cost::float8 FROM aperture.price_suggestions WHERE charge_id = $1 FOR UPDATE")
            .bind(charge_id)
            .fetch_optional(tx.app())
            .await?;
    let Some((status, applied)) = row else { return Ok(Err(ActionError::NotFound)) };
    let status = Status::parse(&status);
    let Some(applied) = applied.filter(|_| status.applied()) else { return Ok(Err(ActionError::WrongStatus(status))) };
    let r = sqlx::query("UPDATE charging_processes SET cost = NULL WHERE id = $1 AND cost = $2::numeric")
        .bind(charge_id)
        .bind(applied)
        .execute(tx.tm())
        .await?;
    if r.rows_affected() != 1 {
        return Ok(Err(ActionError::CostChanged));
    }
    sqlx::query(
        "UPDATE aperture.price_suggestions SET status = 'undone', applied_cost = NULL, updated_at = now() WHERE charge_id = $1",
    )
    .bind(charge_id)
    .execute(tx.app())
    .await?;
    Ok(Ok(()))
}

/// Suggestions, newest first (`pending_only` limits to pending ones).
pub async fn list(pool: &AppDb, pending_only: bool, limit: i64) -> Result<Vec<PriceSuggestion>, sqlx::Error> {
    let sql = crate::sqlf!("{SELECT} WHERE ($1 = false OR status = 'pending') ORDER BY updated_at DESC LIMIT $2");
    sqlx::query(sql).bind(pending_only).bind(limit).fetch_all(pool.pg()).await?.iter().map(read).collect()
}

pub async fn pending_count(pool: &AppDb) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM aperture.price_suggestions WHERE status = 'pending'").fetch_one(pool.pg()).await
}

// --------------------------------------------------------------- annotation

/// Records (or clears) a manual cost edit, for `cost_source = "manual"`.
pub async fn set_manual(pool: &AppDb, charge_id: i64, cost: Option<f64>) -> Result<(), sqlx::Error> {
    let mut conn = pool.pg().acquire().await?;
    set_manual_on(&mut conn, charge_id, cost).await
}

/// [`set_manual`] on a given connection (e.g. `&mut *tx`).
pub async fn set_manual_on(pool: &mut sqlx::PgConnection, charge_id: i64, cost: Option<f64>) -> Result<(), sqlx::Error> {
    match cost {
        Some(c) => {
            sqlx::query(
                "INSERT INTO aperture.cost_sources (charge_id, source, cost) VALUES ($1, 'manual', $2::numeric) \
                 ON CONFLICT (charge_id) DO UPDATE SET source = 'manual', cost = EXCLUDED.cost",
            )
            .bind(charge_id)
            .bind(c)
            .execute(&mut *pool)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM aperture.cost_sources WHERE charge_id = $1").bind(charge_id).execute(&mut *pool).await?;
        }
    }
    Ok(())
}

fn same_money(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.005
}

/// Fills `cost_source` overrides (`manual`, `schedule`, `dcfc`, `tesla`), `price_suggestion` and
/// `tesla_bill` for the given summaries, then classifies each `network`. Missing tables (e.g.
/// `APERTURE_NO_MIGRATE`) are not an error.
pub async fn annotate(pool: &AppDb, items: &mut [ChargeSummary]) {
    annotate_dcfc(pool, items).await;
    crate::fleet::store::annotate(pool, items).await;
    // The network depends on the Tesla bill and the DCFC suggestion filled above.
    for c in items.iter_mut() {
        c.network = crate::networks::classify(c);
    }
}

async fn annotate_dcfc(pool: &AppDb, items: &mut [ChargeSummary]) {
    if items.is_empty() {
        return;
    }
    let ids: Vec<i64> = items.iter().map(|c| c.id).collect();
    let sugg = sqlx::query(
        "SELECT charge_id, cost::float8 AS cost, rate, unit, station_name, network, status, applied_cost::float8 AS applied_cost, \
         fx_currency, fx_rate, fx_date, converted_cost::float8 AS converted_cost \
         FROM aperture.price_suggestions WHERE charge_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(pool.pg())
    .await;
    let recorded: Result<Vec<(i64, String, Option<f64>)>, _> = sqlx::query_as(
        "SELECT charge_id, source, cost::float8 FROM aperture.cost_sources WHERE charge_id = ANY($1) AND source IN ('manual', 'schedule')",
    )
    .bind(&ids)
    .fetch_all(pool.pg())
    .await;
    if let Ok(recorded) = recorded {
        for (id, source, mc) in recorded {
            if let Some(c) = items.iter_mut().find(|c| c.id == id)
                && let (Some(cur), Some(mc)) = (c.cost, mc)
                && same_money(cur, mc)
            {
                c.cost_source = Some(if source == "manual" { "manual" } else { "schedule" });
            }
        }
    }
    let Ok(rows) = sugg else { return };
    for r in rows {
        let (Ok(id), Ok(cost), Ok(rate), Ok(unit), Ok(name), Ok(network), Ok(status), Ok(applied)) = (
            r.try_get::<i64, _>("charge_id"),
            r.try_get::<f64, _>("cost"),
            r.try_get::<f64, _>("rate"),
            r.try_get::<String, _>("unit"),
            r.try_get::<String, _>("station_name"),
            r.try_get::<Option<String>, _>("network"),
            r.try_get::<String, _>("status"),
            r.try_get::<Option<f64>, _>("applied_cost"),
        ) else {
            continue;
        };
        let Some(c) = items.iter_mut().find(|c| c.id == id) else { continue };
        let status = Status::parse(&status);
        if status.applied()
            && let (Some(cur), Some(a)) = (c.cost, applied)
            && same_money(cur, a)
        {
            c.cost_source = Some("dcfc");
        }
        let converted = read_converted(&r);
        c.price_suggestion = Some(SuggestionBrief { cost, rate, unit, station_name: name, network, status, converted });
    }
}
