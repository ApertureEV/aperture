use axum::{Extension, Json, extract::State};

use super::{ApiJson, Id};
use crate::{
    db::{self, cars},
    error::{ApiResult, AppError},
    mqtt::LiveState,
    auth::AuthUser,
    settings::{DeparturePlan, DeparturePlanInput},
    smart_charge::{self, SmartCharge, SmartChargePatch, SmartChargeSettings},
    state::AppState,
};

/// All cars in TeslaMate.
#[utoipa::path(get, path = "/api/v1/cars", tag = "cars", responses((status = 200, description = "Cars", body = Vec<cars::Car>)))]
pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<cars::Car>>> {
    Ok(Json(super::garage::load_cars(&st).await?))
}

/// The car's live state (MQTT, else the latest database row).
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/state",
    tag = "cars",
    params(("id" = i64, Path, minimum = 1, description = "Car id")),
    responses((status = 200, description = "Live state", body = LiveState), (status = 404, description = "No such car", body = crate::error::ErrorBody))
)]
pub async fn state(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<LiveState>> {
    let live = st.live.get(id).await;
    if let (None, Some(l)) = (st.db(), &live) {
        return Ok(Json(l.clone()));
    }
    let db_state = db::state::fallback(st.pool()?, id).await?;
    match (live, db_state) {
        // MQTT wins; the database only fills fields TeslaMate does not retain (TPMS).
        (Some(l), Some(d)) => Ok(Json(st.live.backfill(&d).await.unwrap_or(l))),
        (Some(l), None) => Ok(Json(l)),
        (None, Some(d)) => Ok(Json(d)),
        (None, None) => Err(AppError::not_found("no such car")),
    }
}

/// Lifetime totals for the overview.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/summary",
    tag = "cars",
    params(("id" = i64, Path, minimum = 1, description = "Car id")),
    responses((status = 200, description = "Summary", body = cars::CarSummary), (status = 404, description = "No such car", body = crate::error::ErrorBody))
)]
pub async fn summary(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<cars::CarSummary>> {
    let pool = st.pool()?;
    if !cars::exists(pool, id).await? {
        return Err(AppError::not_found("no such car"));
    }
    let rk = db::range_kind(pool).await?;
    Ok(Json(cars::summary(pool, st.app_db.as_ref(), rk, id).await?))
}

pub(super) async fn check_car(st: &AppState, id: i64) -> ApiResult<()> {
    // Without a DB we cannot verify the car; accept any positive id.
    if let Some(pool) = st.db() {
        if !cars::exists(pool, id).await? {
            return Err(AppError::not_found("no such car"));
        }
    } else if id <= 0 {
        return Err(AppError::not_found("no such car"));
    }
    Ok(())
}

/// The departure plan ("Time to go").
#[utoipa::path(get, path = "/api/v1/cars/{id}/departure", tag = "cars", params(("id" = i64, Path, minimum = 1, description = "Car id")), responses((status = 200, description = "Plan", body = DeparturePlan)))]
pub async fn get_departure(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<DeparturePlan>> {
    check_car(&st, id).await?;
    Ok(Json(DeparturePlan::load(&st.kv, id).await))
}

/// Save the departure plan (sends nothing to the car).
#[utoipa::path(
    put,
    path = "/api/v1/cars/{id}/departure",
    tag = "cars",
    params(("id" = i64, Path, minimum = 1, description = "Car id")),
    request_body = DeparturePlanInput,
    responses((status = 200, description = "The saved plan", body = DeparturePlan))
)]
pub async fn put_departure(
    State(st): State<AppState>,
    Id(id): Id,
    ApiJson(input): ApiJson<DeparturePlanInput>,
) -> ApiResult<Json<DeparturePlan>> {
    check_car(&st, id).await?;
    let plan = DeparturePlan::from_input(id, input).map_err(AppError::bad_request)?;
    let value = serde_json::to_value(&plan).map_err(|e| AppError::internal(e.to_string()))?;
    st.kv.put(&DeparturePlan::key(id), value).await;
    Ok(Json(plan))
}

/// Smart charge scheduling: settings, plan and status.
#[utoipa::path(get, path = "/api/v1/cars/{id}/smart-charge", tag = "cars", params(("id" = i64, Path, minimum = 1, description = "Car id")), responses((status = 200, description = "Smart charge", body = SmartCharge)))]
pub async fn get_smart_charge(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<SmartCharge>> {
    check_car(&st, id).await?;
    Ok(Json(smart_charge::view(&st, id, chrono::Utc::now()).await))
}

/// Change smart charge settings (automation needs `confirm: true`).
#[utoipa::path(
    put,
    path = "/api/v1/cars/{id}/smart-charge",
    tag = "cars",
    params(("id" = i64, Path, minimum = 1, description = "Car id")),
    request_body = SmartChargePatch,
    responses((status = 200, description = "Smart charge", body = SmartCharge))
)]
pub async fn put_smart_charge(
    State(st): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Id(id): Id,
    ApiJson(patch): ApiJson<SmartChargePatch>,
) -> ApiResult<Json<SmartCharge>> {
    check_car(&st, id).await?;
    let mut s = SmartChargeSettings::load(&st.kv, id).await;
    s.apply(patch, smart_charge::automation_available(&st), user.0, chrono::Utc::now())?;
    s.save(&st.kv).await;
    Ok(Json(smart_charge::view(&st, id, chrono::Utc::now()).await))
}
