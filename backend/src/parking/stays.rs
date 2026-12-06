//! Parked stays between drives, and their heat map and top spots. Pure
//! functions over drives, charges and TeslaMate `states`.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use h3o::{LatLng, Resolution};
use serde::Serialize;

use crate::{
    db::{Place, charges::ChargeSummary, drives::DriveSummary, round},
    geo::haversine_km,
    insights::vampire::{StateSpan, asleep_pct},
    time::Ts,
};

/// Spots without a geofence group by this H3 cell (~65 m edge).
pub const SPOT_RESOLUTION: u8 = 10;

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ParkingStay {
    pub start: Ts,
    pub end: Option<Ts>,
    pub hours: f64,
    pub drive_id: i64,
    pub next_drive_id: Option<i64>,
    pub place: Place,
    pub latitude: f64,
    pub longitude: f64,
    pub start_soc: Option<f64>,
    pub end_soc: Option<f64>,
    pub soc_lost: Option<f64>,
    pub charged: bool,
    pub charged_kwh: Option<f64>,
    pub outside_temp: Option<f64>,
    pub awake_pct: Option<f64>,
    pub sentry_likely: Option<bool>,
}

impl ParkingStay {
    pub fn end_or(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        self.end.map(|e| e.0).unwrap_or(now)
    }

    /// Hours of the stay inside `[from, to)` (open bounds = unbounded).
    pub fn hours_in(&self, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>, now: DateTime<Utc>) -> f64 {
        let a = from.map_or(self.start.0, |f| f.max(self.start.0));
        let b = to.map_or(self.end_or(now), |t| t.min(self.end_or(now)));
        ((b - a).num_milliseconds() as f64 / 3_600_000.0).max(0.0)
    }

    pub fn overlaps(&self, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
        to.is_none_or(|t| self.start.0 < t) && from.is_none_or(|f| self.end_or(now) > f)
    }
}

fn hours(a: DateTime<Utc>, b: DateTime<Utc>) -> f64 {
    (b - a).num_milliseconds() as f64 / 3_600_000.0
}

/// Stays between consecutive drives (drives in any order; charges sorted or not).
/// Oldest first. The last stay is open when the last drive has ended.
pub fn derive_stays(
    drives: &[DriveSummary],
    charges: &[ChargeSummary],
    states: &[StateSpan],
    now: DateTime<Utc>,
    min_minutes: f64,
) -> Vec<ParkingStay> {
    let mut ds: Vec<&DriveSummary> = drives.iter().collect();
    ds.sort_by_key(|d| (d.start_date, d.id));
    let mut cs: Vec<&ChargeSummary> = charges.iter().collect();
    cs.sort_by_key(|c| c.start_date);
    let mut out = Vec::new();
    for (i, d) in ds.iter().enumerate() {
        let Some(start) = d.end_date else { continue };
        let (Some(lat), Some(lon)) = (d.end.latitude, d.end.longitude) else { continue };
        let next = ds.get(i + 1);
        let end = next.map(|n| n.start_date);
        let end_t = end.map(|e| e.0).unwrap_or(now);
        let h = hours(start.0, end_t);
        if h * 60.0 < min_minutes {
            continue;
        }
        let first = cs.partition_point(|c| c.start_date < start);
        let inside: Vec<&&ChargeSummary> = cs[first..].iter().take_while(|c| c.start_date.0 < end_t).collect();
        let charged = !inside.is_empty();
        let soc_added: Option<f64> = inside.iter().map(|c| Some(c.end_battery_level? - c.start_battery_level?)).sum();
        let charged_kwh: Option<f64> = charged.then(|| inside.iter().filter_map(|c| c.energy_added_kwh).sum::<f64>());
        let start_soc = d.end_battery_level;
        let end_soc = next.and_then(|n| n.start_battery_level);
        let soc_lost = match (start_soc, end_soc, soc_added) {
            (Some(a), Some(b), Some(add)) => Some(round(a - b + add, 1)),
            _ => None,
        };
        let temps: Vec<f64> = [d.outside_temp_avg, next.and_then(|n| n.outside_temp_avg)].into_iter().flatten().collect();
        let outside_temp = (!temps.is_empty()).then(|| round(temps.iter().sum::<f64>() / temps.len() as f64, 1));
        let awake_pct = asleep_pct(start.0, end_t, states, now).map(|a| round(100.0 - a, 1));
        let sentry_likely = awake_pct.map(|a| h >= 2.0 && !charged && a >= 50.0);
        out.push(ParkingStay {
            start,
            end,
            hours: round(h, 2),
            drive_id: d.id,
            next_drive_id: next.map(|n| n.id),
            place: d.end.clone(),
            latitude: lat,
            longitude: lon,
            start_soc,
            end_soc,
            soc_lost,
            charged,
            charged_kwh: charged_kwh.map(|k| round(k, 2)),
            outside_temp,
            awake_pct,
            sentry_likely,
        });
    }
    out
}

/// A geofence whose stays stay off the heat map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HiddenFence {
    pub id: i64,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
}

pub fn is_hidden(s: &ParkingStay, fences: &[HiddenFence]) -> bool {
    fences.iter().any(|f| {
        s.place.geofence_id == Some(f.id) || haversine_km(f.lat, f.lon, s.latitude, s.longitude) * 1000.0 <= f.radius_m
    })
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ParkingCell {
    pub h3: String,
    pub hours: f64,
    pub stays: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ParkingHeatmap {
    pub resolution: u8,
    pub cells: Vec<ParkingCell>,
    pub max_hours: f64,
    pub total_hours: f64,
    pub stays: u32,
    pub hidden_stays: u32,
    pub bounds: Option<[f64; 4]>,
}

/// Hours parked per H3 cell. `stays` = (stay, hours in the window).
pub fn heatmap(stays: &[(&ParkingStay, f64)], resolution: u8, hidden_stays: u32) -> Option<ParkingHeatmap> {
    let res = Resolution::try_from(resolution).ok().filter(|_| (6..=11).contains(&resolution))?;
    let mut cells: HashMap<h3o::CellIndex, (f64, u32)> = HashMap::new();
    let mut bounds: Option<[f64; 4]> = None;
    for (s, h) in stays {
        let Ok(ll) = LatLng::new(s.latitude, s.longitude) else { continue };
        let e = cells.entry(ll.to_cell(res)).or_default();
        e.0 += h;
        e.1 += 1;
        let b = bounds.get_or_insert([s.longitude, s.latitude, s.longitude, s.latitude]);
        b[0] = b[0].min(s.longitude);
        b[1] = b[1].min(s.latitude);
        b[2] = b[2].max(s.longitude);
        b[3] = b[3].max(s.latitude);
    }
    let mut cells: Vec<ParkingCell> =
        cells.into_iter().map(|(c, (h, n))| ParkingCell { h3: c.to_string(), hours: round(h, 2), stays: n }).collect();
    cells.sort_by(|a, b| a.h3.cmp(&b.h3));
    Some(ParkingHeatmap {
        resolution,
        max_hours: cells.iter().map(|c| c.hours).fold(0.0, f64::max),
        total_hours: round(stays.iter().map(|x| x.1).sum(), 2),
        stays: stays.len() as u32,
        hidden_stays,
        cells,
        bounds,
    })
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ParkingSpot {
    pub key: String,
    pub label: String,
    pub geofence_id: Option<i64>,
    pub latitude: f64,
    pub longitude: f64,
    pub stays: u32,
    pub total_hours: f64,
    pub avg_hours: f64,
    pub last_parked: Ts,
    pub soc_lost_per_day: Option<f64>,
}

#[derive(Default)]
struct SpotAcc {
    label: Option<String>,
    geofence_id: Option<i64>,
    addresses: HashMap<String, u32>,
    lat: f64,
    lon: f64,
    stays: u32,
    hours: f64,
    last: Option<Ts>,
    drain: f64,
    drain_hours: f64,
}

/// Top spots by total time (window hours), ≤ `limit`.
pub fn spots(stays: &[(&ParkingStay, f64)], limit: usize) -> Vec<ParkingSpot> {
    let res = Resolution::try_from(SPOT_RESOLUTION).expect("valid resolution");
    let mut acc: HashMap<String, SpotAcc> = HashMap::new();
    for (s, h) in stays {
        let key = match s.place.geofence_id {
            Some(g) => format!("g:{g}"),
            None => match LatLng::new(s.latitude, s.longitude) {
                Ok(ll) => format!("h:{}", ll.to_cell(res)),
                Err(_) => continue,
            },
        };
        let a = acc.entry(key).or_default();
        a.geofence_id = s.place.geofence_id;
        if a.label.is_none() {
            a.label = s.place.geofence_name.clone();
        }
        if let Some(addr) = &s.place.address {
            *a.addresses.entry(addr.clone()).or_default() += 1;
        }
        a.lat += s.latitude;
        a.lon += s.longitude;
        a.stays += 1;
        a.hours += h;
        a.last = a.last.max(Some(s.start));
        if let (Some(l), false) = (s.soc_lost, s.charged)
            && s.hours > 0.0
        {
            a.drain += l;
            a.drain_hours += s.hours;
        }
    }
    let mut out: Vec<ParkingSpot> = acc
        .into_iter()
        .filter_map(|(key, a)| {
            let n = a.stays as f64;
            let label = a.label.or_else(|| {
                a.addresses.into_iter().max_by(|x, y| x.1.cmp(&y.1).then(y.0.cmp(&x.0))).map(|x| x.0)
            });
            Some(ParkingSpot {
                key,
                label: label.unwrap_or_else(|| "Unnamed place".into()),
                geofence_id: a.geofence_id,
                latitude: round(a.lat / n, 6),
                longitude: round(a.lon / n, 6),
                stays: a.stays,
                total_hours: round(a.hours, 2),
                avg_hours: round(a.hours / n, 2),
                last_parked: a.last?,
                soc_lost_per_day: (a.drain_hours >= 1.0).then(|| round(a.drain / a.drain_hours * 24.0, 2)),
            })
        })
        .collect();
    out.sort_by(|a, b| b.total_hours.total_cmp(&a.total_hours).then(a.key.cmp(&b.key)));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse_iso;

    fn t(s: &str) -> DateTime<Utc> {
        parse_iso(s).unwrap()
    }

    fn place(g: Option<(i64, &str)>, addr: &str, lat: f64, lon: f64) -> Place {
        Place {
            address: Some(addr.into()),
            geofence_id: g.map(|x| x.0),
            geofence_name: g.map(|x| x.1.to_string()),
            latitude: Some(lat),
            longitude: Some(lon),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn drive(id: i64, start: &str, end: Option<&str>, to: Place, soc0: f64, soc1: f64, temp: f64) -> DriveSummary {
        DriveSummary {
            id,
            car_id: 1,
            start_date: Ts(t(start)),
            end_date: end.map(|e| Ts(t(e))),
            duration_min: None,
            start: Place::default(),
            end: to,
            distance_km: Some(10.0),
            speed_max: None,
            power_max: None,
            power_min: None,
            start_battery_level: Some(soc0),
            end_battery_level: Some(soc1),
            start_range_km: None,
            end_range_km: None,
            energy_kwh: None,
            efficiency_wh_km: None,
            outside_temp_avg: Some(temp),
            inside_temp_avg: None,
            ascent: None,
            descent: None,
        }
    }

    fn charge(start: &str, soc0: f64, soc1: f64, kwh: f64) -> ChargeSummary {
        ChargeSummary {
            id: 1,
            car_id: 1,
            start_date: Ts(t(start)),
            end_date: None,
            duration_min: None,
            place: Place::default(),
            kind: Some("ac"),
            fast_charger_brand: None,
            energy_added_kwh: Some(kwh),
            energy_used_kwh: None,
            charger_efficiency: None,
            start_battery_level: Some(soc0),
            end_battery_level: Some(soc1),
            start_range_km: None,
            end_range_km: None,
            power_max_kw: None,
            outside_temp_avg: None,
            cost: None,
            cost_per_kwh: None,
            cost_source: None,
            price_suggestion: None,
            tesla_bill: None,
            fast_charger_type: None,
            network: None,
        }
    }

    const HOME: (f64, f64) = (37.7793, -122.4193);
    const WORK: (f64, f64) = (37.7955, -122.3937);

    fn sample() -> (Vec<DriveSummary>, Vec<ChargeSummary>) {
        let home = || place(Some((1, "Home")), "Civic Center, San Francisco", HOME.0, HOME.1);
        let work = || place(None, "Ferry Building, San Francisco", WORK.0, WORK.1);
        let drives = vec![
            drive(1, "2026-11-20T08:00:00Z", Some("2026-11-20T08:20:00Z"), work(), 80.0, 77.0, 10.0),
            drive(2, "2026-11-20T17:00:00Z", Some("2026-11-20T17:20:00Z"), home(), 76.0, 73.0, 14.0),
            // a 2-minute stop is not a stay
            drive(3, "2026-11-20T17:22:00Z", Some("2026-11-20T17:30:00Z"), home(), 73.0, 72.0, 14.0),
            drive(4, "2026-11-21T08:00:00Z", Some("2026-11-21T08:20:00Z"), work(), 90.0, 87.0, 8.0),
        ];
        // overnight charge at home 72 → 91
        (drives, vec![charge("2026-11-20T22:00:00Z", 72.0, 91.0, 14.25)])
    }

    #[test]
    fn derives_stays_between_drives() {
        let (d, c) = sample();
        let now = t("2026-11-21T12:20:00Z");
        let states = vec![
            StateSpan { asleep: false, start: t("2026-11-20T08:20:00Z"), end: Some(t("2026-11-20T12:40:00Z")) },
            StateSpan { asleep: true, start: t("2026-11-20T12:40:00Z"), end: Some(t("2026-11-20T17:00:00Z")) },
        ];
        let s = derive_stays(&d, &c, &states, now, 5.0);
        assert_eq!(s.len(), 3, "{s:#?}");
        // at work: 08:20 → 17:00, lost 1 %, awake half the time → sentry likely
        assert_eq!(s[0].hours, 8.67);
        assert_eq!((s[0].drive_id, s[0].next_drive_id), (1, Some(2)));
        assert_eq!(s[0].soc_lost, Some(1.0));
        assert!(!s[0].charged);
        assert_eq!(s[0].outside_temp, Some(12.0));
        assert_eq!(s[0].awake_pct, Some(50.0));
        assert_eq!(s[0].sentry_likely, Some(true));
        // at home overnight with a charge: 72 → 90 at departure, +19 charged → lost 1 %
        assert_eq!(s[1].drive_id, 3);
        assert!(s[1].charged);
        assert_eq!(s[1].charged_kwh, Some(14.25));
        assert_eq!(s[1].soc_lost, Some(1.0));
        assert_eq!(s[1].awake_pct, None, "no state rows cover it");
        assert_eq!(s[1].sentry_likely, None);
        // still parked at work: open stay up to now
        assert_eq!(s[2].end, None);
        assert_eq!(s[2].hours, 4.0);
        assert_eq!(s[2].soc_lost, None);
        // window helpers
        assert!(s[1].overlaps(Some(t("2026-11-21T00:00:00Z")), Some(t("2026-11-22T00:00:00Z")), now));
        assert!(!s[0].overlaps(Some(t("2026-11-21T00:00:00Z")), None, now));
        assert_eq!(s[1].hours_in(Some(t("2026-11-21T00:00:00Z")), None, now), 8.0);
    }

    #[test]
    fn heat_map_and_spots() {
        let (d, c) = sample();
        let now = t("2026-11-21T12:20:00Z");
        let s = derive_stays(&d, &c, &[], now, 5.0);
        let all: Vec<(&ParkingStay, f64)> = s.iter().map(|x| (x, x.hours)).collect();
        let h = heatmap(&all, 9, 0).unwrap();
        assert_eq!(h.cells.len(), 2);
        assert_eq!(h.stays, 3);
        assert!((h.total_hours - (8.67 + 14.5 + 4.0)).abs() < 1e-9);
        assert_eq!(h.max_hours, 14.5);
        assert!(heatmap(&all, 12, 0).is_none());

        let sp = spots(&all, 10);
        assert_eq!(sp.len(), 2);
        assert_eq!(sp[0].label, "Home");
        assert_eq!(sp[0].key, "g:1");
        assert_eq!(sp[1].label, "Ferry Building, San Francisco");
        assert!(sp[1].key.starts_with("h:"));
        assert_eq!(sp[1].stays, 2);
        assert_eq!(sp[1].last_parked, Ts(t("2026-11-21T08:20:00Z")));
        // 1 % over 8.67 h (the open stay has no end SoC)
        assert_eq!(sp[1].soc_lost_per_day, Some(2.77));
        assert_eq!(spots(&all, 1).len(), 1);
    }

    #[test]
    fn hidden_geofences() {
        let (d, c) = sample();
        let s = derive_stays(&d, &c, &[], t("2026-11-21T12:20:00Z"), 5.0);
        let by_id = [HiddenFence { id: 1, lat: 0.0, lon: 0.0, radius_m: 1.0 }];
        assert!(is_hidden(&s[1], &by_id));
        assert!(!is_hidden(&s[0], &by_id));
        // a stay without geofence_id inside the radius is hidden too
        let by_radius = [HiddenFence { id: 9, lat: WORK.0, lon: WORK.1, radius_m: 100.0 }];
        assert!(is_hidden(&s[0], &by_radius));
        assert!(!is_hidden(&s[1], &by_radius));
    }
}
