//! Writes the mirrored data into TeslaMate's table layout (Aperture's own database) and the
//! `aperture.mirror_*` bookkeeping.
//!
//! TeslaMate's ids are kept (drives, charging processes, positions = drive detail ids,
//! charges = charge detail ids, cars, updates). A charging process needs a `position_id`;
//! TeslaMateApi does not expose it, so the mirror writes one position per charge with the
//! negative charge id (never collides with TeslaMate's positive ids). Addresses are
//! Aperture's own rows, one per distinct address string.
//!
//! Upserts never touch `cost`, `geofence_id` or `start/end_geofence_id` of an existing row:
//! those are Aperture's to set (geofences, tariffs, Tesla bills).

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder, Row};

use super::convert::{self, ApiCar, ApiCharge, ApiDrive, ApiSettings, ApiUpdate, non_empty, utc, utc_opt};

/// The mirror's schema (TeslaMate's layout + `aperture.mirror_*`).
pub const SCHEMA_SQL: &str = include_str!("schema.sql");
/// A detail TeslaMateApi keeps failing on is given up after this many attempts.
pub const MAX_DETAIL_ATTEMPTS: i32 = 3;
/// Rows per multi-row INSERT (positions have 26 columns: well under Postgres' 65535 binds).
const CHUNK: usize = 1000;

// ------------------------------------------------------------------ startup

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prepared {
    /// Empty database: TeslaMate's layout and the mirror tables were created.
    Created,
    /// Already an Aperture mirror: nothing to do.
    Existing,
}

/// Startup safety (docs/API.md "Data source: TeslaMateApi mirror"):
/// * an Aperture mirror (`aperture.mirror_meta` row) → no-op;
/// * TeslaMate's `schema_migrations` without that row → refuse (a real TeslaMate database);
/// * otherwise (empty) → create everything in one transaction.
pub async fn prepare_database(pool: &PgPool, tmapi_host: &str) -> anyhow::Result<Prepared> {
    let mut tx = pool.begin().await?;
    // Two Aperture processes starting at once must not both create the schema.
    sqlx::query("SELECT pg_advisory_xact_lock(74612026)").execute(&mut *tx).await?;
    let (migrations, meta_table): (bool, bool) = sqlx::query_as(
        "SELECT to_regclass('public.schema_migrations') IS NOT NULL, to_regclass('aperture.mirror_meta') IS NOT NULL",
    )
    .fetch_one(&mut *tx)
    .await?;
    let meta_row = if meta_table {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM aperture.mirror_meta WHERE id = 1").fetch_one(&mut *tx).await? > 0
    } else {
        false
    };
    if meta_row {
        super::geofences::ensure_schema(&mut tx).await?;
        tx.commit().await?;
        return Ok(Prepared::Existing);
    }
    if migrations {
        anyhow::bail!(
            "APERTURE_SOURCE=teslamateapi: this database has TeslaMate's schema_migrations but is not an Aperture mirror \
             (no aperture.mirror_meta row). Refusing to write a mirror into what looks like a real TeslaMate database. \
             Point DATABASE_* at Aperture's own, empty database (the bundled aperture-db service), or use \
             APERTURE_SOURCE=teslamate to read this TeslaMate database directly."
        );
    }
    sqlx::raw_sql(sqlx::AssertSqlSafe(SCHEMA_SQL)).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO aperture.mirror_meta (id, tmapi_host) VALUES (1, $1)").bind(tmapi_host).execute(&mut *tx).await?;
    super::geofences::ensure_schema(&mut tx).await?;
    tx.commit().await?;
    Ok(Prepared::Created)
}

/// The TeslaMateApi host recorded in `aperture.mirror_meta` (`None`: not a mirror yet).
pub async fn mirror_host(pool: &PgPool) -> Result<Option<String>, sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('aperture.mirror_meta') IS NOT NULL").fetch_one(pool).await?;
    if !exists {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT tmapi_host FROM aperture.mirror_meta WHERE id = 1").fetch_optional(pool).await
}

/// No mirrored car, drive or charge yet (a different instance can be selected freely).
pub async fn is_empty(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM cars) AND NOT EXISTS (SELECT 1 FROM drives) \
           AND NOT EXISTS (SELECT 1 FROM charging_processes)",
    )
    .fetch_one(pool)
    .await
}

/// The mirrored TeslaMate tables emptied by a switch to another instance (`reset: true`).
/// `geofences` (Aperture-only in mirror mode) and everything else in schema `aperture` stay.
pub const RESET_TABLES: &[&str] =
    &["charges", "positions", "charging_processes", "drives", "states", "updates", "addresses", "cars", "car_settings", "settings"];

/// Switches the mirror to `tmapi_host`. With `reset`, first empties [`RESET_TABLES`] and the
/// sync bookkeeping (`aperture.mirror_sync`, `aperture.mirror_details`), in one transaction.
/// Only ever called on a database [`prepare_database`] accepted as an Aperture mirror.
pub async fn switch_host(pool: &PgPool, tmapi_host: &str, reset: bool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let marker: Option<String> = sqlx::query_scalar("SELECT tmapi_host FROM aperture.mirror_meta WHERE id = 1 FOR UPDATE")
        .fetch_optional(&mut *tx)
        .await?;
    if marker.is_none() {
        // Not a mirror: never truncate anything here.
        return Err(sqlx::Error::RowNotFound);
    }
    if reset {
        let tables = RESET_TABLES.iter().map(|t| format!("public.{t}")).collect::<Vec<_>>().join(", ");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "TRUNCATE {tables}, aperture.mirror_sync, aperture.mirror_details RESTART IDENTITY"
        )))
        .execute(&mut *tx)
        .await?;
        // Another instance: its geofences are not this one's (they stay, as Aperture-only).
        super::geofences::forget_instance(&mut tx).await?;
    }
    sqlx::query("UPDATE aperture.mirror_meta SET tmapi_host = $1 WHERE id = 1").bind(tmapi_host).execute(&mut *tx).await?;
    tx.commit().await
}

// ------------------------------------------------------------------ settings, cars

pub async fn upsert_settings(pool: &PgPool, s: &ApiSettings) -> Result<(), sqlx::Error> {
    let id = if s.setting_id > 0 { s.setting_id } else { 1 };
    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT INTO settings (id, inserted_at, updated_at, unit_of_length, unit_of_temperature, preferred_range, language) \
         VALUES ($1, $2, $3, $4::unit_of_length, $5::unit_of_temperature, $6::preferred_range, $7) \
         ON CONFLICT (id) DO UPDATE SET updated_at = EXCLUDED.updated_at, unit_of_length = EXCLUDED.unit_of_length, \
           unit_of_temperature = EXCLUDED.unit_of_temperature, preferred_range = EXCLUDED.preferred_range, language = EXCLUDED.language",
    )
    .bind(id)
    .bind(utc_opt(s.account_info.inserted_at.as_deref()).unwrap_or(now))
    .bind(utc_opt(s.account_info.updated_at.as_deref()).unwrap_or(now))
    .bind(s.length())
    .bind(s.temperature())
    .bind(s.preferred_range())
    .bind(s.language())
    .execute(pool)
    .await?;
    Ok(())
}

fn opt_str(s: &str) -> Option<&str> {
    non_empty(s)
}

/// `cars` (+ its `car_settings` row, id = car id). Returns false for an unusable row.
pub async fn upsert_car(pool: &PgPool, c: &ApiCar) -> Result<bool, sqlx::Error> {
    if c.car_id <= 0 || c.car_id > i64::from(i16::MAX) {
        return Ok(false);
    }
    let d = &c.car_details;
    let s = c.car_settings.clone().unwrap_or_default();
    let now = Utc::now().naive_utc();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO car_settings (id, suspend_min, suspend_after_idle_min, req_not_unlocked, free_supercharging, use_streaming_api) \
         VALUES ($1, COALESCE($2, 21), COALESCE($3, 15), COALESCE($4, false), COALESCE($5, false), COALESCE($6, true)) \
         ON CONFLICT (id) DO UPDATE SET suspend_min = EXCLUDED.suspend_min, suspend_after_idle_min = EXCLUDED.suspend_after_idle_min, \
           req_not_unlocked = EXCLUDED.req_not_unlocked, free_supercharging = EXCLUDED.free_supercharging, \
           use_streaming_api = EXCLUDED.use_streaming_api",
    )
    .bind(c.car_id)
    .bind(s.suspend_min)
    .bind(s.suspend_after_idle_min)
    .bind(s.req_not_unlocked)
    .bind(s.free_supercharging)
    .bind(s.use_streaming_api)
    .execute(&mut *tx)
    .await?;
    // eid/vid/vin are NOT NULL UNIQUE in TeslaMate; fall back to per-car placeholders.
    let vin = opt_str(&d.vin).map(str::to_string).unwrap_or_else(|| format!("unknown-{}", c.car_id));
    sqlx::query(
        "INSERT INTO cars (id, eid, vid, vin, name, model, trim_badging, efficiency, exterior_color, spoiler_type, wheel_type, \
           settings_id, inserted_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $1, $12, $13) \
         ON CONFLICT (id) DO UPDATE SET eid = EXCLUDED.eid, vid = EXCLUDED.vid, vin = EXCLUDED.vin, name = EXCLUDED.name, \
           model = EXCLUDED.model, trim_badging = EXCLUDED.trim_badging, efficiency = EXCLUDED.efficiency, \
           exterior_color = EXCLUDED.exterior_color, spoiler_type = EXCLUDED.spoiler_type, wheel_type = EXCLUDED.wheel_type, \
           updated_at = EXCLUDED.updated_at",
    )
    .bind(c.car_id)
    .bind(if d.eid != 0 { d.eid } else { -c.car_id })
    .bind(if d.vid != 0 { d.vid } else { -c.car_id })
    .bind(vin)
    .bind(opt_str(&c.name))
    .bind(opt_str(&d.model))
    .bind(opt_str(&d.trim_badging))
    .bind(d.efficiency)
    .bind(c.car_exterior.exterior_color.as_deref().and_then(non_empty))
    .bind(c.car_exterior.spoiler_type.as_deref().and_then(non_empty))
    .bind(c.car_exterior.wheel_type.as_deref().and_then(non_empty))
    .bind(utc_opt(c.teslamate_details.inserted_at.as_deref()).unwrap_or(now))
    .bind(utc_opt(c.teslamate_details.updated_at.as_deref()).unwrap_or(now))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn car_ids(pool: &PgPool) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT id::int8 FROM cars ORDER BY id").fetch_all(pool).await
}

// ------------------------------------------------------------------ addresses

/// The `addresses` row for an address string (`display_name`), created once per string.
async fn address_id(conn: &mut PgConnection, s: &str) -> Result<Option<i32>, sqlx::Error> {
    let Some(s) = non_empty(s) else { return Ok(None) };
    let s: String = s.chars().take(512).collect();
    if let Some(id) = sqlx::query_scalar::<_, i32>("SELECT id FROM addresses WHERE display_name = $1 ORDER BY id LIMIT 1")
        .bind(&s)
        .fetch_optional(&mut *conn)
        .await?
    {
        return Ok(Some(id));
    }
    let now = Utc::now().naive_utc();
    sqlx::query_scalar("INSERT INTO addresses (display_name, inserted_at, updated_at) VALUES ($1, $2, $2) RETURNING id")
        .bind(&s)
        .bind(now)
        .fetch_one(&mut *conn)
        .await
        .map(Some)
}

// ------------------------------------------------------------------ drives

/// A finished drive from the list (already metric). Upsert by TeslaMate's id; registers
/// its detail as pending.
pub async fn upsert_drive(pool: &PgPool, car_id: i64, d: &ApiDrive) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    write_drive(&mut tx, car_id, d).await?;
    sqlx::query("INSERT INTO aperture.mirror_details (kind, id, car_id) VALUES ('drive', $1, $2) ON CONFLICT DO NOTHING")
        .bind(d.drive_id)
        .bind(car_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

async fn write_drive(conn: &mut PgConnection, car_id: i64, d: &ApiDrive) -> Result<(), sqlx::Error> {
    let start_addr = address_id(conn, &d.start_address).await?;
    let end_addr = address_id(conn, &d.end_address).await?;
    let o = &d.odometer_details;
    let distance = o.odometer_distance.or(match (o.odometer_start, o.odometer_end) {
        (Some(s), Some(e)) => Some(e - s),
        _ => None,
    });
    sqlx::query(
        "INSERT INTO drives (id, car_id, start_date, end_date, start_km, end_km, distance, duration_min, speed_max, \
           power_max, power_min, start_ideal_range_km, end_ideal_range_km, start_rated_range_km, end_rated_range_km, \
           outside_temp_avg, inside_temp_avg, start_address_id, end_address_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19) \
         ON CONFLICT (id) DO UPDATE SET car_id = EXCLUDED.car_id, start_date = EXCLUDED.start_date, end_date = EXCLUDED.end_date, \
           start_km = EXCLUDED.start_km, end_km = EXCLUDED.end_km, distance = EXCLUDED.distance, \
           duration_min = EXCLUDED.duration_min, speed_max = EXCLUDED.speed_max, power_max = EXCLUDED.power_max, \
           power_min = EXCLUDED.power_min, start_ideal_range_km = EXCLUDED.start_ideal_range_km, \
           end_ideal_range_km = EXCLUDED.end_ideal_range_km, start_rated_range_km = EXCLUDED.start_rated_range_km, \
           end_rated_range_km = EXCLUDED.end_rated_range_km, outside_temp_avg = EXCLUDED.outside_temp_avg, \
           inside_temp_avg = EXCLUDED.inside_temp_avg, start_address_id = EXCLUDED.start_address_id, \
           end_address_id = EXCLUDED.end_address_id",
    )
    .bind(d.drive_id)
    .bind(car_id)
    .bind(utc(&d.start_date))
    .bind(utc_opt(d.end_date.as_deref()))
    .bind(o.odometer_start)
    .bind(o.odometer_end)
    .bind(distance)
    .bind(d.duration_min.map(|m| m.round()))
    .bind(d.speed_max.map(|v| v.round()))
    .bind(d.power_max.map(|v| v.round()))
    .bind(d.power_min.map(|v| v.round()))
    .bind(d.range_ideal.start_range)
    .bind(d.range_ideal.end_range)
    .bind(d.range_rated.start_range)
    .bind(d.range_rated.end_range)
    .bind(d.outside_temp_avg)
    .bind(d.inside_temp_avg)
    .bind(start_addr)
    .bind(end_addr)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A drive's detail (already metric): its positions (ids kept), start/end position and
/// elevation gain. Returns the number of positions.
pub async fn save_drive_detail(pool: &PgPool, car_id: i64, d: &ApiDrive) -> Result<usize, sqlx::Error> {
    let mut points: Vec<&convert::ApiPosition> = d.drive_details.iter().flatten().filter(|p| p.usable()).collect();
    points.sort_by_key(|p| (utc(&p.date), p.detail_id));
    let mut tx = pool.begin().await?;
    write_drive(&mut tx, car_id, d).await?;
    for chunk in points.chunks(CHUNK) {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO positions (id, car_id, drive_id, date, latitude, longitude, speed, power, odometer, battery_level, \
               usable_battery_level, elevation, inside_temp, outside_temp, is_climate_on, fan_status, driver_temp_setting, \
               passenger_temp_setting, is_rear_defroster_on, is_front_defroster_on, est_battery_range_km, \
               ideal_battery_range_km, rated_battery_range_km, battery_heater, battery_heater_on, battery_heater_no_power) ",
        );
        qb.push_values(chunk, |mut b, p| {
            let c = &p.climate_info;
            let bi = &p.battery_info;
            b.push_bind(p.detail_id)
                .push_bind(car_id)
                .push_bind(d.drive_id)
                .push_bind(utc(&p.date))
                .push_bind(p.latitude)
                .push_bind(p.longitude)
                .push_bind(p.speed.map(f64::round))
                .push_bind(p.power.map(f64::round))
                .push_bind(p.odometer)
                .push_bind(p.battery_level.map(f64::round))
                .push_bind(p.usable_battery_level.map(f64::round))
                .push_bind(p.elevation.map(f64::round))
                .push_bind(c.inside_temp)
                .push_bind(c.outside_temp)
                .push_bind(c.is_climate_on)
                .push_bind(c.fan_status)
                .push_bind(c.driver_temp_setting)
                .push_bind(c.passenger_temp_setting)
                .push_bind(c.is_rear_defroster_on)
                .push_bind(c.is_front_defroster_on)
                .push_bind(bi.est_battery_range)
                .push_bind(bi.ideal_battery_range)
                .push_bind(bi.rated_battery_range)
                .push_bind(bi.battery_heater)
                .push_bind(bi.battery_heater_on)
                .push_bind(bi.battery_heater_no_power);
        });
        qb.push(" ON CONFLICT (id) DO NOTHING");
        qb.build().execute(&mut *tx).await?;
    }
    let (ascent, descent) = convert::ascent_descent(points.iter().map(|p| p.elevation));
    sqlx::query(
        "UPDATE drives SET start_position_id = $2, end_position_id = $3, \
           ascent = COALESCE($4, ascent), descent = COALESCE($5, descent) WHERE id = $1",
    )
    .bind(d.drive_id)
    .bind(points.first().map(|p| p.detail_id))
    .bind(points.last().map(|p| p.detail_id))
    .bind(ascent)
    .bind(descent)
    .execute(&mut *tx)
    .await?;
    detail_done(&mut tx, "drive", d.drive_id, car_id, points.len()).await?;
    tx.commit().await?;
    Ok(points.len())
}

// ------------------------------------------------------------------ charges

/// A finished charging session from the list (already metric). Returns false when it has
/// no coordinates (TeslaMate requires a position).
pub async fn upsert_charge(pool: &PgPool, car_id: i64, c: &ApiCharge) -> Result<bool, sqlx::Error> {
    let (Some(lat), Some(lon)) = (c.latitude, c.longitude) else { return Ok(false) };
    let start = utc(&c.start_date);
    let mut tx = pool.begin().await?;
    // The session's position (TeslaMateApi does not expose TeslaMate's): id = -charge id.
    sqlx::query(
        "INSERT INTO positions (id, car_id, date, latitude, longitude, odometer, battery_level) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (id) DO UPDATE SET date = EXCLUDED.date, latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude, \
           odometer = EXCLUDED.odometer, battery_level = EXCLUDED.battery_level",
    )
    .bind(-c.charge_id)
    .bind(car_id)
    .bind(start)
    .bind(lat)
    .bind(lon)
    .bind(c.odometer)
    .bind(c.battery_details.start_battery_level.map(f64::round))
    .execute(&mut *tx)
    .await?;
    let addr = address_id(&mut tx, &c.address).await?;
    sqlx::query(
        "INSERT INTO charging_processes (id, car_id, start_date, end_date, charge_energy_added, charge_energy_used, \
           start_battery_level, end_battery_level, start_ideal_range_km, end_ideal_range_km, start_rated_range_km, \
           end_rated_range_km, duration_min, outside_temp_avg, position_id, address_id, cost) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17) \
         ON CONFLICT (id) DO UPDATE SET car_id = EXCLUDED.car_id, start_date = EXCLUDED.start_date, end_date = EXCLUDED.end_date, \
           charge_energy_added = EXCLUDED.charge_energy_added, charge_energy_used = EXCLUDED.charge_energy_used, \
           start_battery_level = EXCLUDED.start_battery_level, end_battery_level = EXCLUDED.end_battery_level, \
           start_ideal_range_km = EXCLUDED.start_ideal_range_km, end_ideal_range_km = EXCLUDED.end_ideal_range_km, \
           start_rated_range_km = EXCLUDED.start_rated_range_km, end_rated_range_km = EXCLUDED.end_rated_range_km, \
           duration_min = EXCLUDED.duration_min, outside_temp_avg = EXCLUDED.outside_temp_avg, \
           position_id = EXCLUDED.position_id, address_id = EXCLUDED.address_id",
    )
    .bind(c.charge_id)
    .bind(car_id)
    .bind(start)
    .bind(utc_opt(c.end_date.as_deref()))
    .bind(c.charge_energy_added)
    .bind(c.charge_energy_used)
    .bind(c.battery_details.start_battery_level.map(f64::round))
    .bind(c.battery_details.end_battery_level.map(f64::round))
    .bind(c.range_ideal.start_range)
    .bind(c.range_ideal.end_range)
    .bind(c.range_rated.start_range)
    .bind(c.range_rated.end_range)
    .bind(c.duration_min.map(f64::round))
    .bind(c.outside_temp_avg)
    .bind(-c.charge_id)
    .bind(addr)
    .bind(c.cost_or_null())
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO aperture.mirror_details (kind, id, car_id) VALUES ('charge', $1, $2) ON CONFLICT DO NOTHING")
        .bind(c.charge_id)
        .bind(car_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// A charging session's curve (`charges` rows, ids kept). Returns the number of rows.
pub async fn save_charge_detail(pool: &PgPool, car_id: i64, c: &ApiCharge) -> Result<usize, sqlx::Error> {
    let points: Vec<&convert::ApiChargePoint> = c.charge_details.iter().flatten().filter(|p| p.usable()).collect();
    let mut tx = pool.begin().await?;
    for chunk in points.chunks(CHUNK) {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO charges (id, charging_process_id, date, battery_level, usable_battery_level, charge_energy_added, \
               charger_actual_current, charger_phases, charger_pilot_current, charger_power, charger_voltage, \
               fast_charger_present, conn_charge_cable, fast_charger_brand, fast_charger_type, ideal_battery_range_km, \
               rated_battery_range_km, not_enough_power_to_heat, outside_temp, battery_heater, battery_heater_on, \
               battery_heater_no_power) ",
        );
        qb.push_values(chunk, |mut b, p| {
            let cd = &p.charger_details;
            let bi = &p.battery_info;
            let fc = &p.fast_charger_info;
            let s = |v: &Option<String>| v.as_deref().and_then(non_empty).map(|x| x.chars().take(255).collect::<String>());
            b.push_bind(p.detail_id)
                .push_bind(c.charge_id)
                .push_bind(utc(&p.date))
                .push_bind(p.battery_level.map(f64::round))
                .push_bind(p.usable_battery_level.map(f64::round))
                .push_bind(p.charge_energy_added.unwrap_or(0.0))
                .push_bind(cd.charger_actual_current.map(f64::round))
                .push_bind(p.phases().map(f64::round))
                .push_bind(cd.charger_pilot_current.map(f64::round))
                .push_bind(cd.charger_power.unwrap_or(0.0).round())
                .push_bind(cd.charger_voltage.map(f64::round))
                .push_bind(fc.fast_charger_present)
                .push_bind(s(&p.conn_charge_cable))
                .push_bind(s(&fc.fast_charger_brand))
                .push_bind(s(&fc.fast_charger_type))
                .push_bind(bi.ideal_battery_range.or(bi.rated_battery_range).unwrap_or(0.0))
                .push_bind(bi.rated_battery_range)
                .push_bind(p.not_enough_power_to_heat)
                .push_bind(p.outside_temp)
                .push_bind(bi.battery_heater)
                .push_bind(bi.battery_heater_on)
                .push_bind(bi.battery_heater_no_power);
        });
        qb.push(" ON CONFLICT (id) DO NOTHING");
        qb.build().execute(&mut *tx).await?;
    }
    detail_done(&mut tx, "charge", c.charge_id, car_id, points.len()).await?;
    tx.commit().await?;
    Ok(points.len())
}

// ------------------------------------------------------------------ updates

pub async fn upsert_update(pool: &PgPool, car_id: i64, u: &ApiUpdate) -> Result<bool, sqlx::Error> {
    let Some(start) = utc(&u.start_date) else { return Ok(false) };
    if u.update_id <= 0 {
        return Ok(false);
    }
    // TeslaMate's check: end_date >= start_date.
    let end = utc_opt(u.end_date.as_deref()).filter(|e| *e >= start);
    sqlx::query(
        "INSERT INTO updates (id, car_id, start_date, end_date, version) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (id) DO UPDATE SET car_id = EXCLUDED.car_id, start_date = EXCLUDED.start_date, \
           end_date = EXCLUDED.end_date, version = EXCLUDED.version",
    )
    .bind(u.update_id)
    .bind(car_id)
    .bind(start)
    .bind(end)
    .bind(u.version.as_deref().and_then(non_empty).map(|v| v.chars().take(255).collect::<String>()))
    .execute(pool)
    .await?;
    Ok(true)
}

// ------------------------------------------------------------------ bookkeeping

async fn detail_done(conn: &mut PgConnection, kind: &str, id: i64, car_id: i64, points: usize) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.mirror_details (kind, id, car_id, fetched_at, points, attempts) VALUES ($1, $2, $3, now(), $4, 1) \
         ON CONFLICT (kind, id) DO UPDATE SET fetched_at = now(), points = EXCLUDED.points, \
           attempts = aperture.mirror_details.attempts + 1, last_error = NULL",
    )
    .bind(kind)
    .bind(id)
    .bind(car_id)
    .bind(i32::try_from(points).unwrap_or(i32::MAX))
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn detail_failed(pool: &PgPool, kind: &str, id: i64, error: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE aperture.mirror_details SET attempts = attempts + 1, last_error = $3 WHERE kind = $1 AND id = $2")
        .bind(kind)
        .bind(id)
        .bind(error.chars().take(200).collect::<String>())
        .execute(pool)
        .await?;
    Ok(())
}

/// Details still to fetch, newest first: `(kind, car_id, id)`.
pub async fn pending_details(pool: &PgPool, limit: i64) -> Result<Vec<(String, i64, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT kind, car_id, id FROM aperture.mirror_details WHERE fetched_at IS NULL AND attempts < $1 \
         ORDER BY id DESC, kind LIMIT $2",
    )
    .bind(MAX_DETAIL_ATTEMPTS)
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn synced_through(pool: &PgPool, car_id: i64, kind: &str) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "SELECT synced_through FROM aperture.mirror_sync WHERE car_id = $1 AND kind = $2",
    )
    .bind(car_id)
    .bind(kind)
    .fetch_optional(pool)
    .await?
    .flatten())
}

/// Records a completed list pass (`through` = newest start date seen; never moves back).
pub async fn set_synced_through(pool: &PgPool, car_id: i64, kind: &str, through: Option<DateTime<Utc>>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.mirror_sync (car_id, kind, synced_through, updated_at) VALUES ($1, $2, $3, now()) \
         ON CONFLICT (car_id, kind) DO UPDATE SET updated_at = now(), \
           synced_through = GREATEST(aperture.mirror_sync.synced_through, EXCLUDED.synced_through)",
    )
    .bind(car_id)
    .bind(kind)
    .bind(through)
    .execute(pool)
    .await?;
    Ok(())
}

/// `MirrorStatus.counts` in docs/API.md.
#[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
pub struct MirrorCounts {
    pub cars: i64,
    pub drives: i64,
    pub drives_with_path: i64,
    pub charges: i64,
    pub charges_with_curve: i64,
    pub updates: i64,
}

/// Counts and whether the backfill is complete (every car's lists fetched once, no detail pending).
pub async fn counts(pool: &PgPool) -> Result<(MirrorCounts, bool), sqlx::Error> {
    let r = sqlx::query(
        "SELECT (SELECT count(*) FROM cars) AS cars, (SELECT count(*) FROM drives) AS drives, \
           (SELECT count(*) FROM aperture.mirror_details WHERE kind = 'drive' AND points > 0) AS drives_with_path, \
           (SELECT count(*) FROM charging_processes) AS charges, \
           (SELECT count(*) FROM aperture.mirror_details WHERE kind = 'charge' AND points > 0) AS charges_with_curve, \
           (SELECT count(*) FROM updates) AS updates, \
           (SELECT count(*) FROM aperture.mirror_details WHERE fetched_at IS NULL AND attempts < $1) AS pending, \
           (SELECT count(*) FROM cars c WHERE NOT EXISTS (SELECT 1 FROM aperture.mirror_sync s \
              WHERE s.car_id = c.id AND s.kind = 'drives') OR NOT EXISTS (SELECT 1 FROM aperture.mirror_sync s \
              WHERE s.car_id = c.id AND s.kind = 'charges')) AS unsynced",
    )
    .bind(MAX_DETAIL_ATTEMPTS)
    .fetch_one(pool)
    .await?;
    let c = MirrorCounts {
        cars: r.try_get("cars")?,
        drives: r.try_get("drives")?,
        drives_with_path: r.try_get("drives_with_path")?,
        charges: r.try_get("charges")?,
        charges_with_curve: r.try_get("charges_with_curve")?,
        updates: r.try_get("updates")?,
    };
    let pending: i64 = r.try_get("pending")?;
    let unsynced: i64 = r.try_get("unsynced")?;
    let complete = c.cars > 0 && pending == 0 && unsynced == 0;
    Ok((c, complete))
}

// ------------------------------------------------------------------ states (live poller)

/// Appends to `states` when the car's `states_status` changes (closing the open row).
pub async fn record_state(pool: &PgPool, car_id: i64, status: &str, since: Option<NaiveDateTime>) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let open: Option<(i32, String, NaiveDateTime)> = sqlx::query_as(
        "SELECT id, state::text, start_date FROM states WHERE car_id = $1 AND end_date IS NULL FOR UPDATE",
    )
    .bind(car_id)
    .fetch_optional(&mut *tx)
    .await?;
    if open.as_ref().is_some_and(|(_, s, _)| s == status) {
        tx.rollback().await?;
        return Ok(false);
    }
    let now = Utc::now().naive_utc();
    let mut start = since.filter(|s| *s <= now).unwrap_or(now);
    if let Some((id, _, prev_start)) = open {
        start = start.max(prev_start);
        sqlx::query("UPDATE states SET end_date = $2 WHERE id = $1").bind(id).bind(start).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO states (state, start_date, car_id) VALUES ($1::states_status, $2, $3)")
        .bind(status)
        .bind(start)
        .bind(car_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
