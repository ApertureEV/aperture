//! The API contract (`docs/openapi.json`) and the guards every route sits behind.
//!
//! Every route is enumerated from the generated OpenAPI document (which `utoipa_axum`
//! builds from the same registrations as the router), so a new route is covered here
//! automatically. No database needed.
//!
//! Regenerate the committed spec after changing a route or a request/response type:
//!   APERTURE_UPDATE_OPENAPI=1 cargo test --test contract openapi_spec_is_current

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn config(env: &[(&str, &str)]) -> Config {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.entry("APERTURE_AUTH".into()).or_insert("none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    Config::from_lookup(|k| m.get(k).cloned()).unwrap()
}

fn app_with(env: &[(&str, &str)], kv: KvStore) -> Router {
    build_router(AppState::new(config(env), None, Arc::new(LiveHub::new()), kv))
}

fn app(env: &[(&str, &str)]) -> Router {
    app_with(env, KvStore::memory_only())
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn req(method: &Method, uri: &str, csrf: bool, body: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if csrf {
        b = b.header("x-aperture", "1");
    }
    match body {
        Some(s) => b.header("content-type", "application/json").body(Body::from(s.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    }
}

/// Every (method, path) in the contract, path parameters filled in.
fn operations() -> Vec<(Method, String, String)> {
    let spec = serde_json::to_value(aperture::api::openapi()).unwrap();
    let mut out = Vec::new();
    for (path, item) in spec["paths"].as_object().unwrap() {
        for m in ["get", "put", "post", "delete", "patch"] {
            if item.get(m).is_some() {
                let uri = path.replace("{id}", "1").replace("{command}", "wake_up").replace("{key}", "tesla");
                out.push((Method::from_bytes(m.to_uppercase().as_bytes()).unwrap(), uri, path.clone()));
            }
        }
    }
    assert!(out.len() > 80, "the contract lists every route ({} found)", out.len());
    out
}

fn mutating(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD)
}

const PUBLIC: &[(&str, &str)] = &[("GET", "/api/v1/health"), ("GET", "/api/v1/auth/me"), ("POST", "/api/v1/auth/login"), ("POST", "/api/v1/auth/logout")];

/// Car commands are routed only in car-control builds with APERTURE_CAR_CONTROL=on.
fn command_route(path: &str) -> bool {
    path.contains("/commands/") || path.ends_with("/commands/log")
}

fn is_public(m: &Method, path: &str) -> bool {
    PUBLIC.iter().any(|(pm, pp)| *pm == m.as_str() && *pp == path)
}

#[test]
fn openapi_spec_is_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/openapi.json");
    let generated = aperture::api::openapi().to_pretty_json().unwrap() + "\n";
    if std::env::var("APERTURE_UPDATE_OPENAPI").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &generated).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "docs/openapi.json is stale. Regenerate it:\n  APERTURE_UPDATE_OPENAPI=1 cargo test --test contract openapi_spec_is_current\n\
         then run `pnpm gen:api` in web/ to refresh the generated TypeScript types."
    );
}

#[test]
fn operation_ids_are_unique() {
    let spec = serde_json::to_value(aperture::api::openapi()).unwrap();
    let mut seen = std::collections::HashSet::new();
    for (path, item) in spec["paths"].as_object().unwrap() {
        for (m, op) in item.as_object().unwrap() {
            let id = op["operationId"].as_str().unwrap_or_else(|| panic!("{m} {path}: no operationId"));
            assert!(seen.insert(id.to_string()), "{m} {path}: duplicate operationId {id}");
        }
    }
}

#[test]
fn every_request_body_is_a_named_strict_schema() {
    let spec = serde_json::to_value(aperture::api::openapi()).unwrap();
    let schemas = &spec["components"]["schemas"];
    for (path, item) in spec["paths"].as_object().unwrap() {
        for (m, op) in item.as_object().unwrap() {
            let Some(body) = op.get("requestBody") else { continue };
            let schema = &body["content"]["application/json"]["schema"];
            let name = schema["$ref"]
                .as_str()
                .or_else(|| schema["oneOf"].as_array().and_then(|a| a.iter().find_map(|s| s["$ref"].as_str())))
                .unwrap_or_else(|| panic!("{m} {path}: request body is not a named schema: {schema}"))
                .trim_start_matches("#/components/schemas/");
            let s = &schemas[name];
            assert_eq!(s["type"], "object", "{m} {path}: {name} is an object");
            assert!(s["properties"].is_object(), "{m} {path}: {name} declares its properties");
        }
    }
}

/// Every mutating route needs the CSRF header, and every non-public route needs a session.
#[tokio::test]
async fn every_route_requires_auth_and_csrf() {
    // Tailscale mode with no identity header: unauthenticated.
    let unauth = app(&[("APERTURE_AUTH", "tailscale")]);
    for (m, uri, path) in operations() {
        if mutating(&m) {
            let (s, v) = send(&unauth, req(&m, &uri, false, None)).await;
            assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("csrf")), "{m} {path} without X-Aperture");
        }
        if is_public(&m, &path) || command_route(&path) {
            continue;
        }
        let (s, v) = send(&unauth, req(&m, &uri, true, None)).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("unauthorized")), "{m} {path} without a session");
    }
}

/// View-only mode switched on in Settings: every mutating route answers 403 `view_only`,
/// except signing in/out and PUT /security (which only accepts turning it off).
#[tokio::test]
async fn view_only_blocks_every_mutating_route() {
    let kv = KvStore::memory_only();
    kv.put("security", json!({"view_only": true})).await;
    // One request per route exceeds the default burst (120) once the API has that many routes.
    let app = app_with(&[("APERTURE_RATE_LIMIT", "off")], kv);
    let mut blocked = 0;
    for (m, uri, path) in operations().into_iter().filter(|o| o.2 != "/api/v1/stream") {
        if command_route(&path) || (m == Method::PUT && path == "/api/v1/security") {
            continue;
        }
        let exempt = matches!((m.as_str(), path.as_str()), ("POST", "/api/v1/auth/login" | "/api/v1/auth/logout"));
        let (s, v) = send(&app, req(&m, &uri, true, Some("{}"))).await;
        if mutating(&m) && !exempt {
            assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("view_only")), "{m} {path}");
            blocked += 1;
        } else {
            assert_ne!(v["error"]["code"].as_str(), Some("view_only"), "{m} {path} must stay readable");
        }
    }
    assert!(blocked > 30, "{blocked} mutating routes");
    // The only accepted change: turning it off, with a confirmation.
    let put = |b: &str| req(&Method::PUT, "/api/v1/security", true, Some(b));
    let (s, v) = send(&app, put(r#"{"vehicle_controls":false}"#)).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("view_only")));
    let (s, v) = send(&app, put(r#"{"view_only":false}"#)).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("confirmation_required")));
    let (s, v) = send(&app, req(&Method::GET, "/api/v1/settings", false, None)).await;
    assert_eq!((s, v["view_only"].as_bool()), (StatusCode::OK, Some(true)));
    let (s, v) = send(&app, put(r#"{"view_only":false,"confirm":true}"#)).await;
    assert_eq!((s, v["view_only"].as_bool()), (StatusCode::OK, Some(false)));
    let (s, _) = send(&app, req(&Method::PUT, "/api/v1/settings", true, Some(r#"{"theme":"dark"}"#))).await;
    assert_eq!(s, StatusCode::OK, "writable again");
}

/// APERTURE_VIEW_ONLY=on: no mutating route is registered at all.
#[tokio::test]
async fn view_only_env_lock_registers_no_mutating_route() {
    let app = app(&[("APERTURE_VIEW_ONLY", "on")]);
    for (m, uri, path) in operations().into_iter().filter(|o| o.2 != "/api/v1/stream") {
        let (s, v) = send(&app, req(&m, &uri, true, Some("{}"))).await;
        if !mutating(&m) {
            assert_ne!(v["error"]["code"].as_str(), Some("view_only"), "{m} {path} must stay readable");
            continue;
        }
        if matches!(path.as_str(), "/api/v1/auth/login" | "/api/v1/auth/logout") {
            continue;
        }
        // Not registered: 404 (no such path) or 405 (only the GET of that path exists;
        // the View-only guard in front of it may answer 403 first).
        let ok = matches!(s, StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED)
            || (s == StatusCode::FORBIDDEN && v["error"]["code"] == "view_only");
        assert!(ok, "{m} {path}: {s} {v}");
    }
    let (_, v) = send(&app, req(&Method::GET, "/api/v1/security", false, None)).await;
    assert_eq!((v["view_only"].as_bool(), v["view_only_locked"].as_bool()), (Some(true), Some(true)));
    // Proof the routes are absent, not just guarded: the router itself has no mutating route.
    let routes = aperture::api::registered_mutating_routes(&config(&[("APERTURE_VIEW_ONLY", "on")]));
    assert_eq!(routes, vec!["POST /api/v1/auth/login".to_string(), "POST /api/v1/auth/logout".to_string()]);
    let all = aperture::api::registered_mutating_routes(&config(&[]));
    assert!(all.len() > 40 && all.contains(&"PUT /api/v1/security".to_string()), "{all:?}");
}

#[tokio::test]
async fn strict_input_validation() {
    let app = app(&[]);
    let put = |uri: &str, b: &str| req(&Method::PUT, uri, true, Some(b));
    // Unknown fields, wrong types, out-of-range values: uniform 400 invalid_request.
    for (uri, body) in [
        ("/api/v1/settings", r#"{"theme":"dark","admin":true}"#),
        ("/api/v1/settings", r#"{"heatmap_default_resolution":"9"}"#),
        ("/api/v1/settings", r#"{"heatmap_default_resolution":42}"#),
        ("/api/v1/settings", r#"{"currency":"DOLLARS"}"#),
        ("/api/v1/security", r#"{"confirm":"yes"}"#),
        ("/api/v1/parking/settings", r#"{"hidden_geofence_ids":[0]}"#),
        ("/api/v1/parking/settings", r#"{"min_stay_minutes":-1}"#),
        ("/api/v1/settings", r#"not json"#),
    ] {
        let (s, v) = send(&app, put(uri, body)).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{uri} {body}: {v}");
        let msg = v["error"]["message"].as_str().unwrap();
        assert!(!msg.contains("line") && !msg.contains("column") && !msg.contains("DOLLARS"), "no parser internals or echoed values: {msg}");
    }
    // Query strings too.
    for uri in [
        "/api/v1/cars/1/drives?limit=501",
        "/api/v1/cars/1/drives?from=yesterday",
        "/api/v1/cars/1/drives?debug=1",
        "/api/v1/cars/1/charges?kind=nuclear",
        "/api/v1/cars/1/range?lat=91&lon=0",
        "/api/v1/cars/1/heatmap?drive_ids=1,x",
        "/api/v1/ai/proposals?conversation_id=../../etc",
    ] {
        let (s, v) = send(&app, req(&Method::GET, uri, false, None)).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{uri}: {v}");
    }
    // Path ids are positive integers / safe keys.
    for uri in ["/api/v1/cars/0/summary", "/api/v1/cars/-1/summary", "/api/v1/drives/abc"] {
        let (s, v) = send(&app, req(&Method::GET, uri, false, None)).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{uri}");
    }
    let (s, _) = send(&app, req(&Method::DELETE, "/api/v1/ai/conversations/a%20b", true, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

/// Names people type (geofence, MCP client) reject `<` and `>`: 400 invalid_request naming the
/// field, never echoing the value, before anything is stored (docs/API.md "Implementation notes").
#[tokio::test]
async fn names_reject_angle_brackets() {
    let app = app(&[]);
    let geofence = |name: &str| json!({"name": name, "latitude": 37.77, "longitude": -122.42, "radius": 50, "billing_type": "per_kwh", "cost_per_unit": null, "session_fee": null}).to_string();
    for name in ["<script>alert(1);</script>", "Home >", "a<b"] {
        for (m, uri, body) in [
            (Method::POST, "/api/v1/geofences", geofence(name)),
            (Method::PUT, "/api/v1/geofences/1", geofence(name)),
            (Method::POST, "/api/v1/geofences/impact", geofence(name)),
            (Method::POST, "/api/v1/ai/mcp/clients", json!({"name": name}).to_string()),
        ] {
            let (s, v) = send(&app, req(&m, uri, true, Some(&body))).await;
            assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{m} {uri} {name}: {v}");
            let msg = v["error"]["message"].as_str().unwrap();
            assert!(msg.contains("name") && msg.contains("must not contain < or >"), "{msg}");
            assert!(!msg.contains("script") && !msg.contains("Home"), "never echoes the value: {msg}");
        }
    }
}

#[tokio::test]
async fn content_type_and_body_limit() {
    let app = app(&[]);
    // A body that is not JSON.
    let r = Request::builder()
        .method(Method::PUT)
        .uri("/api/v1/settings")
        .header("x-aperture", "1")
        .header("content-type", "text/plain")
        .body(Body::from(r#"{"theme":"dark"}"#))
        .unwrap();
    let (s, v) = send(&app, r).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, Some("unsupported_media_type")));
    // Form posts are refused even on bodiless-by-design routes.
    let r = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/integrations/tesla/sync")
        .header("x-aperture", "1")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("backfill=true"))
        .unwrap();
    let (s, _) = send(&app, r).await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    // Over the body limit.
    let big = format!(r#"{{"theme":"{}"}}"#, "x".repeat(aperture::api::BODY_LIMIT + 1));
    let (s, v) = send(&app, req(&Method::PUT, "/api/v1/settings", true, Some(&big))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("payload_too_large")));
    // The optional-JSON routes (`optional_json`) read their `Bytes` under the same limit.
    let big = format!(r#"{{"backfill":true,"x":"{}"}}"#, "x".repeat(65 * 1024));
    let (s, v) = send(&app, req(&Method::POST, "/api/v1/integrations/tesla/sync", true, Some(&big))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("payload_too_large")));
    // Bodiless POSTs still work.
    let (s, v) = send(&app, req(&Method::POST, "/api/v1/insights/fuel/sync", true, None)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
}

#[tokio::test]
async fn rate_limits() {
    // Strict: 3 a minute on login (password mode not configured: 400, but still counted).
    let app = app(&[("APERTURE_RATE_LIMIT_STRICT_PER_MIN", "3"), ("APERTURE_RATE_LIMIT_STRICT_BURST", "3")]);
    for _ in 0..3 {
        let (s, _) = send(&app, req(&Method::POST, "/api/v1/auth/login", true, Some(r#"{"password":"x"}"#))).await;
        assert_ne!(s, StatusCode::TOO_MANY_REQUESTS);
    }
    let resp = app.clone().oneshot(req(&Method::POST, "/api/v1/auth/login", true, Some(r#"{"password":"x"}"#))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(resp.headers().contains_key("retry-after"));
    // Other routes are not affected by the strict limit.
    let (s, _) = send(&app, req(&Method::GET, "/api/v1/health", false, None)).await;
    assert_eq!(s, StatusCode::OK);

    // Global: a burst of 5.
    let app = app_with(&[("APERTURE_RATE_LIMIT_PER_MIN", "5"), ("APERTURE_RATE_LIMIT_BURST", "5")], KvStore::memory_only());
    let mut codes = Vec::new();
    for _ in 0..7 {
        let (s, v) = send(&app, req(&Method::GET, "/api/v1/health", false, None)).await;
        codes.push((s, v["error"]["code"].as_str().map(str::to_string)));
    }
    assert_eq!(codes.iter().filter(|(s, _)| *s == StatusCode::OK).count(), 5, "{codes:?}");
    assert_eq!(codes.last().unwrap(), &(StatusCode::TOO_MANY_REQUESTS, Some("rate_limited".into())));

    // Off.
    let app = app_with(&[("APERTURE_RATE_LIMIT", "off"), ("APERTURE_RATE_LIMIT_BURST", "1")], KvStore::memory_only());
    for _ in 0..5 {
        let (s, _) = send(&app, req(&Method::GET, "/api/v1/health", false, None)).await;
        assert_eq!(s, StatusCode::OK);
    }
}

/// Settings → Vehicle Connectivity without any database: every provider listed, in order.
#[tokio::test]
async fn connectivity_lists_every_provider() {
    let (s, v) = send(&app(&[]), req(&Method::GET, "/api/v1/connectivity", false, None)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ids: Vec<&str> = v["providers"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["teslamate", "rivianmate", "lucidmate", "bydmate", "xiaomimate"]);
    assert_eq!(v["providers"][0]["status"], "not_configured");
    assert_eq!(v["providers"][0]["setup_env"], "DATABASE_URL");
    assert_eq!(v["providers"][0]["mode"], "direct");
}
