//! Geofences: CRUD with drive/charge reassignment, impact preview and cost
//! recalculation. Every write runs in one transaction on TeslaMate's side; schedules and
//! cost sources live in Aperture's database ([`AppDb`], joined in Rust, written via [`Tx2`]).
//!
//! Membership uses TeslaMate's earthdistance test. When a row loses its
//! geofence (move/resize/delete), it is reassigned to the nearest other
//! geofence that contains its position, or `NULL` — like TeslaMate's
//! `apply_geofence(except: id)`.

use std::collections::HashSet;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow};

use super::{RangeKind, charges, inside, round};
use crate::{
    appdb::{AppDb, CommitOrder, Tx2},
    cost::{self, BillingType, Pricing, Session},
    tariff::{self, CostSegment, store::GeofenceTariff},
    time::Ts,
};

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct GeofenceStats {
    pub charges: i64,
    pub drives_start: i64,
    pub drives_end: i64,
}

/// OpenAPI: `per_kwh` | `per_minute` (stored as TeslaMate's text column).
#[derive(utoipa::ToSchema)]
#[schema(as = BillingType, rename_all = "snake_case")]
#[allow(dead_code)]
pub enum BillingTypeSchema {
    PerKwh,
    PerMinute,
}

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct Geofence {
    pub id: i64,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub radius: f64,
    #[schema(value_type = BillingTypeSchema)]
    pub billing_type: String,
    pub cost_per_unit: Option<f64>,
    pub session_fee: Option<f64>,
    pub inserted_at: Ts,
    pub updated_at: Ts,
    pub stats: GeofenceStats,
    /// Time-of-use schedule, if one was ever saved (see `crate::tariff`).
    pub tariff: Option<GeofenceTariff>,
    /// Whose geofence this is (docs/API.md `GeofenceOrigin`); set by `crate::geofence_backend`.
    pub origin: GeofenceOrigin,
}

/// `GeofenceOrigin` in docs/API.md.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum GeofenceOrigin {
    /// TeslaMate's (always in `teslamate` mode; mirrored from a TeslaMateApi in a synced mirror).
    Teslamate,
    /// Exists in Aperture only (TeslaMateApi mirror).
    Aperture,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct GeofenceInput {
    #[garde(length(chars, min = 1, max = 255), custom(crate::api::rules::name))]
    #[schema(min_length = 1, max_length = 255)]
    pub name: String,
    #[garde(range(min = -90.0, max = 90.0))]
    #[schema(minimum = -90.0, maximum = 90.0)]
    pub latitude: f64,
    #[garde(range(min = -180.0, max = 180.0))]
    #[schema(minimum = -180.0, maximum = 180.0)]
    pub longitude: f64,
    #[garde(range(min = 1.0, max = 32767.0))]
    #[schema(minimum = 1.0, maximum = 32767.0)]
    pub radius: f64,
    #[garde(length(max = 10))]
    #[schema(value_type = BillingTypeSchema)]
    pub billing_type: String,
    #[garde(range(min = 0.0, max = 99999.9999), custom(crate::api::rules::finite))]
    #[schema(minimum = 0.0, maximum = 99999.9999)]
    pub cost_per_unit: Option<f64>,
    #[garde(range(min = 0.0, max = 999999999999.0), custom(crate::api::rules::finite))]
    #[schema(minimum = 0.0)]
    pub session_fee: Option<f64>,
    /// Only used by the impact preview.
    #[serde(default)]
    #[garde(range(min = 1))]
    #[schema(minimum = 1)]
    pub id: Option<i64>,
}

impl GeofenceInput {
    pub fn validate(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 255 {
            return Err("name must be 1..255 characters".into());
        }
        if crate::api::has_angle_brackets(name) {
            return Err(format!("name {}", crate::api::ANGLE_BRACKETS_MSG));
        }
        if !(-90.0..=90.0).contains(&self.latitude) || !(-180.0..=180.0).contains(&self.longitude) {
            return Err("latitude/longitude out of range".into());
        }
        if !self.radius.is_finite() || self.radius < 1.0 || self.radius > 32767.0 {
            return Err("radius must be 1..32767 m".into());
        }
        if BillingType::parse(&self.billing_type).is_none() {
            return Err("billing_type must be per_kwh or per_minute".into());
        }
        if let Some(c) = self.cost_per_unit
            && !(0.0..100_000.0).contains(&c)
        {
            return Err("cost_per_unit must be 0..99999.9999".into());
        }
        if let Some(f) = self.session_fee
            && !(0.0..1e12).contains(&f)
        {
            return Err("session_fee must be ≥ 0".into());
        }
        Ok(())
    }

    fn radius_m(&self) -> f64 {
        self.radius.round()
    }
}

const SELECT: &str = "SELECT g.id::int8 AS id, g.name, g.latitude::float8 AS latitude, g.longitude::float8 AS longitude, \
    g.radius::float8 AS radius, g.billing_type::text AS billing_type, g.cost_per_unit::float8 AS cost_per_unit, \
    g.session_fee::float8 AS session_fee, g.inserted_at, g.updated_at, \
    (SELECT count(*) FROM charging_processes cp WHERE cp.geofence_id = g.id)::int8 AS n_charges, \
    (SELECT count(*) FROM drives d WHERE d.start_geofence_id = g.id)::int8 AS n_start, \
    (SELECT count(*) FROM drives d WHERE d.end_geofence_id = g.id)::int8 AS n_end \
    FROM geofences g";

fn read(r: &PgRow) -> Result<Geofence, sqlx::Error> {
    let ins: NaiveDateTime = r.try_get("inserted_at")?;
    let upd: NaiveDateTime = r.try_get("updated_at")?;
    Ok(Geofence {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        latitude: r.try_get("latitude")?,
        longitude: r.try_get("longitude")?,
        radius: r.try_get("radius")?,
        billing_type: r.try_get("billing_type")?,
        cost_per_unit: r.try_get("cost_per_unit")?,
        session_fee: r.try_get("session_fee")?,
        inserted_at: Ts::from_naive(ins),
        updated_at: Ts::from_naive(upd),
        stats: GeofenceStats {
            charges: r.try_get("n_charges")?,
            drives_start: r.try_get("n_start")?,
            drives_end: r.try_get("n_end")?,
        },
        tariff: None,
        origin: GeofenceOrigin::Teslamate,
    })
}

pub async fn list(pool: &PgPool, app: &AppDb) -> Result<Vec<Geofence>, sqlx::Error> {
    let rows = sqlx::query(sqlf!("{SELECT} ORDER BY g.name COLLATE \"C\", g.id")).fetch_all(pool).await?;
    let mut out = rows.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let mut tariffs = tariff::store::all(app).await;
    for g in &mut out {
        g.tariff = tariffs.remove(&g.id);
    }
    Ok(out)
}

pub async fn get(pool: &PgPool, app: &AppDb, id: i64) -> Result<Option<Geofence>, sqlx::Error> {
    let row = sqlx::query(sqlf!("{SELECT} WHERE g.id = $1")).bind(id).fetch_optional(pool).await?;
    let Some(mut g) = row.as_ref().map(read).transpose()? else { return Ok(None) };
    g.tariff = tariff::store::get(app, id).await.ok().flatten();
    Ok(Some(g))
}

/// (table, geofence column, position column)
const TARGETS: [(&str, &str, &str); 3] = [
    ("drives", "start_geofence_id", "start_position_id"),
    ("drives", "end_geofence_id", "end_position_id"),
    ("charging_processes", "geofence_id", "position_id"),
];

/// Sets `id` on rows without a geofence whose position is inside the circle.
async fn assign_unassigned(tx: &mut PgConnection, id: i64, i: &GeofenceInput) -> Result<(), sqlx::Error> {
    for (table, gcol, pcol) in TARGETS {
        let sql = format!(
            "UPDATE {table} m SET {gcol} = $4 FROM positions p \
             WHERE m.{pcol} = p.id AND m.{gcol} IS NULL AND {}",
            inside("$1::float8", "$2::float8", "$3::float8", "p")
        );
        sqlx::query(sqlx::AssertSqlSafe(sql)).bind(i.latitude).bind(i.longitude).bind(i.radius_m()).bind(id).execute(&mut *tx).await?;
    }
    Ok(())
}

/// Rows assigned to `id` whose position is not inside the circle (or all of
/// them when `circle` is `None`) move to the nearest other containing geofence,
/// or `NULL`.
pub(crate) async fn release(tx: &mut PgConnection, id: i64, circle: Option<&GeofenceInput>) -> Result<(), sqlx::Error> {
    for (table, gcol, pcol) in TARGETS {
        let outside = match circle {
            Some(_) => format!("AND NOT {}", inside("$2::float8", "$3::float8", "$4::float8", "p")),
            None => String::new(),
        };
        let sql = format!(
            "UPDATE {table} m SET {gcol} = ( \
                SELECT g.id FROM geofences g WHERE g.id <> $1 AND {inside_g} \
                ORDER BY earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth(p.latitude, p.longitude)) \
                LIMIT 1) \
             FROM positions p WHERE m.{pcol} = p.id AND m.{gcol} = $1 {outside}",
            inside_g = inside("g.latitude", "g.longitude", "g.radius", "p"),
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id);
        if let Some(c) = circle {
            q = q.bind(c.latitude).bind(c.longitude).bind(c.radius_m());
        }
        q.execute(&mut *tx).await?;
        // Rows without a position cannot be re-tested; clear them on delete.
        if circle.is_none() {
            sqlx::query(sqlf!("UPDATE {table} SET {gcol} = NULL WHERE {gcol} = $1"))
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    Ok(())
}

/// TeslaMate's `apply_geofence` for one circle: every drive start/end and charge whose position is
/// inside it gets the nearest geofence containing that position, or `NULL`. Used after a geofence
/// appeared, moved, was resized or deleted (TeslaMateApi mirror sync and synced writes). Costs
/// are never touched.
pub(crate) async fn recompute_circle(tx: &mut PgConnection, latitude: f64, longitude: f64, radius: f64) -> Result<(), sqlx::Error> {
    for (table, gcol, pcol) in TARGETS {
        let sql = format!(
            "UPDATE {table} m SET {gcol} = ( \
                SELECT g.id FROM geofences g WHERE {inside_g} \
                ORDER BY earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth(p.latitude, p.longitude)) \
                LIMIT 1) \
             FROM positions p WHERE m.{pcol} = p.id AND {inside_c}",
            inside_g = inside("g.latitude", "g.longitude", "g.radius", "p"),
            inside_c = inside("$1::float8", "$2::float8", "$3::float8", "p"),
        );
        sqlx::query(sqlx::AssertSqlSafe(sql)).bind(latitude).bind(longitude).bind(radius.round()).execute(&mut *tx).await?;
    }
    Ok(())
}

/// Gives every row without a geofence the nearest geofence that contains its position, as
/// TeslaMate does when it records a drive or charge. Used by the TeslaMateApi mirror, whose
/// rows arrive without geofence ids (TeslaMateApi does not expose geofences). Returns the
/// number of rows assigned.
pub async fn assign_all_unassigned(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut n = 0;
    for (table, gcol, pcol) in TARGETS {
        let sql = format!(
            "UPDATE {table} m SET {gcol} = ( \
                SELECT g.id FROM geofences g WHERE {inside_g} \
                ORDER BY earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth(p.latitude, p.longitude)) \
                LIMIT 1) \
             FROM positions p WHERE m.{pcol} = p.id AND m.{gcol} IS NULL \
               AND EXISTS (SELECT 1 FROM geofences g WHERE {inside_g})",
            inside_g = inside("g.latitude", "g.longitude", "g.radius", "p"),
        );
        n += sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await?.rows_affected();
    }
    Ok(n)
}

const NOW_SQL: &str = "date_trunc('second', timezone('UTC', now()))";

pub async fn create(pool: &PgPool, app: &AppDb, i: &GeofenceInput) -> Result<Geofence, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id = create_in(&mut tx, i).await?;
    tx.commit().await?;
    get(pool, app, id).await?.ok_or(sqlx::Error::RowNotFound)
}

/// Creates a geofence inside `tx` (TeslaMate's side) and assigns unassigned rows inside it.
/// Returns the new id.
pub async fn create_in(tx: &mut PgConnection, i: &GeofenceInput) -> Result<i64, sqlx::Error> {
    let id: i64 = sqlx::query_scalar(sqlf!(
        "INSERT INTO geofences (name, latitude, longitude, radius, billing_type, cost_per_unit, session_fee, inserted_at, updated_at) \
         VALUES ($1, $2::numeric, $3::numeric, $4::float8, $5::text::billing_type, $6::numeric, $7::numeric, {NOW_SQL}, {NOW_SQL}) \
         RETURNING id::int8"
    ))
    .bind(i.name.trim())
    .bind(i.latitude)
    .bind(i.longitude)
    .bind(i.radius_m())
    .bind(&i.billing_type)
    .bind(i.cost_per_unit)
    .bind(i.session_fee)
    .fetch_one(&mut *tx)
    .await?;
    assign_unassigned(tx, id, i).await?;
    Ok(id)
}

pub async fn update(pool: &PgPool, app: &AppDb, id: i64, i: &GeofenceInput) -> Result<Option<Geofence>, sqlx::Error> {
    let mut tx = Tx2::begin(pool, app).await?;
    if !update_in(&mut tx, id, i).await? {
        return Ok(None);
    }
    tx.commit(UPDATE_COMMIT_ORDER).await?;
    get(pool, app, id).await
}

/// How [`update_in`] commits with two databases: Aperture's side first, because a flat price
/// may move from the geofence into the enabled schedule's `saved_flat`
/// (`tariff::store::after_geofence_update`). A crash in between leaves the price on the
/// geofence as well: nothing is lost, and the next save moves it again.
pub const UPDATE_COMMIT_ORDER: CommitOrder = CommitOrder::AppFirst;

/// How [`delete_in`] commits with two databases: TeslaMate's side first. A crash in between
/// leaves an orphan `geofence_tariffs` row for an id that no longer exists (ids are never
/// reused; it is ignored). The other way round could lose the flat price of a geofence
/// that still exists.
pub const DELETE_COMMIT_ORDER: CommitOrder = CommitOrder::TmFirst;

/// Updates a geofence inside `tx` and reassigns membership. Returns false if it does not exist.
pub async fn update_in(tx: &mut Tx2, id: i64, i: &GeofenceInput) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(sqlf!(
        "UPDATE geofences SET name = $2, latitude = $3::numeric, longitude = $4::numeric, radius = $5::float8, \
         billing_type = $6::text::billing_type, cost_per_unit = $7::numeric, session_fee = $8::numeric, \
         updated_at = {NOW_SQL} WHERE id = $1"
    ))
    .bind(id)
    .bind(i.name.trim())
    .bind(i.latitude)
    .bind(i.longitude)
    .bind(i.radius_m())
    .bind(&i.billing_type)
    .bind(i.cost_per_unit)
    .bind(i.session_fee)
    .execute(tx.tm())
    .await?
    .rows_affected();
    if n == 0 {
        return Ok(false);
    }
    release(tx.tm(), id, Some(i)).await?;
    assign_unassigned(tx.tm(), id, i).await?;
    // With an enabled schedule, flat prices are kept aside instead of on the geofence.
    tariff::store::after_geofence_update(tx, id).await?;
    Ok(true)
}

pub async fn delete(pool: &PgPool, app: &AppDb, id: i64) -> Result<bool, sqlx::Error> {
    let mut tx = Tx2::begin(pool, app).await?;
    if !delete_in(&mut tx, id).await? {
        return Ok(false);
    }
    tx.commit(DELETE_COMMIT_ORDER).await?;
    Ok(true)
}

/// Deletes a geofence inside `tx` (references are moved or nulled first). Returns false if it does not exist.
pub async fn delete_in(tx: &mut Tx2, id: i64) -> Result<bool, sqlx::Error> {
    let exists = sqlx::query_scalar::<_, i32>("SELECT 1 FROM geofences WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(tx.tm())
        .await?
        .is_some();
    if !exists {
        return Ok(false);
    }
    release(tx.tm(), id, None).await?;
    tariff::store::forget_in(tx, id).await?;
    sqlx::query("DELETE FROM geofences WHERE id = $1").bind(id).execute(tx.tm()).await?;
    Ok(true)
}

/// The editable fields of a geofence, locked `FOR UPDATE` inside `tx` (TeslaMate's side).
pub async fn input_for_update(tx: &mut PgConnection, id: i64) -> Result<Option<GeofenceInput>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT name, latitude::float8 AS latitude, longitude::float8 AS longitude, radius::float8 AS radius, \
         billing_type::text AS billing_type, cost_per_unit::float8 AS cost_per_unit, session_fee::float8 AS session_fee \
         FROM geofences WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    row.map(|r| {
        Ok(GeofenceInput {
            name: r.try_get("name")?,
            latitude: r.try_get("latitude")?,
            longitude: r.try_get("longitude")?,
            radius: r.try_get("radius")?,
            billing_type: r.try_get("billing_type")?,
            cost_per_unit: r.try_get("cost_per_unit")?,
            session_fee: r.try_get("session_fee")?,
            id: Some(id),
        })
    })
    .transpose()
}

// -------------------------------------------------------------------- impact

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Overlap {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GeofenceImpact {
    pub charges_matched: i64,
    pub drives_start_matched: i64,
    pub drives_end_matched: i64,
    pub overlaps: Vec<Overlap>,
    pub charges_cost_recalculable: i64,
}

pub async fn impact(pool: &PgPool, i: &GeofenceInput) -> Result<GeofenceImpact, sqlx::Error> {
    let cond = inside("$1::float8", "$2::float8", "$3::float8", "p");
    let id = i.id.unwrap_or(-1);
    let row = sqlx::query(sqlf!(
        "SELECT \
          (SELECT count(*) FROM charging_processes m JOIN positions p ON p.id = m.position_id WHERE {cond})::int8 AS charges, \
          (SELECT count(*) FROM drives m JOIN positions p ON p.id = m.start_position_id WHERE {cond})::int8 AS starts, \
          (SELECT count(*) FROM drives m JOIN positions p ON p.id = m.end_position_id WHERE {cond})::int8 AS ends, \
          (SELECT count(*) FROM charging_processes m JOIN positions p ON p.id = m.position_id \
             WHERE {cond} AND (m.geofence_id IS NULL OR m.geofence_id = $4))::int8 AS recalculable"
    ))
    .bind(i.latitude)
    .bind(i.longitude)
    .bind(i.radius_m())
    .bind(id)
    .fetch_one(pool)
    .await?;
    let overlaps = sqlx::query(
        "SELECT g.id::int8 AS id, g.name FROM geofences g \
         WHERE g.id <> $4 AND earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth($1::float8, $2::float8)) \
               < g.radius + $3::float8 \
         ORDER BY g.name COLLATE \"C\"",
    )
    .bind(i.latitude)
    .bind(i.longitude)
    .bind(i.radius_m())
    .bind(id)
    .fetch_all(pool)
    .await?
    .iter()
    .map(|r| Ok(Overlap { id: r.try_get("id")?, name: r.try_get("name")? }))
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(GeofenceImpact {
        charges_matched: row.try_get("charges")?,
        drives_start_matched: row.try_get("starts")?,
        drives_end_matched: row.try_get("ends")?,
        overlaps,
        charges_cost_recalculable: row.try_get("recalculable")?,
    })
}

// ------------------------------------------------------------- recalculation

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct RecalcSample {
    pub charge_id: i64,
    pub start_date: Ts,
    pub before: Option<f64>,
    pub after: Option<f64>,
    /// Per-segment breakdown (schedule mode only).
    pub segments: Option<Vec<CostSegment>>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct RecalcResult {
    pub dry_run: bool,
    /// `flat` (TeslaMate's formula) or `schedule` (the enabled time-of-use schedule).
    pub mode: &'static str,
    pub charges_updated: i64,
    /// Manual costs left alone because `overwrite_manual` was off.
    pub skipped_manual: i64,
    pub total_cost_before: Option<f64>,
    pub total_cost_after: Option<f64>,
    pub sample: Vec<RecalcSample>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RecalcOptions {
    pub dry_run: bool,
    /// Only sessions without a cost.
    pub only_empty: bool,
    /// Also replace costs that were entered by hand.
    pub overwrite_manual: bool,
}

fn same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() < 0.005,
        (None, None) => true,
        _ => false,
    }
}

fn sum_opt(it: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    it.flatten().fold(None, |acc, v| Some(acc.unwrap_or(0.0) + v)).map(|v| round(v, 2))
}

struct Considered {
    id: i64,
    start: Ts,
    before: Option<f64>,
    after: Option<f64>,
    segments: Option<Vec<CostSegment>>,
}

/// Recomputes the costs of the geofence's sessions: with its enabled
/// time-of-use schedule if it has one, else TeslaMate's flat formula.
/// `aperture_tables`: whether `aperture.cost_sources` / `geofence_tariffs`
/// exist (else no schedule, no manual protection, no source bookkeeping).
pub async fn recalculate(
    pool: &PgPool,
    app: &AppDb,
    rk: RangeKind,
    id: i64,
    opts: RecalcOptions,
    aperture_tables: bool,
) -> Result<Option<RecalcResult>, sqlx::Error> {
    let Some(g) = get(pool, app, id).await? else { return Ok(None) };
    let schedule = if aperture_tables { tariff::store::enabled_schedule(app, id).await } else { None };
    let pricing = Pricing {
        billing_type: BillingType::parse(&g.billing_type).unwrap_or(BillingType::PerKwh),
        cost_per_unit: g.cost_per_unit,
        session_fee: g.session_fee,
    };
    let f = charges::ChargeFilter { geofence_id: Some(id), ..Default::default() };
    let rows: Vec<_> = charges::all_with_cost_info(pool, rk, &f)
        .await?
        .into_iter()
        .filter(|(c, _)| !(opts.only_empty && c.cost.is_some()))
        .collect();
    let manual: HashSet<i64> = if aperture_tables {
        tariff::store::manual_ids(app, &rows.iter().map(|(c, _)| (c.id, c.cost)).collect::<Vec<_>>()).await?
    } else {
        HashSet::new()
    };
    let samples = match &schedule {
        Some(_) => tariff::store::samples_for(pool, &rows.iter().map(|(c, _)| c.id).collect::<Vec<_>>()).await?,
        None => Default::default(),
    };

    let mut skipped_manual = 0;
    let mut considered = Vec::new();
    for (c, info) in rows {
        if manual.contains(&c.id) && !opts.overwrite_manual {
            skipped_manual += 1;
            continue;
        }
        let (after, segments) = match &schedule {
            Some(s) => {
                let p = tariff::store::price_charge(s, &c, &info, samples.get(&c.id).map(Vec::as_slice).unwrap_or(&[]));
                (p.total, Some(p.segments))
            }
            None => {
                let session = Session {
                    energy_added_kwh: c.energy_added_kwh,
                    energy_used_kwh: c.energy_used_kwh,
                    duration_min: c.duration_min,
                    is_tesla_supercharger: cost::is_tesla_fast_charger_type(info.fast_charger_type.as_deref()),
                    car_free_supercharging: info.free_supercharging,
                };
                (cost::charge_cost(&session, Some(&pricing)), None)
            }
        };
        considered.push(Considered { id: c.id, start: c.start_date, before: c.cost, after, segments });
    }
    let changed: Vec<&Considered> = considered.iter().filter(|c| !same(c.before, c.after)).collect();

    if !opts.dry_run && (!changed.is_empty() || schedule.is_some()) {
        let ids: Vec<i64> = changed.iter().map(|c| c.id).collect();
        let costs: Vec<Option<f64>> = changed.iter().map(|c| c.after).collect();
        let mut tx = Tx2::begin(pool, app).await?;
        sqlx::query(
            "UPDATE charging_processes cp SET cost = u.cost::numeric \
             FROM UNNEST($1::int8[], $2::float8[]) AS u(id, cost) \
             WHERE cp.id = u.id AND cp.geofence_id = $3",
        )
        .bind(&ids)
        .bind(&costs)
        .bind(id)
        .execute(tx.tm())
        .await?;
        if aperture_tables {
            if schedule.is_some() {
                // Every session priced by the schedule (changed or not) now has source `schedule`.
                for c in &considered {
                    tariff::store::record_schedule_source(tx.app(), c.id, c.after).await?;
                }
            } else if !ids.is_empty() {
                sqlx::query("DELETE FROM aperture.cost_sources WHERE charge_id = ANY($1) AND source IN ('manual', 'schedule')")
                    .bind(&ids)
                    .execute(tx.app())
                    .await?;
            }
        }
        // Costs first: a crash in between leaves the old sources, which no longer match the new
        // costs and are therefore ignored. Removing the sources first could instead drop the
        // `manual` protection of costs that were not rewritten yet.
        tx.commit(CommitOrder::TmFirst).await?;
    }

    Ok(Some(RecalcResult {
        dry_run: opts.dry_run,
        mode: if schedule.is_some() { "schedule" } else { "flat" },
        charges_updated: changed.len() as i64,
        skipped_manual,
        total_cost_before: sum_opt(considered.iter().map(|c| c.before)),
        total_cost_after: sum_opt(considered.iter().map(|c| c.after)),
        sample: changed
            .iter()
            .take(20)
            .map(|c| RecalcSample { charge_id: c.id, start_date: c.start, before: c.before, after: c.after, segments: c.segments.clone() })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> GeofenceInput {
        GeofenceInput {
            name: "Home".into(),
            latitude: 37.77,
            longitude: -122.42,
            radius: 50.0,
            billing_type: "per_kwh".into(),
            cost_per_unit: Some(0.3),
            session_fee: None,
            id: None,
        }
    }

    #[test]
    fn validation() {
        assert!(input().validate().is_ok());
        assert!(GeofenceInput { name: " ".into(), ..input() }.validate().is_err());
        assert!(GeofenceInput { latitude: 91.0, ..input() }.validate().is_err());
        assert!(GeofenceInput { radius: 0.0, ..input() }.validate().is_err());
        assert!(GeofenceInput { radius: 40000.0, ..input() }.validate().is_err());
        assert!(GeofenceInput { billing_type: "flat".into(), ..input() }.validate().is_err());
        assert!(GeofenceInput { cost_per_unit: Some(-1.0), ..input() }.validate().is_err());
        // Names reject < and > (also Ion's proposals, which go through validate()).
        for bad in ["<script>alert(1);</script>", "Home >", "a<b"] {
            assert_eq!(GeofenceInput { name: bad.into(), ..input() }.validate(), Err("name must not contain < or >".into()), "{bad}");
        }
        assert!(GeofenceInput { name: "Mom & Dad's".into(), ..input() }.validate().is_ok());
    }

    #[test]
    fn sums() {
        assert_eq!(sum_opt([None, None].into_iter()), None);
        assert_eq!(sum_opt([Some(1.25), None, Some(2.0)].into_iter()), Some(3.25));
        assert!(same(Some(1.0), Some(1.001)));
        assert!(!same(Some(1.0), None));
    }
}
