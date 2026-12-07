//! `/api/v1/insights/*`, `/api/v1/cars/:id/insights/*`, `/api/v1/cars/:id/trips`, `/api/v1/trips/:id`.
//! Thin wrappers over the service functions in `crate::insights`.

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use utoipa::IntoParams;

use super::{ApiJson, ApiQuery, Id, WindowQuery};
use crate::{
    db::cars,
    error::{ApiResult, AppError},
    fuel::{self, FuelStatus},
    secrets_file::{EIA_API_KEY, SecretsError},
    insights::{
        self, InsightSettings, Period,
        battery::BatteryHealth,
        recap::Recap,
        savings::Savings,
        settings::{InsightSettingsPatch, VehicleMode},
        trips::{TripDetail, TripList},
        vampire::{EnergyBreakdown, VampireDrain},
    },
    state::AppState,
};

/// Insights settings (trip detection, CO₂, the comparison car, fuel prices).
#[utoipa::path(get, path = "/api/v1/insights/settings", tag = "insights", responses((status = 200, description = "Settings", body = InsightSettings)))]
pub async fn get_settings(State(st): State<AppState>) -> Json<InsightSettings> {
    Json(InsightSettings::load(&st.kv).await)
}

/// Change insights settings.
#[utoipa::path(
    put,
    path = "/api/v1/insights/settings",
    tag = "insights",
    request_body = InsightSettingsPatch,
    responses((status = 200, description = "The new settings", body = InsightSettings))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(p): ApiJson<InsightSettingsPatch>) -> ApiResult<Json<InsightSettings>> {
    p.validate().map_err(AppError::bad_request)?;
    let mut s = InsightSettings::load(&st.kv).await;
    let before = s;
    s.apply(&p);
    if s.vehicle_mode == VehicleMode::Class && s.vehicle_class.is_none() {
        return Err(AppError::bad_request("pick a vehicle_class for vehicle_mode \"class\""));
    }
    s.save(&st.kv).await;
    fuel::sync_egress(&s);
    let fetch_changed = (s.eia_enabled && (!before.eia_enabled || s.eia_area != before.eia_area))
        || (s.ecb_enabled && !before.ecb_enabled);
    if fetch_changed {
        st.fuel.wake(false);
    }
    Ok(Json(s))
}

#[derive(Deserialize, Debug, Default, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct FuelQuery {
    /// Price the comparison for this car.
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub car_id: Option<i64>,
}

/// Fuel price status (EIA / ECB, opt-in) and the price in use.
#[utoipa::path(get, path = "/api/v1/insights/fuel", tag = "insights", params(FuelQuery), responses((status = 200, description = "Fuel status", body = FuelStatus)))]
pub async fn get_fuel(State(st): State<AppState>, ApiQuery(q): ApiQuery<FuelQuery>) -> Json<FuelStatus> {
    Json(fuel::status(&st, q.car_id).await)
}

#[derive(Deserialize, Default, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = FuelInput)]
pub struct FuelPatch {
    /// Write-only. Saved to `secrets.age`, never returned.
    #[garde(length(min = 1, max = 256), custom(super::rules::opt_text))]
    #[schema(min_length = 1, max_length = 256, write_only)]
    pub eia_api_key: Option<String>,
    #[garde(skip)]
    pub clear_eia_key: Option<bool>,
}

impl std::fmt::Debug for FuelPatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FuelPatch")
            .field("eia_api_key", &self.eia_api_key.as_ref().map(|_| "<redacted>"))
            .field("clear_eia_key", &self.clear_eia_key)
            .finish()
    }
}

/// Save or clear the EIA API key.
#[utoipa::path(
    put,
    path = "/api/v1/insights/fuel",
    tag = "insights",
    request_body = FuelPatch,
    responses((status = 200, description = "Fuel status", body = FuelStatus), (status = 409, description = "`env_only`, `key_set_via_env` or `state_not_writable`", body = crate::error::ErrorBody))
)]
pub async fn put_fuel(State(st): State<AppState>, ApiJson(p): ApiJson<FuelPatch>) -> ApiResult<Json<FuelStatus>> {
    let clear = p.clear_eia_key == Some(true);
    if clear && p.eia_api_key.is_some() {
        return Err(AppError::bad_request("send either eia_api_key or clear_eia_key, not both"));
    }
    if p.eia_api_key.is_some() || clear {
        crate::secrets_file::ensure_ui_secrets(&st.cfg, EIA_API_KEY)?;
        if st.cfg.eia_api_key.is_some() {
            return Err(AppError::new(
                StatusCode::CONFLICT,
                "key_set_via_env",
                "The EIA API key is set via the APERTURE_EIA_API_KEY environment variable",
            ));
        }
        let value = p.eia_api_key.as_deref().map(str::trim).map(str::to_string);
        let secrets = st.secrets.clone();
        let res = tokio::task::spawn_blocking(move || secrets.set(EIA_API_KEY, value.as_deref()))
            .await
            .map_err(|_| AppError::internal("internal error"))?;
        match res {
            Ok(()) => {}
            Err(SecretsError::NotWritable) => {
                return Err(AppError::new(
                    StatusCode::CONFLICT,
                    "state_not_writable",
                    format!("Mount a volume at {} to save keys from Settings, or set APERTURE_EIA_API_KEY", st.cfg.state_dir.display()),
                ));
            }
            Err(SecretsError::Invalid(m)) => return Err(AppError::bad_request(m)),
            Err(e) => return Err(crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error"))),
        }
        tracing::info!(action = if clear { "cleared" } else { "saved" }, "EIA API key updated in secrets.age");
        if !clear {
            st.fuel.wake(true);
        }
    }
    Ok(Json(fuel::status(&st, None).await))
}

/// Fetches now in the background (ignores the once-a-day limit).
/// Fetch fuel prices now (in the background).
#[utoipa::path(post, path = "/api/v1/insights/fuel/sync", tag = "insights", responses((status = 202, description = "Started", body = FuelStatus)))]
pub async fn sync_fuel(State(st): State<AppState>) -> (StatusCode, Json<FuelStatus>) {
    st.fuel.wake(true);
    (StatusCode::ACCEPTED, Json(fuel::status(&st, None).await))
}

async fn car_pool(st: &AppState, id: i64) -> ApiResult<&sqlx::PgPool> {
    let pool = st.pool()?;
    if !cars::exists(pool, id).await? {
        return Err(AppError::not_found("no such car"));
    }
    Ok(pool)
}

/// Battery health (capacity trend, degradation).
#[utoipa::path(get, path = "/api/v1/cars/{id}/insights/battery", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id")), responses((status = 200, description = "Battery health", body = BatteryHealth)))]
pub async fn battery(State(st): State<AppState>, Id(car): Id) -> ApiResult<Json<BatteryHealth>> {
    let pool = car_pool(&st, car).await?;
    Ok(Json(insights::battery_health(pool, st.app_db.as_ref(), car).await?))
}

/// Vampire drain while parked.
#[utoipa::path(get, path = "/api/v1/cars/{id}/insights/vampire", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id"), WindowQuery), responses((status = 200, description = "Vampire drain", body = VampireDrain)))]
pub async fn vampire(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<WindowQuery>) -> ApiResult<Json<VampireDrain>> {
    let w = q.window();
    let pool = car_pool(&st, car).await?;
    Ok(Json(insights::vampire_drain(pool, car, w).await?))
}

/// Where the energy went (driving, parked, climate).
#[utoipa::path(get, path = "/api/v1/cars/{id}/insights/energy", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id"), WindowQuery), responses((status = 200, description = "Energy breakdown", body = EnergyBreakdown)))]
pub async fn energy(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<WindowQuery>) -> ApiResult<Json<EnergyBreakdown>> {
    let w = q.window();
    let pool = car_pool(&st, car).await?;
    Ok(Json(insights::energy_breakdown(pool, car, w).await?))
}

/// Savings against the comparison car.
#[utoipa::path(get, path = "/api/v1/cars/{id}/insights/savings", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id"), WindowQuery), responses((status = 200, description = "Savings", body = Savings)))]
pub async fn savings(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<WindowQuery>) -> ApiResult<Json<Savings>> {
    let w = q.window();
    let pool = car_pool(&st, car).await?;
    let s = InsightSettings::load(&st.kv).await;
    Ok(Json(insights::savings(pool, st.app_db.as_ref(), &st.kv, car, w, &s).await?))
}

/// Exactly one of `year` or `month`.
#[derive(Deserialize, Debug, Default, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct RecapQuery {
    /// `YYYY` (2000..2100).
    #[garde(length(max = 4))]
    #[param(pattern = "^[0-9]{4}$")]
    pub year: Option<String>,
    /// `YYYY-MM`.
    #[garde(length(max = 7))]
    #[param(pattern = "^[0-9]{4}-[0-9]{2}$")]
    pub month: Option<String>,
}

/// A year or month in review.
#[utoipa::path(get, path = "/api/v1/cars/{id}/insights/recap", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id"), RecapQuery), responses((status = 200, description = "Recap", body = Recap)))]
pub async fn recap(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<RecapQuery>) -> ApiResult<Json<Recap>> {
    let period = Period::parse(q.year.as_deref(), q.month.as_deref()).map_err(AppError::bad_request)?;
    let pool = car_pool(&st, car).await?;
    let s = InsightSettings::load(&st.kv).await;
    Ok(Json(insights::recap(pool, st.app_db.as_ref(), &st.kv, car, period, &s).await?))
}

/// Trips (drives joined into journeys).
#[utoipa::path(get, path = "/api/v1/cars/{id}/trips", tag = "insights", params(("id" = i64, Path, minimum = 1, description = "Car id"), WindowQuery), responses((status = 200, description = "Trips", body = TripList)))]
pub async fn trips(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<WindowQuery>) -> ApiResult<Json<TripList>> {
    let (from, to) = q.window();
    let pool = car_pool(&st, car).await?;
    let s = InsightSettings::load(&st.kv).await;
    Ok(Json(TripList { items: insights::list_trips(pool, car, from, to, &s).await? }))
}

/// One trip, by the id of its first drive.
#[utoipa::path(
    get,
    path = "/api/v1/trips/{id}",
    tag = "insights",
    params(("id" = i64, Path, minimum = 1, description = "Id of the trip's first drive")),
    responses((status = 200, description = "The trip", body = TripDetail), (status = 404, description = "No trip starts with this drive", body = crate::error::ErrorBody))
)]
pub async fn trip(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<TripDetail>> {
    let pool = st.pool()?;
    let s = InsightSettings::load(&st.kv).await;
    insights::trip_detail(pool, id, &s).await?.map(Json).ok_or_else(|| AppError::not_found("no trip starts with this drive"))
}
