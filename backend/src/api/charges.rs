use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::request::Parts,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use super::{ApiJson, ApiQuery, BucketParam, Id, WindowQuery, rules, window};
use crate::{
    db::{
        self, Page,
        charges::{self, ChargeDetail, ChargeFilter, ChargeStats, ChargeSummary},
        decode_cursor, encode_cursor,
    },
    error::{ApiResult, AppError, ErrorBody},
    networks::{self, ChargingNetworks, NetworkCurve},
    state::AppState,
};

/// `ac` | `dc`
#[derive(Deserialize, Clone, Copy, Debug, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ChargeKind {
    Ac,
    Dc,
}

/// An optional network key (`^[a-z0-9_]{1,40}$`).
fn network_key(v: &Option<String>, _: &()) -> garde::Result {
    match v.as_deref() {
        Some(s) if !networks::valid_key(s) => Err(garde::Error::new("must match ^[a-z0-9_]{1,40}$")),
        _ => Ok(()),
    }
}

/// `?from&to&limit&cursor&geofence_id&kind&network` of a charge list.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ChargeListQuery {
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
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
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub geofence_id: Option<i64>,
    #[garde(skip)]
    #[param(inline)]
    pub kind: Option<ChargeKind>,
    /// Only sessions of this charging network (a `NetworkKey`; filtered after classification).
    #[garde(custom(network_key))]
    #[param(max_length = 40, pattern = "^[a-z0-9_]{1,40}$")]
    pub network: Option<String>,
}

/// `?from&to&geofence_id&kind&bucket` of charge statistics.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ChargeStatsQuery {
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    #[garde(range(min = 1))]
    #[param(minimum = 1)]
    pub geofence_id: Option<i64>,
    #[garde(skip)]
    #[param(inline)]
    pub kind: Option<ChargeKind>,
    /// Default `month`.
    #[garde(skip)]
    #[param(inline)]
    pub bucket: Option<BucketParam>,
}

fn filter(car: i64, from: &Option<String>, to: &Option<String>, geofence_id: Option<i64>, kind: Option<ChargeKind>) -> ChargeFilter {
    let (from, to) = window(from, to);
    let kind = kind.map(|k| match k {
        ChargeKind::Ac => "ac".to_string(),
        ChargeKind::Dc => "dc".to_string(),
    });
    ChargeFilter { car_id: Some(car), from, to, geofence_id, kind, ..Default::default() }
}

/// Charging sessions of a car, newest first.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/charges",
    tag = "charges",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), ChargeListQuery),
    responses((status = 200, description = "A page of charging sessions", body = Page<ChargeSummary>))
)]
pub async fn list(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<ChargeListQuery>) -> ApiResult<Json<Page<ChargeSummary>>> {
    let f = filter(car, &q.from, &q.to, q.geofence_id, q.kind);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let limit = q.limit.unwrap_or(50);
    let Some(key) = q.network.as_deref() else {
        return Ok(Json(charges::list(pool, st.app_db.as_ref(), rk, &f, limit, q.cursor.as_deref()).await?));
    };
    // The network is known only after annotation: classify the window, then page in memory.
    let all = networks::store::classified(pool, st.app_db.as_ref(), rk, &f).await?;
    Ok(Json(page_by_network(all, key, limit, q.cursor.as_deref())))
}

/// Sessions of one network, newest first, with the same keyset cursor as [`charges::list`].
fn page_by_network(all: Vec<ChargeSummary>, key: &str, limit: i64, cursor: Option<&str>) -> Page<ChargeSummary> {
    let after = cursor.and_then(decode_cursor);
    let mut items: Vec<ChargeSummary> = all
        .into_iter()
        .filter(|c| c.network.as_ref().is_some_and(|n| n.key == key))
        .filter(|c| after.is_none_or(|a| (c.start_date.0.naive_utc(), c.id) < a))
        .collect();
    items.sort_by_key(|c| std::cmp::Reverse((c.start_date, c.id)));
    let limit = limit.max(1) as usize;
    let more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = if more { items.last().map(|c| encode_cursor(c.start_date.0.naive_utc(), c.id)) } else { None };
    Page { items, next_cursor }
}

/// Charging totals and per-bucket series.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/charges/stats",
    tag = "charges",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), ChargeStatsQuery),
    responses((status = 200, description = "Charging statistics", body = ChargeStats))
)]
pub async fn stats(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<ChargeStatsQuery>) -> ApiResult<Json<ChargeStats>> {
    let f = filter(car, &q.from, &q.to, q.geofence_id, q.kind);
    let bucket = BucketParam::bucket(q.bucket);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let all = charges::all(pool, rk, &f).await?;
    Ok(Json(charges::compute_stats(&all, bucket)))
}

/// `?from&to&bucket` of charging networks.
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct NetworksQuery {
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
    /// Default `month`.
    #[garde(skip)]
    #[param(inline)]
    pub bucket: Option<BucketParam>,
}

/// Every session in the window grouped by the network it charged on.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/charges/networks",
    tag = "charges",
    params(("id" = i64, Path, minimum = 1, description = "Car id"), NetworksQuery),
    responses((status = 200, description = "Per-network spend, energy and stations", body = ChargingNetworks))
)]
pub async fn networks(State(st): State<AppState>, Id(car): Id, ApiQuery(q): ApiQuery<NetworksQuery>) -> ApiResult<Json<ChargingNetworks>> {
    let f = filter(car, &q.from, &q.to, None, None);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let all = networks::store::classified(pool, st.app_db.as_ref(), rk, &f).await?;
    Ok(Json(networks::compute_networks(&all, BucketParam::bucket(q.bucket))))
}

/// `/{id}/charges/networks/{key}`: a positive car id and a network key (`^[a-z0-9_]{1,40}$`).
pub struct CarNetwork(pub i64, pub String);

impl<S: Send + Sync> FromRequestParts<S> for CarNetwork {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Ok(axum::extract::Path((id, key))) = axum::extract::Path::<(i64, String)>::from_request_parts(parts, state).await else {
            return Err(AppError::invalid_request("id must be a positive integer"));
        };
        if id <= 0 {
            return Err(AppError::invalid_request("id must be a positive integer"));
        }
        if !networks::valid_key(&key) {
            return Err(AppError::bad_request("network key must match ^[a-z0-9_]{1,40}$"));
        }
        Ok(CarNetwork(id, key))
    }
}

/// Charging curve of one network: power against state of charge, per session and typical, plus a monthly trend.
#[utoipa::path(
    get,
    path = "/api/v1/cars/{id}/charges/networks/{key}/curve",
    tag = "charges",
    params(
        ("id" = i64, Path, minimum = 1, description = "Car id"),
        ("key" = String, Path, max_length = 40, pattern = "^[a-z0-9_]{1,40}$", description = "Network key"),
        WindowQuery,
    ),
    responses(
        (status = 200, description = "The network's charging curve (empty arrays when it has no sessions in the window)", body = NetworkCurve),
        (status = 400, description = "Invalid network key", body = ErrorBody),
    )
)]
pub async fn network_curve(
    State(st): State<AppState>,
    CarNetwork(car, key): CarNetwork,
    ApiQuery(q): ApiQuery<WindowQuery>,
) -> ApiResult<Json<NetworkCurve>> {
    let f = filter(car, &q.from, &q.to, None, None);
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let all = networks::store::classified(pool, st.app_db.as_ref(), rk, &f).await?;
    let sessions: Vec<&ChargeSummary> = all.iter().filter(|c| c.network.as_ref().is_some_and(|n| n.key == key)).collect();
    // The name of the newest session (DCFC Tracker networks carry their own), else the known name.
    let name = sessions
        .iter()
        .max_by_key(|c| (c.start_date, c.id))
        .and_then(|c| c.network.as_ref())
        .map(|n| n.name.clone())
        .or_else(|| networks::known_name(&key).map(str::to_string))
        .unwrap_or_else(|| key.clone());
    let ids: Vec<i64> = sessions.iter().map(|c| c.id).collect();
    let bins = networks::store::curve_bins(pool, &ids).await?;
    Ok(Json(networks::build_curve(&key, &name, &sessions, &bins)))
}

/// One charging session with its samples and cost breakdown.
#[utoipa::path(
    get,
    path = "/api/v1/charges/{id}",
    tag = "charges",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    responses((status = 200, description = "The session", body = ChargeDetail), (status = 404, description = "No such charge", body = ErrorBody))
)]
pub async fn detail(State(st): State<AppState>, Id(id): Id) -> ApiResult<Json<ChargeDetail>> {
    let pool = st.pool()?;
    let rk = db::range_kind(pool).await?;
    let app = st.app_pool()?;
    let summary = charges::get(pool, Some(app), rk, id).await?.ok_or_else(|| AppError::not_found("no such charge"))?;
    let samples = charges::samples(pool, id).await?;
    let cost_breakdown = match summary.place.geofence_id {
        Some(_) if st.tariffs.ensure_schema(app, st.cfg.no_migrate).await => crate::tariff::store::breakdown(pool, app, rk, id).await?,
        _ => None,
    };
    Ok(Json(ChargeDetail { summary, samples, cost_breakdown }))
}

/// `PATCH /api/v1/charges/{id}` body.
#[derive(Deserialize, ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = ChargeCostPatch)]
pub struct CostPatch {
    /// The session cost in the app currency; `null` clears it.
    #[garde(range(min = 0.0, max = 999_999_999_999.0), custom(rules::finite))]
    #[schema(minimum = 0.0, maximum = 999_999_999_999.0)]
    cost: Option<f64>,
}

/// Set (or clear) a session's cost by hand.
#[utoipa::path(
    patch,
    path = "/api/v1/charges/{id}",
    tag = "charges",
    params(("id" = i64, Path, minimum = 1, description = "Charge id")),
    request_body = CostPatch,
    responses((status = 200, description = "The updated session", body = ChargeSummary), (status = 404, description = "No such charge", body = ErrorBody))
)]
pub async fn patch(State(st): State<AppState>, Id(id): Id, ApiJson(body): ApiJson<CostPatch>) -> ApiResult<Json<ChargeSummary>> {
    let (pool, app) = st.pools()?;
    // Two databases: the manual source is recorded first (best effort: the table may be absent).
    // If the cost write then fails, the source does not match the cost and is ignored.
    let tables = st.dcfc.ensure_schema(app, st.cfg.no_migrate).await;
    if tables
        && charges::exists(pool, id).await?
        && let Err(e) = crate::dcfc::store::set_manual(app, id, body.cost.map(|c| crate::db::round(c, 2))).await
    {
        tracing::warn!(error = %e, "could not record manual cost source");
    }
    if !charges::set_cost(pool, id, body.cost).await? {
        return Err(AppError::not_found("no such charge"));
    }
    let rk = db::range_kind(pool).await?;
    charges::get(pool, Some(app), rk, id).await?.map(Json).ok_or_else(|| AppError::not_found("no such charge"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::networks::{classify, tests::charge};

    fn at(id: i64, date: &str, kind: &'static str) -> ChargeSummary {
        let mut c = charge(id, Some(kind));
        c.start_date = crate::time::Ts(date.parse().unwrap());
        c.network = classify(&c);
        c
    }

    #[test]
    fn network_pages() {
        let all = vec![
            at(1, "2026-11-01T00:00:00Z", "dc"),
            at(2, "2026-11-02T00:00:00Z", "ac"),
            at(3, "2026-11-03T00:00:00Z", "dc"),
            at(4, "2026-11-03T00:00:00Z", "dc"),
            at(5, "2026-11-05T00:00:00Z", "dc"),
        ];
        let p = page_by_network(all.clone(), "other_dc", 2, None);
        assert_eq!(p.items.iter().map(|c| c.id).collect::<Vec<_>>(), [5, 4]);
        let cur = p.next_cursor.unwrap();
        let p = page_by_network(all.clone(), "other_dc", 2, Some(&cur));
        assert_eq!(p.items.iter().map(|c| c.id).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(p.next_cursor, None);
        let p = page_by_network(all.clone(), "other_ac", 50, None);
        assert_eq!(p.items.iter().map(|c| c.id).collect::<Vec<_>>(), [2]);
        assert!(page_by_network(all, "tesla", 50, None).items.is_empty());
    }
}
