//! `/api/v1/drivers*` and `/api/v1/cars/:id/driver`: driver profiles and clock-in/out
//! assignments (groundwork). Thin wrappers over `crate::drivers`; writes record the
//! authenticated user. Drivers are data, not accounts: nothing here changes authentication.

use axum::{Extension, Json, extract::State, http::StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use utoipa::IntoParams;

use super::{ApiJson, ApiOptionalJson, ApiQuery, Id, cars::check_car, rules};
use crate::{
    auth::AuthUser,
    drivers::{
        self, CarDriver, Driver, DriverAssignment, SOURCE_TESLAMATE,
        store::{self, Refusal, StoreError},
    },
    error::{ApiResult, AppError, ErrorBody},
    state::AppState,
    time::parse_iso,
};

/// How far a clock-in may lie in the future (clock skew between a kiosk and the server).
const FUTURE_SLACK_MINUTES: i64 = 2;
const DEFAULT_LIMIT: i64 = 50;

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

/// A required ISO-8601 timestamp, at most 40 characters.
fn iso_required(v: &str, _: &()) -> garde::Result {
    if v.len() > 40 || parse_iso(v).is_none() {
        return Err(garde::Error::new("must be an ISO-8601 timestamp"));
    }
    Ok(())
}

fn ts(v: &str) -> DateTime<Utc> {
    parse_iso(v).unwrap_or_else(Utc::now) // validated by `iso_required` / `rules::iso`
}

fn opt_ts(v: &Option<String>) -> Option<DateTime<Utc>> {
    v.as_deref().filter(|s| !s.is_empty()).and_then(parse_iso)
}

fn clean(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn actor(user: &AuthUser) -> &str {
    user.0.as_deref().unwrap_or("owner")
}

fn not_in_future(at: DateTime<Utc>) -> ApiResult<()> {
    if at > Utc::now() + Duration::minutes(FUTURE_SLACK_MINUTES) {
        return Err(AppError::bad_request("`at` must not be in the future"));
    }
    Ok(())
}

// ------------------------------------------------------------------ drivers

/// `POST` / `PUT /api/v1/drivers` body.
#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = DriverInput)]
pub struct DriverBody {
    /// 1..60 characters.
    #[garde(length(chars, min = 1, max = 60), custom(rules::text))]
    #[schema(min_length = 1, max_length = 60)]
    name: String,
    #[garde(length(chars, max = 500), custom(rules::opt_text))]
    #[schema(max_length = 500)]
    note: Option<String>,
    /// Reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today.
    #[garde(length(chars, max = 200), custom(rules::opt_text))]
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

// ------------------------------------------------------------------ clock in / out

/// `POST /api/v1/drivers/{id}/clock-in` body.
#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = ClockInInput)]
pub struct ClockInBody {
    #[garde(range(min = 1))]
    #[schema(minimum = 1)]
    car_id: i64,
    /// Default now; not in the future (2 minutes of slack).
    #[garde(custom(rules::iso))]
    #[schema(value_type = Option<String>, format = DateTime, max_length = 40)]
    at: Option<String>,
    #[garde(length(chars, max = 500), custom(rules::opt_text))]
    #[schema(max_length = 500)]
    note: Option<String>,
}

/// Start a driver's shift on a car.
#[utoipa::path(
    post,
    path = "/api/v1/drivers/{id}/clock-in",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Driver id")),
    request_body = ClockInBody,
    responses(
        (status = 201, description = "The open assignment", body = DriverAssignment),
        (status = 404, description = "No such driver or car", body = ErrorBody),
        (status = 409, description = "`driver_clocked_in`, `car_in_use`, `driver_inactive` or `assignment_overlap`", body = ErrorBody)
    )
)]
pub async fn clock_in(
    State(st): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Id(id): Id,
    ApiJson(b): ApiJson<ClockInBody>,
) -> ApiResult<(StatusCode, Json<DriverAssignment>)> {
    let pool = pool(&st).await?;
    let at = opt_ts(&b.at).unwrap_or_else(Utc::now);
    not_in_future(at)?;
    store::get_driver(pool, id).await?.ok_or_else(|| AppError::not_found("no such driver"))?;
    check_car(&st, b.car_id).await?;
    let row = store::clock_in(pool, id, b.car_id, SOURCE_TESLAMATE, at, clean(&b.note), actor(&user)).await?;
    tracing::info!(driver = id, car = b.car_id, "driver clocked in");
    Ok((StatusCode::CREATED, Json(row.into())))
}

/// `POST /api/v1/drivers/{id}/clock-out` body (may be empty).
#[derive(Deserialize, Default, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = ClockOutInput)]
pub struct ClockOutBody {
    /// Default now; must be after the clock-in time.
    #[garde(custom(rules::iso))]
    #[schema(value_type = Option<String>, format = DateTime, max_length = 40)]
    at: Option<String>,
}

/// End a driver's open shift.
#[utoipa::path(
    post,
    path = "/api/v1/drivers/{id}/clock-out",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Driver id")),
    request_body(content = Option<ClockOutBody>, description = "Optional"),
    responses(
        (status = 200, description = "The closed assignment", body = DriverAssignment),
        (status = 404, description = "No such driver", body = ErrorBody),
        (status = 409, description = "`not_clocked_in`", body = ErrorBody)
    )
)]
pub async fn clock_out(State(st): State<AppState>, Id(id): Id, ApiOptionalJson(b): ApiOptionalJson<ClockOutBody>) -> ApiResult<Json<DriverAssignment>> {
    let pool = pool(&st).await?;
    let row = store::clock_out(pool, id, opt_ts(&b.at)).await?;
    tracing::info!(driver = id, car = row.car_id, "driver clocked out");
    Ok(Json(row.into()))
}

// ------------------------------------------------------------------ assignments

/// `?driver_id&car_id&from&to&limit` of the assignment list.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct AssignmentListQuery {
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub driver_id: Option<i64>,
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub car_id: Option<i64>,
    /// Only assignments ending after this instant (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    /// Only assignments starting before this instant (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    /// 1..500, default 50.
    #[garde(range(min = 1, max = 500))]
    #[param(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct AssignmentList {
    pub items: Vec<DriverAssignment>,
}

/// Assignments overlapping the window, newest start first.
#[utoipa::path(
    get,
    path = "/api/v1/drivers/assignments",
    tag = "drivers",
    params(AssignmentListQuery),
    responses((status = 200, description = "Assignments", body = AssignmentList))
)]
pub async fn list_assignments(State(st): State<AppState>, ApiQuery(q): ApiQuery<AssignmentListQuery>) -> ApiResult<Json<AssignmentList>> {
    let pool = pool(&st).await?;
    let rows = store::list_assignments(pool, q.driver_id, q.car_id, opt_ts(&q.from), opt_ts(&q.to), q.limit.unwrap_or(DEFAULT_LIMIT)).await?;
    Ok(Json(AssignmentList { items: rows.into_iter().map(Into::into).collect() }))
}

/// `POST /api/v1/drivers/assignments` body (manual backfill).
#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = AssignmentInput)]
pub struct AssignmentBody {
    #[garde(range(min = 1))]
    #[schema(minimum = 1)]
    driver_id: i64,
    #[garde(range(min = 1))]
    #[schema(minimum = 1)]
    car_id: i64,
    #[garde(custom(iso_required))]
    #[schema(value_type = String, format = DateTime, max_length = 40)]
    start: String,
    /// After `start`.
    #[garde(custom(iso_required))]
    #[schema(value_type = String, format = DateTime, max_length = 40)]
    end: String,
    #[garde(length(chars, max = 500), custom(rules::opt_text))]
    #[schema(max_length = 500)]
    note: Option<String>,
}

/// Record a finished assignment by hand.
#[utoipa::path(
    post,
    path = "/api/v1/drivers/assignments",
    tag = "drivers",
    request_body = AssignmentBody,
    responses(
        (status = 201, description = "The assignment", body = DriverAssignment),
        (status = 400, description = "Invalid input (end not after start)", body = ErrorBody),
        (status = 404, description = "No such driver or car", body = ErrorBody),
        (status = 409, description = "`assignment_overlap`", body = ErrorBody)
    )
)]
pub async fn create_assignment(
    State(st): State<AppState>,
    Extension(user): Extension<AuthUser>,
    ApiJson(b): ApiJson<AssignmentBody>,
) -> ApiResult<(StatusCode, Json<DriverAssignment>)> {
    let pool = pool(&st).await?;
    let (start, end) = (ts(&b.start), ts(&b.end));
    if end <= start {
        return Err(AppError::bad_request("`end` must be after `start`"));
    }
    store::get_driver(pool, b.driver_id).await?.ok_or_else(|| AppError::not_found("no such driver"))?;
    check_car(&st, b.car_id).await?;
    let row = store::backfill(pool, b.driver_id, b.car_id, SOURCE_TESLAMATE, start, end, clean(&b.note), actor(&user)).await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

/// Delete an assignment.
#[utoipa::path(
    delete,
    path = "/api/v1/drivers/assignments/{id}",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Assignment id")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "No such assignment", body = ErrorBody))
)]
pub async fn delete_assignment(State(st): State<AppState>, Id(id): Id) -> ApiResult<StatusCode> {
    let pool = pool(&st).await?;
    if store::delete_assignment(pool, id).await? { Ok(StatusCode::NO_CONTENT) } else { Err(AppError::not_found("no such assignment")) }
}

// ------------------------------------------------------------------ who drove

/// `?at=` of the car's driver lookup.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct AtQuery {
    /// ISO-8601 instant; default now.
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub at: Option<String>,
}

/// Who had the car at an instant.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/driver",
    tag = "drivers",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), AtQuery),
    responses((status = 200, description = "Driver and assignment (both null when nobody was assigned)", body = CarDriver), (status = 404, description = "No such car", body = ErrorBody))
)]
pub async fn car_driver(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<AtQuery>) -> ApiResult<Json<CarDriver>> {
    check_car(&st, car).await?;
    let pool = pool(&st).await?;
    let at = opt_ts(&q.at).unwrap_or_else(Utc::now);
    let assignment = store::assignment_at(pool, car, at).await?;
    let driver = match &assignment {
        Some(a) => match store::get_driver(pool, a.driver_id).await? {
            Some(d) => Some(drivers::driver_view(pool, d).await?),
            None => None,
        },
        None => None,
    };
    Ok(Json(CarDriver { car_id: car, at, driver, assignment: assignment.map(Into::into) }))
}
