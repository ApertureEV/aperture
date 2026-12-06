//! Geofence schedules in the database and their TeslaMate side effects.
//!
//! * `aperture.geofence_tariffs` holds one [`RateSchedule`] per geofence.
//! * Enabling a schedule records the geofence's flat TeslaMate tariff in
//!   `saved_flat` and clears `cost_per_unit`/`session_fee`, so TeslaMate stores
//!   no conflicting cost (NULL, or 0 for free Supercharging). Disabling or
//!   deleting restores it.
//! * Aperture then writes `charging_processes.cost` itself, recording
//!   `aperture.cost_sources(source = 'schedule')`; manual costs are left alone
//!   unless the caller asks to overwrite them.
//! * [`run_background`] prices finished sessions in scheduled geofences.
//!
//! `aperture.*` lives in Aperture's database ([`AppDb`]), the geofence and session rows in
//! TeslaMate's: nothing here joins the two; writes to both go through [`Tx2`].

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow};
use tokio::sync::{Notify, OnceCell};

use super::{
    schedule::RateSchedule,
    session::{ChargeSample, SessionCost, SessionInput, price_session},
};
use crate::{
    appdb::{AppDb, CommitOrder, Tx2},
    db::{
        RangeKind,
        charges::{self, ChargeCostInfo, ChargeFilter, ChargeSummary},
    },
    time::Ts,
};

/// How often the background job looks for new sessions.
pub const TICK: Duration = Duration::from_secs(5 * 60);
/// Sessions priced per background run.
pub const SESSIONS_PER_RUN: i64 = 200;

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.geofence_tariffs (
        geofence_id bigint PRIMARY KEY,
        schedule jsonb NOT NULL,
        enabled boolean NOT NULL DEFAULT false,
        enabled_at timestamptz,
        saved_flat jsonb,
        updated_at timestamptz NOT NULL DEFAULT now())",
    // Shared with the DCFC integration (same definition).
    "CREATE TABLE IF NOT EXISTS aperture.cost_sources (
        charge_id bigint PRIMARY KEY,
        source text NOT NULL,
        cost numeric(14,2))",
];

pub async fn ensure_schema(app: &AppDb) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(app.pg(), DDL).await?;
    Ok(())
}

/// Whether `aperture.geofence_tariffs` exists (safe inside a transaction; Aperture's side).
pub async fn table_exists(conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT to_regclass('aperture.geofence_tariffs') IS NOT NULL").fetch_one(conn).await
}

/// Schema-once guard and wake-up for the background job (one per process).
#[derive(Debug, Default)]
pub struct Tariffs {
    schema: OnceCell<bool>,
    wake: Notify,
}

impl Tariffs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the tables once (unless `no_migrate`). Returns whether they are usable.
    pub async fn ensure_schema(&self, app: &AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.geofence_tariffs LIMIT 1").execute(pool).await.is_ok()
                        && sqlx::query("SELECT 1 FROM aperture.cost_sources LIMIT 1").execute(pool).await.is_ok();
                }
                match ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create tariff tables; time-of-use pricing is unavailable");
                        false
                    }
                }
            })
            .await
    }

    /// Runs the background job now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

// ------------------------------------------------------------------ model

/// TeslaMate's flat geofence tariff, recorded while a schedule is enabled.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct FlatTariff {
    pub billing_type: String,
    pub cost_per_unit: Option<f64>,
    pub session_fee: Option<f64>,
}

impl FlatTariff {
    fn is_priced(&self) -> bool {
        self.cost_per_unit.is_some() || self.session_fee.is_some()
    }
}

/// `GeofenceTariff` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct GeofenceTariff {
    pub geofence_id: i64,
    pub enabled: bool,
    pub schedule: RateSchedule,
    pub updated_at: Ts,
    pub enabled_at: Option<Ts>,
    pub saved_flat: Option<FlatTariff>,
}

const SELECT: &str = "SELECT geofence_id, schedule, enabled, enabled_at, saved_flat, updated_at FROM aperture.geofence_tariffs";

fn read(r: &PgRow) -> Result<GeofenceTariff, sqlx::Error> {
    let schedule: serde_json::Value = r.try_get("schedule")?;
    let saved: Option<serde_json::Value> = r.try_get("saved_flat")?;
    Ok(GeofenceTariff {
        geofence_id: r.try_get("geofence_id")?,
        enabled: r.try_get("enabled")?,
        schedule: serde_json::from_value(schedule).map_err(|e| sqlx::Error::Decode(Box::new(e)))?,
        updated_at: Ts(r.try_get("updated_at")?),
        enabled_at: r.try_get::<Option<DateTime<Utc>>, _>("enabled_at")?.map(Ts),
        saved_flat: saved.and_then(|v| serde_json::from_value(v).ok()),
    })
}

pub async fn get(app: &AppDb, geofence_id: i64) -> Result<Option<GeofenceTariff>, sqlx::Error> {
    sqlx::query(crate::sqlf!("{SELECT} WHERE geofence_id = $1")).bind(geofence_id).fetch_optional(app.pg()).await?.as_ref().map(read).transpose()
}

/// Every saved schedule by geofence id; empty when the table is missing.
pub async fn all(app: &AppDb) -> HashMap<i64, GeofenceTariff> {
    match sqlx::query(SELECT).fetch_all(app.pg()).await {
        Ok(rows) => rows.iter().filter_map(|r| read(r).ok()).map(|t| (t.geofence_id, t)).collect(),
        Err(_) => HashMap::new(),
    }
}

/// The enabled schedule of a geofence, if any (`None` also when the table is missing).
pub async fn enabled_schedule(app: &AppDb, geofence_id: i64) -> Option<RateSchedule> {
    get(app, geofence_id).await.ok().flatten().filter(|t| t.enabled).map(|t| t.schedule)
}

async fn flat_for_update(tx: &mut PgConnection, geofence_id: i64) -> Result<Option<FlatTariff>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT billing_type::text AS billing_type, cost_per_unit::float8 AS cost_per_unit, session_fee::float8 AS session_fee \
         FROM geofences WHERE id = $1 FOR UPDATE",
    )
    .bind(geofence_id)
    .fetch_optional(&mut *tx)
    .await?;
    row.map(|r| {
        Ok(FlatTariff {
            billing_type: r.try_get("billing_type")?,
            cost_per_unit: r.try_get("cost_per_unit")?,
            session_fee: r.try_get("session_fee")?,
        })
    })
    .transpose()
}

async fn clear_flat(tx: &mut PgConnection, geofence_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE geofences SET cost_per_unit = NULL, session_fee = NULL WHERE id = $1").bind(geofence_id).execute(tx).await?;
    Ok(())
}

/// Puts `f` back on the geofence, unless someone priced it in TeslaMate meanwhile.
async fn restore_flat(tx: &mut PgConnection, geofence_id: i64, f: &FlatTariff) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE geofences SET billing_type = $2::text::billing_type, cost_per_unit = $3::numeric, session_fee = $4::numeric \
         WHERE id = $1 AND cost_per_unit IS NULL AND session_fee IS NULL",
    )
    .bind(geofence_id)
    .bind(&f.billing_type)
    .bind(f.cost_per_unit)
    .bind(f.session_fee)
    .execute(tx)
    .await?;
    Ok(())
}

/// Saves a schedule and switches it on or off, in `tx` (the caller validates
/// `schedule`). Returns `None` when the geofence does not exist.
///
/// * on: TeslaMate's flat tariff is recorded in `saved_flat` (a newer flat
///   price set in TeslaMate replaces the recorded one) and cleared on the geofence.
/// * off: the recorded flat tariff is restored.
///
/// Locks the geofence (TeslaMate's side) before the schedule row (Aperture's side), like
/// every other caller. Commit with [`set_commit_order`].
pub async fn set_in(tx: &mut Tx2, geofence_id: i64, enabled: bool, schedule: &RateSchedule) -> Result<Option<()>, sqlx::Error> {
    let Some(flat) = flat_for_update(tx.tm(), geofence_id).await? else { return Ok(None) };
    let cur: Option<(bool, Option<serde_json::Value>)> =
        sqlx::query_as("SELECT enabled, saved_flat FROM aperture.geofence_tariffs WHERE geofence_id = $1 FOR UPDATE")
            .bind(geofence_id)
            .fetch_optional(tx.app())
            .await?;
    let was_enabled = cur.as_ref().is_some_and(|c| c.0);
    let recorded: Option<FlatTariff> = cur.and_then(|c| c.1).and_then(|v| serde_json::from_value(v).ok());
    let saved = if enabled {
        let keep = if was_enabled && !flat.is_priced() { recorded.clone() } else { None };
        clear_flat(tx.tm(), geofence_id).await?;
        Some(keep.unwrap_or(flat))
    } else {
        if was_enabled && let Some(f) = &recorded {
            restore_flat(tx.tm(), geofence_id, f).await?;
        }
        None
    };
    let schedule = serde_json::to_value(schedule).map_err(|e| sqlx::Error::Encode(Box::new(e)))?;
    sqlx::query(
        "INSERT INTO aperture.geofence_tariffs (geofence_id, schedule, enabled, enabled_at, saved_flat, updated_at) \
         VALUES ($1, $2, $3, CASE WHEN $3 THEN now() END, $4, now()) \
         ON CONFLICT (geofence_id) DO UPDATE SET schedule = EXCLUDED.schedule, enabled = EXCLUDED.enabled, \
           enabled_at = CASE WHEN EXCLUDED.enabled AND NOT aperture.geofence_tariffs.enabled THEN now() \
                             ELSE aperture.geofence_tariffs.enabled_at END, \
           saved_flat = EXCLUDED.saved_flat, updated_at = now()",
    )
    .bind(geofence_id)
    .bind(schedule)
    .bind(enabled)
    .bind(saved.map(|f| serde_json::to_value(f).unwrap_or_default()))
    .execute(tx.app())
    .await?;
    Ok(Some(()))
}

/// With two databases: switching a schedule **on** moves the flat tariff from the geofence
/// into `saved_flat`, so Aperture's side commits first (a crash in between leaves the flat
/// price on the geofence and a copy in `saved_flat`: nothing lost, the next save or geofence
/// edit tidies it). Switching **off** restores the flat tariff, so TeslaMate's side commits
/// first (a crash leaves the schedule enabled with the flat price already back; `restore_flat`
/// never overwrites a price, so repeating it is harmless).
pub fn set_commit_order(enabled: bool) -> CommitOrder {
    if enabled { CommitOrder::AppFirst } else { CommitOrder::TmFirst }
}

/// [`set_in`] in its own transaction(s), returning the stored tariff.
pub async fn set(tm: &PgPool, app: &AppDb, geofence_id: i64, enabled: bool, schedule: &RateSchedule) -> Result<Option<GeofenceTariff>, sqlx::Error> {
    let mut tx = Tx2::begin(tm, app).await?;
    if set_in(&mut tx, geofence_id, enabled, schedule).await?.is_none() {
        return Ok(None);
    }
    tx.commit(set_commit_order(enabled)).await?;
    get(app, geofence_id).await
}

/// Deletes the schedule (restoring the flat tariff if it was enabled). Returns false if there was none.
pub async fn delete(tm: &PgPool, app: &AppDb, geofence_id: i64) -> Result<bool, sqlx::Error> {
    let mut tx = Tx2::begin(tm, app).await?;
    if !delete_in(&mut tx, geofence_id).await? {
        return Ok(false);
    }
    // Flat tariff restored first: a crash leaves the (disabled-in-effect) row, deleted on retry.
    tx.commit(DELETE_COMMIT_ORDER).await?;
    Ok(true)
}

/// How [`delete_in`] commits with two databases (see [`delete`]).
pub const DELETE_COMMIT_ORDER: CommitOrder = CommitOrder::TmFirst;

/// [`delete`] inside `tx`. Returns false if there was no schedule.
pub async fn delete_in(tx: &mut Tx2, geofence_id: i64) -> Result<bool, sqlx::Error> {
    // Geofence first, then the schedule row (the lock order of `set_in`).
    let _ = flat_for_update(tx.tm(), geofence_id).await?;
    let Some(t) = sqlx::query(crate::sqlf!("{SELECT} WHERE geofence_id = $1 FOR UPDATE"))
        .bind(geofence_id)
        .fetch_optional(tx.app())
        .await?
        .as_ref()
        .map(read)
        .transpose()?
    else {
        return Ok(false);
    };
    if t.enabled {
        set_in(tx, geofence_id, false, &t.schedule).await?;
    }
    sqlx::query("DELETE FROM aperture.geofence_tariffs WHERE geofence_id = $1").bind(geofence_id).execute(tx.app()).await?;
    Ok(true)
}

/// Called after a geofence PUT inside its transaction: while a schedule is
/// enabled, flat prices from the input go to `saved_flat` (not the geofence).
/// The caller commits with [`CommitOrder::AppFirst`] (the price moves into Aperture's side).
pub async fn after_geofence_update(tx: &mut Tx2, geofence_id: i64) -> Result<(), sqlx::Error> {
    if !table_exists(tx.app()).await? {
        return Ok(());
    }
    let enabled: Option<bool> = sqlx::query_scalar("SELECT enabled FROM aperture.geofence_tariffs WHERE geofence_id = $1 FOR UPDATE")
        .bind(geofence_id)
        .fetch_optional(tx.app())
        .await?;
    if enabled != Some(true) {
        return Ok(());
    }
    let Some(flat) = flat_for_update(tx.tm(), geofence_id).await? else { return Ok(()) };
    if flat.is_priced() {
        sqlx::query("UPDATE aperture.geofence_tariffs SET saved_flat = $2, updated_at = now() WHERE geofence_id = $1")
            .bind(geofence_id)
            .bind(serde_json::to_value(&flat).unwrap_or_default())
            .execute(tx.app())
            .await?;
        clear_flat(tx.tm(), geofence_id).await?;
    }
    Ok(())
}

/// Called when a geofence is deleted inside its transaction.
pub async fn forget_in(tx: &mut Tx2, geofence_id: i64) -> Result<(), sqlx::Error> {
    if table_exists(tx.app()).await? {
        sqlx::query("DELETE FROM aperture.geofence_tariffs WHERE geofence_id = $1").bind(geofence_id).execute(tx.app()).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------- pricing

/// `charge_energy_added` samples of the given sessions, ordered by time.
pub async fn samples_for(pool: &PgPool, ids: &[i64]) -> Result<HashMap<i64, Vec<ChargeSample>>, sqlx::Error> {
    let mut out: HashMap<i64, Vec<ChargeSample>> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let rows: Vec<(i64, NaiveDateTime, Option<f64>)> = sqlx::query_as(
        "SELECT charging_process_id::int8, date, charge_energy_added::float8 FROM charges \
         WHERE charging_process_id = ANY($1) ORDER BY charging_process_id, date",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    for (id, at, e) in rows {
        if let Some(e) = e {
            out.entry(id).or_default().push(ChargeSample { at: at.and_utc(), energy_added_kwh: e });
        }
    }
    Ok(out)
}

/// Prices one session (as read by `db::charges`) under `schedule`.
pub fn price_charge(schedule: &RateSchedule, c: &ChargeSummary, info: &ChargeCostInfo, samples: &[ChargeSample]) -> SessionCost {
    let start = c.start_date.0;
    let end = c.end_date.map(|t| t.0).or_else(|| samples.last().map(|s| s.at)).unwrap_or(start);
    price_session(
        schedule,
        &SessionInput {
            start,
            end,
            energy_added_kwh: c.energy_added_kwh,
            energy_used_kwh: c.energy_used_kwh,
            samples,
            free_supercharging: info.free_supercharging && crate::cost::is_tesla_fast_charger_type(info.fast_charger_type.as_deref()),
        },
    )
}

/// The live breakdown of a session whose geofence has an enabled schedule.
pub async fn breakdown(pool: &PgPool, app: &AppDb, rk: RangeKind, charge_id: i64) -> Result<Option<SessionCost>, sqlx::Error> {
    let f = ChargeFilter { charge_id: Some(charge_id), ..Default::default() };
    let Some((c, info)) = charges::all_with_cost_info(pool, rk, &f).await?.into_iter().next() else { return Ok(None) };
    let Some(gid) = c.place.geofence_id else { return Ok(None) };
    let Some(schedule) = enabled_schedule(app, gid).await else { return Ok(None) };
    let samples = samples_for(pool, &[charge_id]).await?;
    Ok(Some(price_charge(&schedule, &c, &info, samples.get(&charge_id).map(Vec::as_slice).unwrap_or(&[]))))
}

fn same_money(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.005
}

/// Sessions among `items` whose current cost was set by hand or billed by Tesla (and not
/// changed since): recalculation leaves them alone unless told to overwrite.
pub async fn manual_ids(app: &AppDb, items: &[(i64, Option<f64>)]) -> Result<HashSet<i64>, sqlx::Error> {
    let ids: Vec<i64> = items.iter().map(|x| x.0).collect();
    let rows: Vec<(i64, Option<f64>)> = sqlx::query_as(
        "SELECT charge_id, cost::float8 FROM aperture.cost_sources WHERE charge_id = ANY($1) AND source IN ('manual', 'tesla')",
    )
            .bind(&ids)
            .fetch_all(app.pg())
            .await?;
    let cur: HashMap<i64, Option<f64>> = items.iter().copied().collect();
    Ok(rows
        .into_iter()
        .filter(|(id, mc)| matches!((cur.get(id).copied().flatten(), mc), (Some(c), Some(m)) if same_money(c, *m)))
        .map(|(id, _)| id)
        .collect())
}

/// Records `source = 'schedule'` for written costs (or forgets the source when `cost` is `None`).
pub async fn record_schedule_source(conn: &mut PgConnection, charge_id: i64, cost: Option<f64>) -> Result<(), sqlx::Error> {
    match cost {
        Some(c) => {
            sqlx::query(
                "INSERT INTO aperture.cost_sources (charge_id, source, cost) VALUES ($1, 'schedule', $2::numeric) \
                 ON CONFLICT (charge_id) DO UPDATE SET source = 'schedule', cost = EXCLUDED.cost",
            )
            .bind(charge_id)
            .bind(c)
            .execute(conn)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM aperture.cost_sources WHERE charge_id = $1").bind(charge_id).execute(conn).await?;
        }
    }
    Ok(())
}

/// One background pass: finished sessions in geofences with an enabled
/// schedule, `cost IS NULL`, ending after the schedule was enabled. Writes
/// only while the cost is still NULL. Returns how many were priced.
///
/// The enabled schedules come from Aperture's database, the sessions from TeslaMate's
/// (passed as arrays: no cross-database join).
pub async fn price_pending(pool: &PgPool, app: &AppDb, rk: RangeKind) -> Result<u32, sqlx::Error> {
    let enabled: Vec<(i64, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT geofence_id, enabled_at FROM aperture.geofence_tariffs WHERE enabled").fetch_all(app.pg()).await?;
    if enabled.is_empty() {
        return Ok(0);
    }
    let (gids, since): (Vec<i64>, Vec<Option<DateTime<Utc>>>) = enabled.into_iter().unzip();
    let pending: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT cp.id::int8, cp.geofence_id::int8 FROM charging_processes cp \
         JOIN UNNEST($2::int8[], $3::timestamptz[]) AS t(geofence_id, enabled_at) ON t.geofence_id = cp.geofence_id \
         WHERE cp.cost IS NULL AND cp.end_date IS NOT NULL \
           AND cp.end_date >= (t.enabled_at AT TIME ZONE 'UTC') \
         ORDER BY cp.end_date LIMIT $1",
    )
    .bind(SESSIONS_PER_RUN)
    .bind(&gids)
    .bind(&since)
    .fetch_all(pool)
    .await?;
    if pending.is_empty() {
        return Ok(0);
    }
    let ids: Vec<i64> = pending.iter().map(|p| p.0).collect();
    let rows = charges::all_with_cost_info(pool, rk, &ChargeFilter { ids: Some(ids.clone()), ..Default::default() }).await?;
    let samples = samples_for(pool, &ids).await?;
    let mut schedules: HashMap<i64, Option<RateSchedule>> = HashMap::new();
    let mut n = 0;
    for (c, info) in rows {
        let Some(gid) = c.place.geofence_id else { continue };
        if let std::collections::hash_map::Entry::Vacant(e) = schedules.entry(gid) {
            e.insert(enabled_schedule(app, gid).await);
        }
        let Some(Some(schedule)) = schedules.get(&gid) else { continue };
        let priced = price_charge(schedule, &c, &info, samples.get(&c.id).map(Vec::as_slice).unwrap_or(&[]));
        let Some(cost) = priced.total else { continue };
        let mut tx = Tx2::begin(pool, app).await?;
        let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2 AND cost IS NULL")
            .bind(cost)
            .bind(c.id)
            .execute(tx.tm())
            .await?;
        if r.rows_affected() == 1 {
            record_schedule_source(tx.app(), c.id, Some(cost)).await?;
            n += 1;
        }
        // Source first: a crash in between leaves `cost_sources` saying `schedule` with the cost
        // still NULL. Readers trust a source only while it equals the cost, and the next run
        // prices the session again (same result), so the job stays idempotent.
        tx.commit(CommitOrder::AppFirst).await?;
    }
    Ok(n)
}

/// Background job: every [`TICK`] (or when woken after a schedule is enabled).
pub async fn run_background(st: crate::AppState) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        if let (Some(pool), Some(app)) = (st.db(), st.app_db.as_ref())
            && st.tariffs.ensure_schema(app, st.cfg.no_migrate).await
        {
            let rk = crate::db::range_kind(pool).await.unwrap_or(RangeKind::Rated);
            match price_pending(pool, app, rk).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(sessions = n, "priced sessions from time-of-use schedules"),
                Err(e) => tracing::warn!(error = %e, "time-of-use pricing run failed"),
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = st.tariffs.wake.notified() => {}
        }
    }
}
