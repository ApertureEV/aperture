use std::time::Duration;

use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;

use super::ApiJson;
use crate::{
    db::{self, TeslaMateSettings},
    error::{ApiResult, AppError},
    settings::{AppSettings, AppSettingsPatch},
    state::AppState,
    tiles,
    ultra_secure::{PatchError, SecurityPatch, SecurityState},
};

#[derive(Serialize, utoipa::ToSchema)]
pub struct Health {
    status: &'static str,
    db: bool,
    mqtt: bool,
    teslamate_schema_version: Option<String>,
    teslamate_schema: crate::db::schema_check::SchemaStatus,
    /// Where TeslaMate data comes from (docs/API.md "Data source: TeslaMateApi mirror").
    source: crate::mirror::DataSource,
    version: &'static str,
    #[schema(value_type = super::openapi::EgressStatusSchema)]
    egress: crate::egress::EgressStatus,
    car_control: &'static str,
    car_control_reason: Option<&'static str>,
}

/// Liveness and dependency status (no auth).
#[utoipa::path(get, path = "/api/v1/health", tag = "system", responses((status = 200, description = "Health", body = Health)))]
pub async fn health(State(st): State<AppState>) -> Json<Health> {
    let (db_ok, schema) = match st.db() {
        Some(pool) => {
            let q = async {
                sqlx::query_scalar::<_, Option<String>>("SELECT max(version)::text FROM schema_migrations")
                    .fetch_one(pool)
                    .await
            };
            match tokio::time::timeout(Duration::from_secs(3), q).await {
                Ok(Ok(v)) => (true, v),
                Ok(Err(e)) => {
                    // Connected but no schema_migrations: still report db reachability.
                    let ok = !matches!(e, sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::PoolClosed);
                    (ok, None)
                }
                Err(_) => (false, None),
            }
        }
        None => (false, None),
    };
    let mqtt = st.live.is_connected();
    let mqtt_ok = mqtt || !st.live.is_enabled();
    let cc = crate::control::status(&st.cfg);
    Json(Health {
        car_control: cc.status,
        car_control_reason: cc.reason,
        status: if db_ok && mqtt_ok { "ok" } else { "degraded" },
        db: db_ok,
        mqtt,
        teslamate_schema_version: schema,
        teslamate_schema: st.schema.report().await.status,
        source: st.mirror.data_source(),
        version: env!("CARGO_PKG_VERSION"),
        egress: crate::egress::status(&st),
    })
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Settings {
    teslamate: TeslaMateSettings,
    app: AppSettings,
    /// `enabled` | `disabled`
    car_control: &'static str,
    car_control_reason: Option<&'static str>,
    /// Allowlisted command names; `[]` when disabled.
    #[schema(value_type = Vec<super::command_doc::CommandNameDoc>)]
    car_commands: Vec<&'static str>,
    /// View-only mode is on (Settings or APERTURE_VIEW_ONLY): the UI shows no edit controls.
    view_only: bool,
    /// TeslaMate schema check (docs/API.md "TeslaMate schema check").
    teslamate_schema: crate::db::schema_check::SchemaReport,
    /// APERTURE_ALLOW_UI_SECRETS=true: API keys and Privacy & Security switches can be changed in Settings.
    ui_secrets: bool,
}

async fn settings(st: &AppState) -> Settings {
    let teslamate = match st.db() {
        Some(pool) => db::teslamate_settings(pool).await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read TeslaMate settings; using defaults");
            TeslaMateSettings::default()
        }),
        None => TeslaMateSettings::default(),
    };
    let cc = crate::control::status(&st.cfg);
    Settings {
        teslamate,
        app: AppSettings::load(&st.kv).await,
        car_control: cc.status,
        car_control_reason: cc.reason,
        car_commands: cc.commands,
        view_only: crate::ultra_secure::view_only_active(&st.cfg, &st.kv).await,
        teslamate_schema: st.schema.report().await,
        ui_secrets: st.cfg.allow_ui_secrets,
    }
}

/// TeslaMate settings, app settings and car-control status.
#[utoipa::path(get, path = "/api/v1/settings", tag = "settings", responses((status = 200, description = "Settings", body = Settings)))]
pub async fn get_settings(State(st): State<AppState>) -> Json<Settings> {
    Json(settings(&st).await)
}

/// Change app settings (currency, heatmap resolution, theme).
#[utoipa::path(
    put,
    path = "/api/v1/settings",
    tag = "settings",
    request_body = AppSettingsPatch,
    responses((status = 200, description = "Settings", body = Settings))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(patch): ApiJson<AppSettingsPatch>) -> ApiResult<Json<Settings>> {
    AppSettings::validate_patch(&patch).map_err(AppError::bad_request)?;
    AppSettings::apply(&st.kv, patch).await;
    Ok(Json(settings(&st).await))
}

// ------------------------------------------------------------ Privacy & Security

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = SecurityEffective)]
pub struct SecurityEffective {
    internet: bool,
    vehicle_controls: bool,
}

/// `SecuritySettings` in docs/API.md.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = SecuritySettings)]
pub struct SecurityView {
    ultra_secure: bool,
    internet_access: bool,
    vehicle_controls: bool,
    locked: bool,
    effective: SecurityEffective,
    car_control: &'static str,
    car_control_reason: Option<&'static str>,
    /// `EncryptionStatus` (docs/API.md "Secrets & encryption").
    encryption: crate::vault::EncryptionStatus,
    /// View-only mode in effect (the stored switch, or forced by APERTURE_VIEW_ONLY).
    view_only: bool,
    /// APERTURE_VIEW_ONLY=on: View-only mode can't be turned off (PUT /security does not exist).
    view_only_locked: bool,
    /// APERTURE_INTERNET_ACCESS=off: internet access is forced off.
    internet_locked: bool,
    /// APERTURE_ALLOW_UI_SECRETS=true: these switches can be changed here (else PUT answers 409 `env_only`).
    ui_secrets: bool,
}

fn security_view(st: &AppState, s: SecurityState) -> SecurityView {
    let locked = crate::egress::ultra_secure_locked();
    let configured = crate::control::configured_status(&st.cfg);
    SecurityView {
        ultra_secure: s.ultra_secure || locked,
        internet_access: s.internet_access,
        vehicle_controls: s.vehicle_controls,
        locked,
        effective: SecurityEffective {
            internet: crate::egress::internet_access(),
            vehicle_controls: crate::control::status(&st.cfg).status == "enabled",
        },
        car_control: configured.status,
        car_control_reason: configured.reason,
        encryption: crate::vault::EncryptionStatus::new(st.cfg.master_key.is_some(), st.secrets.plaintext_pending()),
        view_only: s.view_only || st.cfg.view_only,
        view_only_locked: st.cfg.view_only,
        internet_locked: crate::ultra_secure::internet_locked_off(),
        ui_secrets: st.cfg.allow_ui_secrets,
    }
}

/// Privacy & Security: Ultra Secure Mode, Internet Access, Vehicle Controls, View-only mode.
#[utoipa::path(get, path = "/api/v1/security", tag = "settings", responses((status = 200, description = "Security settings", body = SecurityView)))]
pub async fn get_security(State(st): State<AppState>) -> Json<SecurityView> {
    let s = SecurityState::load(&st.kv).await;
    Json(security_view(&st, s))
}

/// Change Privacy & Security switches. Loosening (Ultra Secure or View-only off) needs
/// `confirm: true`; while View-only mode is on, turning it off is the only change accepted.
/// Not registered when `APERTURE_VIEW_ONLY` locks View-only mode.
#[utoipa::path(
    put,
    path = "/api/v1/security",
    tag = "settings",
    request_body = SecurityPatch,
    responses(
        (status = 200, description = "Security settings", body = SecurityView),
        (status = 409, description = "`env_only` (no APERTURE_ALLOW_UI_SECRETS), `ultra_secure_locked` (APERTURE_ULTRA_SECURE forbids loosening) or `internet_locked` (APERTURE_INTERNET_ACCESS=off)", body = crate::error::ErrorBody),
    )
)]
pub async fn put_security(State(st): State<AppState>, ApiJson(p): ApiJson<SecurityPatch>) -> ApiResult<Json<SecurityView>> {
    if st.cfg.view_only {
        // Unreachable: the route is not registered while APERTURE_VIEW_ONLY locks the mode.
        return Err(super::guard::view_only_error());
    }
    if !st.cfg.allow_ui_secrets {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "env_only",
            "Privacy & Security comes from the server environment (APERTURE_ULTRA_SECURE, APERTURE_INTERNET_ACCESS, \
             APERTURE_CAR_CONTROL, APERTURE_VIEW_ONLY). APERTURE_ALLOW_UI_SECRETS=true allows changing it in Settings.",
        ));
    }
    if p.internet_access == Some(true) && crate::ultra_secure::internet_locked_off() {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "internet_locked",
            "Internet access is turned off by APERTURE_INTERNET_ACCESS and can't be turned on from Settings",
        ));
    }
    let cur = SecurityState::load(&st.kv).await;
    let next = cur.patched(&p, crate::egress::ultra_secure_locked()).map_err(|e| match e {
        PatchError::Locked => AppError::new(
            StatusCode::CONFLICT,
            "ultra_secure_locked",
            "Ultra Secure Mode is locked by APERTURE_ULTRA_SECURE and can't be turned off from Settings",
        ),
        PatchError::ConfirmationRequired => AppError::new(
            StatusCode::BAD_REQUEST,
            "confirmation_required",
            if cur.view_only {
                "turning View-only mode off needs an explicit \"confirm\": true"
            } else {
                "turning Ultra Secure Mode off needs an explicit \"confirm\": true"
            },
        ),
        PatchError::ViewOnly => super::guard::view_only_error(),
    })?;
    next.save(&st.kv).await;
    next.apply();
    if next != cur {
        tracing::warn!(
            ultra_secure = next.ultra_secure,
            internet_access = next.internet_access,
            vehicle_controls = next.vehicle_controls,
            view_only = next.view_only,
            "privacy & security settings changed"
        );
    }
    Ok(Json(security_view(&st, next)))
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct MapConfig {
    pmtiles_url: Option<String>,
    attribution: Option<String>,
}

/// The offline basemap, if one is installed.
#[utoipa::path(get, path = "/api/v1/map/config", tag = "system", responses((status = 200, description = "Map config", body = MapConfig)))]
pub async fn map_config(State(st): State<AppState>) -> Json<MapConfig> {
    let dir = st.cfg.tiles_dir.clone();
    let found = tokio::task::spawn_blocking(move || tiles::find_basemap(&dir)).await.ok().flatten();
    Json(MapConfig {
        attribution: found.as_ref().map(|_| "© OpenStreetMap contributors, © Protomaps".to_string()),
        pmtiles_url: found.map(|f| format!("/tiles/{f}")),
    })
}
