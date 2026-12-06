//! `/api/v1/setup`, `/api/v1/mirror*`: first-run setup and the TeslaMateApi mirror data source
//! (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)"). The token is write-only:
//! never returned (`token_last4` only), never logged.

use std::sync::Arc;

use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::Deserialize;

use super::ApiJson;
use crate::{
    config::TmapiAuth,
    error::{ApiResult, AppError},
    mirror::{
        self, MirrorAuth, MirrorStatus,
        setup::{self, MirrorTestResult, SetupStatus},
    },
    state::AppState,
};

/// First-run state: what the onboarding needs.
#[utoipa::path(get, path = "/api/v1/setup", tag = "mirror", responses((status = 200, description = "Setup status", body = SetupStatus)))]
pub async fn setup_status(State(st): State<AppState>) -> Json<SetupStatus> {
    Json(setup::status(&st).await)
}

/// Data source and mirror sync status. Present in every mode; while no mirror is configured
/// only `source` is meaningful.
#[utoipa::path(get, path = "/api/v1/mirror", tag = "mirror", responses((status = 200, description = "Mirror status", body = MirrorStatus)))]
pub async fn mirror_status(State(st): State<AppState>) -> Json<MirrorStatus> {
    Json(mirror::status(&st).await)
}

/// Starts a sync run now (in the background); 202 with the status. 409 `busy` while a run
/// is active; 404 `not_found` while no mirror is configured.
#[utoipa::path(
    post,
    path = "/api/v1/mirror/sync",
    tag = "mirror",
    responses(
        (status = 202, description = "Started", body = MirrorStatus),
        (status = 404, description = "No mirror is configured", body = crate::error::ErrorBody),
        (status = 409, description = "A run is already active", body = crate::error::ErrorBody)
    )
)]
pub async fn mirror_sync(State(st): State<AppState>) -> ApiResult<impl IntoResponse> {
    if !st.mirror.enabled() {
        return Err(AppError::not_found("the TeslaMateApi mirror is not in use"));
    }
    st.pool()?;
    let Some(guard) = st.mirror.try_start() else {
        return Err(AppError::new(StatusCode::CONFLICT, "busy", "a mirror sync is already running"));
    };
    let st2 = st.clone();
    tokio::spawn(async move {
        let _ = mirror::run_locked(&st2, guard).await;
    });
    Ok((StatusCode::ACCEPTED, Json(mirror::status(&st).await)))
}

/// `MirrorConfigInput` in docs/API.md.
#[derive(Deserialize, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct MirrorConfigInput {
    /// `https://<instance>.api.myteslamate.com`, or `http(s)://` on the private network.
    #[garde(length(min = 1, max = 255), custom(super::rules::text))]
    #[schema(max_length = 255)]
    url: String,
    #[garde(skip)]
    auth: MirrorAuth,
    /// Basic: default = the instance name of a MyTeslaMate host.
    #[garde(length(max = 128), custom(super::rules::opt_text))]
    #[schema(max_length = 128)]
    #[serde(default)]
    user: Option<String>,
    /// Password (basic) or API token (bearer). Write-only.
    #[garde(length(min = 8, max = 512))]
    #[schema(min_length = 8, max_length = 512, format = Password)]
    token: String,
    /// `PUT` only: switching to another instance empties the mirrored TeslaMate tables first.
    #[garde(skip)]
    #[serde(default)]
    reset: Option<bool>,
}

impl MirrorConfigInput {
    async fn config(self) -> Result<(crate::config::TmapiConfig, bool), AppError> {
        let auth = match self.auth {
            MirrorAuth::Basic => TmapiAuth::Basic,
            MirrorAuth::Bearer => TmapiAuth::Bearer,
        };
        let reset = self.reset.unwrap_or(false);
        Ok((setup::validate(&self.url, auth, self.user, self.token).await?, reset))
    }
}

/// Dry run against a TeslaMateApi (`/cars` + `/globalsettings`); stores nothing. Upstream
/// failures are 200 with `ok: false`.
#[utoipa::path(
    post,
    path = "/api/v1/mirror/test",
    tag = "mirror",
    request_body = MirrorConfigInput,
    responses(
        (status = 200, description = "Test result", body = MirrorTestResult),
        (status = 400, description = "`invalid_request` or `egress_blocked`", body = crate::error::ErrorBody)
    )
)]
pub async fn mirror_test(State(st): State<AppState>, ApiJson(b): ApiJson<MirrorConfigInput>) -> ApiResult<Json<MirrorTestResult>> {
    let (cfg, _) = b.config().await?;
    Ok(Json(setup::test(&st, Arc::new(cfg)).await))
}

/// Saves the mirror config (after the same test) and switches to mirror mode without a restart.
#[utoipa::path(
    put,
    path = "/api/v1/mirror/config",
    tag = "mirror",
    request_body = MirrorConfigInput,
    responses(
        (status = 200, description = "Mirror status", body = MirrorStatus),
        (status = 400, description = "`invalid_request`, `egress_blocked` or `mirror_test_failed`", body = crate::error::ErrorBody),
        (status = 409, description = "`set_via_env`, `teslamate_mode`, `no_app_database`, `mirror_not_empty`, `busy`, `not_a_mirror_database`, `encryption_key_missing` or `state_not_writable`", body = crate::error::ErrorBody)
    )
)]
pub async fn put_mirror_config(State(st): State<AppState>, ApiJson(b): ApiJson<MirrorConfigInput>) -> ApiResult<Json<MirrorStatus>> {
    let (cfg, reset) = b.config().await?;
    setup::save(&st, cfg, reset).await?;
    Ok(Json(mirror::status(&st).await))
}

/// Forgets the config saved in Settings and stops syncing; the mirrored data stays.
#[utoipa::path(
    delete,
    path = "/api/v1/mirror/config",
    tag = "mirror",
    responses(
        (status = 200, description = "Mirror status", body = MirrorStatus),
        (status = 404, description = "No config is saved in Settings", body = crate::error::ErrorBody),
        (status = 409, description = "`set_via_env` or `busy`", body = crate::error::ErrorBody)
    )
)]
pub async fn delete_mirror_config(State(st): State<AppState>) -> ApiResult<Json<MirrorStatus>> {
    setup::remove(&st).await?;
    Ok(Json(mirror::status(&st).await))
}
