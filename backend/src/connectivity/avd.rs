//! Aperture Vehicle Data (AVD) v1: the source-neutral layout every non-TeslaMate provider is
//! mirrored into (docs/API.md "Vehicle connectivity"). Schema `aperture`, tables `veh_*`.
//!
//! Units: km, km/h, kWh, kW, °C, metres for elevation, SoC in percent (0–100), `timestamptz`.
//! Every row is keyed by `(vehicle_id, source_id)` or `(vehicle_id, at)`, so a re-sync is an
//! idempotent upsert. `vehicle_id` is Aperture's own id (`veh_vehicles.id`); `source` +
//! `source_id` is the provider's.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.veh_vehicles (
        id bigserial PRIMARY KEY,
        source text NOT NULL,
        source_id text NOT NULL,
        vin text,
        name text,
        make text,
        model text,
        model_year integer,
        updated_at timestamptz NOT NULL DEFAULT now(),
        UNIQUE (source, source_id))",
    "CREATE TABLE IF NOT EXISTS aperture.veh_drives (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        source_id bigint NOT NULL,
        started_at timestamptz NOT NULL,
        ended_at timestamptz,
        distance_km double precision,
        start_odometer_km double precision,
        end_odometer_km double precision,
        start_soc double precision,
        end_soc double precision,
        start_range_km double precision,
        end_range_km double precision,
        energy_kwh double precision,
        max_speed_kmh double precision,
        outside_temp_avg_c double precision,
        elevation_gain_m double precision,
        start_lat double precision,
        start_lon double precision,
        end_lat double precision,
        end_lon double precision,
        start_address text,
        end_address text,
        PRIMARY KEY (vehicle_id, source_id))",
    "CREATE INDEX IF NOT EXISTS veh_drives_started_idx ON aperture.veh_drives (vehicle_id, started_at)",
    "CREATE TABLE IF NOT EXISTS aperture.veh_positions (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        at timestamptz NOT NULL,
        lat double precision NOT NULL,
        lon double precision NOT NULL,
        speed_kmh double precision,
        heading_deg double precision,
        elevation_m double precision,
        drive_source_id bigint,
        PRIMARY KEY (vehicle_id, at))",
    "CREATE INDEX IF NOT EXISTS veh_positions_drive_idx ON aperture.veh_positions (vehicle_id, drive_source_id) WHERE drive_source_id IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS aperture.veh_charges (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        source_id bigint NOT NULL,
        started_at timestamptz NOT NULL,
        ended_at timestamptz,
        energy_added_kwh double precision,
        energy_used_kwh double precision,
        start_soc double precision,
        end_soc double precision,
        range_added_km double precision,
        avg_power_kw double precision,
        max_power_kw double precision,
        kind text CHECK (kind IN ('ac', 'dc')),
        lat double precision,
        lon double precision,
        address text,
        network text,
        is_home boolean,
        cost double precision,
        currency text,
        PRIMARY KEY (vehicle_id, source_id))",
    "CREATE INDEX IF NOT EXISTS veh_charges_started_idx ON aperture.veh_charges (vehicle_id, started_at)",
    "CREATE TABLE IF NOT EXISTS aperture.veh_charge_points (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        charge_source_id bigint NOT NULL,
        at timestamptz NOT NULL,
        power_kw double precision,
        soc double precision,
        PRIMARY KEY (vehicle_id, charge_source_id, at))",
    "CREATE TABLE IF NOT EXISTS aperture.veh_states (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        started_at timestamptz NOT NULL,
        ended_at timestamptz,
        state text NOT NULL CHECK (state IN ('online', 'asleep', 'offline')),
        PRIMARY KEY (vehicle_id, started_at))",
    "CREATE TABLE IF NOT EXISTS aperture.veh_battery (
        vehicle_id bigint NOT NULL REFERENCES aperture.veh_vehicles(id) ON DELETE CASCADE,
        at timestamptz NOT NULL,
        soc double precision,
        range_km double precision,
        capacity_kwh double precision,
        odometer_km double precision,
        PRIMARY KEY (vehicle_id, at))",
    "CREATE TABLE IF NOT EXISTS aperture.veh_sync (
        source text PRIMARY KEY,
        last_sync_at timestamptz,
        last_success_at timestamptz,
        last_error text)",
];

/// Creates the AVD tables (idempotent).
pub async fn ensure_schema(pool: &PgPool) -> Result<(), sqlx::Error> {
    for q in DDL {
        sqlx::query(*q).execute(pool).await?;
    }
    Ok(())
}

/// Whether the AVD tables exist (for `APERTURE_NO_MIGRATE`).
pub async fn schema_exists(pool: &PgPool) -> bool {
    sqlx::query("SELECT 1 FROM aperture.veh_sync LIMIT 1").execute(pool).await.is_ok()
}

// ------------------------------------------------------------------ records

#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    pub source_id: String,
    pub vin: Option<String>,
    pub name: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub model_year: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    pub source_id: i64,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub distance_km: Option<f64>,
    pub start_odometer_km: Option<f64>,
    pub end_odometer_km: Option<f64>,
    pub start_soc: Option<f64>,
    pub end_soc: Option<f64>,
    pub start_range_km: Option<f64>,
    pub end_range_km: Option<f64>,
    pub energy_kwh: Option<f64>,
    pub max_speed_kmh: Option<f64>,
    pub outside_temp_avg_c: Option<f64>,
    pub elevation_gain_m: Option<f64>,
    pub start: Option<(f64, f64)>,
    pub end: Option<(f64, f64)>,
    pub start_address: Option<String>,
    pub end_address: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub at: DateTime<Utc>,
    pub lat: f64,
    pub lon: f64,
    pub speed_kmh: Option<f64>,
    pub heading_deg: Option<f64>,
    pub elevation_m: Option<f64>,
    pub drive_source_id: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeKind {
    Ac,
    Dc,
}

impl ChargeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ChargeKind::Ac => "ac",
            ChargeKind::Dc => "dc",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Charge {
    pub source_id: i64,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub energy_added_kwh: Option<f64>,
    pub energy_used_kwh: Option<f64>,
    pub start_soc: Option<f64>,
    pub end_soc: Option<f64>,
    pub range_added_km: Option<f64>,
    pub avg_power_kw: Option<f64>,
    pub max_power_kw: Option<f64>,
    pub kind: Option<ChargeKind>,
    pub location: Option<(f64, f64)>,
    pub address: Option<String>,
    pub network: Option<String>,
    pub is_home: Option<bool>,
    pub cost: Option<f64>,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChargePoint {
    pub charge_source_id: i64,
    pub at: DateTime<Utc>,
    pub power_kw: Option<f64>,
    pub soc: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Online,
    Asleep,
    Offline,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Online => "online",
            State::Asleep => "asleep",
            State::Offline => "offline",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StateSpan {
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub state: State,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatterySample {
    pub at: DateTime<Utc>,
    pub soc: Option<f64>,
    pub range_km: Option<f64>,
    pub capacity_kwh: Option<f64>,
    pub odometer_km: Option<f64>,
}

// ------------------------------------------------------------------ writes

/// Inserts or updates a vehicle; returns Aperture's id for it.
pub async fn upsert_vehicle(c: &mut PgConnection, source: &str, v: &Vehicle) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO aperture.veh_vehicles (source, source_id, vin, name, make, model, model_year) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (source, source_id) DO UPDATE SET vin = EXCLUDED.vin, name = EXCLUDED.name, make = EXCLUDED.make, \
         model = EXCLUDED.model, model_year = EXCLUDED.model_year, updated_at = now() \
         RETURNING id",
    )
    .bind(source)
    .bind(&v.source_id)
    .bind(&v.vin)
    .bind(&v.name)
    .bind(&v.make)
    .bind(&v.model)
    .bind(v.model_year)
    .fetch_one(c)
    .await
}

pub async fn upsert_drives(c: &mut PgConnection, vehicle: i64, rows: &[Drive]) -> Result<(), sqlx::Error> {
    for d in rows {
        sqlx::query(
            "INSERT INTO aperture.veh_drives (vehicle_id, source_id, started_at, ended_at, distance_km, start_odometer_km, \
             end_odometer_km, start_soc, end_soc, start_range_km, end_range_km, energy_kwh, max_speed_kmh, outside_temp_avg_c, \
             elevation_gain_m, start_lat, start_lon, end_lat, end_lon, start_address, end_address) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21) \
             ON CONFLICT (vehicle_id, source_id) DO UPDATE SET started_at = EXCLUDED.started_at, ended_at = EXCLUDED.ended_at, \
             distance_km = EXCLUDED.distance_km, start_odometer_km = EXCLUDED.start_odometer_km, \
             end_odometer_km = EXCLUDED.end_odometer_km, start_soc = EXCLUDED.start_soc, end_soc = EXCLUDED.end_soc, \
             start_range_km = EXCLUDED.start_range_km, end_range_km = EXCLUDED.end_range_km, energy_kwh = EXCLUDED.energy_kwh, \
             max_speed_kmh = EXCLUDED.max_speed_kmh, outside_temp_avg_c = EXCLUDED.outside_temp_avg_c, \
             elevation_gain_m = EXCLUDED.elevation_gain_m, start_lat = EXCLUDED.start_lat, start_lon = EXCLUDED.start_lon, \
             end_lat = EXCLUDED.end_lat, end_lon = EXCLUDED.end_lon, start_address = EXCLUDED.start_address, \
             end_address = EXCLUDED.end_address",
        )
        .bind(vehicle)
        .bind(d.source_id)
        .bind(d.started_at)
        .bind(d.ended_at)
        .bind(d.distance_km)
        .bind(d.start_odometer_km)
        .bind(d.end_odometer_km)
        .bind(d.start_soc)
        .bind(d.end_soc)
        .bind(d.start_range_km)
        .bind(d.end_range_km)
        .bind(d.energy_kwh)
        .bind(d.max_speed_kmh)
        .bind(d.outside_temp_avg_c)
        .bind(d.elevation_gain_m)
        .bind(d.start.map(|p| p.0))
        .bind(d.start.map(|p| p.1))
        .bind(d.end.map(|p| p.0))
        .bind(d.end.map(|p| p.1))
        .bind(&d.start_address)
        .bind(&d.end_address)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

pub async fn upsert_charges(c: &mut PgConnection, vehicle: i64, rows: &[Charge]) -> Result<(), sqlx::Error> {
    for s in rows {
        sqlx::query(
            "INSERT INTO aperture.veh_charges (vehicle_id, source_id, started_at, ended_at, energy_added_kwh, energy_used_kwh, \
             start_soc, end_soc, range_added_km, avg_power_kw, max_power_kw, kind, lat, lon, address, network, is_home, cost, currency) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19) \
             ON CONFLICT (vehicle_id, source_id) DO UPDATE SET started_at = EXCLUDED.started_at, ended_at = EXCLUDED.ended_at, \
             energy_added_kwh = EXCLUDED.energy_added_kwh, energy_used_kwh = EXCLUDED.energy_used_kwh, \
             start_soc = EXCLUDED.start_soc, end_soc = EXCLUDED.end_soc, range_added_km = EXCLUDED.range_added_km, \
             avg_power_kw = EXCLUDED.avg_power_kw, max_power_kw = EXCLUDED.max_power_kw, kind = EXCLUDED.kind, \
             lat = EXCLUDED.lat, lon = EXCLUDED.lon, address = EXCLUDED.address, network = EXCLUDED.network, \
             is_home = EXCLUDED.is_home, cost = EXCLUDED.cost, currency = EXCLUDED.currency",
        )
        .bind(vehicle)
        .bind(s.source_id)
        .bind(s.started_at)
        .bind(s.ended_at)
        .bind(s.energy_added_kwh)
        .bind(s.energy_used_kwh)
        .bind(s.start_soc)
        .bind(s.end_soc)
        .bind(s.range_added_km)
        .bind(s.avg_power_kw)
        .bind(s.max_power_kw)
        .bind(s.kind.map(ChargeKind::as_str))
        .bind(s.location.map(|p| p.0))
        .bind(s.location.map(|p| p.1))
        .bind(&s.address)
        .bind(&s.network)
        .bind(s.is_home)
        .bind(s.cost)
        .bind(&s.currency)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

pub async fn upsert_positions(c: &mut PgConnection, vehicle: i64, rows: &[Position]) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let at: Vec<DateTime<Utc>> = rows.iter().map(|r| r.at).collect();
    let lat: Vec<f64> = rows.iter().map(|r| r.lat).collect();
    let lon: Vec<f64> = rows.iter().map(|r| r.lon).collect();
    let speed: Vec<Option<f64>> = rows.iter().map(|r| r.speed_kmh).collect();
    let heading: Vec<Option<f64>> = rows.iter().map(|r| r.heading_deg).collect();
    let elev: Vec<Option<f64>> = rows.iter().map(|r| r.elevation_m).collect();
    let drive: Vec<Option<i64>> = rows.iter().map(|r| r.drive_source_id).collect();
    sqlx::query(
        "INSERT INTO aperture.veh_positions (vehicle_id, at, lat, lon, speed_kmh, heading_deg, elevation_m, drive_source_id) \
         SELECT $1, * FROM UNNEST($2::timestamptz[], $3::float8[], $4::float8[], $5::float8[], $6::float8[], $7::float8[], $8::int8[]) \
         ON CONFLICT (vehicle_id, at) DO UPDATE SET lat = EXCLUDED.lat, lon = EXCLUDED.lon, speed_kmh = EXCLUDED.speed_kmh, \
         heading_deg = EXCLUDED.heading_deg, elevation_m = EXCLUDED.elevation_m, drive_source_id = EXCLUDED.drive_source_id",
    )
    .bind(vehicle)
    .bind(&at)
    .bind(&lat)
    .bind(&lon)
    .bind(&speed)
    .bind(&heading)
    .bind(&elev)
    .bind(&drive)
    .execute(c)
    .await?;
    Ok(())
}

/// Replaces the curve of each charge in `charges` with `points`.
pub async fn replace_charge_points(c: &mut PgConnection, vehicle: i64, charges: &[i64], points: &[ChargePoint]) -> Result<(), sqlx::Error> {
    if charges.is_empty() {
        return Ok(());
    }
    sqlx::query("DELETE FROM aperture.veh_charge_points WHERE vehicle_id = $1 AND charge_source_id = ANY($2)")
        .bind(vehicle)
        .bind(charges)
        .execute(&mut *c)
        .await?;
    if points.is_empty() {
        return Ok(());
    }
    let id: Vec<i64> = points.iter().map(|p| p.charge_source_id).collect();
    let at: Vec<DateTime<Utc>> = points.iter().map(|p| p.at).collect();
    let power: Vec<Option<f64>> = points.iter().map(|p| p.power_kw).collect();
    let soc: Vec<Option<f64>> = points.iter().map(|p| p.soc).collect();
    sqlx::query(
        "INSERT INTO aperture.veh_charge_points (vehicle_id, charge_source_id, at, power_kw, soc) \
         SELECT $1, * FROM UNNEST($2::int8[], $3::timestamptz[], $4::float8[], $5::float8[]) \
         ON CONFLICT DO NOTHING",
    )
    .bind(vehicle)
    .bind(&id)
    .bind(&at)
    .bind(&power)
    .bind(&soc)
    .execute(c)
    .await?;
    Ok(())
}

pub async fn upsert_states(c: &mut PgConnection, vehicle: i64, rows: &[StateSpan]) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let start: Vec<DateTime<Utc>> = rows.iter().map(|r| r.started_at).collect();
    let end: Vec<Option<DateTime<Utc>>> = rows.iter().map(|r| r.ended_at).collect();
    let state: Vec<&str> = rows.iter().map(|r| r.state.as_str()).collect();
    sqlx::query(
        "INSERT INTO aperture.veh_states (vehicle_id, started_at, ended_at, state) \
         SELECT $1, * FROM UNNEST($2::timestamptz[], $3::timestamptz[], $4::text[]) \
         ON CONFLICT (vehicle_id, started_at) DO UPDATE SET ended_at = EXCLUDED.ended_at, state = EXCLUDED.state",
    )
    .bind(vehicle)
    .bind(&start)
    .bind(&end)
    .bind(&state)
    .execute(c)
    .await?;
    Ok(())
}

pub async fn upsert_battery(c: &mut PgConnection, vehicle: i64, rows: &[BatterySample]) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let at: Vec<DateTime<Utc>> = rows.iter().map(|r| r.at).collect();
    let soc: Vec<Option<f64>> = rows.iter().map(|r| r.soc).collect();
    let range: Vec<Option<f64>> = rows.iter().map(|r| r.range_km).collect();
    let cap: Vec<Option<f64>> = rows.iter().map(|r| r.capacity_kwh).collect();
    let odo: Vec<Option<f64>> = rows.iter().map(|r| r.odometer_km).collect();
    sqlx::query(
        "INSERT INTO aperture.veh_battery (vehicle_id, at, soc, range_km, capacity_kwh, odometer_km) \
         SELECT $1, * FROM UNNEST($2::timestamptz[], $3::float8[], $4::float8[], $5::float8[], $6::float8[]) \
         ON CONFLICT (vehicle_id, at) DO UPDATE SET soc = EXCLUDED.soc, range_km = EXCLUDED.range_km, \
         capacity_kwh = EXCLUDED.capacity_kwh, odometer_km = EXCLUDED.odometer_km",
    )
    .bind(vehicle)
    .bind(&at)
    .bind(&soc)
    .bind(&range)
    .bind(&cap)
    .bind(&odo)
    .execute(c)
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ reads

/// Watermarks of one vehicle, for incremental syncs.
#[derive(Clone, Debug, Default)]
pub struct Watermarks {
    pub drive_id: Option<i64>,
    pub charge_id: Option<i64>,
    pub position_at: Option<DateTime<Utc>>,
    pub state_at: Option<DateTime<Utc>>,
    pub battery_at: Option<DateTime<Utc>>,
}

pub async fn watermarks(pool: &PgPool, vehicle: i64) -> Result<Watermarks, sqlx::Error> {
    let (drive_id, charge_id, position_at, state_at, battery_at) = sqlx::query_as(
        "SELECT (SELECT max(source_id) FROM aperture.veh_drives WHERE vehicle_id = $1), \
         (SELECT max(source_id) FROM aperture.veh_charges WHERE vehicle_id = $1), \
         (SELECT max(at) FROM aperture.veh_positions WHERE vehicle_id = $1), \
         (SELECT max(started_at) FROM aperture.veh_states WHERE vehicle_id = $1), \
         (SELECT max(at) FROM aperture.veh_battery WHERE vehicle_id = $1)",
    )
    .bind(vehicle)
    .fetch_one(pool)
    .await?;
    Ok(Watermarks { drive_id, charge_id, position_at, state_at, battery_at })
}

/// `ConnectivityCounts` in docs/API.md: rows mirrored for one source.
#[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
#[schema(as = ConnectivityCounts)]
pub struct Counts {
    pub vehicles: i64,
    pub drives: i64,
    pub charges: i64,
    pub positions: i64,
}

pub async fn counts(pool: &PgPool, source: &str) -> Result<Counts, sqlx::Error> {
    let (vehicles, drives, charges, positions) = sqlx::query_as(
        "WITH v AS (SELECT id FROM aperture.veh_vehicles WHERE source = $1) SELECT \
         (SELECT count(*) FROM v), \
         (SELECT count(*) FROM aperture.veh_drives WHERE vehicle_id IN (SELECT id FROM v)), \
         (SELECT count(*) FROM aperture.veh_charges WHERE vehicle_id IN (SELECT id FROM v)), \
         (SELECT count(*) FROM aperture.veh_positions WHERE vehicle_id IN (SELECT id FROM v))",
    )
    .bind(source)
    .fetch_one(pool)
    .await?;
    Ok(Counts { vehicles, drives, charges, positions })
}

/// Mirrored vehicles of one source: (source_id, name, model, model_year).
pub async fn vehicles(pool: &PgPool, source: &str) -> Result<Vec<(String, Option<String>, Option<String>, Option<i32>)>, sqlx::Error> {
    sqlx::query_as("SELECT source_id, name, model, model_year FROM aperture.veh_vehicles WHERE source = $1 ORDER BY id")
        .bind(source)
        .fetch_all(pool)
        .await
}

pub async fn record_sync(pool: &PgPool, source: &str, at: DateTime<Utc>, error: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.veh_sync (source, last_sync_at, last_success_at, last_error) \
         VALUES ($1, $2, CASE WHEN $3::text IS NULL THEN $2 END, $3) \
         ON CONFLICT (source) DO UPDATE SET last_sync_at = EXCLUDED.last_sync_at, \
         last_success_at = COALESCE(EXCLUDED.last_success_at, aperture.veh_sync.last_success_at), last_error = EXCLUDED.last_error",
    )
    .bind(source)
    .bind(at)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

/// (last_sync_at, last_success_at, last_error) of one source.
pub async fn sync_row(pool: &PgPool, source: &str) -> Result<Option<(Option<DateTime<Utc>>, Option<DateTime<Utc>>, Option<String>)>, sqlx::Error> {
    sqlx::query_as("SELECT last_sync_at, last_success_at, last_error FROM aperture.veh_sync WHERE source = $1")
        .bind(source)
        .fetch_optional(pool)
        .await
}
