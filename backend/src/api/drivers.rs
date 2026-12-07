//! `/api/v1/drivers`: driver profiles (groundwork for clock-in/out). Thin wrappers over
//! `crate::drivers`. Drivers are data, not accounts: nothing here changes authentication.

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;

use super::{ApiJson, Id, rules};
use crate::{
    drivers::{
        self, Driver,
        store::{self, Refusal, StoreError},
    },
    error::{ApiResult, AppError, ErrorBody},
    state::AppState,
};

type Pool<'a> = &'a sqlx::PgPool;

/// Aperture's own database, with the driver tables created (once) unless `APERTURE_NO_MIGRATE`.
async fn pool(st: &AppState) -> ApiResult<Pool<'_>> {
    let pool = st.app_pool()?.pg();
    if !drivers::ensure_schema(pool, st.cfg.no_migrate).await {
        return Err(AppError::db_unavailable());
    }
    Ok(pool)
}

fn conflict(code: &'static str, message: &str) -> AppError {
    AppError::new(StatusCode::CONFLICT, code, message)
}

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Db(e) => e.into(),
            StoreError::Refused(r) => match r {
                Refusal::NoDriver => AppError::not_found("no such driver"),
                Refusal::DriverInactive => conflict("driver_inactive", "the driver is deactivated"),
                Refusal::DriverClockedIn => conflict("driver_clocked_in", "the driver is already clocked in"),
                Refusal::CarInUse => conflict("car_in_use", "the car already has a driver in that period"),
                Refusal::Overlap => conflict("assignment_overlap", "overlaps another assignment of this car or this driver"),
                Refusal::HasAssignments => conflict("driver_has_assignments", "the driver has assignments; deactivate instead"),
                Refusal::NotClockedIn => conflict("not_clocked_in", "the driver is not clocked in"),
                Refusal::EndBeforeStart => AppError::bad_request("`at` must be after the clock-in time"),
            },
        }
    }
}

fn clean(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

// ------------------------------------------------------------------ drivers

/// `POST` / `PUT /api/v1/drivers` body.
#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = DriverInput)]
pub struct DriverBody {
    /// 1..60 characters.
    #[garde(length(chars, min = 1, max = 60), custom(rules::name))]
    #[schema(min_length = 1, max_length = 60)]
    name: String,
    #[garde(length(chars, max = 500), custom(rules::opt_name))]
    #[schema(max_length = 500)]
    note: Option<String>,
    /// Reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today.
    #[garde(length(chars, max = 200), custom(rules::opt_name))]
    #[schema(max_length = 200)]
    login: Option<String>,
    /// Default `true`.
    #[garde(skip)]
    active: Option<bool>,
}

impl DriverBody {
    fn name(&self) -> ApiResult<&str> {
        let n = self.name.trim();
        if n.is_empty() { Err(AppError::bad_request("name must not be blank")) } else { Ok(n) }
    }
}

/// All drivers, active first, then by name.
#[utoipa::path(get, path = "/api/v1/drivers", tag = "drivers", responses((status = 200, description = "Drivers", body = Vec<Driver>)))]
pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<Driver>>> {
    let pool = pool(&st).await?;
    Ok(Json(drivers::with_current(pool, store::list_drivers(pool).await?).await?))
}

/// Add a driver profile.
#[utoipa::path(
    post,
    path = "/api/v1/drivers",
    tag = "drivers",
    request_body = DriverBody,
    responses((status = 201, description = "The new driver", body = Driver), (status = 400, description = "Invalid input", body = ErrorBody))
)]
pub async fn create(State(st): State<AppState>, ApiJson(b): ApiJson<DriverBody>) -> ApiResult<(StatusCode, Json<Driver>)> {
    let pool = pool(&st).await?;
    let row = store::insert_driver(pool, b.name()?, clean(&b.note), clean(&b.login), b.active.unwrap_or(true)).await?;
    Ok((StatusCode::CREATED, Json(drivers::driver_view(pool, row).await?)))
}

/// Replace a driver profile.
#[utoipa::path(
    put,
    path = "/api/v1/drivers/{id}",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Driver id")),
    request_body = DriverBody,
    responses((status = 200, description = "The driver", body = Driver), (status = 404, description = "No such driver", body = ErrorBody))
)]
pub async fn update(State(st): State<AppState>, Id(id): Id, ApiJson(b): ApiJson<DriverBody>) -> ApiResult<Json<Driver>> {
    let pool = pool(&st).await?;
    let row = store::update_driver(pool, id, b.name()?, clean(&b.note), clean(&b.login), b.active.unwrap_or(true))
        .await?
        .ok_or_else(|| AppError::not_found("no such driver"))?;
    Ok(Json(drivers::driver_view(pool, row).await?))
}

/// Delete a driver that has no assignments (deactivate it otherwise).
#[utoipa::path(
    delete,
    path = "/api/v1/drivers/{id}",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Driver id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No such driver", body = ErrorBody),
        (status = 409, description = "`driver_has_assignments`", body = ErrorBody)
    )
)]
pub async fn delete(State(st): State<AppState>, Id(id): Id) -> ApiResult<StatusCode> {
    let pool = pool(&st).await?;
    if store::delete_driver(pool, id).await? { Ok(StatusCode::NO_CONTENT) } else { Err(AppError::not_found("no such driver")) }
}
