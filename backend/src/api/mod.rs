//! HTTP routes.
//!
//! Every API route is declared once, with `#[utoipa::path]` on its handler, and registered
//! through `utoipa_axum::routes!`, so the router and the machine contract
//! (`docs/openapi.json`, see [`openapi`]) cannot drift apart. Every request body and query
//! goes through [`ApiJson`] / [`ApiQuery`]: unknown fields are rejected
//! (`deny_unknown_fields`), every field is checked with `garde`, and any failure is a
//! uniform 400 `{error:{code:"invalid_request",message}}`.

mod ai;
mod cars;
mod charges;
mod connectivity;
pub mod command_doc;
#[cfg(feature = "car-control")]
mod commands;
mod dcfc;
mod drivers;
mod drives;
mod fleet;
mod garage;
mod geofences;
pub mod guard;
mod heatmap;
mod insights;
mod mirror;
mod misc;
mod notify;
pub mod openapi;
mod parking;
mod range;
mod stream;
mod vehicle;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header, request::Parts},
    middleware,
};
use serde::{Deserialize, de::DeserializeOwned};
use tower_http::{
    compression::{CompressionLayer, DefaultPredicate},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, router::UtoipaMethodRouter, routes};

use crate::{auth, error::AppError, security, state::AppState, static_files, tiles, time::parse_iso};

/// Request bodies are small JSON documents; nothing legitimate comes close to this.
pub const BODY_LIMIT: usize = 64 * 1024;

// ------------------------------------------------------------ extractors

/// JSON body extractor: `Content-Type: application/json`, no unknown fields, every
/// field validated (`garde`). Rejections are uniform API errors without internals.
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned + garde::Validate<Context = ()>,
{
    type Rejection = AppError;
    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(v) = Json::<T>::from_request(req, state).await.map_err(json_rejection)?;
        v.validate().map_err(invalid)?;
        Ok(ApiJson(v))
    }
}

fn json_rejection(e: JsonRejection) -> AppError {
    match e.status() {
        StatusCode::UNSUPPORTED_MEDIA_TYPE => {
            AppError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type", "Content-Type must be application/json")
        }
        StatusCode::PAYLOAD_TOO_LARGE => AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", "request body is too large"),
        _ => AppError::invalid_request(body_error(&e.body_text())),
    }
}

/// A short, safe description of a body that does not match the schema: the offending
/// field name for unknown/missing fields (letters, digits and `_` only), never values.
fn body_error(serde_msg: &str) -> String {
    let field = |prefix: &str| -> Option<String> {
        let rest = serde_msg.split(prefix).nth(1)?;
        let name: String = rest.trim_start_matches('`').chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').take(64).collect();
        (!name.is_empty()).then_some(name)
    };
    if let Some(f) = field("unknown field ") {
        format!("unknown field `{f}`")
    } else if let Some(f) = field("missing field ") {
        format!("missing field `{f}`")
    } else if serde_msg.contains("EOF") || serde_msg.contains("expected value") || serde_msg.contains("syntax") {
        "request body is not valid JSON".into()
    } else {
        "request body does not match the schema for this endpoint".into()
    }
}

fn invalid(r: garde::Report) -> AppError {
    let msg = r
        .iter()
        .take(3)
        .map(|(path, e)| {
            let p = path.to_string();
            if p.is_empty() { e.to_string() } else { format!("{p}: {e}") }
        })
        .collect::<Vec<_>>()
        .join("; ");
    AppError::invalid_request(msg)
}

/// An optional JSON body (empty = `T::default()`), with the same rules as [`ApiJson`]
/// (the content type is checked by [`guard::content_type_guard`]).
///
/// Safe to deserialize (CodeQL `rust/unsafe-deserialization` is a false positive here):
/// `body` is the `Bytes` extractor's output, so it is already capped by the router-wide
/// 64 KiB `DefaultBodyLimit` (413 above it; see `tests/contract.rs`). `T` is a plain
/// typed serde struct with `deny_unknown_fields` (no type tags, no trait objects, no code
/// paths chosen by the input), and the result is then checked by `garde` before use.
pub fn optional_json<T>(body: &[u8]) -> Result<T, AppError>
where
    T: DeserializeOwned + Default + garde::Validate<Context = ()>,
{
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    let v: T = serde_json::from_slice(body).map_err(|e| AppError::invalid_request(body_error(&e.to_string())))?;
    v.validate().map_err(invalid)?;
    Ok(v)
}

/// Extractor for an optional JSON body: reads the bytes under the same [`BODY_LIMIT`]
/// (uniform 413 `payload_too_large`) and parses them with [`optional_json`].
pub struct ApiOptionalJson<T>(pub T);

impl<S: Send + Sync, T> FromRequest<S> for ApiOptionalJson<T>
where
    T: DeserializeOwned + Default + garde::Validate<Context = ()>,
{
    type Rejection = AppError;
    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let body = axum::body::Bytes::from_request(req, state).await.map_err(|e| match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", "request body is too large"),
            _ => AppError::invalid_request("request body could not be read"),
        })?;
        optional_json(&body).map(ApiOptionalJson)
    }
}

/// Query extractor with the same rules as [`ApiJson`].
pub struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned + garde::Validate<Context = ()>,
{
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let axum::extract::Query(v) = axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map_err(|e| AppError::invalid_request(query_error(&e.body_text())))?;
        v.validate().map_err(invalid)?;
        Ok(ApiQuery(v))
    }
}

fn query_error(msg: &str) -> String {
    match body_error(msg).as_str() {
        m if m.starts_with("unknown field") || m.starts_with("missing field") => m.replace("field", "query parameter"),
        _ => "query string does not match the schema for this endpoint".into(),
    }
}

/// Positive integer path id (`/{id}`).
pub struct Id(pub i64);

impl<S: Send + Sync> FromRequestParts<S> for Id {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match axum::extract::Path::<i64>::from_request_parts(parts, state).await {
            Ok(axum::extract::Path(id)) if id > 0 => Ok(Id(id)),
            _ => Err(AppError::invalid_request("id must be a positive integer")),
        }
    }
}

/// Opaque string path id (`/{id}` of conversations, proposals and MCP clients):
/// 1..64 characters of letters, digits, `_` and `-`.
pub struct Key(pub String);

pub fn valid_key(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl<S: Send + Sync> FromRequestParts<S> for Key {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match axum::extract::Path::<String>::from_request_parts(parts, state).await {
            Ok(axum::extract::Path(id)) if valid_key(&id) => Ok(Key(id)),
            _ => Err(AppError::invalid_request("id must be 1..64 characters of letters, digits, _ and -")),
        }
    }
}

// ------------------------------------------------------------ shared validators

/// `garde` custom rules (all take the field as declared, `Option`s included).
/// Names people type must not contain `<` or `>` (see [`rules::name`]).
pub fn has_angle_brackets(s: &str) -> bool {
    s.contains(['<', '>'])
}

pub const ANGLE_BRACKETS_MSG: &str = "must not contain < or >";

pub mod rules {
    /// An ISO-8601 timestamp or date (`parse_iso`), at most 40 characters.
    pub fn iso(v: &Option<String>, _: &()) -> garde::Result {
        match v.as_deref().filter(|s| !s.is_empty()) {
            Some(s) if s.len() > 40 || crate::time::parse_iso(s).is_none() => {
                Err(garde::Error::new("must be an ISO-8601 timestamp or date"))
            }
            _ => Ok(()),
        }
    }

    /// An opaque id (see [`super::valid_key`]).
    pub fn key(v: &Option<String>, _: &()) -> garde::Result {
        match v.as_deref().filter(|s| !s.is_empty()) {
            Some(s) if !super::valid_key(s) => Err(garde::Error::new("must be 1..64 characters of letters, digits, _ and -")),
            _ => Ok(()),
        }
    }

    /// Printable text: no control characters (newlines and tabs allowed when `multiline`).
    fn printable(s: &str, multiline: bool) -> garde::Result {
        if s.chars().any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t'))) {
            Err(garde::Error::new("must not contain control characters"))
        } else {
            Ok(())
        }
    }

    pub fn text(v: &str, _: &()) -> garde::Result {
        printable(v, false)
    }

    /// A name people type (geofence, MCP client, driver, vehicle nickname): printable text without `<` or `>` (docs/API.md
    /// "Implementation notes"). Defence in depth: names are only ever returned as JSON and shown as text.
    pub fn name(v: &str, _: &()) -> garde::Result {
        printable(v, false)?;
        if super::has_angle_brackets(v) { Err(garde::Error::new(super::ANGLE_BRACKETS_MSG)) } else { Ok(()) }
    }

    pub fn opt_text(v: &Option<String>, _: &()) -> garde::Result {
        v.as_deref().map_or(Ok(()), |s| printable(s, false))
    }

    /// An optional name or short note people type (driver note/login): like [`name`].
    pub fn opt_name(v: &Option<String>, _: &()) -> garde::Result {
        v.as_deref().map_or(Ok(()), |s| name(s, &()))
    }

    pub fn multiline(v: &str, _: &()) -> garde::Result {
        printable(v, true)
    }

    /// A finite number (JSON cannot carry NaN, but be explicit).
    pub fn finite(v: &Option<f64>, _: &()) -> garde::Result {
        match v {
            Some(x) if !x.is_finite() => Err(garde::Error::new("must be a finite number")),
            _ => Ok(()),
        }
    }
}

// ------------------------------------------------------------ shared queries

/// `?from=&to=` (ISO-8601, both optional).
#[derive(Deserialize, Default, Debug, IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct WindowQuery {
    /// Inclusive start (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub from: Option<String>,
    /// Exclusive end (ISO-8601).
    #[garde(custom(rules::iso))]
    #[param(value_type = Option<String>, format = DateTime, max_length = 40)]
    pub to: Option<String>,
}

pub type Window = (Option<chrono::DateTime<chrono::Utc>>, Option<chrono::DateTime<chrono::Utc>>);

/// Parses validated `from` / `to` values.
pub fn window(from: &Option<String>, to: &Option<String>) -> Window {
    let p = |v: &Option<String>| v.as_deref().filter(|s| !s.is_empty()).and_then(parse_iso);
    (p(from), p(to))
}

impl WindowQuery {
    pub fn window(&self) -> Window {
        window(&self.from, &self.to)
    }
}

/// `day` | `week` | `month` | `year` (default `month`).
#[derive(Deserialize, Clone, Copy, Debug, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BucketParam {
    Day,
    Week,
    Month,
    Year,
}

impl BucketParam {
    pub fn bucket(v: Option<Self>) -> crate::db::drives::Bucket {
        use crate::db::drives::Bucket;
        match v.unwrap_or(BucketParam::Month) {
            BucketParam::Day => Bucket::Day,
            BucketParam::Week => Bucket::Week,
            BucketParam::Month => Bucket::Month,
            BucketParam::Year => Bucket::Year,
        }
    }
}

// ------------------------------------------------------------ router

/// Registers routes, skipping every mutating one when `read_only` (View-only mode locked
/// by `APERTURE_VIEW_ONLY`): those paths then simply do not exist (404/405).
struct Routes {
    r: OpenApiRouter<AppState>,
    read_only: bool,
}

impl Routes {
    fn add(self, m: UtoipaMethodRouter<AppState>) -> Self {
        if self.read_only && mutating(&m.1) {
            return self;
        }
        Self { r: self.r.routes(m), ..self }
    }
}

fn mutating(p: &utoipa::openapi::path::Paths) -> bool {
    p.paths.values().any(|i| i.post.is_some() || i.put.is_some() || i.patch.is_some() || i.delete.is_some())
}

/// The stricter rate limit on one route (see [`guard::strict`]).
fn strict(m: UtoipaMethodRouter<AppState>, st: Option<&AppState>) -> UtoipaMethodRouter<AppState> {
    (m.0, m.1, guard::strict(m.2, st))
}

/// Public routes (no auth): health and the login flow.
fn public_routes(st: Option<&AppState>) -> OpenApiRouter<AppState> {
    // Login/logout stay in View-only mode: they change no data.
    OpenApiRouter::new()
        .routes(routes!(misc::health))
        .routes(strict(routes!(auth::login), st))
        .routes(routes!(auth::me))
        .routes(routes!(auth::logout))
}

/// Authenticated API routes. With `read_only`, no mutating route is registered.
fn protected_routes(read_only: bool, st: Option<&AppState>) -> OpenApiRouter<AppState> {
    let r = Routes { r: OpenApiRouter::new(), read_only };
    let r = r
        // settings, security, map
        .add(routes!(misc::get_settings))
        .add(routes!(misc::put_settings))
        .add(routes!(misc::get_security))
        .add(routes!(misc::put_security))
        .add(routes!(misc::map_config))
        // cars
        .add(routes!(cars::list))
        .add(routes!(garage::put_profile))
        .add(routes!(garage::summary))
        .add(routes!(garage::drive_stats))
        .add(routes!(garage::charge_stats))
        .add(routes!(cars::state))
        .add(routes!(cars::summary))
        .add(routes!(cars::get_departure))
        .add(routes!(cars::put_departure))
        .add(routes!(cars::get_smart_charge))
        .add(routes!(cars::put_smart_charge))
        // drives, charges
        .add(routes!(drives::list))
        .add(routes!(drives::stats))
        .add(routes!(drives::detail))
        .add(routes!(charges::list))
        .add(routes!(charges::stats))
        .add(routes!(charges::networks))
        .add(routes!(charges::network_curve))
        .add(routes!(charges::detail))
        .add(routes!(charges::patch))
        // drivers (clock-in/out groundwork)
        .add(routes!(drivers::list))
        .add(routes!(drivers::create))
        .add(routes!(drivers::update))
        .add(routes!(drivers::delete))
        .add(routes!(drivers::clock_in))
        .add(routes!(drivers::clock_out))
        .add(routes!(drivers::list_assignments))
        .add(routes!(drivers::create_assignment))
        .add(routes!(drivers::delete_assignment))
        .add(routes!(drivers::car_driver))
        // DCFC Tracker
        .add(routes!(dcfc::get_suggestion))
        .add(routes!(dcfc::accept))
        .add(routes!(dcfc::reject))
        .add(routes!(dcfc::undo))
        .add(routes!(dcfc::get_settings))
        .add(routes!(dcfc::put_settings))
        .add(routes!(dcfc::test))
        .add(routes!(dcfc::status))
        .add(routes!(dcfc::sync))
        // Ion (AI) + MCP clients
        .add(routes!(ai::get_settings))
        .add(routes!(ai::put_settings))
        .add(strict(routes!(ai::chat), st))
        .add(routes!(ai::list_conversations))
        .add(routes!(ai::get_conversation))
        .add(routes!(ai::delete_conversation))
        .add(routes!(ai::list_proposals))
        .add(routes!(ai::apply_proposal))
        .add(routes!(ai::dismiss_proposal))
        .add(routes!(ai::undo_proposal))
        .add(routes!(ai::audit))
        .add(routes!(ai::list_clients))
        .add(routes!(ai::create_client))
        .add(routes!(ai::revoke_client))
        // geofences + tariffs
        .add(routes!(geofences::list))
        .add(routes!(geofences::create))
        .add(routes!(geofences::impact))
        .add(routes!(geofences::update))
        .add(routes!(geofences::delete))
        .add(routes!(geofences::copy_to_teslamate))
        .add(routes!(geofences::recalculate))
        .add(routes!(geofences::get_tariff))
        .add(routes!(geofences::put_tariff))
        .add(routes!(geofences::delete_tariff))
        .add(routes!(geofences::preview_tariff))
        .add(routes!(heatmap::heatmap))
        // insights
        .add(routes!(insights::get_settings))
        .add(routes!(insights::put_settings))
        .add(routes!(insights::get_fuel))
        .add(routes!(insights::put_fuel))
        .add(routes!(insights::sync_fuel))
        .add(routes!(insights::battery))
        .add(routes!(insights::vampire))
        .add(routes!(insights::energy))
        .add(routes!(insights::savings))
        .add(routes!(insights::recap))
        .add(routes!(insights::trips))
        .add(routes!(insights::trip))
        // vehicle
        .add(routes!(vehicle::report))
        .add(routes!(vehicle::put))
        .add(routes!(vehicle::recalls))
        .add(routes!(vehicle::get_settings))
        .add(routes!(vehicle::put_settings))
        // range + parking
        .add(routes!(range::places))
        .add(routes!(range::predict))
        .add(routes!(parking::stays))
        .add(routes!(parking::heatmap))
        .add(routes!(parking::spots))
        .add(routes!(parking::get_settings))
        .add(routes!(parking::put_settings))
        // notifications
        .add(routes!(notify::get_settings))
        .add(routes!(notify::put_settings))
        .add(routes!(notify::test))
        // vehicle connectivity
        .add(routes!(connectivity::get))
        .add(routes!(connectivity::sync_rivianmate))
        // Tesla Fleet
        .add(routes!(fleet::get_settings))
        .add(routes!(fleet::put_settings))
        .add(routes!(fleet::test))
        .add(routes!(fleet::status))
        .add(routes!(fleet::sync))
        .add(routes!(fleet::rematch))
        .add(routes!(fleet::sessions))
        .add(routes!(fleet::drive_fsd))
        .add(routes!(fleet::insights_fsd))
        // TeslaMateApi mirror (data source)
        .add(routes!(mirror::setup_status))
        .add(routes!(mirror::mirror_status))
        .add(routes!(mirror::mirror_sync))
        .add(strict(routes!(mirror::mirror_test), st))
        .add(strict(routes!(mirror::put_mirror_config, mirror::delete_mirror_config), st))
        .add(routes!(stream::stream));
    r.r
}

/// The OpenAPI document: every route [`build_router`] can register (car commands
/// included, which exist only in `car-control` builds with `APERTURE_CAR_CONTROL=on`).
/// `docs/openapi.json` is this, pretty-printed (`openapi_spec_is_current` checks it).
pub fn openapi() -> utoipa::openapi::OpenApi {
    let (_, public) = public_routes(None).split_for_parts();
    let (_, protected) = protected_routes(false, None).split_for_parts();
    openapi::document(public, protected)
}

/// `METHOD /path` of every mutating route [`build_router`] registers for `cfg` (car
/// commands aside, which also need a car-control client). Used to prove that
/// `APERTURE_VIEW_ONLY` leaves none but sign-in/out.
pub fn registered_mutating_routes(cfg: &crate::config::Config) -> Vec<String> {
    let mut out = Vec::new();
    for doc in [public_routes(None).into_openapi(), protected_routes(cfg.view_only, None).into_openapi()] {
        for (path, item) in doc.paths.paths {
            for (m, op) in [("POST", &item.post), ("PUT", &item.put), ("PATCH", &item.patch), ("DELETE", &item.delete)] {
                if op.is_some() {
                    out.push(format!("{m} {path}"));
                }
            }
        }
    }
    out.sort();
    out
}

pub fn build_router(state: AppState) -> Router {
    let read_only = state.cfg.view_only;
    let (public, _) = public_routes(Some(&state)).split_for_parts();
    let (protected, _) = protected_routes(read_only, Some(&state)).split_for_parts();

    // Car commands exist only in `car-control` builds, and are only routed when
    // APERTURE_CAR_CONTROL=on built a client (and View-only mode is not locked).
    // Otherwise these paths are 404. Documented in `command_doc`.
    #[cfg(feature = "car-control")]
    let protected = if state.control.is_some() {
        let p = protected.route("/api/v1/commands/log", axum::routing::get(commands::log));
        if read_only {
            p
        } else {
            p.route("/api/v1/cars/{id}/commands/{command}", guard::strict(axum::routing::post(commands::execute), Some(&state)))
        }
    } else {
        protected
    };

    // The machine contract, for tooling during development only (never in release builds).
    #[cfg(debug_assertions)]
    let protected = protected.route("/api/v1/openapi.json", axum::routing::get(|| async { Json(openapi()) }));

    let protected = protected.route_layer(middleware::from_fn_with_state(state.clone(), auth::require_auth));

    let api = public
        .merge(protected)
        .layer(middleware::from_fn_with_state(state.clone(), guard::view_only_guard))
        .layer(middleware::from_fn(guard::content_type_guard))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")));
    let api = guard::rate_limit(api, &state, state.cfg.rate_limit.global)
        .fallback(static_files::spa)
        // DefaultPredicate never compresses `text/event-stream`, so SSE frames
        // are flushed immediately through Pangolin / Cloudflare.
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new()));

    // Tiles are not compressed (Range responses must stay byte-exact).
    let tiles = Router::new()
        .route("/tiles/{file}", axum::routing::get(tiles::serve))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::require_auth));

    // MCP (inbound only): its own guard (enabled? auth layer? bearer token?).
    let mcp = guard::rate_limit(crate::ai::mcp::router(state.clone()), &state, state.cfg.rate_limit.global);
    let mut app = tiles.merge(api).with_state(state).merge(mcp);
    for l in security::header_layers() {
        app = app.layer(l);
    }
    app.layer(middleware::from_fn(security::csrf_guard)).layer(TraceLayer::new_for_http())
}
