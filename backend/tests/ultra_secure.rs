//! Ultra Secure Mode from Settings (`/api/v1/security`): persisted, applied to the egress
//! guard and to the run-time vehicle-controls gate. No database; commands only ever go to a
//! local axum mock of TeslaMateApi on 127.0.0.1.
//!
//! The gates are process-wide, so every test here takes `LOCK` and resets them. The
//! env-locked case (`APERTURE_ULTRA_SECURE=on`) lives in its own binary
//! (`tests/ultra_secure_locked.rs`) because that lock can't be undone in a process.
//!
//! Run both ways:
//!   cargo test --test ultra_secure                         # read-only build
//!   cargo test --test ultra_secure --features car-control  # control-capable build

use std::{collections::HashMap, sync::Arc};

use aperture::{AppState, build_router, config::Config, mqtt::LiveHub, settings::KvStore, ultra_secure::SecurityState};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());

fn config(env: &[(&str, &str)]) -> Config {
    let mut m: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    m.entry("APERTURE_AUTH".into()).or_insert("none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    Config::from_lookup(|k| m.get(k).cloned()).unwrap()
}

fn state(cfg: Config) -> AppState {
    // Every test starts from the defaults (the gates are process-wide).
    SecurityState::default().apply();
    AppState::new(cfg, None, Arc::new(LiveHub::new()), KvStore::memory_only())
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method.clone()).uri(uri);
    if method != Method::GET {
        b = b.header("x-aperture", "1");
    }
    let req = match body {
        Some(v) => b.header("content-type", "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
}

async fn put(app: &Router, body: Value) -> (StatusCode, Value) {
    call(app, Method::PUT, "/api/v1/security", Some(body)).await
}

#[tokio::test]
async fn defaults_persist_and_internet_gate() {
    let _g = LOCK.lock().await;
    let st = state(config(&[]));
    let app = build_router(st.clone());
    let (s, v) = call(&app, Method::GET, "/api/v1/security", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["ultra_secure"].as_bool(), v["internet_access"].as_bool(), v["vehicle_controls"].as_bool(), v["locked"].as_bool()),
        (Some(false), Some(true), Some(true), Some(false)),
        "{v}"
    );
    assert_eq!(v["effective"]["internet"], true);

    // On: instant, persisted, and external purposes are blocked.
    let (s, v) = put(&app, json!({"ultra_secure": true})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["ultra_secure"].as_bool(), v["effective"]["internet"].as_bool()), (Some(true), Some(false)));
    assert!(SecurityState::load(&st.kv).await.ultra_secure, "persisted in aperture.settings");
    assert!(!aperture::egress::internet_access());
    let Err(e) = aperture::egress::external(aperture::egress::Purpose::DcfcTracker) else { panic!("DCFC Tracker must be blocked") };
    assert!(e.to_string().contains("internet access is off"), "{e}");
    let (_, h) = call(&app, Method::GET, "/api/v1/health", None).await;
    assert_eq!(h["egress"]["internet_access"], false, "{h}");
    assert_eq!(h["egress"]["ultra_secure_locked"], false, "{h}");

    // Startup applies the stored state again.
    SecurityState::default().apply();
    assert!(aperture::egress::internet_access());
    SecurityState::load_and_apply(&st.kv).await;
    assert!(!aperture::egress::internet_access(), "stored state applied at startup");

    // Off needs a confirmation.
    let (s, v) = put(&app, json!({"ultra_secure": false})).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("confirmation_required")), "{v}");
    assert!(!aperture::egress::internet_access());
    let (s, v) = put(&app, json!({"ultra_secure": false, "confirm": true})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["effective"]["internet"], true);
    assert!(aperture::egress::internet_access());
    assert!(aperture::egress::external(aperture::egress::Purpose::DcfcTracker).is_ok());

    // The Internet Access switch alone.
    let (_, v) = put(&app, json!({"internet_access": false})).await;
    assert_eq!((v["ultra_secure"].as_bool(), v["effective"]["internet"].as_bool()), (Some(false), Some(false)));
    let (_, v) = put(&app, json!({"internet_access": true})).await;
    assert_eq!(v["effective"]["internet"], true);

    // Unknown fields are refused.
    let (s, _) = put(&app, json!({"ultra": true})).await;
    assert!(s.is_client_error(), "{s}");
    SecurityState::default().apply();
}

#[tokio::test]
async fn read_only_build_reports_configured_status() {
    let _g = LOCK.lock().await;
    let app = build_router(state(config(&[])));
    let (_, v) = put(&app, json!({"ultra_secure": true})).await;
    assert_eq!(v["car_control"], "disabled");
    assert_eq!(v["car_control_reason"], "disabled by environment");
    assert_eq!(v["effective"]["vehicle_controls"], false);
    // Settings still says "disabled by environment" (the configured reason wins when not enabled).
    let (_, s) = call(&app, Method::GET, "/api/v1/settings", None).await;
    assert_eq!(s["car_control_reason"], "disabled by environment");
    SecurityState::default().apply();
}

#[cfg(feature = "car-control")]
mod enabled {
    use super::*;
    use std::sync::Mutex as StdMutex;

    use aperture::{
        ai::{
            privacy::Privacy,
            tools::{Origin, ToolCtx},
        },
        config::CarControlConfig,
        mqtt::LiveState,
        settings::DeparturePlan,
        smart_charge::{
            CapacitySource, GeofenceRef, Inputs, SmartChargeSettings,
            scheduler::{self, Cmd},
        },
        tariff::{Rate, RateRule, RateSchedule, WeekTime},
    };
    use axum::{
        Json,
        extract::{OriginalUri, State},
        response::IntoResponse,
        routing::post,
    };
    use chrono::{DateTime, Utc, Weekday};

    const TOKEN: &str = "test-token-0123456789abcdef0123456789"; // gitleaks:allow (test literal, mock only)

    #[derive(Default)]
    struct Mock {
        seen: StdMutex<Vec<String>>,
    }

    async fn handler(State(m): State<Arc<Mock>>, OriginalUri(uri): OriginalUri) -> axum::response::Response {
        m.seen.lock().unwrap().push(uri.path().to_string());
        Json(json!({"response": {"result": true, "reason": ""}})).into_response()
    }

    async fn mock() -> (String, Arc<Mock>) {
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

    fn enabled_cfg(url: &str) -> Config {
        let mut c = config(&[("APERTURE_CAR_CONTROL", "on"), ("TESLAMATEAPI_URL", url), ("TESLAMATEAPI_TOKEN", TOKEN)]);
        if let CarControlConfig::Enabled(t) = &mut c.car_control {
            t.min_interval = std::time::Duration::ZERO;
        }
        c
    }

    fn utc(s: &str) -> DateTime<Utc> {
        aperture::time::parse_iso(s).unwrap()
    }

    /// Plugged in at "Home", cheap 00:00–05:00 UTC, 40 % → 80 %, automation on.
    fn inputs() -> Inputs {
        let days = [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri, Weekday::Sat, Weekday::Sun];
        let rules = days
            .iter()
            .map(|d| RateRule {
                name: "Night".into(),
                start: WeekTime::new(*d, 0, 0),
                end: WeekTime::new(*d, 5, 0),
                months: None,
                rate: Rate::PerKwh(0.10),
                priority: 0,
            })
            .collect();
        let mut live = LiveState::new(1);
        live.state = Some("online".into());
        live.battery_level = Some(40.0);
        live.charge_limit_soc = Some(90.0);
        live.plugged_in = Some(true);
        let mut dep = DeparturePlan::default_for(1);
        dep.enabled = true;
        dep.time = "07:00".into();
        dep.days = vec![];
        dep.target_soc = Some(80);
        let mut settings = SmartChargeSettings::default_for(1);
        settings.enabled = true;
        settings.automation = true;
        settings.automation_enabled_by = Some("demo@example.com".into());
        Inputs {
            settings,
            departure: dep,
            live: Some(live),
            capacity: Some((75.0, CapacitySource::Estimate)),
            geofence: Some(GeofenceRef { id: 3, name: "Home".into() }),
            rates: Some(Arc::new(RateSchedule { timezone: "UTC".into(), default: Rate::PerKwh(0.40), rules, session_fee: None })),
            last_session_kw: Some(7.5),
        }
    }

    fn tool_ctx(st: &AppState) -> ToolCtx {
        ToolCtx {
            st: st.clone(),
            privacy: Privacy::coarse(),
            default_car: Some(1),
            origin: Origin::Mcp { client_name: "test".into() },
            call_id: None,
            currency: "USD".into(),
        }
    }

    fn proposal_input() -> Value {
        json!({"car_id": 1, "command": "set_charge_limit", "percent": 80, "charging_amps": null,
            "driver_temp_c": null, "passenger_temp_c": null, "reason": "road trip"})
    }

    #[tokio::test]
    async fn ultra_secure_refuses_every_command_path() {
        let _g = LOCK.lock().await;
        let (url, m) = mock().await;
        let st = state(enabled_cfg(&url));
        let app = build_router(st.clone());
        let (_, s) = call(&app, Method::GET, "/api/v1/settings", None).await;
        assert_eq!(s["car_control"], "enabled");

        let (s, v) = put(&app, json!({"ultra_secure": true})).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!((v["car_control"].as_str(), v["effective"]["vehicle_controls"].as_bool()), (Some("enabled"), Some(false)), "{v}");

        // Health / Settings report it as disabled with the reason; no commands are listed.
        let (_, h) = call(&app, Method::GET, "/api/v1/health", None).await;
        assert_eq!((h["car_control"].as_str(), h["car_control_reason"].as_str()), (Some("disabled"), Some("Ultra Secure Mode")), "{h}");
        let (_, s) = call(&app, Method::GET, "/api/v1/settings", None).await;
        assert_eq!(s["car_commands"], json!([]));

        // HTTP route: 409, nothing logged.
        let (s, v) = call(&app, Method::POST, "/api/v1/cars/1/commands/set_charge_limit", Some(json!({"confirm": true, "params": {"percent": 80}}))).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("vehicle_controls_blocked")), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("Ultra Secure Mode"));
        let (_, log) = call(&app, Method::GET, "/api/v1/commands/log", None).await;
        assert_eq!(log, json!([]), "a refused command is not even logged");

        // The service itself (what Ion's Apply and the scheduler use).
        let cc = st.control.as_ref().unwrap();
        let by = aperture::control::ConfirmedBy { user: None, via: "agent" };
        let e = cc.execute(1, aperture::control::CarCommand::from_params(aperture::control::CommandName::ChargeStart, None).unwrap(), by).await.unwrap_err();
        assert_eq!(e, aperture::control::CommandError::Blocked(aperture::control::RuntimeBlock::UltraSecure));

        // Ion: the car-command tool refuses to create a proposal.
        let tool = st.ai.registry.get("propose_car_command").expect("registered: car control is configured on");
        let Err(err) = tool.call(&tool_ctx(&st), proposal_input()).await else { panic!("the proposal must be refused") };
        assert!(err.message().contains("Ultra Secure Mode"), "{}", err.message());

        // Smart charging: unavailable, can't be turned on, and a step sends nothing.
        let (_, v) = call(&app, Method::GET, "/api/v1/cars/1/smart-charge", None).await;
        assert_eq!(v["automation"]["available"], false, "{v}");
        let (s, v) = call(&app, Method::PUT, "/api/v1/cars/1/smart-charge", Some(json!({"enabled": true, "automation": true, "confirm": true}))).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("vehicle_controls_blocked")), "{v}");
        assert_eq!(scheduler::drive(&st, 1, &inputs(), utc("2026-12-02T00:00:00Z")).await, None);
        assert!(scheduler::spawn(st.clone()).map(|t| t.abort()).is_some(), "the task still starts, so automation resumes later");

        assert!(m.seen.lock().unwrap().is_empty(), "TeslaMateApi must never be called");

        // Off (confirmed): commands flow again.
        let (s, _) = put(&app, json!({"ultra_secure": false, "confirm": true})).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(scheduler::drive(&st, 1, &inputs(), utc("2026-12-02T00:00:00Z")).await, Some(Cmd::SetChargeLimit(80)));
        let (s, v) = call(&app, Method::POST, "/api/v1/cars/1/commands/door_lock", Some(json!({"confirm": true}))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(m.seen.lock().unwrap().len(), 2);
        SecurityState::default().apply();
    }

    #[tokio::test]
    async fn vehicle_controls_switch_blocks_commands_but_not_internet() {
        let _g = LOCK.lock().await;
        let (url, m) = mock().await;
        let st = state(enabled_cfg(&url));
        let app = build_router(st.clone());
        let (_, v) = put(&app, json!({"vehicle_controls": false})).await;
        assert_eq!((v["effective"]["internet"].as_bool(), v["effective"]["vehicle_controls"].as_bool()), (Some(true), Some(false)), "{v}");
        let (_, h) = call(&app, Method::GET, "/api/v1/health", None).await;
        assert_eq!(h["car_control_reason"], "turned off in Settings");
        let (s, v) = call(&app, Method::POST, "/api/v1/cars/1/commands/door_lock", Some(json!({"confirm": true}))).await;
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("vehicle_controls_blocked")), "{v}");
        assert!(m.seen.lock().unwrap().is_empty());
        let (_, v) = put(&app, json!({"vehicle_controls": true})).await;
        assert_eq!(v["effective"]["vehicle_controls"], true);
        SecurityState::default().apply();
    }
}
