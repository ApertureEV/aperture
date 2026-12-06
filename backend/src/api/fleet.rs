//! `/api/v1/integrations/tesla*`, `/api/v1/drives/:id/fsd`, `/api/v1/cars/:id/insights/fsd`.
//! Tokens are write-only: no response ever contains one (only `last4`).

use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};

use super::{ApiJson, ApiQuery, Id, WindowQuery};
use crate::{
    db::cars,
    dcfc::KeySource,
    egress,
    error::{ApiResult, AppError},
    fleet::{
        self,
        client::{FleetError, resolve_token},
        settings::{self as fs, FleetSettings, FleetSettingsPatch, ProviderId, ProviderInfo},
        store::{self, SessionView},
    },
    secrets_file::{SecretsError, TESLA_REFRESH_SEED, TESLA_REFRESH_TOKEN},
    state::AppState,
};

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = TeslaTokenView)]
pub struct TokenView {
    configured: bool,
    source: Option<KeySource>,
    last4: Option<String>,
}

/// `TeslaFleetSettings` in docs/API.md.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = TeslaFleetSettings)]
pub struct FleetView {
    provider: ProviderId,
    client_id: Option<String>,
    import_charging: bool,
    overwrite_manual: bool,
    fsd_enabled: bool,
    daily_call_cap: u32,
    backfill_from: Option<String>,
    providers: Vec<ProviderInfo>,
    token: TokenView,
    writable: bool,
    state_dir: String,
    internet_access: bool,
    ultra_secure_locked: bool,
}

async fn view(st: &AppState) -> FleetView {
    let s = FleetSettings::load(&st.kv).await;
    let tok = resolve_token(&st.cfg, &st.secrets, s.provider);
    let secrets = st.secrets.clone();
    let writable = tokio::task::spawn_blocking(move || secrets.is_writable()).await.unwrap_or(false);
    FleetView {
        provider: s.provider,
        client_id: s.client_id.clone(),
        import_charging: s.import_charging,
        overwrite_manual: s.overwrite_manual,
        fsd_enabled: s.fsd_enabled,
        daily_call_cap: s.daily_call_cap,
        backfill_from: s.backfill_from.map(|d| d.format("%Y-%m-%d").to_string()),
        providers: fs::providers(),
        token: TokenView {
            configured: tok.is_some(),
            source: tok.as_ref().map(|t| t.1),
            last4: None,
        },
        writable,
        state_dir: st.cfg.state_dir.display().to_string(),
        internet_access: egress::internet_access(),
        ultra_secure_locked: egress::ultra_secure_locked(),
    }
}

/// Tesla connection settings. Tokens are never returned (only `last4`).
#[utoipa::path(get, path = "/api/v1/integrations/tesla", tag = "tesla", responses((status = 200, description = "Settings", body = FleetView)))]
pub async fn get_settings(State(st): State<AppState>) -> Json<FleetView> {
    Json(view(&st).await)
}

fn not_writable(st: &AppState) -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "state_not_writable",
        format!("Mount a volume at {} to save tokens from Settings, or set the token's environment variable", st.cfg.state_dir.display()),
    )
}

/// Change Tesla connection settings; save or clear the token (write-only).
#[utoipa::path(
    put,
    path = "/api/v1/integrations/tesla",
    tag = "tesla",
    request_body = FleetSettingsPatch,
    responses((status = 200, description = "Settings", body = FleetView), (status = 409, description = "`env_only`, `key_set_via_env` or `state_not_writable`", body = crate::error::ErrorBody))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(p): ApiJson<FleetSettingsPatch>) -> ApiResult<Json<FleetView>> {
    let clear = p.clear_token == Some(true);
    if clear && p.token.is_some() {
        return Err(AppError::bad_request("send either token or clear_token, not both"));
    }
    let mut s = FleetSettings::load(&st.kv).await;
    let before = s.clone();
    s.apply(&p, chrono::Utc::now().date_naive()).map_err(AppError::bad_request)?;
    if p.token.is_some() || clear {
        let Some(var) = s.provider.token_var() else {
            return Err(AppError::bad_request("select a provider before saving a token"));
        };
        crate::secrets_file::ensure_ui_secrets(&st.cfg, var)?;
        if st.cfg.fleet_tokens.contains_key(var) {
            return Err(AppError::new(StatusCode::CONFLICT, "key_set_via_env", format!("The token is set via the {var} environment variable")));
        }
        let value = p.token.as_deref().map(str::trim).map(str::to_string);
        let secrets = st.secrets.clone();
        // A new Tesla refresh token starts a new rotation chain (no seed).
        let res = tokio::task::spawn_blocking(move || {
            if var == TESLA_REFRESH_TOKEN {
                secrets.set_many(&[(var, value.as_deref()), (TESLA_REFRESH_SEED, None)])
            } else {
                secrets.set(var, value.as_deref())
            }
        })
        .await
        .map_err(|_| AppError::internal("internal error"))?;
        match res {
            Ok(()) => {}
            Err(SecretsError::NotWritable) => return Err(not_writable(&st)),
            Err(SecretsError::Invalid(m)) => return Err(AppError::bad_request(m)),
            Err(e) => return Err(crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error"))),
        }
        tracing::info!(provider = s.provider.as_str(), action = if clear { "cleared" } else { "saved" }, "Tesla Fleet token updated in secrets.age");
    }
    s.save(&st.kv).await;
    if s != before || p.token.is_some() || clear {
        st.fleet.reset().await;
    }
    if fleet::configured(&st, &s) {
        st.fleet.wake();
    }
    Ok(Json(view(&st).await))
}

fn map_err(e: FleetError) -> AppError {
    let msg = e.to_string();
    match e {
        FleetError::NotConfigured(_) => AppError::new(StatusCode::BAD_REQUEST, "tesla_not_configured", msg),
        FleetError::Blocked(_) => AppError::new(StatusCode::BAD_REQUEST, "egress_blocked", msg),
        FleetError::Unauthorized(_) | FleetError::PaymentRequired => AppError::new(StatusCode::BAD_REQUEST, "tesla_invalid_token", msg),
        FleetError::RateLimited { .. } | FleetError::CallCap(_) => AppError::new(StatusCode::TOO_MANY_REQUESTS, "tesla_rate_limited", msg),
        FleetError::NotFound | FleetError::Upstream(_) | FleetError::Network(_) => AppError::new(StatusCode::BAD_GATEWAY, "tesla_unavailable", msg),
    }
}

/// Check the token against the selected provider.
#[utoipa::path(
    post,
    path = "/api/v1/integrations/tesla/test",
    tag = "tesla",
    responses((status = 200, description = "The token works", body = fleet::TestResult), (status = 502, description = "`tesla_unavailable`", body = crate::error::ErrorBody))
)]
pub async fn test(State(st): State<AppState>) -> ApiResult<Json<fleet::TestResult>> {
    fleet::test(&st).await.map(Json).map_err(map_err)
}

/// Background sync status.
#[utoipa::path(get, path = "/api/v1/integrations/tesla/status", tag = "tesla", responses((status = 200, description = "Status", body = fleet::Status)))]
pub async fn status(State(st): State<AppState>) -> Json<fleet::Status> {
    Json(fleet::status(&st).await)
}

#[derive(Deserialize, Default, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = TeslaSyncInput)]
pub struct SyncBody {
    /// Restart the history import from `backfill_from`.
    #[garde(skip)]
    backfill: Option<bool>,
}

/// Starts a run now (charging history + FSD history) in the background; 202 with the status.
/// The body is optional.
#[utoipa::path(
    post,
    path = "/api/v1/integrations/tesla/sync",
    tag = "tesla",
    request_body(content = Option<SyncBody>, content_type = "application/json"),
    responses((status = 202, description = "Started", body = fleet::Status))
)]
pub async fn sync(State(st): State<AppState>, super::ApiOptionalJson(b): super::ApiOptionalJson<SyncBody>) -> ApiResult<impl IntoResponse> {
    let restart = b.backfill.unwrap_or(false);
    let s = FleetSettings::load(&st.kv).await;
    if !fleet::configured(&st, &s) {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "tesla_not_configured", "the Tesla connection is not configured"));
    }
    st.pool()?;
    if !st.fleet.is_running() {
        let st2 = st.clone();
        tokio::spawn(async move {
            if let Err(e) = fleet::run_once(&st2, restart).await {
                tracing::info!(reason = %e, "Tesla sync not started");
            }
            let s = FleetSettings::load(&st2.kv).await;
            if let Err(e) = fleet::fsd_history_once(&st2, &s, true).await {
                tracing::info!(reason = %e, "FSD history sync failed");
            }
        });
    }
    Ok((StatusCode::ACCEPTED, Json(fleet::status(&st).await)))
}

/// Re-match imported sessions to TeslaMate charges.
#[utoipa::path(post, path = "/api/v1/integrations/tesla/rematch", tag = "tesla", responses((status = 200, description = "Result", body = fleet::RematchResult)))]
pub async fn rematch(State(st): State<AppState>) -> ApiResult<Json<fleet::RematchResult>> {
    st.pool()?;
    fleet::rematch(&st).await.map(Json).map_err(AppError::internal)
}

/// Match status of an imported session.
#[derive(Deserialize, Clone, Copy, Debug, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TeslaSessionStatus)]
pub enum SessionStatus {
    Applied,
    Matched,
    Unmatched,
    Ambiguous,
    SkippedManual,
    NeedsFx,
    NoCar,
}

impl SessionStatus {
    fn as_str(self) -> &'static str {
        match self {
            SessionStatus::Applied => "applied",
            SessionStatus::Matched => "matched",
            SessionStatus::Unmatched => "unmatched",
            SessionStatus::Ambiguous => "ambiguous",
            SessionStatus::SkippedManual => "skipped_manual",
            SessionStatus::NeedsFx => "needs_fx",
            SessionStatus::NoCar => "no_car",
        }
    }
}

#[derive(Deserialize, Default, utoipa::IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct SessionsQuery {
    #[garde(skip)]
    #[param(inline)]
    status: Option<SessionStatus>,
    /// 1..500, default 50.
    #[garde(range(min = 1, max = 500))]
    #[param(minimum = 1, maximum = 500)]
    limit: Option<i64>,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = TeslaSessions)]
pub struct Sessions {
    items: Vec<SessionView>,
}

/// Imported Tesla charging sessions, newest first.
#[utoipa::path(get, path = "/api/v1/integrations/tesla/sessions", tag = "tesla", params(SessionsQuery), responses((status = 200, description = "Sessions", body = Sessions)))]
pub async fn sessions(State(st): State<AppState>, ApiQuery(q): ApiQuery<SessionsQuery>) -> ApiResult<Json<Sessions>> {
    let limit = q.limit.unwrap_or(50);
    let pool = st.app_pool()?;
    if !st.fleet.ensure_schema(pool, st.cfg.no_migrate).await {
        return Ok(Json(Sessions { items: vec![] }));
    }
    Ok(Json(Sessions { items: store::list(pool, q.status.map(SessionStatus::as_str), limit).await? }))
}

/// FSD miles of one drive.
#[utoipa::path(
    get,
    path = "/api/v1/drives/{id}/fsd",
    tag = "tesla",
    params(("id" = i64, Path, minimum = 1, description = "Drive id")),
    responses((status = 200, description = "FSD share", body = fleet::DriveFsd), (status = 404, description = "No such drive", body = crate::error::ErrorBody))
)]
pub async fn drive_fsd(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<fleet::DriveFsd>> {
    st.pool()?;
    fleet::drive_fsd(&st, id).await?.map(Json).ok_or_else(|| AppError::not_found("no such drive"))
}

/// FSD miles over a period.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/insights/fsd",
    tag = "tesla",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), WindowQuery),
    responses((status = 200, description = "FSD summary", body = fleet::FsdSummary), (status = 404, description = "No such car", body = crate::error::ErrorBody))
)]
pub async fn insights_fsd(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<WindowQuery>) -> ApiResult<Json<fleet::FsdSummary>> {
    let (from, to) = q.window();
    let pool = st.pool()?;
    if !cars::exists(pool, car).await? {
        return Err(AppError::not_found("no such car"));
    }
    Ok(Json(fleet::summary(&st, car, from, to).await?))
}
