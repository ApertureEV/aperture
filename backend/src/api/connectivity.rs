//! `/api/v1/connectivity*`: Settings → Vehicle Connectivity. Thin wrappers over `crate::connectivity`.

use axum::{Json, extract::State};

use crate::{
    connectivity::{self, Connectivity},
    state::AppState,
};

/// Every vehicle data provider, its status and vehicles.
#[utoipa::path(get, path = "/api/v1/connectivity", tag = "connectivity", responses((status = 200, description = "Providers", body = Connectivity)))]
pub async fn get(State(st): State<AppState>) -> Json<Connectivity> {
    Json(connectivity::report(&st).await)
}
