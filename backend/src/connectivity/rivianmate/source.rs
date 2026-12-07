//! Read-only queries against RivianMate's Postgres (tested against RivianMate v0.12.1).
//!
//! Only the tables in [`REQUIRED`] are read. Never `rivian_account` (encrypted Rivian tokens),
//! `app_settings` (password hash, notification secrets), `parallax_*` or `ota_release_notes`.
//! Every numeric column is cast to `float8`/`int4`/`int8` so decoding does not depend on
//! RivianMate's `real`/`smallint`/`numeric` choices.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Row, postgres::PgRow};

use super::convert::{RmCharge, RmCurvePoint, RmDrive, RmPoint, RmStateChange, RmVehicle};

/// Every (table, column) Aperture reads. A missing one stops the sync with a clear message
/// instead of a SQL error (RivianMate calls its schema internal; it may change in a release).
pub const REQUIRED: &[(&str, &[&str])] = &[
    ("vehicles", &["id", "seq", "vin", "name", "make", "model", "model_year"]),
    (
        "drives",
        &[
            "id", "vehicle_id", "started_at", "ended_at", "start_lat", "start_lon", "end_lat", "end_lon", "distance_km",
            "start_mileage_m", "end_mileage_m", "start_battery", "end_battery", "battery_capacity_kwh", "elevation_gain_m",
            "start_range_km", "end_range_km", "start_place", "start_address", "end_place", "end_address", "avg_outside_temp_c",
        ],
    ),
    ("location_points", &["vehicle_id", "ts", "lat", "lon", "speed_kmh", "bearing", "altitude", "drive_id"]),
    (
        "charging_sessions",
        &[
            "id", "vehicle_id", "started_at", "ended_at", "charger_type", "start_soc", "end_soc", "energy_kwh", "pack_kwh",
            "range_added_km", "avg_power_kw", "max_power_kw", "cost", "currency", "lat", "lon", "vendor", "city", "is_home_charger",
        ],
    ),
    ("charging_curve_points", &["session_id", "source", "ts", "power_kw", "soc"]),
    ("state_fields", &["id", "name"]),
    ("state_changes", &["vehicle_seq", "field_id", "at", "num", "value"]),
];

/// `table.column` names in [`REQUIRED`] that the database lacks (or the role cannot see).
pub async fn missing_columns(c: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    let have: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema()",
    )
    .fetch_all(&mut *c)
    .await?;
    let have: std::collections::HashSet<(String, String)> = have.into_iter().collect();
    let mut missing = Vec::new();
    for (t, cols) in REQUIRED {
        for col in *cols {
            if !have.contains(&((*t).to_string(), (*col).to_string())) {
                missing.push(format!("{t}.{col}"));
            }
        }
    }
    Ok(missing)
}

fn all<T>(rows: Vec<PgRow>, f: impl Fn(&PgRow) -> Result<T, sqlx::Error>) -> Result<Vec<T>, sqlx::Error> {
    rows.iter().map(f).collect()
}

pub async fn vehicles(c: &mut PgConnection) -> Result<Vec<RmVehicle>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, seq::int4 AS seq, vin, name, make, model, model_year::int4 AS model_year FROM vehicles ORDER BY seq")
        .fetch_all(c)
        .await?;
    all(rows, |r| {
        Ok(RmVehicle {
            id: r.try_get("id")?,
            seq: r.try_get("seq")?,
            vin: r.try_get("vin")?,
            name: r.try_get("name")?,
            make: r.try_get("make")?,
            model: r.try_get("model")?,
            model_year: r.try_get("model_year")?,
        })
    })
}

/// Which rows a sync reads: ids above `cursor` (paging) that are new (`id > mirrored`) or
/// started since `since` (revisited), in id order.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub cursor: i64,
    pub mirrored: i64,
    pub since: DateTime<Utc>,
    pub limit: i64,
}

/// Drives in `w`.
pub async fn drives(c: &mut PgConnection, vehicle: &str, w: Window) -> Result<Vec<RmDrive>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT d.id::int8 AS id, d.started_at, d.ended_at, d.start_lat::float8 AS start_lat, d.start_lon::float8 AS start_lon, \
         d.end_lat::float8 AS end_lat, d.end_lon::float8 AS end_lon, d.distance_km::float8 AS distance_km, \
         d.start_mileage_m::float8 AS start_mileage_m, d.end_mileage_m::float8 AS end_mileage_m, \
         d.start_battery::float8 AS start_battery, d.end_battery::float8 AS end_battery, \
         d.battery_capacity_kwh::float8 AS battery_capacity_kwh, d.elevation_gain_m::float8 AS elevation_gain_m, \
         d.start_range_km::float8 AS start_range_km, d.end_range_km::float8 AS end_range_km, \
         d.start_place, d.start_address, d.end_place, d.end_address, d.avg_outside_temp_c::float8 AS avg_outside_temp_c, \
         (SELECT max(p.speed_kmh)::float8 FROM location_points p WHERE p.drive_id = d.id) AS max_speed_kmh \
         FROM drives d WHERE d.vehicle_id = $1 AND d.id > $2 AND (d.id > $3 OR d.started_at >= $4) ORDER BY d.id LIMIT $5",
    )
    .bind(vehicle)
    .bind(w.cursor)
    .bind(w.mirrored)
    .bind(w.since)
    .bind(w.limit)
    .fetch_all(c)
    .await?;
    all(rows, |r| {
        Ok(RmDrive {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            start_lat: r.try_get("start_lat")?,
            start_lon: r.try_get("start_lon")?,
            end_lat: r.try_get("end_lat")?,
            end_lon: r.try_get("end_lon")?,
            distance_km: r.try_get("distance_km")?,
            start_mileage_m: r.try_get("start_mileage_m")?,
            end_mileage_m: r.try_get("end_mileage_m")?,
            start_battery: r.try_get("start_battery")?,
            end_battery: r.try_get("end_battery")?,
            battery_capacity_kwh: r.try_get("battery_capacity_kwh")?,
            elevation_gain_m: r.try_get("elevation_gain_m")?,
            start_range_km: r.try_get("start_range_km")?,
            end_range_km: r.try_get("end_range_km")?,
            start_place: r.try_get("start_place")?,
            start_address: r.try_get("start_address")?,
            end_place: r.try_get("end_place")?,
            end_address: r.try_get("end_address")?,
            avg_outside_temp_c: r.try_get("avg_outside_temp_c")?,
            max_speed_kmh: r.try_get("max_speed_kmh")?,
        })
    })
}

/// GPS points at or after `from`, oldest first, at most `limit`.
pub async fn points(c: &mut PgConnection, vehicle: &str, from: DateTime<Utc>, limit: i64) -> Result<Vec<RmPoint>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT ts, lat::float8 AS lat, lon::float8 AS lon, speed_kmh::float8 AS speed_kmh, bearing::float8 AS bearing, \
         altitude::float8 AS altitude, drive_id::int8 AS drive_id FROM location_points \
         WHERE vehicle_id = $1 AND ts >= $2 ORDER BY ts LIMIT $3",
    )
    .bind(vehicle)
    .bind(from)
    .bind(limit)
    .fetch_all(c)
    .await?;
    all(rows, |r| {
        Ok(RmPoint {
            ts: r.try_get("ts")?,
            lat: r.try_get("lat")?,
            lon: r.try_get("lon")?,
            speed_kmh: r.try_get("speed_kmh")?,
            bearing: r.try_get("bearing")?,
            altitude: r.try_get("altitude")?,
            drive_id: r.try_get("drive_id")?,
        })
    })
}

/// Charging sessions in `w`.
pub async fn charges(c: &mut PgConnection, vehicle: &str, w: Window) -> Result<Vec<RmCharge>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id::int8 AS id, started_at, ended_at, charger_type, start_soc::float8 AS start_soc, end_soc::float8 AS end_soc, \
         energy_kwh::float8 AS energy_kwh, pack_kwh::float8 AS pack_kwh, range_added_km::float8 AS range_added_km, \
         avg_power_kw::float8 AS avg_power_kw, max_power_kw::float8 AS max_power_kw, cost::float8 AS cost, currency, \
         lat::float8 AS lat, lon::float8 AS lon, vendor, city, is_home_charger \
         FROM charging_sessions WHERE vehicle_id = $1 AND id > $2 AND (id > $3 OR started_at >= $4) ORDER BY id LIMIT $5",
    )
    .bind(vehicle)
    .bind(w.cursor)
    .bind(w.mirrored)
    .bind(w.since)
    .bind(w.limit)
    .fetch_all(c)
    .await?;
    all(rows, |r| {
        Ok(RmCharge {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            charger_type: r.try_get("charger_type")?,
            start_soc: r.try_get("start_soc")?,
            end_soc: r.try_get("end_soc")?,
            energy_kwh: r.try_get("energy_kwh")?,
            pack_kwh: r.try_get("pack_kwh")?,
            range_added_km: r.try_get("range_added_km")?,
            avg_power_kw: r.try_get("avg_power_kw")?,
            max_power_kw: r.try_get("max_power_kw")?,
            cost: r.try_get("cost")?,
            currency: r.try_get("currency")?,
            lat: r.try_get("lat")?,
            lon: r.try_get("lon")?,
            vendor: r.try_get("vendor")?,
            city: r.try_get("city")?,
            is_home_charger: r.try_get("is_home_charger")?,
        })
    })
}

pub async fn curve_points(c: &mut PgConnection, sessions: &[i64]) -> Result<Vec<RmCurvePoint>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT session_id::int8 AS session_id, source, ts, power_kw::float8 AS power_kw, soc::float8 AS soc \
         FROM charging_curve_points WHERE session_id = ANY($1) ORDER BY session_id, ts",
    )
    .bind(sessions)
    .fetch_all(c)
    .await?;
    all(rows, |r| {
        Ok(RmCurvePoint {
            session_id: r.try_get("session_id")?,
            source: r.try_get("source")?,
            ts: r.try_get("ts")?,
            power_kw: r.try_get("power_kw")?,
            soc: r.try_get("soc")?,
        })
    })
}

fn state_change(r: &PgRow) -> Result<RmStateChange, sqlx::Error> {
    Ok(RmStateChange { field: r.try_get("field")?, at: r.try_get("at")?, num: r.try_get("num")?, value: r.try_get("value")? })
}

fn names(fields: &[&str]) -> Vec<String> {
    fields.iter().map(|s| (*s).to_string()).collect()
}

/// Changes of `fields` at or after `from`, oldest first.
pub async fn state_changes(c: &mut PgConnection, seq: i32, fields: &[&str], from: DateTime<Utc>) -> Result<Vec<RmStateChange>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT f.name AS field, s.at, s.num::float8 AS num, s.value FROM state_changes s \
         JOIN state_fields f ON f.id = s.field_id \
         WHERE s.vehicle_seq = $1 AND f.name = ANY($2) AND s.at >= $3 ORDER BY s.at, f.name",
    )
    .bind(seq)
    .bind(names(fields))
    .bind(from)
    .fetch_all(c)
    .await?;
    all(rows, state_change)
}

/// Each field's last change before `before` (the values held when a window starts).
pub async fn state_before(c: &mut PgConnection, seq: i32, fields: &[&str], before: DateTime<Utc>) -> Result<Vec<RmStateChange>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (f.name) f.name AS field, s.at, s.num::float8 AS num, s.value FROM state_changes s \
         JOIN state_fields f ON f.id = s.field_id \
         WHERE s.vehicle_seq = $1 AND f.name = ANY($2) AND s.at < $3 ORDER BY f.name, s.at DESC",
    )
    .bind(seq)
    .bind(names(fields))
    .bind(before)
    .fetch_all(c)
    .await?;
    all(rows, state_change)
}
