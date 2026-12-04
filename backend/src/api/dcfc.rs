//! `/api/v1/integrations/dcfc*` and `/api/v1/charges/:id/price-suggestion*`.
//! The API key is write-only: no response ever contains it.

use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use chrono::{DateTime, Utc};
use serde::Serialize;

use super::{ApiJson, Id};
use crate::{
    dcfc::{
        self, KeySource,
        client::DcfcError,
        settings::{DcfcSettings, DcfcSettingsPatch, Mode},
        store::{self, ActionError, PriceSuggestion},
    },
    error::{ApiResult, AppError},
    secrets_file::{DCFC_API_KEY, SecretsError},
    settings::AppSettings,
    state::AppState,
};

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = DcfcKeyView)]
pub struct KeyView {
    configured: bool,
    source: Option<KeySource>,
    last4: Option<String>,
    /// Whether a key entered in Settings can be saved (state dir writable).
    writable: bool,
    state_dir: String,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = DcfcSettings)]
pub struct DcfcView {
    enabled: bool,
    mode: Mode,
    effective_mode: Mode,
    use_member_rate: bool,
    currency: String,
    auto_available: bool,
    fx_enabled: bool,
    key: KeyView,
}

async fn view(st: &AppState) -> DcfcView {
    let s = DcfcSettings::load(&st.kv).await;
    let currency = AppSettings::load(&st.kv).await.currency;
    let fx_enabled = crate::insights::InsightSettings::load(&st.kv).await.ecb_enabled;
    let key = dcfc::resolve_key(&st.cfg, &st.secrets);
    let secrets = st.secrets.clone();
    let writable = tokio::task::spawn_blocking(move || secrets.is_writable()).await.unwrap_or(false);
    DcfcView {
        enabled: s.enabled,
        mode: s.mode,
        effective_mode: s.effective_mode(&currency, fx_enabled),
        use_member_rate: s.use_member_rate,
        auto_available: DcfcSettings::auto_available(&currency, fx_enabled),
        fx_enabled,
        currency,
        key: KeyView {
            configured: key.is_some(),
            source: key.as_ref().map(|k| k.1),
            last4: None,
            writable,
            state_dir: st.cfg.state_dir.display().to_string(),
        },
    }
}

/// DCFC Tracker settings. The key is never returned (only `last4`).
#[utoipa::path(get, path = "/api/v1/integrations/dcfc", tag = "dcfc", responses((status = 200, description = "Settings", body = DcfcView)))]
pub async fn get_settings(State(st): State<AppState>) -> Json<DcfcView> {
    Json(view(&st).await)
}

fn not_writable(st: &AppState) -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "state_not_writable",
        format!(
            "Mount a volume at {} to save keys from Settings, or set APERTURE_DCFC_API_KEY",
            st.cfg.state_dir.display()
        ),
    )
}

/// Change DCFC Tracker settings; save or clear the API key (write-only).
#[utoipa::path(
    put,
    path = "/api/v1/integrations/dcfc",
    tag = "dcfc",
    request_body = DcfcSettingsPatch,
    responses((status = 200, description = "Settings", body = DcfcView), (status = 409, description = "`env_only`, `key_set_via_env` or `state_not_writable`", body = crate::error::ErrorBody))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(p): ApiJson<DcfcSettingsPatch>) -> ApiResult<Json<DcfcView>> {
    let clear = p.clear_key == Some(true);
    if clear && p.api_key.is_some() {
        return Err(AppError::bad_request("send either api_key or clear_key, not both"));
    }
    let mut s = DcfcSettings::load(&st.kv).await;
    let had_key = dcfc::resolve_key(&st.cfg, &st.secrets).is_some();
    if p.api_key.is_some() || clear {
        crate::secrets_file::ensure_ui_secrets(&st.cfg, DCFC_API_KEY)?;
        if st.cfg.dcfc_api_key.is_some() {
            return Err(AppError::new(
                StatusCode::CONFLICT,
                "key_set_via_env",
                "The API key is set via the APERTURE_DCFC_API_KEY environment variable",
            ));
        }
        let value = p.api_key.as_deref().map(str::trim).map(str::to_string);
        let secrets = st.secrets.clone();
        let res = tokio::task::spawn_blocking(move || secrets.set(DCFC_API_KEY, value.as_deref()))
            .await
            .map_err(|_| AppError::internal("internal error"))?;
        match res {
            Ok(()) => {}
            Err(SecretsError::NotWritable) => return Err(not_writable(&st)),
            Err(SecretsError::Invalid(m)) => return Err(AppError::bad_request(m)),
            Err(e) => return Err(crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error"))),
        }
        tracing::info!(action = if clear { "cleared" } else { "saved" }, "DCFC API key updated in secrets.age");
        // Saving the first key turns the integration on unless told otherwise.
        if !clear && !had_key && p.enabled.is_none() {
            s.enabled = true;
        }
    }
    s.apply(&p);
    s.save(&st.kv).await;
    if s.enabled && dcfc::resolve_key(&st.cfg, &st.secrets).is_some() {
        st.dcfc.wake();
    }
    Ok(Json(view(&st).await))
}

fn map_dcfc(e: DcfcError) -> AppError {
    match e {
        DcfcError::Unauthorized => AppError::new(StatusCode::BAD_REQUEST, "dcfc_invalid_key", e.to_string()),
        DcfcError::PlanRequired => AppError::new(StatusCode::BAD_REQUEST, "dcfc_plan_required", e.to_string()),
        DcfcError::RateLimited { .. } => AppError::new(StatusCode::TOO_MANY_REQUESTS, "dcfc_rate_limited", e.to_string()),
        other => AppError::new(StatusCode::BAD_GATEWAY, "dcfc_unavailable", other.to_string()),
    }
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = DcfcTestResult)]
pub struct TestResult {
    ok: bool,
    plan: String,
    limit: u64,
    used: u64,
    remaining: u64,
    resets_at: Option<DateTime<Utc>>,
}

/// Validates the configured key with `GET /usage` (not counted against the quota).
#[utoipa::path(
    post,
    path = "/api/v1/integrations/dcfc/test",
    tag = "dcfc",
    responses((status = 200, description = "The key works", body = TestResult), (status = 502, description = "`dcfc_unavailable`", body = crate::error::ErrorBody))
)]
pub async fn test(State(st): State<AppState>) -> ApiResult<Json<TestResult>> {
    let Some((key, _)) = dcfc::resolve_key(&st.cfg, &st.secrets) else {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "dcfc_not_configured", "no DCFC Tracker API key is configured"));
    };
    let u = st.dcfc.client.usage(&key).await.map_err(map_dcfc)?;
    Ok(Json(TestResult {
        ok: true,
        resets_at: u.resets_at.as_deref().and_then(crate::time::parse_iso),
        plan: u.plan,
        limit: u.limit,
        used: u.used,
        remaining: u.remaining,
    }))
}

async fn status_of(st: &AppState) -> dcfc::SyncStatus {
    let s = DcfcSettings::load(&st.kv).await;
    let configured = dcfc::resolve_key(&st.cfg, &st.secrets).is_some();
    let pool = match &st.app_db {
        Some(p) if st.dcfc.ensure_schema(p, st.cfg.no_migrate).await => Some(p),
        _ => None,
    };
    st.dcfc.status(pool, s.enabled, configured).await
}

/// Background sync status.
#[utoipa::path(get, path = "/api/v1/integrations/dcfc/status", tag = "dcfc", responses((status = 200, description = "Status", body = dcfc::SyncStatus)))]
pub async fn status(State(st): State<AppState>) -> Json<dcfc::SyncStatus> {
    Json(status_of(&st).await)
}

/// Starts a run now (in the background) and returns 202 with the status.
#[utoipa::path(post, path = "/api/v1/integrations/dcfc/sync", tag = "dcfc", responses((status = 202, description = "Started", body = dcfc::SyncStatus)))]
pub async fn sync(State(st): State<AppState>) -> ApiResult<impl IntoResponse> {
    if dcfc::resolve_key(&st.cfg, &st.secrets).is_none() {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "dcfc_not_configured", "no DCFC Tracker API key is configured"));
    }
    st.pool()?;
    if !st.dcfc.is_running() {
        let st2 = st.clone();
        tokio::spawn(async move {
            if let Err(e) = dcfc::run_once(&st2, true, None).await {
                tracing::info!(reason = %e, "DCFC sync not started");
            }
        });
    }
    Ok((StatusCode::ACCEPTED, Json(status_of(&st).await)))
}

// ------------------------------------------------------------ per charge

async fn ready(st: &AppState) -> ApiResult<&crate::appdb::AppDb> {
    let pool = st.app_pool()?;
    if !st.dcfc.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err(AppError::not_found("no price suggestion"));
    }
    Ok(pool)
}

fn map_action(e: ActionError) -> AppError {
    match e {
        ActionError::NotFound => AppError::not_found("no price suggestion for this charge"),
        ActionError::WrongStatus(s) => {
            AppError::new(StatusCode::CONFLICT, "invalid_status", format!("the suggestion is {}", s.as_str()))
        }
        ActionError::CostAlreadySet => {
            AppError::new(StatusCode::CONFLICT, "cost_already_set", "this session already has a cost; clear it first")
        }
        ActionError::CostChanged => AppError::new(
            StatusCode::CONFLICT,
            "cost_changed",
            "the cost was changed after it was applied; edit it manually instead",
        ),
    }
}

/// The price suggestion for one charging session.
#[utoipa::path(
    get,
    path = "/api/v1/charges/{id}/price-suggestion",
    tag = "dcfc",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    responses((status = 200, description = "The suggestion", body = PriceSuggestion), (status = 404, description = "No suggestion", body = crate::error::ErrorBody))
)]
pub async fn get_suggestion(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<PriceSuggestion>> {
    let pool = ready(&st).await?;
    store::get(pool, id).await?.map(Json).ok_or_else(|| AppError::not_found("no price suggestion for this charge"))
}

/// Accept (apply the suggested cost).
#[utoipa::path(
    post,
    path = "/api/v1/charges/{id}/price-suggestion/accept",
    tag = "dcfc",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    responses(
        (status = 200, description = "The suggestion", body = PriceSuggestion),
        (status = 404, description = "No suggestion", body = crate::error::ErrorBody),
        (status = 409, description = "`invalid_status`, `cost_already_set` or `cost_changed`", body = crate::error::ErrorBody),
    )
)]
pub async fn accept(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<PriceSuggestion>> {
    let pool = ready(&st).await?;
    store::accept(st.pool()?, pool, id).await?.map(Json).map_err(map_action)
}

/// Reject.
#[utoipa::path(
    post,
    path = "/api/v1/charges/{id}/price-suggestion/reject",
    tag = "dcfc",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    responses(
        (status = 200, description = "The suggestion", body = PriceSuggestion),
        (status = 404, description = "No suggestion", body = crate::error::ErrorBody),
        (status = 409, description = "`invalid_status`, `cost_already_set` or `cost_changed`", body = crate::error::ErrorBody),
    )
)]
pub async fn reject(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<PriceSuggestion>> {
    let pool = ready(&st).await?;
    store::reject(pool, id).await?.map(Json).map_err(map_action)
}

/// Undo an accept or reject.
#[utoipa::path(
    post,
    path = "/api/v1/charges/{id}/price-suggestion/undo",
    tag = "dcfc",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    responses(
        (status = 200, description = "The suggestion", body = PriceSuggestion),
        (status = 404, description = "No suggestion", body = crate::error::ErrorBody),
        (status = 409, description = "`invalid_status`, `cost_already_set` or `cost_changed`", body = crate::error::ErrorBody),
    )
)]
pub async fn undo(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<PriceSuggestion>> {
    let pool = ready(&st).await?;
    store::undo(st.pool()?, pool, id).await?.map(Json).map_err(map_action)
}
