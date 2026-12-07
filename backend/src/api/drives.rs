use axum::{Json, extract::State};
use serde::Deserialize;
use utoipa::IntoParams;

use super::{ApiQuery, BucketParam, Id, rules, window};
use crate::{
    db::{
        self, Page,
        drives::{self, DriveDetail, DriveFilter, DriveStats, DriveSummary},
    },
    error::{ApiResult, AppError},
    state::AppState,
};

/// `?from&to&limit&cursor&geofence_id` of a drive list.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct DriveListQuery {
    /// Inclusive start (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    /// Exclusive end (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    /// 1..500, default 50.
    #[garde(range(min = 1, max = 500))]
    #[param(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// Opaque `next_cursor` from the previous page.
    #[garde(length(max = 200), custom(rules::opt_text))]
    #[param(max_length = 200)]
    pub cursor: Option<String>,
    /// Only drives starting or ending in this geofence.
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub geofence_id: Option<i64>,
}

/// `?from&to&geofence_id&bucket` of drive statistics.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct DriveStatsQuery {
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub geofence_id: Option<i64>,
    /// Default `month`.
    #[garde(skip)]
    #[param(inline)]
    pub bucket: Option<BucketParam>,
}

/// Drives of a car, newest first.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/drives",
    tag = "drives",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), DriveListQuery),
    responses((status = 200, description = "A page of drives", body = Page<DriveSummary>))
)]
pub async fn list(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<DriveListQuery>) -> ApiResult<Json<Page<DriveSummary>>> {
    let (from, to) = window(&q.from, &q.to);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = DriveFilter { car_id: Some(car), from, to, geofence_id: q.geofence_id, ..Default::default() };
    Ok(Json(drives::list(pool, rk, &f, q.limit.unwrap_or(50), q.cursor.as_deref()).await?))
}

/// Drive totals and per-bucket series.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/drives/stats",
    tag = "drives",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), DriveStatsQuery),
    responses((status = 200, description = "Drive statistics", body = DriveStats))
)]
pub async fn stats(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<DriveStatsQuery>) -> ApiResult<Json<DriveStats>> {
    let (from, to) = window(&q.from, &q.to);
    let bucket = BucketParam::bucket(q.bucket);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = DriveFilter { car_id: Some(car), from, to, geofence_id: q.geofence_id, ..Default::default() };
    let all = drives::all(pool, rk, &f).await?;
    Ok(Json(drives::compute_stats(&all, bucket)))
}

/// One drive with its GPS path.
#[utoipa::path(
    get,
    path = "/api/v1/drives/{id}",
    tag = "drives",
    params(("id" = i64, Path, minimum = 1, description = "Drive id")),
    responses((status = 200, description = "The drive", body = DriveDetail), (status = 404, description = "No such drive", body = crate::error::ErrorBody))
)]
pub async fn detail(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<DriveDetail>> {
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let summary = drives::get(pool, rk, id).await?.ok_or_else(|| AppError::not_found("no such drive"))?;
    let path = drives::path(pool, id).await?;
    Ok(Json(DriveDetail { summary, path }))
}
