//! API error type: `{ "error": { "code", "message" } }`.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug)]
pub struct AppError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// Set on 401s so the UI knows how to recover (`Me.auth_mode`).
    pub auth_mode: Option<&'static str>,
}

pub type ApiResult<T> = Result<T, AppError>;

/// `{ "error": { "code", "message", "auth_mode"? } }` (OpenAPI component `ApiError`).
#[derive(serde::Serialize, utoipa::ToSchema)]
#[schema(as = ApiError)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ErrorDetail {
    /// Machine-readable code, e.g. `invalid_request`, `unauthorized`, `csrf`, `view_only`,
    /// `not_found`, `rate_limited`.
    pub code: String,
    /// Human-readable; never contains internals (SQL, stack traces, secrets).
    pub message: String,
    /// Present on every 401: how the UI should recover.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<crate::config::AuthMode>)]
    pub auth_mode: Option<String>,
}

impl AppError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), auth_mode: None }
    }
    pub fn with_auth_mode(mut self, mode: &'static str) -> Self {
        self.auth_mode = Some(mode);
        self
    }
    /// 400 `invalid_request`: the request does not match the contract (docs/openapi.json).
    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }
    /// A semantic validation failure; same uniform shape as [`AppError::invalid_request`].
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::invalid_request(message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }
    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }
    pub fn db_unavailable() -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "db_unavailable", "database is not configured or unreachable")
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let mut err = json!({ "code": self.code, "message": self.message });
        if let Some(mode) = self.auth_mode {
            err["auth_mode"] = json!(mode);
        }
        (self.status, Json(json!({ "error": err }))).into_response()
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => AppError::not_found("not found"),
            // Undefined table / column / function / type: TeslaMate's schema no longer has
            // something Aperture uses (`db::schema_check`).
            sqlx::Error::Database(ref d) if matches!(d.code().as_deref(), Some("42P01" | "42703" | "42883" | "42704")) => {
                tracing::error!(error = %e, "TeslaMate schema mismatch");
                crate::db::schema_check::request_recheck();
                AppError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "schema_mismatch",
                    "TeslaMate's database is missing something Aperture needs. See Settings → About.",
                )
            }
            sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::PoolClosed => {
                tracing::warn!(error = %e, "database unavailable");
                AppError::db_unavailable()
            }
            other => {
                // sqlx errors never contain the connection password.
                tracing::error!(error = %other, "database error");
                AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "db_error", "database error")
            }
        }
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!(error = %e, "internal error");
        AppError::internal("internal error")
    }
}
