//! Car control kill switch and command safety. No database needed (the audit
//! log falls back to memory). Commands only ever go to a local axum mock of
//! TeslaMateApi on 127.0.0.1; no real URL or token is used.
//!
//! Run both ways:
//!   cargo test --test car_control                         # read-only build
//!   cargo test --test car_control --features car-control  # control-capable build

use std::{collections::HashMap, sync::Arc};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// Every command name, plus a couple that are never supported.
const ALL_COMMANDS: &[&str] = &[
    "wake_up",
    "charge_start",
    "charge_stop",
    "set_charge_limit",
    "set_charging_amps",
    "charge_port_door_open",
    "charge_port_door_close",
    "auto_conditioning_start",
    "auto_conditioning_stop",
    "set_temps",
    "door_lock",
    "door_unlock",
    "honk_horn",
    "flash_lights",
    "set_scheduled_departure",
    "remote_start_drive",
    "actuate_trunk",
];

fn config(env: &[(&str, &str)]) -> Config {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.entry("APERTURE_AUTH".into()).or_insert("none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    Config::from_lookup(|k| m.get(k).cloned()).unwrap()
}

fn app(cfg: Config) -> Router {
    build_router(AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only()))
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>, csrf: bool) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut b = Request::builder().method(method).uri(uri);
    if csrf {
        b = b.header("x-aperture", "1");
    }
    let req = match body {
        Some(v) => b.header("content-type", "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) };
    (status, v, headers)
}

/// With the switch off, every command path (and the log) is a plain 404, for
/// every method, with or without confirmation.
async fn assert_no_command_routes(app: &Router) {
    for cmd in ALL_COMMANDS {
        let uri = format!("/api/v1/cars/1/commands/{cmd}");
        let body = json!({"confirm": true, "params": {"percent": 80}});
        for (m, b) in [(Method::POST, Some(body.clone())), (Method::GET, None), (Method::PUT, Some(body.clone()))] {
            let (s, v, _) = call(app, m.clone(), &uri, b, true).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{m} {uri}: {v}");
            assert_eq!(v["error"]["code"], "not_found", "{m} {uri}: {v}");
        }
    }
    for uri in ["/api/v1/commands/log", "/api/v1/cars/1/commands", "/api/v1/cars/1/wake_up"] {
        let (s, _, _) = call(app, Method::GET, uri, None, false).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{uri}");
    }
}

async fn assert_disabled_status(app: &Router, reason: &str) {
    let (_, h, _) = call(app, Method::GET, "/api/v1/health", None, false).await;
    assert_eq!(h["car_control"], "disabled", "{h}");
    assert_eq!(h["car_control_reason"], reason, "{h}");
    assert!(!h["egress"]["internal"].as_array().unwrap().iter().any(|p| p == "teslamate_api"), "{h}");
    let (s, st, _) = call(app, Method::GET, "/api/v1/settings", None, false).await;
    assert_eq!(s, StatusCode::OK, "{st}");
    assert_eq!(st["car_control"], "disabled");
    assert_eq!(st["car_control_reason"], reason);
    assert_eq!(st["car_commands"], json!([]));
}

#[tokio::test]
async fn default_is_read_only() {
    // Even with TeslaMateApi variables present, the default (switch unset) is off.
    let app = app(config(&[("TESLAMATEAPI_URL", "http://127.0.0.1:9"), ("TESLAMATEAPI_TOKEN", "<API_TOKEN>")]));
    assert_disabled_status(&app, "disabled by environment").await;
    assert_no_command_routes(&app).await;
}

#[tokio::test]
async fn explicit_off_is_read_only() {
    for v in ["off", "false", "0", "OFF"] {
        let app = app(config(&[("APERTURE_CAR_CONTROL", v)]));
        assert_disabled_status(&app, "disabled by environment").await;
        assert_no_command_routes(&app).await;
    }
}

#[cfg(not(feature = "car-control"))]
#[tokio::test]
async fn on_without_feature_is_not_compiled_in() {
    let cfg = config(&[
        ("APERTURE_CAR_CONTROL", "on"),
        ("TESLAMATEAPI_URL", "http://127.0.0.1:9"),
        ("TESLAMATEAPI_TOKEN", "<API_TOKEN>"),
    ]);
    let app = app(cfg);
    assert_disabled_status(&app, "not compiled in").await;
    assert_no_command_routes(&app).await;
}

#[cfg(feature = "car-control")]
mod enabled {
    use super::*;
    use std::{
        sync::{
            Mutex,
            atomic::{AtomicU8, Ordering},
        },
        time::Duration,
    };

    use aperture::config::CarControlConfig;
    use axum::{
        Json,
        extract::{OriginalUri, State},
        http::HeaderMap,
        response::{IntoResponse, Response},
        routing::post,
    };

    const TOKEN: &str = "test-token-0123456789abcdef0123456789"; // gitleaks:allow (test literal, mock only)

    #[derive(Default)]
    struct Mock {
        /// 0 ok · 1 car says no · 2 401 · 3 403 · 4 500 · 5 hang · 6 408 asleep
        mode: AtomicU8,
        seen: Mutex<Vec<(String, Option<String>, Value)>>,
    }

    async fn handler(State(m): State<Arc<Mock>>, OriginalUri(uri): OriginalUri, h: HeaderMap, body: String) -> Response {
        let auth = h.get("authorization").and_then(|v| v.to_str().ok()).map(str::to_string);
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        m.seen.lock().unwrap().push((uri.path().to_string(), auth.clone(), body));
        // TeslaMateApi: 403 when ENABLE_COMMANDS is off, 401 for a bad token.
        let mode = m.mode.load(Ordering::SeqCst);
        if mode == 3 {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "You are not allowed to access commands"}))).into_response();
        }
        if mode == 2 || auth.as_deref() != Some(&format!("Bearer {TOKEN}")) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error": "unauthorized"}))).into_response();
        }
        match mode {
            1 => Json(json!({"response": {"result": false, "reason": "already_set"}})).into_response(),
            4 => (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response(),
            5 => {
                tokio::time::sleep(Duration::from_secs(10)).await;
                Json(json!({"response": {"result": true, "reason": ""}})).into_response()
            }
            6 => (StatusCode::REQUEST_TIMEOUT, Json(json!({"response": null, "error": "vehicle unavailable: asleep"}))).into_response(),
            _ if uri.path().ends_with("/wake_up") => Json(json!({"response": {"id": 1, "state": "online"}})).into_response(),
            _ => Json(json!({"response": {"result": true, "reason": ""}})).into_response(),
        }
    }

    async fn mock() -> (String, Arc<Mock>) {
        // The mock is plain http on loopback; let egress clients reach it (debug builds only).
        aperture::egress::testing::allow_loopback();
        let m = Arc::new(Mock::default());
        let r = Router::new()
            .route("/api/v1/cars/{id}/command/{cmd}", post(handler))
            .route("/api/v1/cars/{id}/wake_up", post(handler))
            .with_state(m.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
        (format!("http://{addr}"), m)
    }

    fn enabled_cfg(url: &str, extra: &[(&str, &str)], interval: Duration) -> Config {
        let mut env = vec![
            ("APERTURE_CAR_CONTROL", "on"),
            ("TESLAMATEAPI_URL", url),
            ("TESLAMATEAPI_TOKEN", TOKEN),
            ("APERTURE_CAR_COMMAND_TIMEOUT_SECS", "1"),
            // These tests fire many commands from one (in-process) client; the strict
            // per-client limit itself is covered by tests/contract.rs.
            ("APERTURE_RATE_LIMIT_STRICT_BURST", "1000"),
        ];
        env.extend_from_slice(extra);
        let mut c = config(&env);
        if let CarControlConfig::Enabled(t) = &mut c.car_control {
            t.min_interval = interval;
        }
        c
    }

    async fn cmd(app: &Router, car: i64, name: &str, body: Value) -> (StatusCode, Value, axum::http::HeaderMap) {
        call(app, Method::POST, &format!("/api/v1/cars/{car}/commands/{name}"), Some(body), true).await
    }

    #[tokio::test]
    async fn runtime_off_never_touches_teslamateapi() {
        let (url, m) = mock().await;
        let app = app(config(&[("APERTURE_CAR_CONTROL", "off"), ("TESLAMATEAPI_URL", &url), ("TESLAMATEAPI_TOKEN", TOKEN)]));
        assert_disabled_status(&app, "disabled by environment").await;
        assert_no_command_routes(&app).await;
        assert!(m.seen.lock().unwrap().is_empty(), "the mock must never be called");
    }

    #[tokio::test]
    async fn status_and_happy_path() {
        let (url, m) = mock().await;
        let app = app(enabled_cfg(&url, &[], Duration::ZERO));
        let (_, h, _) = call(&app, Method::GET, "/api/v1/health", None, false).await;
        assert_eq!(h["car_control"], "enabled");
        assert_eq!(h["car_control_reason"], Value::Null);
        assert!(h["egress"]["internal"].as_array().unwrap().iter().any(|p| p == "teslamate_api"), "{h}");
        let (_, st, _) = call(&app, Method::GET, "/api/v1/settings", None, false).await;
        assert_eq!(st["car_commands"].as_array().unwrap().len(), 15);

        let (s, v, _) = cmd(&app, 1, "set_charge_limit", json!({"confirm": true, "params": {"percent": 80}})).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["ok"], true);
        assert_eq!(v["command"], "set_charge_limit");
        let (s, v, _) = cmd(&app, 1, "wake_up", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let (s, _, _) = cmd(&app, 1, "door_lock", json!({"confirm": true, "params": {}})).await;
        assert_eq!(s, StatusCode::OK);

        let seen = m.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].0, "/api/v1/cars/1/command/set_charge_limit");
        assert_eq!(seen[0].1.as_deref(), Some(format!("Bearer {TOKEN}").as_str()));
        assert_eq!(seen[0].2, json!({"percent": 80}));
        assert_eq!(seen[1].0, "/api/v1/cars/1/wake_up");
        assert_eq!(seen[2].0, "/api/v1/cars/1/command/door_lock");

        // Audit log, newest first, never contains the token.
        let (s, log, _) = call(&app, Method::GET, "/api/v1/commands/log", None, false).await;
        assert_eq!(s, StatusCode::OK);
        let log = log.as_array().unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log[0]["command"], "door_lock");
        assert_eq!(log[2]["command"], "set_charge_limit");
        assert_eq!(log[2]["params"], json!({"percent": 80}));
        assert_eq!(log[2]["result"], "ok");
        assert_eq!(log[2]["via"], "ui");
        assert!(!serde_json::to_string(&log).unwrap().contains(TOKEN));
        let (_, one, _) = call(&app, Method::GET, "/api/v1/commands/log?limit=1&car_id=1", None, false).await;
        assert_eq!(one.as_array().unwrap().len(), 1);
        let (s, _, _) = call(&app, Method::GET, "/api/v1/commands/log?limit=0", None, false).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn confirm_csrf_and_params_are_enforced() {
        let (url, m) = mock().await;
        let app = app(enabled_cfg(&url, &[], Duration::ZERO));
        // No X-Aperture header.
        let (s, v, _) = call(&app, Method::POST, "/api/v1/cars/1/commands/charge_start", Some(json!({"confirm": true})), false).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("csrf")));
        // Missing / non-true confirm.
        for body in [json!({}), json!({"confirm": false})] {
            let (s, v, _) = cmd(&app, 1, "charge_start", body.clone()).await;
            assert_eq!(s, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(v["error"]["code"], "confirmation_required");
        }
        // Not a boolean: refused by the contract before anything else.
        for body in [json!({"confirm": "true"}), json!({"confirm": 1}), json!({"confirm": true, "params": {"percent": "80"}})] {
            let (s, v, _) = cmd(&app, 1, "charge_start", body.clone()).await;
            assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_request")), "{body}");
        }
        // No body at all.
        let (s, _, _) = call(&app, Method::POST, "/api/v1/cars/1/commands/charge_start", None, true).await;
        assert!(s.is_client_error());
        // Typed params.
        for p in [json!({"percent": 49}), json!({"percent": 101}), json!({}), json!({"percent": 80, "extra": 1})] {
            let (s, _, _) = cmd(&app, 1, "set_charge_limit", json!({"confirm": true, "params": p})).await;
            assert_eq!(s, StatusCode::BAD_REQUEST, "{p}");
        }
        // Unknown / never-supported commands.
        for c in ["remote_start_drive", "actuate_trunk", "trigger_homelink", "../wake_up"] {
            let (s, _, _) = cmd(&app, 1, c, json!({"confirm": true})).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{c}");
        }
        // Bad car id.
        let (s, _, _) = cmd(&app, 0, "charge_start", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        assert!(m.seen.lock().unwrap().is_empty(), "nothing may reach TeslaMateApi");
    }

    #[tokio::test]
    async fn allowlist_narrows() {
        let (url, m) = mock().await;
        let app = app(enabled_cfg(&url, &[("APERTURE_CAR_COMMANDS", "charge_start,charge_stop")], Duration::ZERO));
        let (_, st, _) = call(&app, Method::GET, "/api/v1/settings", None, false).await;
        assert_eq!(st["car_commands"], json!(["charge_start", "charge_stop"]));
        for c in ["door_unlock", "charge_port_door_open", "wake_up"] {
            let (s, v, _) = cmd(&app, 1, c, json!({"confirm": true})).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{c}");
            assert_eq!(v["error"]["code"], "command_not_allowed");
        }
        assert!(m.seen.lock().unwrap().is_empty());
        let (s, _, _) = cmd(&app, 1, "charge_stop", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
    }

    #[tokio::test]
    async fn rate_limited_per_car() {
        let (url, m) = mock().await;
        let app = app(enabled_cfg(&url, &[], Duration::from_secs(3)));
        let (s, _, _) = cmd(&app, 1, "charge_start", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
        let (s, v, h) = cmd(&app, 1, "charge_stop", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
        assert_eq!(v["error"]["code"], "rate_limited");
        let ra: u64 = h.get("retry-after").unwrap().to_str().unwrap().parse().unwrap();
        assert!((1..=3).contains(&ra));
        // Another car is independent.
        let (s, _, _) = cmd(&app, 2, "charge_stop", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(m.seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn upstream_errors_and_timeouts() {
        let (url, m) = mock().await;
        let app = app(enabled_cfg(&url, &[], Duration::ZERO));
        let cases: &[(u8, StatusCode, &str)] = &[
            (2, StatusCode::BAD_GATEWAY, "teslamateapi_unauthorized"),
            (3, StatusCode::BAD_GATEWAY, "teslamateapi_commands_disabled"),
            (4, StatusCode::BAD_GATEWAY, "teslamateapi_error"),
            (5, StatusCode::GATEWAY_TIMEOUT, "teslamateapi_timeout"),
        ];
        for (mode, status, code) in cases {
            m.mode.store(*mode, Ordering::SeqCst);
            let (s, v, _) = cmd(&app, 1, "charge_start", json!({"confirm": true})).await;
            assert_eq!(s, *status, "mode {mode}: {v}");
            assert_eq!(v["error"]["code"], *code);
            assert!(!v.to_string().contains(TOKEN));
        }
        // The car answered but refused: 200 with ok:false.
        m.mode.store(1, Ordering::SeqCst);
        let (s, v, _) = cmd(&app, 1, "charge_start", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!((v["ok"].as_bool(), v["reason"].as_str()), (Some(false), Some("already_set")));
        m.mode.store(6, Ordering::SeqCst);
        let (s, v, _) = cmd(&app, 1, "charge_start", json!({"confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["ok"], false);
        assert!(v["reason"].as_str().unwrap().contains("asleep"));

        let (_, log, _) = call(&app, Method::GET, "/api/v1/commands/log", None, false).await;
        let results: Vec<&str> = log.as_array().unwrap().iter().map(|r| r["result"].as_str().unwrap()).collect();
        assert_eq!(results, vec!["failed", "failed", "error", "error", "error", "error"]);
        assert_eq!(log[5]["detail"], "teslamateapi_unauthorized");
        assert_eq!(log[2]["detail"], "teslamateapi_timeout");
    }

    /// The egress guard: TeslaMateApi must be a private Docker-network service.
    /// Documentation-range (TEST-NET) addresses: nothing is ever sent.
    #[tokio::test]
    async fn public_teslamateapi_is_blocked() {
        for url in ["http://203.0.113.10:8080", "http://[2001:db8::1]:8080"] {
            let cfg = enabled_cfg(url, &[], Duration::ZERO);
            let err = aperture::control::validate_startup(&cfg).await.unwrap_err().to_string();
            assert!(err.contains("car control refused"), "{err}");
            let app = app(cfg);
            let (s, v, _) = cmd(&app, 1, "charge_start", json!({"confirm": true})).await;
            assert_eq!(s, StatusCode::BAD_GATEWAY, "{v}");
            assert_eq!(v["error"]["code"], "egress_blocked");
            let (_, log, _) = call(&app, Method::GET, "/api/v1/commands/log", None, false).await;
            assert_eq!(log[0]["result"], "error");
            assert_eq!(log[0]["detail"], "egress_blocked");
        }
        // A private address passes the startup check.
        let ok = enabled_cfg("http://10.0.0.5:8080", &[], Duration::ZERO);
        aperture::control::validate_startup(&ok).await.unwrap();
    }

    #[tokio::test]
    async fn unreachable_teslamateapi() {
        // Port 9 (discard) on loopback: nothing listens there.
        aperture::egress::testing::allow_loopback();
        let app = app(enabled_cfg("http://127.0.0.1:9", &[], Duration::ZERO));
        let (s, v, _) = cmd(&app, 1, "honk_horn", json!({"confirm": true})).await;
        assert!(s == StatusCode::BAD_GATEWAY || s == StatusCode::GATEWAY_TIMEOUT, "{s} {v}");
    }

    /// `aperture.command_log` in Postgres (skipped unless `TEST_DATABASE_URL` is set).
    #[tokio::test]
    async fn audit_log_in_postgres() {
        use aperture::control::{CarCommand, CarControl, CommandName, ConfirmedBy};
        let Ok(db_url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("TEST_DATABASE_URL not set; skipping");
            return;
        };
        // The command log is one of Aperture's own tables (its own database when configured).
        let db_url = std::env::var("TEST_APP_DATABASE_URL").unwrap_or(db_url);
        let pool = sqlx::postgres::PgPoolOptions::new().max_connections(2).connect(&db_url).await.unwrap();
        let (url, m) = mock().await;
        let CarControlConfig::Enabled(t) = enabled_cfg(&url, &[], Duration::ZERO).car_control else { panic!() };
        let cc = CarControl::new(t, Some(aperture::appdb::AppDb::separate(pool.clone())), false).unwrap();
        let car = 900_000 + (std::process::id() as i64 % 10_000);
        let by = ConfirmedBy { user: Some("demo@example.com".into()), via: "ui" };
        cc.execute(car, CarCommand::SetChargeLimit { percent: 70 }, by.clone()).await.unwrap();
        m.mode.store(2, Ordering::SeqCst);
        assert!(cc.execute(car, CarCommand::Simple(CommandName::ChargeStop), by).await.is_err());
        type Row = (String, String, Value, Option<String>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT command, result, params, detail, user_name FROM aperture.command_log WHERE car_id = $1 ORDER BY id",
        )
        .bind(car)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].0.as_str(), rows[0].1.as_str()), ("set_charge_limit", "ok"));
        assert_eq!(rows[0].2, json!({"percent": 70}));
        assert_eq!(rows[0].4.as_deref(), Some("demo@example.com"));
        assert_eq!((rows[1].1.as_str(), rows[1].3.as_deref()), ("error", Some("teslamateapi_unauthorized")));
        let hist = cc.history(Some(car), 10).await.unwrap();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].command, "charge_stop");
        sqlx::query("DELETE FROM aperture.command_log WHERE car_id = $1").bind(car).execute(&pool).await.unwrap();
    }

    #[tokio::test]
    async fn service_execute_for_agents() {
        use aperture::control::{CarCommand, CarControl, CommandError, CommandName, ConfirmedBy};
        let (url, m) = mock().await;
        let cfg = enabled_cfg(&url, &[("APERTURE_CAR_COMMANDS", "set_temps")], Duration::ZERO);
        let CarControlConfig::Enabled(t) = cfg.car_control.clone() else { panic!() };
        let cc = CarControl::new(t, None, true).unwrap();
        let by = ConfirmedBy { user: Some("demo@example.com".into()), via: "agent" };
        let temps = CarCommand::from_params(CommandName::SetTemps, Some(&json!({"driver_temp": 21}))).unwrap();
        let r = cc.execute(7, temps, by.clone()).await.unwrap();
        assert!(r.ok);
        assert_eq!(m.seen.lock().unwrap()[0].2, json!({"driver_temp": 21.0, "passenger_temp": 21.0}));
        let e = cc.execute(7, CarCommand::Simple(CommandName::DoorUnlock), by).await.unwrap_err();
        assert_eq!(e, CommandError::NotAllowed(CommandName::DoorUnlock));
        let log = cc.history(Some(7), 10).await.unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].via, "agent");
        assert_eq!(log[0].user.as_deref(), Some("demo@example.com"));
    }
}
