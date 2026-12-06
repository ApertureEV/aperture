//! Battery health: capacity estimated from the rated range at the end of each charge.
//!
//! For each finished charge with end SoC ≥ 50 %, the rated range at 100 % is
//! `end_rated_range_km / SoC × 100` (SoC = the last sample's `usable_battery_level`,
//! which excludes the cold-locked part of the pack, else `end_battery_level`), and
//! the capacity is that range × `cars.efficiency` (kWh per rated km).
//!
//! Health compares the current capacity with the car's **nominal** usable capacity from the
//! vehicle spec table (`crate::vehicle`) when a spec row matches, which gives a real
//! degradation %. Otherwise it falls back to the estimated baseline (the first months of data).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

use super::median;
use crate::{db::round, geo::downsample, time::Ts};

/// Lowest end SoC used: extrapolating from a low SoC magnifies rounding errors.
pub const MIN_END_SOC: f64 = 50.0;
pub const MAX_POINTS: usize = 1000;
/// Months at each end used for the baseline and the current estimate.
const WINDOW_MONTHS: usize = 3;

/// One charge's end state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChargeEnd {
    pub end: DateTime<Utc>,
    pub rated_range_km: f64,
    /// `usable_battery_level` (preferred) or `battery_level`, 0..100.
    pub soc: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct BatteryMonth {
    pub month: Ts,
    pub capacity_kwh: f64,
    pub range_at_100_km: f64,
    pub samples: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct BatteryHealth {
    pub car_id: i64,
    pub samples: u32,
    pub baseline_capacity_kwh: Option<f64>,
    pub baseline_range_at_100_km: Option<f64>,
    pub current_capacity_kwh: Option<f64>,
    pub current_range_at_100_km: Option<f64>,
    /// Usable capacity when new (vehicle spec table), if a spec matched.
    pub nominal_capacity_kwh: Option<f64>,
    /// `nominal` | `estimate`: what `health_pct` compares against.
    pub basis: &'static str,
    pub health_pct: Option<f64>,
    pub degradation_pct: Option<f64>,
    pub months: Vec<BatteryMonth>,
    /// `[unix_ms, capacity_kwh]`
    pub points: Vec<(i64, f64)>,
}

/// Range at 100 % for one charge, if the sample is usable.
pub fn range_at_100(c: &ChargeEnd) -> Option<f64> {
    (c.soc >= MIN_END_SOC && c.soc <= 100.0 && c.rated_range_km > 0.0)
        .then(|| c.rated_range_km / c.soc * 100.0)
        .filter(|r| r.is_finite())
}

fn month_start(t: DateTime<Utc>) -> DateTime<Utc> {
    NaiveDate::from_ymd_opt(t.year(), t.month(), 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc()
}

/// Pure computation over charge ends (any order). `efficiency` is kWh per rated km.
pub fn compute(car_id: i64, charges: &[ChargeEnd], efficiency: Option<f64>) -> BatteryHealth {
    let eff = efficiency.filter(|e| *e > 0.0 && e.is_finite());
    let mut samples: Vec<(DateTime<Utc>, f64)> = charges.iter().filter_map(|c| range_at_100(c).map(|r| (c.end, r))).collect();
    samples.sort_by_key(|s| s.0);
    let mut by_month: BTreeMap<DateTime<Utc>, Vec<f64>> = BTreeMap::new();
    for (t, r) in &samples {
        by_month.entry(month_start(*t)).or_default().push(*r);
    }
    let cap = |r: f64| eff.map(|e| round(r * e, 2));

    let month_medians: Vec<(DateTime<Utc>, f64, u32)> =
        by_month.iter().filter_map(|(m, v)| median(v).map(|med| (*m, med, v.len() as u32))).collect();
    let baseline_range = month_medians.iter().take(WINDOW_MONTHS).map(|m| m.1).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))));
    let recent: Vec<f64> = by_month.values().rev().take(WINDOW_MONTHS).flatten().copied().collect();
    let current_range = median(&recent);

    let health = match (baseline_range, current_range) {
        (Some(b), Some(c)) if b > 0.0 => Some(round((c / b * 100.0).min(100.0), 1)),
        _ => None,
    };
    let points = downsample(&samples, MAX_POINTS)
        .into_iter()
        .filter_map(|(t, r)| cap(r).map(|c| (t.timestamp_millis(), c)))
        .collect();

    BatteryHealth {
        car_id,
        samples: samples.len() as u32,
        baseline_capacity_kwh: baseline_range.and_then(cap),
        baseline_range_at_100_km: baseline_range.map(|r| round(r, 1)),
        current_capacity_kwh: current_range.and_then(cap),
        current_range_at_100_km: current_range.map(|r| round(r, 1)),
        nominal_capacity_kwh: None,
        basis: "estimate",
        health_pct: health,
        degradation_pct: health.map(|h| round(100.0 - h, 1)),
        months: if eff.is_some() {
            month_medians
                .into_iter()
                .map(|(m, r, n)| BatteryMonth { month: Ts(m), capacity_kwh: cap(r).unwrap_or(0.0), range_at_100_km: round(r, 1), samples: n })
                .collect()
        } else {
            Vec::new()
        },
        points,
    }
}

/// Switches health to the nominal capacity when one is known and a current capacity exists;
/// otherwise keeps the estimate-based values.
pub fn with_nominal(mut h: BatteryHealth, nominal_kwh: Option<f64>) -> BatteryHealth {
    let nominal = nominal_kwh.filter(|n| *n > 0.0 && n.is_finite());
    h.nominal_capacity_kwh = nominal;
    if let (Some(n), Some(c)) = (nominal, h.current_capacity_kwh) {
        let health = round((c / n * 100.0).min(100.0), 1);
        h.health_pct = Some(health);
        h.degradation_pct = Some(round(100.0 - health, 1));
        h.basis = "nominal";
    }
    h
}

/// kWh per rated km: `cars.efficiency` with fallbacks, see [`crate::db::cars::efficiency`].
pub async fn car_efficiency(pool: &PgPool, car_id: i64) -> Result<Option<f64>, sqlx::Error> {
    crate::db::cars::efficiency(pool, car_id).await
}

/// Battery health against the nominal capacity of the car's spec (vehicle profile), falling
/// back to the estimated baseline.
pub async fn battery_health(pool: &PgPool, app: Option<&crate::appdb::AppDb>, car_id: i64) -> Result<BatteryHealth, sqlx::Error> {
    let h = estimate(pool, car_id).await?;
    let nominal = crate::vehicle::profile(pool, app, car_id).await?.and_then(|p| p.nominal_capacity_kwh());
    Ok(with_nominal(h, nominal))
}

/// Loads the end state of each finished charge (last sample per session through the
/// `(charging_process_id, date)` index) and computes the estimate-based [`BatteryHealth`].
pub async fn estimate(pool: &PgPool, car_id: i64) -> Result<BatteryHealth, sqlx::Error> {
    type Row = (NaiveDateTime, Option<f64>, Option<f64>, Option<f64>, Option<f64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT cp.end_date, cp.end_rated_range_km::float8, cp.end_battery_level::float8, \
                last.rated::float8, last.usable::float8 \
         FROM charging_processes cp \
         LEFT JOIN LATERAL ( \
           SELECT ch.rated_battery_range_km AS rated, ch.usable_battery_level AS usable \
           FROM charges ch WHERE ch.charging_process_id = cp.id ORDER BY ch.date DESC LIMIT 1 \
         ) last ON true \
         WHERE cp.car_id = $1 AND cp.end_date IS NOT NULL AND cp.end_battery_level >= $2 \
         ORDER BY cp.end_date",
    )
    .bind(car_id)
    .bind(MIN_END_SOC as i32)
    .fetch_all(pool)
    .await?;
    let charges: Vec<ChargeEnd> = rows
        .into_iter()
        .filter_map(|(end, cp_range, cp_soc, last_range, last_usable)| {
            // Use the last sample's pair when complete (they belong together), else the session's.
            let (range, soc) = match (last_range, last_usable) {
                (Some(r), Some(u)) if u > 0.0 => (r, u),
                _ => (cp_range?, cp_soc?),
            };
            Some(ChargeEnd { end: end.and_utc(), rated_range_km: range, soc })
        })
        .collect();
    Ok(compute(car_id, &charges, car_efficiency(pool, car_id).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        crate::time::parse_iso(s).unwrap()
    }

    #[test]
    fn extrapolates_and_filters() {
        let r = range_at_100(&ChargeEnd { end: at("2026-01-01"), rated_range_km: 392.0, soc: 80.0 }).unwrap();
        assert!((r - 490.0).abs() < 1e-9, "{r}");
        assert_eq!(range_at_100(&ChargeEnd { end: at("2026-01-01"), rated_range_km: 200.0, soc: 40.0 }), None);
        assert_eq!(range_at_100(&ChargeEnd { end: at("2026-01-01"), rated_range_km: 0.0, soc: 80.0 }), None);
    }

    #[test]
    fn degradation_trend() {
        // 500 km/100 % in Jan–Mar, slowly down to 475 km by Oct–Dec.
        let mut v = Vec::new();
        for (m, per_pct) in [(1, 5.0), (2, 4.98), (3, 4.99), (6, 4.9), (10, 4.76), (11, 4.75), (12, 4.74)] {
            for (d, soc) in [(3, 80.0), (12, 90.0), (21, 60.0)] {
                v.push(ChargeEnd { end: at(&format!("2026-{m:02}-{d:02}T06:00:00Z")), rated_range_km: per_pct * soc, soc });
            }
        }
        // a low-SoC outlier is ignored
        v.push(ChargeEnd { end: at("2026-11-15"), rated_range_km: 100.0, soc: 30.0 });
        let h = compute(1, &v, Some(0.16));
        assert_eq!(h.samples, 21);
        assert_eq!(h.months.len(), 7);
        assert_eq!(h.baseline_range_at_100_km, Some(500.0));
        assert_eq!(h.baseline_capacity_kwh, Some(80.0));
        assert_eq!(h.current_range_at_100_km, Some(475.0));
        assert_eq!(h.current_capacity_kwh, Some(76.0));
        assert_eq!(h.health_pct, Some(95.0));
        assert_eq!(h.degradation_pct, Some(5.0));
        assert_eq!(h.points.len(), 21);
        assert_eq!(h.months[0].month.0, at("2026-01-01"));
        assert_eq!(h.months[0].samples, 3);
    }

    #[test]
    fn degradation_against_nominal() {
        let one = [ChargeEnd { end: at("2026-05-01"), rated_range_km: 400.0, soc: 80.0 }];
        let est = compute(1, &one, Some(0.15));
        assert_eq!(est.current_capacity_kwh, Some(75.0));
        assert_eq!(est.health_pct, Some(100.0), "a single sample is its own baseline");
        assert_eq!(est.basis, "estimate");
        let real = with_nominal(est.clone(), Some(80.0));
        assert_eq!(real.basis, "nominal");
        assert_eq!(real.nominal_capacity_kwh, Some(80.0));
        assert_eq!(real.health_pct, Some(93.8));
        assert_eq!(real.degradation_pct, Some(6.2));
        // Above nominal is capped at 100 %.
        assert_eq!(with_nominal(est.clone(), Some(70.0)).health_pct, Some(100.0));
        // No nominal → the estimate stays.
        let fallback = with_nominal(est.clone(), None);
        assert_eq!(fallback, est);
        // No current capacity (no cars.efficiency) → nothing to compare.
        let none = with_nominal(compute(1, &one, None), Some(80.0));
        assert_eq!(none.basis, "estimate");
        assert_eq!(none.nominal_capacity_kwh, Some(80.0));
    }

    #[test]
    fn empty_and_no_efficiency() {
        let h = compute(1, &[], Some(0.15));
        assert_eq!(h.samples, 0);
        assert!(h.health_pct.is_none() && h.current_capacity_kwh.is_none() && h.months.is_empty());
        let one = [ChargeEnd { end: at("2026-05-01"), rated_range_km: 400.0, soc: 80.0 }];
        let h = compute(1, &one, None);
        assert_eq!(h.current_range_at_100_km, Some(500.0));
        assert_eq!(h.current_capacity_kwh, None);
        assert_eq!(h.health_pct, Some(100.0));
    }
}
