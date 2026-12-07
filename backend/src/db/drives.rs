//! Drives: list, detail (with downsampled path) and statistics.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Postgres, QueryBuilder, Row, postgres::PgRow};

use super::{Page, Place, RangeKind, decode_cursor, encode_cursor, place_cols, read_place, round};
use crate::{geo::downsample, time::Ts};

pub const MAX_PATH_POINTS: usize = 2000;

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct DriveSummary {
    pub id: i64,
    pub car_id: i64,
    pub start_date: Ts,
    pub end_date: Option<Ts>,
    pub duration_min: Option<f64>,
    pub start: Place,
    pub end: Place,
    pub distance_km: Option<f64>,
    pub speed_max: Option<f64>,
    pub power_max: Option<f64>,
    pub power_min: Option<f64>,
    pub start_battery_level: Option<f64>,
    pub end_battery_level: Option<f64>,
    pub start_range_km: Option<f64>,
    pub end_range_km: Option<f64>,
    pub energy_kwh: Option<f64>,
    pub efficiency_wh_km: Option<f64>,
    pub outside_temp_avg: Option<f64>,
    pub inside_temp_avg: Option<f64>,
    pub ascent: Option<f64>,
    pub descent: Option<f64>,
}

/// `[lat, lon, unix_ms, speed_kmh, power_kw, elevation_m, battery_level]`
pub type PathPoint = (f64, f64, i64, Option<f64>, Option<f64>, Option<f64>, Option<f64>);

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct DriveDetail {
    #[serde(flatten)]
    pub summary: DriveSummary,
    /// Path points (see `PathPoint` in docs/API.md)
    #[schema(value_type = Vec<Vec<Option<f64>>>)]
    pub path: Vec<PathPoint>,
}

#[derive(Default, Debug, Clone)]
pub struct DriveFilter {
    pub car_id: Option<i64>,
    /// Several cars at once (garage); combines with `car_id`.
    pub car_ids: Option<Vec<i64>>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub geofence_id: Option<i64>,
    pub drive_id: Option<i64>,
}

fn select_sql(rk: RangeKind) -> String {
    let r = rk.col();
    format!(
        "SELECT d.id::int8 AS id, d.car_id::int8 AS car_id, d.start_date, d.end_date, \
         d.duration_min::float8 AS duration_min, \
         {start}, {end}, \
         d.distance::float8 AS distance_km, d.speed_max::float8 AS speed_max, \
         d.power_max::float8 AS power_max, d.power_min::float8 AS power_min, \
         sp.battery_level::float8 AS start_battery_level, ep.battery_level::float8 AS end_battery_level, \
         d.start_{r}_range_km::float8 AS start_range_km, d.end_{r}_range_km::float8 AS end_range_km, \
         d.outside_temp_avg::float8 AS outside_temp_avg, d.inside_temp_avg::float8 AS inside_temp_avg, \
         d.ascent::float8 AS ascent, d.descent::float8 AS descent \
         FROM drives d \
         LEFT JOIN addresses sa ON sa.id = d.start_address_id \
         LEFT JOIN addresses ea ON ea.id = d.end_address_id \
         LEFT JOIN geofences sg ON sg.id = d.start_geofence_id \
         LEFT JOIN geofences eg ON eg.id = d.end_geofence_id \
         LEFT JOIN positions sp ON sp.id = d.start_position_id \
         LEFT JOIN positions ep ON ep.id = d.end_position_id \
         WHERE true",
        start = place_cols("sa", "sg", "sp", "s_"),
        end = place_cols("ea", "eg", "ep", "e_"),
    )
}

fn push_filter(qb: &mut QueryBuilder<Postgres>, f: &DriveFilter) {
    if let Some(id) = f.car_id {
        qb.push(" AND d.car_id = ").push_bind(id);
    }
    if let Some(ids) = &f.car_ids {
        qb.push(" AND d.car_id = ANY(").push_bind(ids.clone()).push(")");
    }
    if let Some(id) = f.drive_id {
        qb.push(" AND d.id = ").push_bind(id);
    }
    if let Some(t) = f.from {
        qb.push(" AND d.start_date >= ").push_bind(t.naive_utc());
    }
    if let Some(t) = f.to {
        qb.push(" AND d.start_date < ").push_bind(t.naive_utc());
    }
    if let Some(g) = f.geofence_id {
        qb.push(" AND (d.start_geofence_id = ").push_bind(g).push(" OR d.end_geofence_id = ").push_bind(g).push(")");
    }
}

pub fn energy_kwh(start_range: Option<f64>, end_range: Option<f64>, efficiency: Option<f64>) -> Option<f64> {
    match (start_range, end_range, efficiency) {
        (Some(s), Some(e), Some(eff)) => Some(round((s - e) * eff, 3)),
        _ => None,
    }
}

pub fn efficiency_wh_km(energy_kwh: Option<f64>, distance_km: Option<f64>) -> Option<f64> {
    match (energy_kwh, distance_km) {
        (Some(e), Some(d)) if d > 0.1 => Some(round(e * 1000.0 / d, 1)),
        _ => None,
    }
}

fn read(row: &PgRow) -> Result<(DriveSummary, NaiveDateTime), sqlx::Error> {
    let start: NaiveDateTime = row.try_get("start_date")?;
    let start_range: Option<f64> = row.try_get("start_range_km")?;
    let end_range: Option<f64> = row.try_get("end_range_km")?;
    let distance: Option<f64> = row.try_get("distance_km")?;
    // Filled by `fill_energy` once the car's kWh/km is known.
    let energy: Option<f64> = None;
    Ok((
        DriveSummary {
            id: row.try_get("id")?,
            car_id: row.try_get("car_id")?,
            start_date: Ts::from_naive(start),
            end_date: crate::time::opt(row.try_get("end_date")?),
            duration_min: row.try_get("duration_min")?,
            start: read_place(row, "s_")?,
            end: read_place(row, "e_")?,
            distance_km: distance.map(|d| round(d, 3)),
            speed_max: row.try_get("speed_max")?,
            power_max: row.try_get("power_max")?,
            power_min: row.try_get("power_min")?,
            start_battery_level: row.try_get("start_battery_level")?,
            end_battery_level: row.try_get("end_battery_level")?,
            start_range_km: start_range,
            end_range_km: end_range,
            energy_kwh: energy,
            efficiency_wh_km: efficiency_wh_km(energy, distance),
            outside_temp_avg: row.try_get("outside_temp_avg")?,
            inside_temp_avg: row.try_get("inside_temp_avg")?,
            ascent: row.try_get("ascent")?,
            descent: row.try_get("descent")?,
        },
        start,
    ))
}

pub async fn list(
    pool: &PgPool,
    rk: RangeKind,
    f: &DriveFilter,
    limit: i64,
    cursor: Option<&str>,
) -> Result<Page<DriveSummary>, sqlx::Error> {
    let mut qb = QueryBuilder::new(select_sql(rk));
    push_filter(&mut qb, f);
    if let Some((ts, id)) = cursor.and_then(decode_cursor) {
        qb.push(" AND (d.start_date, d.id) < (").push_bind(ts).push(", ").push_bind(id).push(")");
    }
    qb.push(" ORDER BY d.start_date DESC, d.id DESC LIMIT ").push_bind(limit + 1);
    let rows = qb.build().fetch_all(pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    let mut last = None;
    for row in rows.iter().take(limit as usize) {
        let (d, start) = read(row)?;
        last = Some(encode_cursor(start, d.id));
        items.push(d);
    }
    fill_energy(pool, &mut items).await?;
    let next_cursor = if rows.len() as i64 > limit { last } else { None };
    Ok(Page { items, next_cursor })
}

pub async fn all(pool: &PgPool, rk: RangeKind, f: &DriveFilter) -> Result<Vec<DriveSummary>, sqlx::Error> {
    let mut qb = QueryBuilder::new(select_sql(rk));
    push_filter(&mut qb, f);
    qb.push(" ORDER BY d.start_date");
    let rows = qb.build().fetch_all(pool).await?;
    let mut items = rows.iter().map(|r| read(r).map(|x| x.0)).collect::<Result<Vec<_>, _>>()?;
    fill_energy(pool, &mut items).await?;
    Ok(items)
}

pub async fn get(pool: &PgPool, rk: RangeKind, id: i64) -> Result<Option<DriveSummary>, sqlx::Error> {
    let f = DriveFilter { drive_id: Some(id), ..Default::default() };
    let mut qb = QueryBuilder::new(select_sql(rk));
    push_filter(&mut qb, &f);
    let row = qb.build().fetch_optional(pool).await?;
    let Some(mut d) = row.map(|r| read(&r).map(|x| x.0)).transpose()? else {
        return Ok(None);
    };
    fill_energy(pool, std::slice::from_mut(&mut d)).await?;
    Ok(Some(d))
}

/// Sets `energy_kwh` (range lost × the car's kWh/km) and `efficiency_wh_km` on each drive.
async fn fill_energy(pool: &PgPool, drives: &mut [DriveSummary]) -> Result<(), sqlx::Error> {
    let mut per_car: BTreeMap<i64, Option<f64>> = BTreeMap::new();
    for d in drives.iter_mut() {
        let eff = match per_car.get(&d.car_id) {
            Some(e) => *e,
            None => {
                let e = super::cars::efficiency(pool, d.car_id).await?;
                per_car.insert(d.car_id, e);
                e
            }
        };
        d.energy_kwh = energy_kwh(d.start_range_km, d.end_range_km, eff);
        d.efficiency_wh_km = efficiency_wh_km(d.energy_kwh, d.distance_km);
    }
    Ok(())
}

pub async fn last(pool: &PgPool, rk: RangeKind, car_id: i64) -> Result<Option<DriveSummary>, sqlx::Error> {
    let page = list(pool, rk, &DriveFilter { car_id: Some(car_id), ..Default::default() }, 1, None).await?;
    Ok(page.items.into_iter().next())
}

pub async fn path(pool: &PgPool, drive_id: i64) -> Result<Vec<PathPoint>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT latitude::float8 AS lat, longitude::float8 AS lon, date, speed::float8 AS speed, \
         power::float8 AS power, elevation::float8 AS elevation, battery_level::float8 AS battery_level \
         FROM positions WHERE drive_id = $1 ORDER BY date",
    )
    .bind(drive_id)
    .fetch_all(pool)
    .await?;
    let mut pts = Vec::with_capacity(rows.len());
    for r in &rows {
        let date: NaiveDateTime = r.try_get("date")?;
        pts.push((
            r.try_get("lat")?,
            r.try_get("lon")?,
            date.and_utc().timestamp_millis(),
            r.try_get("speed")?,
            r.try_get("power")?,
            r.try_get("elevation")?,
            r.try_get("battery_level")?,
        ));
    }
    Ok(downsample(&pts, MAX_PATH_POINTS))
}

// --------------------------------------------------------------------- stats

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Day,
    Week,
    Month,
    Year,
}

impl Bucket {
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s.unwrap_or("month") {
            "day" => Some(Bucket::Day),
            "week" => Some(Bucket::Week),
            "month" => Some(Bucket::Month),
            "year" => Some(Bucket::Year),
            _ => None,
        }
    }

    /// Start of the bucket containing `t` (UTC; weeks start on Monday like `date_trunc`).
    pub fn start(self, t: DateTime<Utc>) -> DateTime<Utc> {
        use chrono::{Datelike, NaiveDate};
        let d = t.date_naive();
        let day = match self {
            Bucket::Day => d,
            Bucket::Week => d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64),
            Bucket::Month => NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap(),
            Bucket::Year => NaiveDate::from_ymd_opt(d.year(), 1, 1).unwrap(),
        };
        day.and_hms_opt(0, 0, 0).unwrap().and_utc()
    }
}

#[derive(Serialize, Debug, Default, utoipa::ToSchema)]
pub struct DriveTotals {
    pub drives: u64,
    pub distance_km: f64,
    pub duration_min: f64,
    pub energy_kwh: f64,
    pub efficiency_wh_km: Option<f64>,
    pub speed_max: Option<f64>,
    pub avg_speed_kmh: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct DriveBucket {
    pub start: Ts,
    pub drives: u64,
    pub distance_km: f64,
    pub duration_min: f64,
    pub energy_kwh: f64,
    pub efficiency_wh_km: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct EffByTemp {
    pub temp_c: f64,
    pub efficiency_wh_km: f64,
    pub distance_km: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct EffBySpeed {
    pub speed_kmh: f64,
    pub efficiency_wh_km: f64,
    pub distance_km: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct DriveStats {
    pub totals: DriveTotals,
    pub buckets: Vec<DriveBucket>,
    pub efficiency_by_temp: Vec<EffByTemp>,
    pub efficiency_by_speed: Vec<EffBySpeed>,
}

/// Distance and energy of drives where both are known, for efficiency ratios.
#[derive(Default, Clone, Copy)]
struct EffAcc {
    km: f64,
    kwh: f64,
}

impl EffAcc {
    fn add(&mut self, d: &DriveSummary) {
        if let (Some(km), Some(kwh)) = (d.distance_km, d.energy_kwh)
            && km > 0.0
        {
            self.km += km;
            self.kwh += kwh;
        }
    }
    fn wh_km(&self) -> Option<f64> {
        (self.km > 0.5).then(|| round(self.kwh * 1000.0 / self.km, 1))
    }
}

pub fn compute_stats(drives: &[DriveSummary], bucket: Bucket) -> DriveStats {
    let mut totals = DriveTotals::default();
    let mut total_eff = EffAcc::default();
    let mut buckets: BTreeMap<DateTime<Utc>, (DriveBucket, EffAcc)> = BTreeMap::new();
    let mut by_temp: BTreeMap<i64, EffAcc> = BTreeMap::new();
    let mut by_speed: BTreeMap<i64, EffAcc> = BTreeMap::new();

    for d in drives {
        let km = d.distance_km.unwrap_or(0.0);
        let min = d.duration_min.unwrap_or(0.0);
        let kwh = d.energy_kwh.unwrap_or(0.0);
        totals.drives += 1;
        totals.distance_km += km;
        totals.duration_min += min;
        totals.energy_kwh += kwh;
        total_eff.add(d);
        if let Some(s) = d.speed_max {
            totals.speed_max = Some(totals.speed_max.map_or(s, |m: f64| m.max(s)));
        }

        let key = bucket.start(d.start_date.0);
        let (b, eff) = buckets.entry(key).or_insert_with(|| {
            (
                DriveBucket { start: Ts(key), drives: 0, distance_km: 0.0, duration_min: 0.0, energy_kwh: 0.0, efficiency_wh_km: None },
                EffAcc::default(),
            )
        });
        b.drives += 1;
        b.distance_km += km;
        b.duration_min += min;
        b.energy_kwh += kwh;
        eff.add(d);

        if km >= 1.0 {
            if let Some(t) = d.outside_temp_avg {
                by_temp.entry((t / 5.0).floor() as i64 * 5).or_default().add(d);
            }
            if min > 0.0 {
                let avg = km / (min / 60.0);
                by_speed.entry((avg / 10.0).floor() as i64 * 10).or_default().add(d);
            }
        }
    }

    totals.efficiency_wh_km = total_eff.wh_km();
    totals.avg_speed_kmh = (totals.duration_min > 0.0).then(|| round(totals.distance_km / (totals.duration_min / 60.0), 1));
    totals.distance_km = round(totals.distance_km, 2);
    totals.energy_kwh = round(totals.energy_kwh, 2);

    DriveStats {
        totals,
        buckets: buckets
            .into_values()
            .map(|(mut b, eff)| {
                b.efficiency_wh_km = eff.wh_km();
                b.distance_km = round(b.distance_km, 2);
                b.energy_kwh = round(b.energy_kwh, 2);
                b
            })
            .collect(),
        efficiency_by_temp: by_temp
            .into_iter()
            .filter_map(|(t, e)| e.wh_km().map(|w| EffByTemp { temp_c: t as f64, efficiency_wh_km: w, distance_km: round(e.km, 2) }))
            .collect(),
        efficiency_by_speed: by_speed
            .into_iter()
            .filter_map(|(s, e)| e.wh_km().map(|w| EffBySpeed { speed_kmh: s as f64, efficiency_wh_km: w, distance_km: round(e.km, 2) }))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_and_efficiency() {
        // 30 km of rated range at 0.153 kWh/km
        assert_eq!(energy_kwh(Some(300.0), Some(270.0), Some(0.153)), Some(4.59));
        assert_eq!(energy_kwh(None, Some(270.0), Some(0.153)), None);
        assert_eq!(efficiency_wh_km(Some(4.59), Some(25.0)), Some(183.6));
        assert_eq!(efficiency_wh_km(Some(4.59), Some(0.0)), None);
    }

    #[test]
    fn buckets() {
        let t = crate::time::parse_iso("2026-11-26T15:30:00Z").unwrap(); // Thursday
        assert_eq!(Bucket::Week.start(t).to_rfc3339(), "2026-11-23T00:00:00+00:00");
        assert_eq!(Bucket::Month.start(t).to_rfc3339(), "2026-11-01T00:00:00+00:00");
        assert_eq!(Bucket::Year.start(t).to_rfc3339(), "2026-01-01T00:00:00+00:00");
        assert_eq!(Bucket::Day.start(t).to_rfc3339(), "2026-11-26T00:00:00+00:00");
        assert_eq!(Bucket::parse(None), Some(Bucket::Month));
        assert_eq!(Bucket::parse(Some("decade")), None);
    }
}
