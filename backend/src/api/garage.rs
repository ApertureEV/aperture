//! `PUT /api/v1/cars/:id/profile` and `/api/v1/garage/*`: Aperture-owned vehicle profiles and
//! combined statistics over several cars ("All vehicles").

use std::collections::HashMap;

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::IntoParams;

use super::{ApiJson, ApiQuery, BucketParam, Id, rules, window};
use crate::{
    db::{
        self,
        cars::{self, Car, GarageSummary},
        charges::{self, ChargeFilter, ChargeStats},
        drives::{self, DriveFilter, DriveStats},
        round,
    },
    error::{ApiResult, AppError},
    garage::{self, Profile, ProviderId},
    state::AppState,
};

const MAX_CARS: usize = 100;
const MAX_NICKNAME: usize = 40;
const MAX_NOTE: usize = 500;

/// Cars with their Aperture-owned profiles (the table is created on first use).
pub(super) async fn load_cars(st: &AppState) -> ApiResult<Vec<Car>> {
    let pool = st.pool()?;
    let mut list = cars::list(pool).await?;
    if let Some(app) = &st.app_db
        && st.vehicle.ensure_profiles(app, st.cfg.no_migrate).await
    {
        garage::apply_profiles(&mut list, Some(app)).await;
    }
    Ok(list)
}

// ------------------------------------------------------------ profile

fn clean(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn nickname_rule(v: &Option<String>, _: &()) -> garde::Result {
    let Some(s) = clean(v) else { return Ok(()) };
    if s.chars().count() > MAX_NICKNAME {
        return Err(garde::Error::new(format!("must be at most {MAX_NICKNAME} characters")));
    }
    if s.chars().any(char::is_control) {
        return Err(garde::Error::new("must not contain control characters"));
    }
    if super::has_angle_brackets(&s) {
        return Err(garde::Error::new(super::ANGLE_BRACKETS_MSG));
    }
    Ok(())
}

fn note_rule(v: &Option<String>, _: &()) -> garde::Result {
    let Some(s) = clean(v) else { return Ok(()) };
    if s.chars().count() > MAX_NOTE {
        return Err(garde::Error::new(format!("must be at most {MAX_NOTE} characters")));
    }
    if s.chars().any(|c| c.is_control() && c != '\n') {
        return Err(garde::Error::new("must not contain control characters"));
    }
    if super::has_angle_brackets(&s) {
        return Err(garde::Error::new(super::ANGLE_BRACKETS_MSG));
    }
    Ok(())
}

/// `PUT /api/v1/cars/{id}/profile` body.
#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = VehicleProfileInput)]
pub struct VehicleProfilePut {
    /// Trimmed; empty becomes null. At most 40 characters, no control characters, no `<` or `>`.
    #[garde(length(max = 400), custom(nickname_rule))]
    #[schema(value_type = Option<String>, max_length = 40)]
    nickname: Option<String>,
    /// Trimmed; empty becomes null. At most 500 characters; newlines allowed, other control characters
    /// and `<` / `>` not.
    #[garde(length(max = 4000), custom(note_rule))]
    #[schema(value_type = Option<String>, max_length = 500)]
    note: Option<String>,
}

/// Set the nickname and note of a car (stored by Aperture, never in TeslaMate).
#[utoipa::path(
    put,
    path = "/api/v1/cars/{id}/profile",
    tag = "cars",
    params(("id" = i64, Path, minimum = 1, description = "Car id")),
    request_body = VehicleProfilePut,
    responses(
        (status = 200, description = "The car with its new profile", body = Car),
        (status = 404, description = "No such car", body = crate::error::ErrorBody),
        (status = 503, description = "Profile storage unavailable", body = crate::error::ErrorBody)
    )
)]
pub async fn put_profile(State(st): State<AppState>, Id(id): Id, ApiJson(b): ApiJson<VehicleProfilePut>) -> ApiResult<Json<Car>> {
    let (pool, app) = st.pools()?;
    if !cars::exists(pool, id).await? {
        return Err(AppError::not_found("no such car"));
    }
    if !st.vehicle.ensure_profiles(app, st.cfg.no_migrate).await {
        return Err(AppError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "profile_store_unavailable",
            "vehicle profiles cannot be stored (aperture.vehicle_profiles is not available)",
        ));
    }
    let profile = Profile { nickname: clean(&b.nickname), note: clean(&b.note) };
    if let Err(e) = garage::save(app, ProviderId::Teslamate, id, &profile).await {
        tracing::warn!(error = %e, "saving vehicle profile failed");
        return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "profile_store_unavailable", "vehicle profile could not be saved"));
    }
    load_cars(&st).await?.into_iter().find(|c| c.id == id).map(Json).ok_or_else(|| AppError::not_found("no such car"))
}

// ------------------------------------------------------------ car_ids

fn car_ids_rule(v: &Option<String>, _: &()) -> garde::Result {
    match v.as_deref() {
        Some(s) if s.len() > 1200 || !s.bytes().all(|b| b.is_ascii_digit() || b == b',') => {
            Err(garde::Error::new("must be comma-separated positive integers"))
        }
        _ => Ok(()),
    }
}

/// Parses `car_ids` (comma-separated positive ids, at most 100 distinct) into a set.
fn parse_car_ids(raw: &str) -> Result<Vec<i64>, AppError> {
    let bad = || AppError::invalid_request("car_ids must be comma-separated positive integers");
    let mut ids: Vec<i64> = Vec::new();
    for part in raw.split(',') {
        let id: i64 = part.parse().map_err(|_| bad())?;
        if id <= 0 {
            return Err(bad());
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() > MAX_CARS {
            return Err(AppError::invalid_request(format!("car_ids lists more than {MAX_CARS} cars")));
        }
    }
    Ok(ids)
}

/// The cars selected by `car_ids` (all cars when absent or empty), in `Car[]` order.
async fn selected(st: &AppState, raw: &Option<String>) -> ApiResult<Vec<i64>> {
    let wanted = match raw.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => Some(parse_car_ids(s)?),
        None => None,
    };
    let all: Vec<i64> = load_cars(st).await?.into_iter().map(|c| c.id).collect();
    let Some(wanted) = wanted else {
        return Ok(all.into_iter().take(MAX_CARS).collect());
    };
    if wanted.iter().any(|w| !all.contains(w)) {
        return Err(AppError::not_found("no such car"));
    }
    Ok(all.into_iter().filter(|id| wanted.contains(id)).collect())
}

// ------------------------------------------------------------ summary

/// `?car_ids` of the garage summary.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct GarageQuery {
    /// Comma-separated car ids (at most 100, duplicates ignored); default every car.
    #[garde(custom(car_ids_rule))]
    #[param(value_type = Option<String>, max_length = 1200, example = "1,2")]
    pub car_ids: Option<String>,
}

/// Combined lifetime and last-30-days totals over several cars, and per car.
#[utoipa::path(
    get,
    path = "/api/v1/garage/summary",
    tag = "garage",
    params(GarageQuery),
    responses(
        (status = 200, description = "Garage summary", body = GarageSummary),
        (status = 400, description = "Malformed car_ids", body = crate::error::ErrorBody),
        (status = 404, description = "A listed id is not a car", body = crate::error::ErrorBody)
    )
)]
pub async fn summary(State(st): State<AppState>, ApiQuery(q): ApiQuery<GarageQuery>) -> ApiResult<Json<GarageSummary>> {
    let ids = selected(&st, &q.car_ids).await?;
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    Ok(Json(cars::garage_summary(pool, rk, &ids).await?))
}

// ------------------------------------------------------------ stats

/// `?car_ids&from&to&bucket` of the garage statistics.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct GarageStatsQuery {
    /// Comma-separated car ids (at most 100, duplicates ignored); default every car.
    #[garde(custom(car_ids_rule))]
    #[param(value_type = Option<String>, max_length = 1200, example = "1,2")]
    pub car_ids: Option<String>,
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    /// Default `month`.
    #[garde(skip)]
    #[param(inline)]
    pub bucket: Option<BucketParam>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageDriveCar {
    pub car_id: i64,
    pub drives: u64,
    pub distance_km: f64,
    pub duration_min: f64,
    pub energy_kwh: f64,
    pub efficiency_wh_km: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageDriveStats {
    #[serde(flatten)]
    pub stats: DriveStats,
    pub car_ids: Vec<i64>,
    pub by_car: Vec<GarageDriveCar>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageChargeCar {
    pub car_id: i64,
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub avg_cost_per_kwh: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageChargeStats {
    #[serde(flatten)]
    pub stats: ChargeStats,
    pub car_ids: Vec<i64>,
    pub by_car: Vec<GarageChargeCar>,
}

/// Drive statistics over several cars (same rules as the per-car stats).
#[utoipa::path(
    get,
    path = "/api/v1/garage/drives/stats",
    tag = "garage",
    params(GarageStatsQuery),
    responses(
        (status = 200, description = "Drive statistics", body = GarageDriveStats),
        (status = 400, description = "Malformed car_ids", body = crate::error::ErrorBody),
        (status = 404, description = "A listed id is not a car", body = crate::error::ErrorBody)
    )
)]
pub async fn drive_stats(State(st): State<AppState>, ApiQuery(q): ApiQuery<GarageStatsQuery>) -> ApiResult<Json<GarageDriveStats>> {
    let ids = selected(&st, &q.car_ids).await?;
    let (from, to) = window(&q.from, &q.to);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = DriveFilter { car_ids: Some(ids.clone()), from, to, ..Default::default() };
    let all = drives::all(pool, rk, &f).await?;
    let bucket = BucketParam::bucket(q.bucket);
    let mut per: HashMap<i64, Vec<drives::DriveSummary>> = HashMap::new();
    for d in &all {
        per.entry(d.car_id).or_default().push(d.clone());
    }
    let by_car = ids
        .iter()
        .map(|&car_id| {
            let t = drives::compute_stats(per.get(&car_id).map_or(&[], Vec::as_slice), bucket).totals;
            GarageDriveCar {
                car_id,
                drives: t.drives,
                distance_km: t.distance_km,
                duration_min: round(t.duration_min, 1),
                energy_kwh: t.energy_kwh,
                efficiency_wh_km: t.efficiency_wh_km,
            }
        })
        .collect();
    Ok(Json(GarageDriveStats { stats: drives::compute_stats(&all, bucket), car_ids: ids, by_car }))
}

/// Charging statistics over several cars (same rules as the per-car stats).
#[utoipa::path(
    get,
    path = "/api/v1/garage/charges/stats",
    tag = "garage",
    params(GarageStatsQuery),
    responses(
        (status = 200, description = "Charging statistics", body = GarageChargeStats),
        (status = 400, description = "Malformed car_ids", body = crate::error::ErrorBody),
        (status = 404, description = "A listed id is not a car", body = crate::error::ErrorBody)
    )
)]
pub async fn charge_stats(State(st): State<AppState>, ApiQuery(q): ApiQuery<GarageStatsQuery>) -> ApiResult<Json<GarageChargeStats>> {
    let ids = selected(&st, &q.car_ids).await?;
    let (from, to) = window(&q.from, &q.to);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = ChargeFilter { car_ids: Some(ids.clone()), from, to, ..Default::default() };
    let all = charges::all(pool, rk, &f).await?;
    let bucket = BucketParam::bucket(q.bucket);
    let mut per: HashMap<i64, Vec<charges::ChargeSummary>> = HashMap::new();
    for c in &all {
        per.entry(c.car_id).or_default().push(c.clone());
    }
    let by_car = ids
        .iter()
        .map(|&car_id| {
            let t = charges::compute_stats(per.get(&car_id).map_or(&[], Vec::as_slice), bucket).totals;
            GarageChargeCar {
                car_id,
                sessions: t.sessions,
                energy_added_kwh: t.energy_added_kwh,
                cost: t.cost,
                avg_cost_per_kwh: t.avg_cost_per_kwh,
            }
        })
        .collect();
    Ok(Json(GarageChargeStats { stats: charges::compute_stats(&all, bucket), car_ids: ids, by_car }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn car_ids_parse() {
        assert_eq!(parse_car_ids("2,1,2").unwrap(), vec![2, 1]);
        for bad in ["", "1,,2", "0", "1,", ",1", "-1", "a", "99999999999999999999"] {
            assert!(parse_car_ids(bad).is_err(), "{bad}");
        }
        let many = (1..=101).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        assert!(parse_car_ids(&many).is_err());
    }

    #[test]
    fn profile_rules() {
        assert!(nickname_rule(&Some("  Steve's  ".into()), &()).is_ok());
        assert!(nickname_rule(&Some("x".repeat(41)), &()).is_err());
        assert!(nickname_rule(&Some("a\nb".into()), &()).is_err());
        assert!(note_rule(&Some("a\nb".into()), &()).is_ok());
        assert!(note_rule(&Some("a\tb".into()), &()).is_err());
        assert!(note_rule(&Some("x".repeat(501)), &()).is_err());
    }
}
