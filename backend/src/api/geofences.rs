use axum::{Json, extract::State, http::StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::{ApiJson, Id, rules};
use crate::{
    appdb::Tx2,
    db::{
        self,
        geofences::{self, Geofence, GeofenceImpact, GeofenceInput, RecalcOptions, RecalcResult},
    },
    error::{ApiResult, AppError},
    geofence_backend::GeofenceBackend,
    state::AppState,
    tariff::{Rate, RateSchedule, store::GeofenceTariff},
    time::{Ts, parse_iso},
};

/// All geofences with usage stats and tariffs.
#[utoipa::path(get, path = "/api/v1/geofences", tag = "geofences", responses((status = 200, description = "Geofences", body = Vec<Geofence>)))]
pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<Geofence>>> {
    let (pool, app) = st.pools()?;
    let mut list = geofences::list(pool, app).await?;
    GeofenceBackend::of(&st).await.annotate(&st, &mut list).await?;
    Ok(Json(list))
}

/// One geofence with its origin, after a write.
async fn fetch(st: &AppState, b: GeofenceBackend, id: i64) -> ApiResult<Geofence> {
    let (pool, app) = st.pools()?;
    let mut g = geofences::get(pool, app, id).await?.ok_or_else(|| AppError::not_found("no such geofence"))?;
    b.annotate(st, std::slice::from_mut(&mut g)).await?;
    Ok(g)
}


/// Create a geofence (in TeslaMate's table; in a synced mirror in TeslaMate first).
#[utoipa::path(
    post,
    path = "/api/v1/geofences",
    tag = "geofences",
    request_body = GeofenceInput,
    responses(
        (status = 201, description = "Created", body = Geofence),
        (status = 409, description = "`geofences_read_only`: writes are off in the TeslaMateApi (synced mirror)", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed (synced mirror)", body = crate::error::ErrorBody)
    )
)]
pub async fn create(State(st): State<AppState>, ApiJson(i): ApiJson<GeofenceInput>) -> ApiResult<(StatusCode, Json<Geofence>)> {
    i.validate().map_err(AppError::bad_request)?;
    let (pool, app) = st.pools()?;
    let b = GeofenceBackend::of(&st).await;
    let mut tx = Tx2::begin(pool, app).await?;
    let id = b.create_in(&st, &mut tx, &i).await?;
    tx.commit(crate::appdb::CommitOrder::TmFirst).await?;
    b.after_commit(&st).await;
    Ok((StatusCode::CREATED, Json(fetch(&st, b, id).await?)))
}

/// Update a geofence.
#[utoipa::path(
    put,
    path = "/api/v1/geofences/{id}",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    request_body = GeofenceInput,
    responses(
        (status = 200, description = "Updated", body = Geofence),
        (status = 404, description = "No such geofence", body = crate::error::ErrorBody),
        (status = 409, description = "`geofences_read_only`: writes are off in the TeslaMateApi (synced mirror)", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed (synced mirror)", body = crate::error::ErrorBody)
    )
)]
pub async fn update(State(st): State<AppState>, Id(id): Id, ApiJson(i): ApiJson<GeofenceInput>) -> ApiResult<Json<Geofence>> {
    i.validate().map_err(AppError::bad_request)?;
    let (pool, app) = st.pools()?;
    let b = GeofenceBackend::of(&st).await;
    let mut tx = Tx2::begin(pool, app).await?;
    if !b.update_in(&st, &mut tx, id, &i).await? {
        return Err(AppError::not_found("no such geofence"));
    }
    tx.commit(geofences::UPDATE_COMMIT_ORDER).await?;
    Ok(Json(fetch(&st, b, id).await?))
}

/// Delete a geofence.
#[utoipa::path(
    delete,
    path = "/api/v1/geofences/{id}",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No such geofence", body = crate::error::ErrorBody),
        (status = 409, description = "`geofences_read_only`: writes are off in the TeslaMateApi (synced mirror)", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed (synced mirror)", body = crate::error::ErrorBody)
    )
)]
pub async fn delete(State(st): State<AppState>, Id(id): Id) -> ApiResult<StatusCode> {
    let (pool, app) = st.pools()?;
    let b = GeofenceBackend::of(&st).await;
    let mut tx = Tx2::begin(pool, app).await?;
    if !b.delete_in(&st, &mut tx, id).await? {
        return Err(AppError::not_found("no such geofence"));
    }
    tx.commit(geofences::DELETE_COMMIT_ORDER).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Copy an Aperture-only geofence to TeslaMate (synced mirror only); adopts TeslaMate's id.
#[utoipa::path(
    post,
    path = "/api/v1/geofences/{id}/copy-to-teslamate",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    responses(
        (status = 200, description = "The geofence under TeslaMate's id", body = Geofence),
        (status = 404, description = "No such geofence", body = crate::error::ErrorBody),
        (status = 409, description = "`geofence_sync_unavailable` / `geofences_read_only` / `already_in_teslamate`", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed", body = crate::error::ErrorBody)
    )
)]
pub async fn copy_to_teslamate(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<Geofence>> {
    let b = GeofenceBackend::of(&st).await;
    let new = b.copy_to_teslamate(&st, id).await?;
    Ok(Json(fetch(&st, b, new).await?))
}

/// What a geofence (draft) would match: charges and drive ends. Changes nothing.
#[utoipa::path(post, path = "/api/v1/geofences/impact", tag = "geofences", request_body = GeofenceInput, responses((status = 200, description = "Impact", body = GeofenceImpact)))]
pub async fn impact(State(st): State<AppState>, ApiJson(i): ApiJson<GeofenceInput>) -> ApiResult<Json<GeofenceImpact>> {
    i.validate().map_err(AppError::bad_request)?;
    Ok(Json(geofences::impact(st.pool()?, &i).await?))
}

#[derive(Deserialize, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = RecalcInput)]
pub struct RecalcBody {
    /// `true`: only report what would change.
    #[garde(skip)]
    dry_run: bool,
    /// Only sessions without a cost.
    #[serde(default)]
    #[garde(skip)]
    only_empty: bool,
    /// Also replace costs entered by hand.
    #[serde(default)]
    #[garde(skip)]
    overwrite_manual: bool,
}

/// Recalculate session costs in a geofence from its pricing.
#[utoipa::path(
    post,
    path = "/api/v1/geofences/{id}/recalculate-costs",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    request_body = RecalcBody,
    responses((status = 200, description = "Result", body = RecalcResult), (status = 404, description = "No such geofence", body = crate::error::ErrorBody))
)]
pub async fn recalculate(State(st): State<AppState>, Id(id): Id, ApiJson(b): ApiJson<RecalcBody>) -> ApiResult<Json<RecalcResult>> {
    let (pool, app) = st.pools()?;
    let rk = db::range_kind(pool).await?;
    let tables = st.tariffs.ensure_schema(app, st.cfg.no_migrate).await;
    let opts = RecalcOptions { dry_run: b.dry_run, only_empty: b.only_empty, overwrite_manual: b.overwrite_manual };
    geofences::recalculate(pool, app, rk, id, opts, tables)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("no such geofence"))
}

// ------------------------------------------------------------ tariffs

async fn tariff_pool(st: &AppState) -> ApiResult<(&sqlx::PgPool, &crate::appdb::AppDb)> {
    let pool = st.pools()?;
    if !st.tariffs.ensure_schema(pool.1, st.cfg.no_migrate).await {
        return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "tariffs_unavailable", "the tariff tables are not available"));
    }
    Ok(pool)
}

/// The geofence's time-of-use schedule.
#[utoipa::path(
    get,
    path = "/api/v1/geofences/{id}/tariff",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    responses((status = 200, description = "Tariff", body = GeofenceTariff), (status = 404, description = "No schedule", body = crate::error::ErrorBody))
)]
pub async fn get_tariff(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<GeofenceTariff>> {
    let (_, app) = tariff_pool(&st).await?;
    crate::tariff::store::get(app, id).await?.map(Json).ok_or_else(|| AppError::not_found("no schedule for this geofence"))
}

#[derive(Deserialize, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = GeofenceTariffInput)]
pub struct TariffBody {
    #[garde(skip)]
    enabled: bool,
    #[garde(dive)]
    schedule: RateSchedule,
}

/// Save the geofence's time-of-use schedule.
#[utoipa::path(
    put,
    path = "/api/v1/geofences/{id}/tariff",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    request_body = TariffBody,
    responses(
        (status = 200, description = "Tariff", body = GeofenceTariff),
        (status = 404, description = "No such geofence", body = crate::error::ErrorBody),
        (status = 409, description = "`geofences_read_only`: writes are off in the TeslaMateApi (synced mirror)", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed (synced mirror)", body = crate::error::ErrorBody)
    )
)]
pub async fn put_tariff(State(st): State<AppState>, Id(id): Id, ApiJson(b): ApiJson<TariffBody>) -> ApiResult<Json<GeofenceTariff>> {
    b.schedule.validate().map_err(AppError::bad_request)?;
    let (pool, app) = tariff_pool(&st).await?;
    let gb = GeofenceBackend::of(&st).await;
    let mut tx = Tx2::begin(pool, app).await?;
    if gb.set_tariff_in(&st, &mut tx, id, b.enabled, &b.schedule).await?.is_none() {
        return Err(AppError::not_found("no such geofence"));
    }
    tx.commit(crate::tariff::store::set_commit_order(b.enabled)).await?;
    let t = crate::tariff::store::get(app, id).await?.ok_or_else(|| AppError::not_found("no such geofence"))?;
    if t.enabled {
        st.tariffs.wake();
    }
    Ok(Json(t))
}

/// Delete the geofence's schedule.
#[utoipa::path(
    delete,
    path = "/api/v1/geofences/{id}/tariff",
    tag = "geofences",
    params(("id" = i64, Path, minimum = 1, description = "Geofence id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No schedule", body = crate::error::ErrorBody),
        (status = 409, description = "`geofences_read_only`: writes are off in the TeslaMateApi (synced mirror)", body = crate::error::ErrorBody),
        (status = 502, description = "TeslaMateApi failed (synced mirror)", body = crate::error::ErrorBody)
    )
)]
pub async fn delete_tariff(State(st): State<AppState>, Id(id): Id) -> ApiResult<StatusCode> {
    let (pool, app) = tariff_pool(&st).await?;
    let gb = GeofenceBackend::of(&st).await;
    let mut tx = Tx2::begin(pool, app).await?;
    if !gb.delete_tariff_in(&st, &mut tx, id).await? {
        return Err(AppError::not_found("no schedule for this geofence"));
    }
    tx.commit(crate::tariff::store::DELETE_COMMIT_ORDER).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = TariffPreviewInput)]
pub struct PreviewBody {
    #[garde(dive)]
    schedule: RateSchedule,
    /// Default: this week (ISO-8601).
    #[serde(default)]
    #[garde(custom(rules::iso))]
    #[schema(value_type = Option<String>, format = DateTime, max_length = 40)]
    from: Option<String>,
    /// Default: `from` + 7 days; at most 31 days after `from`.
    #[serde(default)]
    #[garde(custom(rules::iso))]
    #[schema(value_type = Option<String>, format = DateTime, max_length = 40)]
    to: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct PreviewSegment {
    start: Ts,
    end: Ts,
    rate: Rate,
    rule: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct RateHours {
    rate: Rate,
    hours: f64,
}

/// `TariffPreview` in docs/API.md.
#[derive(Serialize, utoipa::ToSchema)]
pub struct TariffPreview {
    from: Ts,
    to: Ts,
    segments: Vec<PreviewSegment>,
    hours: Vec<RateHours>,
}

pub fn preview(s: &RateSchedule, from: DateTime<Utc>, to: DateTime<Utc>) -> TariffPreview {
    let segs = s.segments(from, to);
    let hours = s.hours_by_rate(from, to).into_iter().map(|(rate, h)| RateHours { rate, hours: db::round(h, 2) }).collect();
    TariffPreview {
        from: Ts(from),
        to: Ts(to),
        segments: segs
            .iter()
            .map(|g| PreviewSegment { start: Ts(g.start), end: Ts(g.end), rate: g.rate, rule: s.rule_name(g.rule).map(str::to_string) })
            .collect(),
        hours,
    }
}

/// Preview a schedule: segments and hours per rate. Changes nothing.
#[utoipa::path(post, path = "/api/v1/tariffs/preview", tag = "geofences", request_body = PreviewBody, responses((status = 200, description = "Preview", body = TariffPreview)))]
pub async fn preview_tariff(ApiJson(b): ApiJson<PreviewBody>) -> ApiResult<Json<TariffPreview>> {
    b.schedule.validate().map_err(AppError::bad_request)?;
    let p = |v: &Option<String>, name: &str| -> ApiResult<Option<DateTime<Utc>>> {
        v.as_deref().filter(|s| !s.is_empty()).map(|s| parse_iso(s).ok_or_else(|| AppError::bad_request(format!("{name} must be ISO-8601")))).transpose()
    };
    let (wf, wt) = b.schedule.week_of(Utc::now());
    let from = p(&b.from, "from")?.unwrap_or(wf);
    let to = p(&b.to, "to")?.unwrap_or(if b.from.is_some() { from + Duration::days(7) } else { wt });
    if to <= from || to - from > Duration::days(31) {
        return Err(AppError::bad_request("to must be after from, at most 31 days later"));
    }
    Ok(Json(preview(&b.schedule, from, to)))
}
