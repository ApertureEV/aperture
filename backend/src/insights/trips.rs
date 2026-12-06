//! Trips: consecutive drives with short gaps, grouped into one journey.
//!
//! Drives (by start time) are chained while the gap between one drive's end and
//! the next drive's start is below `trip_gap_hours`. A chain is a trip when it
//! includes a DC charge or covers more than `trip_min_km`. Charges that start
//! between the first drive's start and the last drive's end belong to the trip.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::{PgPool, Row};

use super::settings::InsightSettings;
use crate::{
    db::{
        self, Place,
        charges::{self, ChargeFilter, ChargeSummary},
        drives::{self, DriveFilter, DriveSummary, PathPoint},
        round,
    },
    geo::haversine_km,
    time::Ts,
};

pub const MAX_TRIP_PATH_POINTS: usize = 3000;
/// How far around a drive [`trip_detail`] looks for the rest of its trip.
const DETAIL_WINDOW_DAYS: i64 = 31;

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct TripSummary {
    pub id: i64,
    pub car_id: i64,
    pub start_date: Ts,
    pub end_date: Ts,
    pub duration_min: f64,
    pub driving_min: f64,
    pub charging_min: f64,
    pub start: Place,
    pub end: Place,
    pub farthest: Place,
    pub distance_km: f64,
    pub energy_kwh: f64,
    pub efficiency_wh_km: Option<f64>,
    pub charged_kwh: f64,
    pub cost: Option<f64>,
    pub drives: u32,
    pub charging_stops: u32,
    pub dc_stops: u32,
    pub start_battery_level: Option<f64>,
    pub end_battery_level: Option<f64>,
    pub drive_ids: Vec<i64>,
    pub charge_ids: Vec<i64>,
}

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TripLeg {
    Drive { drive: DriveSummary },
    Charge { charge: ChargeSummary },
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct TripDetail {
    #[serde(flatten)]
    pub summary: TripSummary,
    pub legs: Vec<TripLeg>,
    /// Path points (see `PathPoint` in docs/API.md)
    #[schema(value_type = Vec<Vec<Option<f64>>>)]
    pub path: Vec<PathPoint>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct TripList {
    pub items: Vec<TripSummary>,
}

fn place_dist(a: &Place, b: &Place) -> Option<f64> {
    Some(haversine_km(a.latitude?, a.longitude?, b.latitude?, b.longitude?))
}

/// Splits drives (sorted by start; unfinished drives are skipped) into chains.
pub fn chains(drives: &[DriveSummary], gap_hours: f64) -> Vec<Vec<&DriveSummary>> {
    let gap = Duration::milliseconds((gap_hours * 3_600_000.0) as i64);
    let mut sorted: Vec<&DriveSummary> = drives.iter().filter(|d| d.end_date.is_some()).collect();
    sorted.sort_by_key(|d| (d.start_date, d.id));
    let mut out: Vec<Vec<&DriveSummary>> = Vec::new();
    for d in sorted {
        let joins = out
            .last()
            .and_then(|c| c.last())
            .and_then(|p| p.end_date)
            .is_some_and(|end| d.start_date.0 - end.0 < gap);
        if joins {
            out.last_mut().unwrap().push(d);
        } else {
            out.push(vec![d]);
        }
    }
    out
}

fn summarize(chain: &[&DriveSummary], charges: &[&ChargeSummary]) -> TripSummary {
    let first = chain[0];
    let last = chain[chain.len() - 1];
    let start = first.start_date;
    let mut end = last.end_date.unwrap_or(last.start_date);
    for c in charges {
        if let Some(e) = c.end_date
            && e > end
        {
            end = e;
        }
    }
    let distance: f64 = chain.iter().filter_map(|d| d.distance_km).sum();
    let energy: f64 = chain.iter().filter_map(|d| d.energy_kwh).sum();
    let farthest = chain
        .iter()
        .map(|d| &d.end)
        .max_by(|a, b| place_dist(&first.start, a).unwrap_or(0.0).total_cmp(&place_dist(&first.start, b).unwrap_or(0.0)))
        .cloned()
        .unwrap_or_default();
    let cost = charges.iter().filter_map(|c| c.cost).fold(None, |a: Option<f64>, c| Some(a.unwrap_or(0.0) + c));
    TripSummary {
        id: first.id,
        car_id: first.car_id,
        start_date: start,
        end_date: end,
        duration_min: round((end.0 - start.0).num_seconds() as f64 / 60.0, 1),
        driving_min: chain.iter().filter_map(|d| d.duration_min).sum(),
        charging_min: charges.iter().filter_map(|c| c.duration_min).sum(),
        start: first.start.clone(),
        end: last.end.clone(),
        farthest,
        distance_km: round(distance, 2),
        energy_kwh: round(energy, 2),
        efficiency_wh_km: drives::efficiency_wh_km(Some(energy), Some(distance)),
        charged_kwh: round(charges.iter().filter_map(|c| c.energy_added_kwh).sum(), 2),
        cost: cost.map(|c| round(c, 2)),
        drives: chain.len() as u32,
        charging_stops: charges.len() as u32,
        dc_stops: charges.iter().filter(|c| c.kind == Some("dc")).count() as u32,
        start_battery_level: first.start_battery_level,
        end_battery_level: last.end_battery_level,
        drive_ids: chain.iter().map(|d| d.id).collect(),
        charge_ids: charges.iter().map(|c| c.id).collect(),
    }
}

/// Pure trip grouping; returns trips oldest first with their charges.
pub fn group<'a>(
    drives: &'a [DriveSummary],
    charges: &'a [ChargeSummary],
    s: &InsightSettings,
) -> Vec<(TripSummary, Vec<&'a DriveSummary>, Vec<&'a ChargeSummary>)> {
    let mut sorted_charges: Vec<&ChargeSummary> = charges.iter().collect();
    sorted_charges.sort_by_key(|c| (c.start_date, c.id));
    let mut out = Vec::new();
    for chain in chains(drives, s.trip_gap_hours) {
        let from = chain[0].start_date;
        let to = chain[chain.len() - 1].end_date.unwrap_or(chain[chain.len() - 1].start_date);
        let lo = sorted_charges.partition_point(|c| c.start_date < from);
        let hi = sorted_charges.partition_point(|c| c.start_date <= to);
        let cs: Vec<&ChargeSummary> = sorted_charges[lo..hi].to_vec();
        let distance: f64 = chain.iter().filter_map(|d| d.distance_km).sum();
        let has_dc = cs.iter().any(|c| c.kind == Some("dc"));
        if has_dc || distance > s.trip_min_km {
            out.push((summarize(&chain, &cs), chain, cs));
        }
    }
    out
}

async fn load(
    pool: &PgPool,
    car_id: i64,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
) -> Result<(Vec<DriveSummary>, Vec<ChargeSummary>), sqlx::Error> {
    let rk = db::range_kind(pool).await?;
    let d = drives::all(pool, rk, &DriveFilter { car_id: Some(car_id), from, to, ..Default::default() }).await?;
    // Charges are bounded by the drives' span (a trip's charges start inside it).
    let (cf, ct) = match (d.first(), d.last()) {
        (Some(a), Some(b)) => (Some(a.start_date.0), Some(b.end_date.unwrap_or(b.start_date).0 + Duration::seconds(1))),
        _ => return Ok((d, Vec::new())),
    };
    let c = charges::all(pool, rk, &ChargeFilter { car_id: Some(car_id), from: cf, to: ct, ..Default::default() }).await?;
    Ok((d, c))
}

/// Trips of a car whose first drive starts in `[from, to)`, newest first.
pub async fn list_trips(
    pool: &PgPool,
    car_id: i64,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    s: &InsightSettings,
) -> Result<Vec<TripSummary>, sqlx::Error> {
    let (d, c) = load(pool, car_id, from, to).await?;
    let mut trips: Vec<TripSummary> = group(&d, &c, s).into_iter().map(|t| t.0).collect();
    trips.reverse();
    Ok(trips)
}

/// The trip whose first drive is `drive_id`, with legs and a combined path.
/// `None` when the drive does not start a qualifying trip.
pub async fn trip_detail(pool: &PgPool, drive_id: i64, s: &InsightSettings) -> Result<Option<TripDetail>, sqlx::Error> {
    let rk = db::range_kind(pool).await?;
    let Some(first) = drives::get(pool, rk, drive_id).await? else { return Ok(None) };
    let t0 = first.start_date.0;
    let (d, c) =
        load(pool, first.car_id, Some(t0 - Duration::days(DETAIL_WINDOW_DAYS)), Some(t0 + Duration::days(DETAIL_WINDOW_DAYS))).await?;
    let Some((summary, ds, cs)) = group(&d, &c, s).into_iter().find(|t| t.0.id == drive_id) else { return Ok(None) };
    let mut legs: Vec<(Ts, TripLeg)> = ds
        .iter()
        .map(|d| (d.start_date, TripLeg::Drive { drive: (*d).clone() }))
        .chain(cs.iter().map(|c| (c.start_date, TripLeg::Charge { charge: (*c).clone() })))
        .collect();
    legs.sort_by_key(|l| l.0);
    let path = trip_path(pool, &summary.drive_ids, MAX_TRIP_PATH_POINTS).await?;
    Ok(Some(TripDetail { summary, legs: legs.into_iter().map(|l| l.1).collect(), path }))
}

/// Positions of several drives, streamed through the `(drive_id, date)` index and
/// strided so at most `max` points (plus each drive's last point) are kept.
pub async fn trip_path(pool: &PgPool, drive_ids: &[i64], max: usize) -> Result<Vec<PathPoint>, sqlx::Error> {
    if drive_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i32> = drive_ids.iter().filter_map(|i| i32::try_from(*i).ok()).collect();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM positions WHERE drive_id = ANY($1)").bind(&ids).fetch_one(pool).await?;
    let stride = ((n as usize).div_ceil(max.max(2) - 1)).max(1);
    let mut rows = sqlx::query(
        "SELECT drive_id::int8 AS drive_id, latitude::float8 AS lat, longitude::float8 AS lon, date, speed::float8 AS speed, \
         power::float8 AS power, elevation::float8 AS elevation, battery_level::float8 AS battery_level \
         FROM positions WHERE drive_id = ANY($1) ORDER BY drive_id, date",
    )
    .bind(&ids)
    .fetch(pool);
    let mut out: Vec<PathPoint> = Vec::with_capacity((n as usize / stride).min(max) + drive_ids.len());
    let mut last: Option<(i64, PathPoint)> = None;
    let mut i = 0usize;
    while let Some(r) = rows.try_next().await? {
        let did: i64 = r.try_get("drive_id")?;
        let date: NaiveDateTime = r.try_get("date")?;
        let p: PathPoint = (
            r.try_get("lat")?,
            r.try_get("lon")?,
            date.and_utc().timestamp_millis(),
            r.try_get("speed")?,
            r.try_get("power")?,
            r.try_get("elevation")?,
            r.try_get("battery_level")?,
        );
        // Keep each drive's final point so legs connect cleanly.
        if let Some((pd, pp)) = last.take()
            && pd != did
            && out.last() != Some(&pp)
        {
            out.push(pp);
        }
        if i.is_multiple_of(stride) {
            out.push(p);
        }
        last = Some((did, p));
        i += 1;
    }
    if let Some((_, pp)) = last
        && out.last() != Some(&pp)
    {
        out.push(pp);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Ts {
        Ts(crate::time::parse_iso(s).unwrap())
    }
    fn place(lat: f64, lon: f64) -> Place {
        Place { latitude: Some(lat), longitude: Some(lon), ..Default::default() }
    }
    fn drive(id: i64, s: &str, e: &str, km: f64, to: (f64, f64)) -> DriveSummary {
        DriveSummary {
            id,
            car_id: 1,
            start_date: at(s),
            end_date: Some(at(e)),
            duration_min: Some(((at(e).0 - at(s).0).num_minutes()) as f64),
            start: place(37.7793, -122.4193),
            end: place(to.0, to.1),
            distance_km: Some(km),
            speed_max: None,
            power_max: None,
            power_min: None,
            start_battery_level: Some(80.0),
            end_battery_level: Some(60.0),
            start_range_km: None,
            end_range_km: None,
            energy_kwh: Some(km * 0.16),
            efficiency_wh_km: None,
            outside_temp_avg: None,
            inside_temp_avg: None,
            ascent: None,
            descent: None,
        }
    }
    fn charge(id: i64, s: &str, e: &str, dc: bool, cost: Option<f64>) -> ChargeSummary {
        ChargeSummary {
            id,
            car_id: 1,
            start_date: at(s),
            end_date: Some(at(e)),
            duration_min: Some(((at(e).0 - at(s).0).num_minutes()) as f64),
            place: Place::default(),
            kind: Some(if dc { "dc" } else { "ac" }),
            fast_charger_brand: None,
            energy_added_kwh: Some(30.0),
            energy_used_kwh: Some(32.0),
            charger_efficiency: None,
            start_battery_level: None,
            end_battery_level: None,
            start_range_km: None,
            end_range_km: None,
            power_max_kw: None,
            outside_temp_avg: None,
            cost,
            cost_per_kwh: None,
            cost_source: None,
            price_suggestion: None,
            tesla_bill: None,
            fast_charger_type: None,
            network: None,
        }
    }

    #[test]
    fn groups_by_gap_and_qualifies() {
        let s = InsightSettings::default(); // 4 h, 150 km
        let drives = vec![
            // Road trip: two legs with a DC stop in between, then the next morning's return (gap > 4 h).
            drive(2, "2026-11-14T10:50:00Z", "2026-11-14T12:30:00Z", 110.0, (36.6, -121.9)),
            drive(1, "2026-11-14T08:00:00Z", "2026-11-14T10:00:00Z", 90.0, (37.2, -121.8)),
            drive(3, "2026-11-15T16:00:00Z", "2026-11-15T18:20:00Z", 180.0, (37.7793, -122.4193)),
            // Short errands: two drives 3 h apart, 20 km → no trip.
            drive(4, "2026-11-20T09:00:00Z", "2026-11-20T09:20:00Z", 10.0, (37.79, -122.40)),
            drive(5, "2026-11-20T12:20:00Z", "2026-11-20T12:40:00Z", 10.0, (37.7793, -122.4193)),
            // Short drive to a DC charger → qualifies through the DC stop.
            drive(6, "2026-11-22T09:00:00Z", "2026-11-22T09:10:00Z", 4.0, (37.78, -122.40)),
            drive(7, "2026-11-22T09:50:00Z", "2026-11-22T10:00:00Z", 4.0, (37.7793, -122.4193)),
        ];
        let charges = vec![
            charge(10, "2026-11-14T10:10:00Z", "2026-11-14T10:40:00Z", true, Some(14.5)),
            charge(11, "2026-11-14T22:00:00Z", "2026-11-15T03:00:00Z", false, Some(6.0)), // overnight, after the trip
            charge(12, "2026-11-22T09:15:00Z", "2026-11-22T09:45:00Z", true, None),
        ];
        let trips = group(&drives, &charges, &s);
        let ids: Vec<i64> = trips.iter().map(|t| t.0.id).collect();
        assert_eq!(ids, vec![1, 3, 6]);
        let t = &trips[0].0;
        assert_eq!(t.drive_ids, vec![1, 2]);
        assert_eq!(t.charge_ids, vec![10]);
        assert_eq!(t.distance_km, 200.0);
        assert_eq!(t.energy_kwh, 32.0);
        assert_eq!(t.efficiency_wh_km, Some(160.0));
        assert_eq!(t.cost, Some(14.5));
        assert_eq!(t.dc_stops, 1);
        assert_eq!(t.duration_min, 270.0);
        assert_eq!(t.driving_min, 220.0);
        assert_eq!(t.charging_min, 30.0);
        assert_eq!(t.farthest.latitude, Some(36.6));
        assert_eq!(trips[1].0.charge_ids, Vec::<i64>::new());
        assert_eq!(trips[1].0.cost, None);
        assert_eq!(trips[2].0.drives, 2);
        assert_eq!(trips[2].0.cost, None, "unknown DC cost stays null");

        // A longer gap setting merges the errands; a lower distance bar makes them a trip.
        let s2 = InsightSettings { trip_gap_hours: 48.0, trip_min_km: 10.0, ..Default::default() };
        let ids: Vec<i64> = group(&drives, &charges, &s2).iter().map(|t| t.0.id).collect();
        assert_eq!(ids, vec![1, 4]);
    }

    #[test]
    fn chains_skip_unfinished_drives() {
        let mut open = drive(9, "2026-11-30T08:00:00Z", "2026-11-30T09:00:00Z", 5.0, (37.0, -122.0));
        open.end_date = None;
        let v = vec![open];
        assert!(chains(&v, 4.0).is_empty());
    }
}
