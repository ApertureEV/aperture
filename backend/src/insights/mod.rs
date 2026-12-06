//! Insights pack (PLAN.md §5c): battery health, vampire drain, energy
//! breakdown, trips, CO₂ and savings, and the monthly/yearly recap.
//!
//! Everything here is read-only math over TeslaMate's tables (plus the cached
//! EIA/ECB prices of `crate::fuel` for savings), with no egress of its own.
//! The public `async fn`s below are the **service API**: plain functions taking a
//! pool and inputs and returning serialisable values. The axum handlers in
//! `api/insights.rs` are thin wrappers, and other callers (the AI agent and its
//! MCP read tools) can use the same functions directly:
//!
//! | function | returns |
//! |---|---|
//! | [`battery_health`] | [`battery::BatteryHealth`] |
//! | [`vampire_drain`] | [`vampire::VampireDrain`] |
//! | [`energy_breakdown`] | [`vampire::EnergyBreakdown`] |
//! | [`savings`] | [`savings::Savings`] |
//! | [`list_trips`] / [`trip_detail`] | [`trips::TripSummary`] / [`trips::TripDetail`] |
//! | [`recap`] | [`recap::Recap`] |
//!
//! Settings: [`InsightSettings::load`] from the app's `KvStore`.

pub mod battery;
pub mod recap;
pub mod savings;
pub mod settings;
pub mod trips;
pub mod vampire;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

pub use self::{
    battery::battery_health,
    recap::Period,
    settings::InsightSettings,
    trips::{list_trips, trip_detail},
};
use self::{
    battery::car_efficiency,
    vampire::{Activity, DrainRates, IdlePeriod, StateSpan},
};
use crate::settings::KvStore;
use crate::db::{
    self, RangeKind,
    charges::{self, ChargeFilter, ChargeSummary},
    drives::{self, DriveFilter, DriveSummary},
};

pub type Window = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

/// Median of a slice (any order); `None` when empty.
pub fn median(v: &[f64]) -> Option<f64> {
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if s.is_empty() {
        return None;
    }
    s.sort_by(f64::total_cmp);
    let n = s.len();
    Some(if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 })
}

async fn drives_in(pool: &PgPool, rk: RangeKind, car_id: i64, w: Window) -> Result<Vec<DriveSummary>, sqlx::Error> {
    drives::all(pool, rk, &DriveFilter { car_id: Some(car_id), from: w.0, to: w.1, ..Default::default() }).await
}

async fn charges_in(pool: &PgPool, rk: RangeKind, car_id: i64, w: Window) -> Result<Vec<ChargeSummary>, sqlx::Error> {
    charges::all(pool, rk, &ChargeFilter { car_id: Some(car_id), from: w.0, to: w.1, ..Default::default() }).await
}

/// TeslaMate `states` rows overlapping `[from, to]`.
pub(crate) async fn states_between(pool: &PgPool, car_id: i64, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<StateSpan>, sqlx::Error> {
    let rows: Vec<(bool, chrono::NaiveDateTime, Option<chrono::NaiveDateTime>)> = sqlx::query_as(
        "SELECT state::text = 'asleep', start_date, end_date FROM states \
         WHERE car_id = $1 AND start_date < $3 AND (end_date IS NULL OR end_date > $2) ORDER BY start_date",
    )
    .bind(car_id)
    .bind(from.naive_utc())
    .bind(to.naive_utc())
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(asleep, s, e)| StateSpan { asleep, start: s.and_utc(), end: e.map(|e| e.and_utc()) }).collect())
}

/// Idle periods in the window (rated range), the drive energy and charge
/// energies they came from, and the fitted drain rates.
struct IdleData {
    periods: Vec<IdlePeriod>,
    rates: DrainRates,
    driving_kwh: f64,
    charges: Vec<(Option<f64>, Option<f64>)>,
}

async fn idle_data(pool: &PgPool, car_id: i64, w: Window) -> Result<IdleData, sqlx::Error> {
    let d = drives_in(pool, RangeKind::Rated, car_id, w).await?;
    let c = charges_in(pool, RangeKind::Rated, car_id, w).await?;
    let acts: Vec<Activity> = d.iter().filter_map(Activity::from_drive).chain(c.iter().filter_map(Activity::from_charge)).collect();
    let span = acts.iter().map(|a| a.start).min().zip(acts.iter().map(|a| a.end).max());
    let states = match span {
        Some((a, b)) => states_between(pool, car_id, a, b).await?,
        None => Vec::new(),
    };
    let efficiency = car_efficiency(pool, car_id).await?;
    let periods = vampire::idle_periods(&acts, &states, efficiency, vampire::MIN_IDLE_HOURS, Utc::now());
    Ok(IdleData {
        rates: vampire::rates(&periods),
        periods,
        driving_kwh: d.iter().filter_map(|d| d.energy_kwh).sum(),
        charges: c.iter().map(|c| (c.energy_added_kwh, c.energy_used_kwh)).collect(),
    })
}

/// Range/SoC lost while parked, per idle period (≥ 1 h) and in total.
pub async fn vampire_drain(pool: &PgPool, car_id: i64, w: Window) -> Result<vampire::VampireDrain, sqlx::Error> {
    let x = idle_data(pool, car_id, w).await?;
    Ok(vampire::VampireDrain {
        car_id,
        min_hours: vampire::MIN_IDLE_HOURS,
        totals: vampire::totals(&x.periods),
        rates: x.rates,
        periods: x.periods.into_iter().rev().take(vampire::MAX_PERIODS).collect(),
    })
}

/// Energy breakdown: charging losses, driving, idle asleep/awake, other.
pub async fn energy_breakdown(pool: &PgPool, car_id: i64, w: Window) -> Result<vampire::EnergyBreakdown, sqlx::Error> {
    let x = idle_data(pool, car_id, w).await?;
    Ok(vampire::breakdown(car_id, w, &x.charges, x.driving_kwh, &x.periods, x.rates))
}

/// Earliest drive day in a list (limits the cached price rows read).
fn first_day(d: &[DriveSummary]) -> Option<chrono::NaiveDate> {
    d.iter().map(|d| d.start_date.0.date_naive()).min()
}

/// CO₂ and money saved vs the comparison gas car (per-drive weekly prices).
pub async fn savings(pool: &PgPool, app: Option<&crate::appdb::AppDb>, kv: &KvStore, car_id: i64, w: Window, s: &InsightSettings) -> Result<savings::Savings, sqlx::Error> {
    let rk = db::range_kind(pool).await?;
    let d = drives_in(pool, rk, car_id, w).await?;
    let c = charges_in(pool, rk, car_id, w).await?;
    let costed: Vec<savings::CostedKwh> =
        c.iter().map(|c| savings::CostedKwh { kwh: vampire::grid_kwh(c.energy_added_kwh, c.energy_used_kwh), cost: c.cost }).collect();
    let fuel = crate::fuel::context(pool, app, kv, Some(car_id), s, first_day(&d)).await;
    Ok(savings::compute(car_id, w, &recap::drive_km(&d), &costed, s, &fuel))
}

/// Monthly report or yearly recap.
pub async fn recap(pool: &PgPool, app: Option<&crate::appdb::AppDb>, kv: &KvStore, car_id: i64, period: Period, s: &InsightSettings) -> Result<recap::Recap, sqlx::Error> {
    let (from, to) = period.bounds();
    let w = (Some(from), Some(to));
    let rk = db::range_kind(pool).await?;
    let d = drives_in(pool, rk, car_id, w).await?;
    let c = charges_in(pool, rk, car_id, w).await?;
    let trips: Vec<trips::TripSummary> = {
        let mut all = trips::group(&d, &c, s).into_iter().map(|t| t.0).collect::<Vec<_>>();
        all.reverse();
        all
    };
    let idle = idle_data(pool, car_id, w).await?;
    let idle_kwh: f64 = idle.periods.iter().filter_map(|p| p.energy_kwh).filter(|e| *e > 0.0).sum();
    let fuel = crate::fuel::context(pool, app, kv, Some(car_id), s, first_day(&d)).await;
    Ok(recap::compute(car_id, period, &d, &c, &trips, idle_kwh, s, &fuel))
}

#[cfg(test)]
mod tests {
    use super::median;

    #[test]
    fn median_works() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[f64::NAN, 1.0]), Some(1.0));
    }
}
