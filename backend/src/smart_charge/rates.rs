//! The planner's link to the tariff module: per-geofence time-of-use schedules
//! (`aperture.geofence_tariffs`, see `crate::tariff`).

use std::sync::Arc;

use crate::tariff::{Rate, RateSchedule};

/// The enabled rate schedule of a geofence, if it has one.
pub async fn for_geofence(st: &crate::state::AppState, geofence_id: i64) -> Option<Arc<RateSchedule>> {
    let pool = st.app_db.as_ref()?;
    crate::tariff::store::enabled_schedule(pool, geofence_id).await.map(Arc::new)
}

/// Effective price per kWh when charging at `power_kw` (per-minute rates converted).
pub fn per_kwh(rate: Rate, power_kw: f64) -> f64 {
    rate.per_kwh_at(power_kw).unwrap_or(f64::INFINITY)
}
