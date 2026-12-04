//! `/api/v1/integrations/notifications*`. The URL and token are write-only:
//! responses contain only the URL's host and the token's last 4 characters.

use secrecy::ExposeSecret;
use axum::{Json, extract::State, http::StatusCode};
use chrono::Utc;
use serde::Serialize;

use super::ApiJson;
use crate::{
    dcfc::KeySource,
    egress::{self, Purpose},
    error::{ApiResult, AppError},
    notify::{self, DeliverError, EventToggles, Notification, NotifyEvent, NotifySettings, NotifySettingsPatch, Provider},
    secrets_file::{NOTIFY_TOKEN, NOTIFY_URL, SecretsError, url_host},
    state::AppState,
    time::Ts,
};

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = NotificationTargetView)]
pub struct TargetView {
    configured: bool,
    source: Option<KeySource>,
    host: Option<String>,
    writable: bool,
    state_dir: String,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = NotificationTokenView)]
pub struct TokenView {
    configured: bool,
    source: Option<KeySource>,
    last4: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = NotificationSettings)]
pub struct NotifyView {
    enabled: bool,
    provider: Provider,
    events: EventToggles,
    unplugged_below_pct: f64,
    target: TargetView,
    token: TokenView,
    last_sent: Option<Ts>,
    last_error: Option<String>,
}

async fn view(st: &AppState) -> NotifyView {
    let s = NotifySettings::load(&st.kv).await;
    let url = notify::resolve_url(&st.cfg, &st.secrets);
    let token = notify::resolve_token(&st.cfg, &st.secrets);
    let secrets = st.secrets.clone();
    let writable = tokio::task::spawn_blocking(move || secrets.is_writable()).await.unwrap_or(false);
    let status = st.notify.status();
    NotifyView {
        enabled: s.enabled,
        provider: s.provider,
        events: s.events,
        unplugged_below_pct: s.unplugged_below_pct,
        target: TargetView {
            configured: url.is_some(),
            source: url.as_ref().map(|u| u.1),
            host: url.as_ref().and_then(|u| url_host(u.0.expose_secret())),
            writable,
            state_dir: st.cfg.state_dir.display().to_string(),
        },
        token: TokenView { configured: token.is_some(), source: token.as_ref().map(|t| t.1), last4: None },
        last_sent: status.last_sent.map(Ts),
        last_error: status.last_error,
    }
}

/// Notification settings. The URL and token are never returned (host / last4 only).
#[utoipa::path(get, path = "/api/v1/integrations/notifications", tag = "notifications", responses((status = 200, description = "Settings", body = NotifyView)))]
pub async fn get_settings(State(st): State<AppState>) -> Json<NotifyView> {
    Json(view(&st).await)
}

async fn write_secret(st: &AppState, key: &'static str, value: Option<String>, env_set: bool) -> ApiResult<()> {
    if env_set {
        return Err(AppError::new(StatusCode::CONFLICT, "set_via_env", format!("{key} is set via the environment")));
    }
    let secrets = st.secrets.clone();
    let res = tokio::task::spawn_blocking(move || secrets.set(key, value.as_deref()))
        .await
        .map_err(|_| AppError::internal("internal error"))?;
    match res {
        Ok(()) => Ok(()),
        Err(SecretsError::NotWritable) => Err(AppError::new(
            StatusCode::CONFLICT,
            "state_not_writable",
            format!("Mount a volume at {} to save this from Settings, or set {key}", st.cfg.state_dir.display()),
        )),
        Err(SecretsError::Invalid(m)) => Err(AppError::bad_request(m)),
        Err(e) => Err(crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error"))),
    }
}

/// Change notification settings; save or clear the URL and token (write-only).
#[utoipa::path(
    put,
    path = "/api/v1/integrations/notifications",
    tag = "notifications",
    request_body = NotifySettingsPatch,
    responses((status = 200, description = "Settings", body = NotifyView), (status = 409, description = "`env_only`, `set_via_env` or `state_not_writable`", body = crate::error::ErrorBody))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(p): ApiJson<NotifySettingsPatch>) -> ApiResult<Json<NotifyView>> {
    NotifySettings::validate(&p).map_err(AppError::bad_request)?;
    // Both checks first, so a refused token never follows a saved URL.
    if p.url.is_some() || p.clear_url == Some(true) {
        crate::secrets_file::ensure_ui_secrets(&st.cfg, NOTIFY_URL)?;
    }
    if p.token.is_some() || p.clear_token == Some(true) {
        crate::secrets_file::ensure_ui_secrets(&st.cfg, NOTIFY_TOKEN)?;
    }
    let mut s = NotifySettings::load(&st.kv).await;
    let had_url = notify::resolve_url(&st.cfg, &st.secrets).is_some();
    if p.url.is_some() || p.clear_url == Some(true) {
        let v = p.url.as_deref().map(str::trim).map(str::to_string);
        if let Some(u) = &v {
            // Syntax (secrets.age-safe, no user-info) first, then the egress policy:
            // it must resolve to a private Docker-network address (400 `egress_blocked`).
            crate::secrets_file::validate_notify_url(u).map_err(|e| AppError::bad_request(e.to_string()))?;
            egress::validate_internal_url(Purpose::Notifications, u).await?;
        }
        write_secret(&st, NOTIFY_URL, v, st.cfg.notify_url.is_some()).await?;
        tracing::info!(action = if p.url.is_some() { "saved" } else { "cleared" }, "notification URL updated in secrets.age");
        // Saving the first URL turns notifications on unless told otherwise.
        if p.url.is_some() && !had_url && p.enabled.is_none() {
            s.enabled = true;
        }
    }
    if p.token.is_some() || p.clear_token == Some(true) {
        let v = p.token.as_deref().map(str::trim).map(str::to_string);
        write_secret(&st, NOTIFY_TOKEN, v, st.cfg.notify_token.is_some()).await?;
        tracing::info!(action = if p.token.is_some() { "saved" } else { "cleared" }, "notification token updated in secrets.age");
    }
    s.apply(&p);
    s.save(&st.kv).await;
    Ok(Json(view(&st).await))
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = NotificationTestResult)]
pub struct TestResult {
    ok: bool,
    status: u16,
}

/// Sends one test message to the configured target (works while disabled, so it can be tried first).
#[utoipa::path(
    post,
    path = "/api/v1/integrations/notifications/test",
    tag = "notifications",
    responses((status = 200, description = "Delivered", body = TestResult), (status = 502, description = "`notify_failed`", body = crate::error::ErrorBody))
)]
pub async fn test(State(st): State<AppState>) -> ApiResult<Json<TestResult>> {
    let n = Notification {
        event: NotifyEvent::ChargeComplete,
        car_id: 0,
        car_name: None,
        title: "Aperture test".into(),
        message: "Notifications from Aperture work.".into(),
        at: Utc::now(),
    };
    match st.notify.deliver(&st, &n).await {
        Ok(status) => Ok(Json(TestResult { ok: true, status })),
        Err(DeliverError::NotConfigured) => {
            Err(AppError::new(StatusCode::BAD_REQUEST, "notify_not_configured", "no notification URL is configured"))
        }
        Err(DeliverError::Send(e)) => Err(AppError::new(StatusCode::BAD_GATEWAY, "notify_failed", e.to_string())),
    }
}
