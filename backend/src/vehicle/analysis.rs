//! What the vehicle profile is used for: chemistry-aware charging advice, the DC charging
//! curve check, rated vs real efficiency and the warranty tracker. Pure functions plus their
//! TeslaMate loaders (indexed per-car queries only).

use chrono::{Datelike, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

use super::{Chemistry, specs::Warranty};
use crate::{
    db::{self, RangeKind, charges::ChargeSummary, round},
    insights::median,
    time::Ts,
};

// ------------------------------------------------------------------ advice

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ChargeAdvice {
    pub chemistry: Chemistry,
    pub daily_limit_pct: u8,
    pub weekly_full: bool,
    pub headline: String,
    pub detail: String,
}

/// Tesla's published guidance: LFP packs should be charged to 100 % at least once a week
/// (and may stay at 100 % daily); nickel-based (NCA/NMC) packs are best kept around 80 % for
/// daily use, with 100 % only right before a long trip.
pub fn advice(chem: Chemistry) -> ChargeAdvice {
    match chem {
        Chemistry::Lfp => ChargeAdvice {
            chemistry: chem,
            daily_limit_pct: 100,
            weekly_full: true,
            headline: "Charge to 100 % at least once a week".into(),
            detail: "This car has an LFP (lithium iron phosphate) battery. Tesla recommends keeping the charge limit at \
                     100 %, or charging to 100 % at least once a week, so the car can calibrate its range estimate."
                .into(),
        },
        Chemistry::Nca | Chemistry::Nmc => ChargeAdvice {
            chemistry: chem,
            daily_limit_pct: 80,
            weekly_full: false,
            headline: "Keep the daily limit around 80 %".into(),
            detail: "This car has a nickel-based (NCA/NMC) battery. For daily driving a limit of about 80 % is \
                     gentlest on the cells; charge to 100 % only shortly before a long trip and avoid leaving it full."
                .into(),
        },
        Chemistry::Unknown => ChargeAdvice {
            chemistry: chem,
            daily_limit_pct: 80,
            weekly_full: false,
            headline: "Battery chemistry unknown".into(),
            detail: "Aperture could not tell the battery chemistry from the VIN or the spec table. If the car's charge \
                     screen suggests 100 %, it has an LFP battery (charge to 100 % weekly); otherwise about 80 % daily \
                     is a good default."
                .into(),
        },
    }
}

// ------------------------------------------------------- charging curve

pub const SLOW_THRESHOLD_PCT: f64 = 50.0;
/// Only sessions starting at or below this SoC can reach the rated peak.
pub const MIN_START_SOC: f64 = 40.0;
const MAX_SLOW: usize = 20;

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct SlowSession {
    pub charge_id: i64,
    pub start_date: Ts,
    pub place_name: Option<String>,
    pub geofence_id: Option<i64>,
    pub fast_charger_brand: Option<String>,
    pub start_battery_level: Option<f64>,
    pub power_max_kw: f64,
    pub ratio_pct: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ChargingCurveCheck {
    pub rated_peak_kw: Option<f64>,
    pub threshold_pct: f64,
    pub min_start_soc: f64,
    pub sessions: u32,
    pub median_peak_kw: Option<f64>,
    pub median_ratio_pct: Option<f64>,
    pub slow: Vec<SlowSession>,
    pub slow_count: u32,
}

/// Compares each finished DC session's peak power with the rated peak.
pub fn charging_curve(rated_peak_kw: Option<f64>, charges: &[ChargeSummary]) -> ChargingCurveCheck {
    let rated = rated_peak_kw.filter(|r| *r > 0.0);
    let mut eligible: Vec<&ChargeSummary> = charges
        .iter()
        .filter(|c| c.kind == Some("dc") && c.end_date.is_some())
        .filter(|c| c.power_max_kw.is_some_and(|p| p > 0.0))
        .filter(|c| c.start_battery_level.is_some_and(|s| s <= MIN_START_SOC))
        .collect();
    eligible.sort_by_key(|c| std::cmp::Reverse(c.start_date));
    let peaks: Vec<f64> = eligible.iter().filter_map(|c| c.power_max_kw).collect();
    let median_peak = median(&peaks);
    let mut slow = Vec::new();
    if let Some(r) = rated {
        for c in &eligible {
            let p = c.power_max_kw.unwrap_or(0.0);
            let ratio = p / r * 100.0;
            if ratio < SLOW_THRESHOLD_PCT {
                slow.push(SlowSession {
                    charge_id: c.id,
                    start_date: c.start_date,
                    place_name: c.place.geofence_name.clone().or_else(|| c.place.address.clone()),
                    geofence_id: c.place.geofence_id,
                    fast_charger_brand: c.fast_charger_brand.clone(),
                    start_battery_level: c.start_battery_level,
                    power_max_kw: round(p, 1),
                    ratio_pct: round(ratio, 1),
                });
            }
        }
    }
    let slow_count = slow.len() as u32;
    slow.truncate(MAX_SLOW);
    ChargingCurveCheck {
        rated_peak_kw: rated,
        threshold_pct: SLOW_THRESHOLD_PCT,
        min_start_soc: MIN_START_SOC,
        sessions: eligible.len() as u32,
        median_peak_kw: median_peak.map(|m| round(m, 1)),
        median_ratio_pct: rated.zip(median_peak).map(|(r, m)| round(m / r * 100.0, 1)),
        slow,
        slow_count,
    }
}

pub async fn load_charging_curve(pool: &PgPool, car_id: i64, rated_peak_kw: Option<f64>) -> Result<ChargingCurveCheck, sqlx::Error> {
    let rk = db::range_kind(pool).await?;
    let f = db::charges::ChargeFilter { car_id: Some(car_id), kind: Some("dc".into()), ..Default::default() };
    let charges = db::charges::all(pool, rk, &f).await?;
    Ok(charging_curve(rated_peak_kw, &charges))
}

// ------------------------------------------------------------ efficiency

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct EfficiencyCheck {
    pub rated_wh_km: Option<f64>,
    pub real_wh_km: Option<f64>,
    pub ratio_pct: Option<f64>,
    pub distance_km: f64,
}

/// `real` over at least 50 km of driving, else no comparison.
pub fn efficiency(rated_wh_km: Option<f64>, distance_km: f64, energy_kwh: f64) -> EfficiencyCheck {
    let real = (distance_km >= 50.0 && energy_kwh > 0.0).then(|| round(energy_kwh * 1000.0 / distance_km, 1));
    EfficiencyCheck {
        rated_wh_km,
        real_wh_km: real,
        ratio_pct: rated_wh_km.filter(|r| *r > 0.0).zip(real).map(|(r, x)| round(x / r * 100.0, 1)),
        distance_km: round(distance_km, 1),
    }
}

/// Lifetime driving distance and battery-side energy (`(start − end range) × kWh/km`, see `db::cars::efficiency`).
pub async fn load_efficiency(pool: &PgPool, car_id: i64, rated_wh_km: Option<f64>) -> Result<EfficiencyCheck, sqlx::Error> {
    let r = match db::range_kind(pool).await? {
        RangeKind::Rated => "rated",
        RangeKind::Ideal => "ideal",
    };
    let (km, kwh): (f64, f64) = sqlx::query_as(crate::sqlf!(
        "SELECT COALESCE(sum(x.km) FILTER (WHERE x.kwh IS NOT NULL), 0)::float8, COALESCE(sum(x.kwh), 0)::float8 FROM ( \
           SELECT d.distance::float8 AS km, \
                  CASE WHEN d.distance > 0 THEN (d.start_{r}_range_km - d.end_{r}_range_km)::float8 * $2::float8 END AS kwh \
           FROM drives d \
           WHERE d.car_id = $1 AND d.end_date IS NOT NULL \
         ) x"
    ))
    .bind(car_id)
    .bind(db::cars::efficiency(pool, car_id).await?)
    .fetch_one(pool)
    .await?;
    Ok(efficiency(rated_wh_km, km, kwh))
}

// -------------------------------------------------------------- warranty

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct WarrantyItem {
    pub years: u32,
    pub km: Option<f64>,
    pub ends_on: String,
    pub days_left: i64,
    pub km_left: Option<f64>,
    pub active: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct WarrantyStatus {
    pub delivery_date: String,
    /// `override` (Settings) | `teslamate` (earliest TeslaMate data).
    pub delivery_source: &'static str,
    pub odometer_km: Option<f64>,
    pub battery: WarrantyItem,
    pub drive_unit: WarrantyItem,
}

fn add_years(d: NaiveDate, years: u32) -> NaiveDate {
    d.with_year(d.year() + years as i32)
        // 29 Feb → 28 Feb
        .or_else(|| (d - chrono::Duration::days(1)).with_year(d.year() + years as i32))
        .unwrap_or(d)
}

pub fn warranty_item(w: &Warranty, delivery: NaiveDate, today: NaiveDate, odometer_km: Option<f64>) -> WarrantyItem {
    let ends = add_years(delivery, w.years);
    let days_left = (ends - today).num_days().max(0);
    let km_left = w.km.zip(odometer_km).map(|(limit, odo)| round((limit - odo).max(0.0), 0));
    let by_km = match (w.km, odometer_km) {
        (Some(limit), Some(odo)) => odo < limit,
        _ => true,
    };
    WarrantyItem {
        years: w.years,
        km: w.km,
        ends_on: ends.format("%Y-%m-%d").to_string(),
        days_left,
        km_left,
        active: today < ends && by_km,
    }
}

pub fn warranty(
    battery: &Warranty,
    drive_unit: &Warranty,
    delivery: NaiveDate,
    source: &'static str,
    today: NaiveDate,
    odometer_km: Option<f64>,
) -> WarrantyStatus {
    WarrantyStatus {
        delivery_date: delivery.format("%Y-%m-%d").to_string(),
        delivery_source: source,
        odometer_km: odometer_km.map(|o| round(o, 1)),
        battery: warranty_item(battery, delivery, today, odometer_km),
        drive_unit: warranty_item(drive_unit, delivery, today, odometer_km),
    }
}

/// The earliest date TeslaMate knows the car from (drives, charges, the car row).
pub async fn first_seen(pool: &PgPool, car_id: i64) -> Result<Option<NaiveDate>, sqlx::Error> {
    let t: Option<NaiveDateTime> = sqlx::query_scalar(
        "SELECT LEAST((SELECT min(start_date) FROM drives WHERE car_id = $1), \
                      (SELECT min(start_date) FROM charging_processes WHERE car_id = $1), \
                      (SELECT inserted_at FROM cars WHERE id = $1))",
    )
    .bind(car_id)
    .fetch_one(pool)
    .await?;
    Ok(t.map(|t| t.date()))
}

pub async fn odometer(pool: &PgPool, car_id: i64) -> Result<Option<f64>, sqlx::Error> {
    sqlx::query_scalar("SELECT odometer::float8 FROM positions WHERE car_id = $1 ORDER BY date DESC LIMIT 1")
        .bind(car_id)
        .fetch_optional(pool)
        .await
        .map(Option::flatten)
}

pub fn today() -> NaiveDate {
    Utc::now().date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Place;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn charge(id: i64, day: u32, kind: &'static str, soc: f64, peak: f64) -> ChargeSummary {
        let start = crate::time::parse_iso(&format!("2026-05-{day:02}T10:00:00Z")).unwrap();
        ChargeSummary {
            id,
            car_id: 1,
            start_date: Ts(start),
            end_date: Some(Ts(start + chrono::Duration::minutes(30))),
            duration_min: Some(30.0),
            place: Place { address: Some("Demo Plaza, San Francisco".into()), geofence_id: None, geofence_name: None, latitude: None, longitude: None },
            kind: Some(kind),
            fast_charger_brand: Some("Tesla".into()),
            energy_added_kwh: Some(30.0),
            energy_used_kwh: Some(32.0),
            charger_efficiency: None,
            start_battery_level: Some(soc),
            end_battery_level: Some(80.0),
            start_range_km: None,
            end_range_km: None,
            power_max_kw: Some(peak),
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

    #[test]
    fn advice_by_chemistry() {
        let lfp = advice(Chemistry::Lfp);
        assert!(lfp.weekly_full && lfp.daily_limit_pct == 100);
        let nca = advice(Chemistry::Nca);
        assert!(!nca.weekly_full && nca.daily_limit_pct == 80);
        assert_eq!(advice(Chemistry::Nmc).daily_limit_pct, 80);
        assert_eq!(advice(Chemistry::Unknown).daily_limit_pct, 80);
    }

    #[test]
    fn flags_slow_dc_sessions() {
        let c = vec![
            charge(1, 1, "dc", 20.0, 240.0), // 96 %
            charge(2, 2, "dc", 15.0, 110.0), // 44 % → slow
            charge(3, 3, "dc", 70.0, 60.0),  // starts too full: ignored
            charge(4, 4, "ac", 10.0, 11.0),  // AC: ignored
            charge(5, 5, "dc", 30.0, 120.0), // 48 % → slow (newest)
        ];
        let r = charging_curve(Some(250.0), &c);
        assert_eq!(r.sessions, 3);
        assert_eq!(r.slow_count, 2);
        assert_eq!(r.slow[0].charge_id, 5);
        assert_eq!(r.slow[0].ratio_pct, 48.0);
        assert_eq!(r.slow[1].charge_id, 2);
        assert_eq!(r.median_peak_kw, Some(120.0));
        assert_eq!(r.median_ratio_pct, Some(48.0));
        let unrated = charging_curve(None, &c);
        assert!(unrated.slow.is_empty() && unrated.median_ratio_pct.is_none());
        assert_eq!(unrated.sessions, 3);
    }

    #[test]
    fn efficiency_ratio() {
        let e = efficiency(Some(140.0), 1000.0, 154.0);
        assert_eq!(e.real_wh_km, Some(154.0));
        assert_eq!(e.ratio_pct, Some(110.0));
        assert_eq!(efficiency(Some(140.0), 10.0, 2.0).real_wh_km, None, "too little driving");
        assert_eq!(efficiency(None, 1000.0, 150.0).ratio_pct, None);
    }

    #[test]
    fn warranty_tracker() {
        let w = Warranty { years: 8, km: Some(193_121.0), min_retention_pct: Some(70.0) };
        let s = warranty(&w, &w, d("2021-03-15"), "override", d("2026-11-30"), Some(80_000.0));
        assert_eq!(s.battery.ends_on, "2029-03-15");
        assert_eq!(s.battery.days_left, (d("2029-03-15") - d("2026-11-30")).num_days());
        assert_eq!(s.battery.km_left, Some(113_121.0));
        assert!(s.battery.active);
        // Distance runs out first.
        let over = warranty_item(&w, d("2021-03-15"), d("2026-11-30"), Some(200_000.0));
        assert!(!over.active);
        assert_eq!(over.km_left, Some(0.0));
        // Time runs out first; unlimited distance.
        let unlimited = Warranty { years: 8, km: None, min_retention_pct: None };
        let old = warranty_item(&unlimited, d("2015-06-01"), d("2026-11-30"), Some(300_000.0));
        assert!(!old.active);
        assert_eq!(old.days_left, 0);
        assert_eq!(old.km_left, None);
        // Leap day.
        assert_eq!(warranty_item(&unlimited, d("2020-02-29"), d("2021-01-01"), None).ends_on, "2028-02-29");
        assert_eq!(add_years(d("2020-02-29"), 1), d("2021-02-28"));
    }
}
