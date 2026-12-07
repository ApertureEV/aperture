//! `/api/v1/connectivity*`: Settings → Vehicle Connectivity. Thin wrappers over `crate::connectivity`.

use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};

use crate::{
    connectivity::{self, Connectivity},
    error::{ApiResult, AppError},
    state::AppState,
};

/// Every vehicle data provider, its status and vehicles.
#[utoipa::path(get, path = "/api/v1/connectivity", tag = "connectivity", responses((status = 200, description = "Providers", body = Connectivity)))]
pub async fn get(State(st): State<AppState>) -> Json<Connectivity> {
    Json(connectivity::report(&st).await)
}

/// Starts a RivianMate sync now (in the background) and returns 202 with the providers.
#[utoipa::path(
    post,
    path = "/api/v1/connectivity/rivianmate/sync",
    tag = "connectivity",
    responses(
        (status = 202, description = "Started", body = Connectivity),
        (status = 400, description = "RivianMate is not configured", body = crate::error::ErrorBody)
    )
)]
pub async fn sync_rivianmate(State(st): State<AppState>) -> ApiResult<impl IntoResponse> {
    let Some(rm) = st.providers.rivianmate.clone() else {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "rivianmate_not_configured",
            "RivianMate is not configured (APERTURE_RIVIANMATE_DATABASE_URL)",
        ));
    };
    st.app_pool()?;
    rm.wake();
    Ok((StatusCode::ACCEPTED, Json(connectivity::report(&st).await)))
}
