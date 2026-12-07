//! Ion (AI assistant) + MCP integration tests. Local axum mocks of every
//! provider API (Anthropic Messages, OpenAI Responses, Gemini
//! streamGenerateContent, an OpenAI-compatible local server) return scripted
//! SSE streams (tool calls, refusal, max_tokens, errors), against the
//! throwaway Postgres (`scripts/test-db.sh up`). Skipped unless
//! `TEST_DATABASE_URL` is set. No real provider is ever called; the only keys
//! used are the obvious fakes below.
#![allow(clippy::disallowed_methods)] // test-only HTTP client for the MCP endpoint

mod common;

use std::{
    collections::{HashMap, VecDeque},
    io::Write,
    net::SocketAddr,
    sync::{Arc, Mutex as StdMutex, OnceLock},
};

use aperture::{
    AppState,
    ai::{
        agent::{MAX_ITERATIONS, SYSTEM_PROMPT},
        privacy::Privacy,
        providers::SseParser,
        tools::{Origin, ToolCtx, ToolError},
    },
    build_router,
    config::Config,
    mqtt::LiveHub,
    settings::KvStore,
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::sync::Mutex;
use tower::ServiceExt;

static LOCK: Mutex<()> = Mutex::const_new(());
const KEY: &str = "sk-ant-test-xxxxxxxxxxxxxxxxxxxx";
const OKEY: &str = "sk-test-openai-xxxxxxxxxxxxxxxx";
const GKEY: &str = "test-gemini-key-xxxxxxxxxxxxxxxx";
const ALL_KEYS: [&str; 3] = [KEY, OKEY, GKEY];
/// Seeded DC session without a cost (tests/fixtures/seed.sql).
const CHARGE: i64 = 5;

// ------------------------------------------------------------------ log capture

static LOGS: OnceLock<Arc<StdMutex<Vec<u8>>>> = OnceLock::new();

#[derive(Clone)]
struct Buf(Arc<StdMutex<Vec<u8>>>);
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Captures every log line (TRACE, all crates) of this test binary.
fn logs() -> Arc<StdMutex<Vec<u8>>> {
    LOGS.get_or_init(|| {
        let buf = Arc::new(StdMutex::new(Vec::new()));
        let b2 = buf.clone();
        let sub = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || Buf(b2.clone()))
            .finish();
        let _ = tracing::subscriber::set_global_default(sub);
        buf
    })
    .clone()
}

fn log_text() -> String {
    String::from_utf8_lossy(&logs().lock().unwrap()).to_string()
}

fn assert_key_not_logged() {
    let text = log_text();
    for k in ALL_KEYS {
        assert!(!text.contains(k), "an API key leaked into the logs");
    }
    assert!(!text.contains("sk-ant-test"), "a key prefix leaked into the logs");
}

// ------------------------------------------------------------------ provider mocks

enum Script {
    /// `(event, data)` frames (Anthropic, OpenAI Responses).
    Sse(Vec<(&'static str, Value)>),
    /// `data:`-only frames (Gemini, Chat Completions); strings are sent verbatim.
    Data(Vec<Value>),
    Status(u16, Value),
}

#[derive(Default)]
struct Mock {
    script: StdMutex<VecDeque<Script>>,
    /// `(route, headers, body)` per request.
    requests: StdMutex<Vec<(String, HeaderMap, Value)>>,
}

impl Mock {
    fn push(&self, s: Script) {
        self.script.lock().unwrap().push_back(s);
    }
    fn requests(&self) -> Vec<(String, HeaderMap, Value)> {
        self.requests.lock().unwrap().clone()
    }
}

fn reply(m: &Mock) -> Response {
    let Some(s) = m.script.lock().unwrap().pop_front() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": {"message": "script exhausted"}}))).into_response();
    };
    let mut out = String::new();
    match s {
        Script::Status(code, v) => return (StatusCode::from_u16(code).unwrap(), [("retry-after", "0")], Json(v)).into_response(),
        Script::Sse(events) => {
            for (e, d) in events {
                out.push_str(&format!("event: {e}\ndata: {d}\n\n"));
            }
        }
        Script::Data(frames) => {
            for d in frames {
                let s = d.as_str().map(str::to_string).unwrap_or_else(|| d.to_string());
                out.push_str(&format!("data: {s}\n\n"));
            }
        }
    }
    ([("content-type", "text/event-stream")], out).into_response()
}

fn deny(code: u16) -> Response {
    (StatusCode::from_u16(code).unwrap(), Json(json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid key", "code": code}}))).into_response()
}

async fn anthropic(State(m): State<Arc<Mock>>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    m.requests.lock().unwrap().push(("anthropic".into(), h.clone(), b));
    if h.get("x-api-key").and_then(|v| v.to_str().ok()) != Some(KEY) {
        return deny(401);
    }
    reply(&m)
}

async fn openai(State(m): State<Arc<Mock>>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    m.requests.lock().unwrap().push(("openai".into(), h.clone(), b));
    if h.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {OKEY}")) {
        return deny(401);
    }
    reply(&m)
}

async fn gemini(State(m): State<Arc<Mock>>, Path(rest): Path<String>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    m.requests.lock().unwrap().push((format!("gemini:{rest}"), h.clone(), b));
    if h.get("x-goog-api-key").and_then(|v| v.to_str().ok()) != Some(GKEY) {
        return deny(403);
    }
    reply(&m)
}

async fn local(State(m): State<Arc<Mock>>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    m.requests.lock().unwrap().push(("local".into(), h, b));
    reply(&m)
}

async fn start_mock() -> (String, Arc<Mock>) {
    let m = Arc::new(Mock::default());
    let app = Router::new()
        .route("/v1/messages", post(anthropic))
        .route("/v1/responses", post(openai))
        .route("/v1beta/models/{rest}", post(gemini))
        .route("/v1/chat/completions", post(local))
        .with_state(m.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), m)
}

fn usage(input: u64, cache_read: u64, cache_write: u64) -> Value {
    json!({"input_tokens": input, "output_tokens": 1, "cache_read_input_tokens": cache_read, "cache_creation_input_tokens": cache_write})
}

fn start(u: Value) -> (&'static str, Value) {
    ("message_start", json!({"type": "message_start", "message": {"id": "msg_test", "type": "message", "role": "assistant", "model": "claude-opus-5-5", "content": [], "usage": u}}))
}

fn stop(reason: &str, out: u64, details: Value) -> Vec<(&'static str, Value)> {
    vec![
        ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": reason, "stop_details": details}, "usage": {"output_tokens": out}})),
        ("message_stop", json!({"type": "message_stop"})),
    ]
}

/// Anthropic: thinking block + text + parallel tool calls, stop_reason tool_use.
fn tool_turn(calls: &[(&str, &str, Value)], u: Value) -> Script {
    let mut ev = vec![
        start(u),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig-abc"}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ("ping", json!({"type": "ping"})),
        ("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Let me check."}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 1})),
    ];
    for (n, (id, name, input)) in calls.iter().enumerate() {
        let i = n + 2;
        let s = input.to_string();
        let (a, b) = s.split_at(s.len() / 2);
        ev.push(("content_block_start", json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}})));
        ev.push(("content_block_delta", json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": a}})));
        ev.push(("content_block_delta", json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": b}})));
        ev.push(("content_block_stop", json!({"type": "content_block_stop", "index": i})));
    }
    ev.extend(stop("tool_use", 80, Value::Null));
    Script::Sse(ev)
}

fn text_turn(text: &str, reason: &str, u: Value) -> Script {
    let mut ev = vec![
        start(u),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
    ];
    for w in text.split_inclusive(' ') {
        ev.push(("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": w}})));
    }
    ev.push(("content_block_stop", json!({"type": "content_block_stop", "index": 0})));
    ev.extend(stop(reason, 40, Value::Null));
    Script::Sse(ev)
}

// ------------------------------------------------------------------ app

async fn pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(PgPoolOptions::new().max_connections(5).connect(&url).await.expect("connect TEST_DATABASE_URL"))
}

struct TestApp {
    router: Router,
    st: AppState,
    base: String,
    _dir: tempfile::TempDir,
}

async fn app(pool: &PgPool, base: &str) -> TestApp {
    app_with(pool, base, &[]).await
}

async fn app_with(pool: &PgPool, base: &str, env: &[(&str, &str)]) -> TestApp {
    logs();
    // The mocks are plain http on loopback; let egress clients reach them (debug builds only).
    aperture::egress::testing::allow_loopback();
    let dir = tempfile::tempdir().unwrap();
    // A legacy plaintext file: migrated into secrets.age (and deleted) when the state is built.
    common::write_legacy(dir.path(), &format!("APERTURE_ANTHROPIC_API_KEY={KEY}\nAPERTURE_OPENAI_API_KEY={OKEY}\nAPERTURE_GEMINI_API_KEY={GKEY}\n"));
    let mut m: HashMap<String, String> = HashMap::new();
    m.insert("APERTURE_AUTH".into(), "none".into());
    m.insert("APERTURE_TILES_DIR".into(), "/nonexistent-aperture-tiles".into());
    // These tests save keys / switches from Settings: the #54 opt-in (a test may override it).
    m.entry("APERTURE_ALLOW_UI_SECRETS".into()).or_insert("true".into());
    m.insert("APERTURE_STATE_DIR".into(), dir.path().display().to_string());
    for (k, v) in env {
        m.insert(k.to_string(), v.to_string());
    }
    let _key = (!m.contains_key("APERTURE_MASTER_KEY_FILE")).then(|| common::with_master_key(&mut m, dir.path()));
    let cfg = Config::from_lookup(|k| m.get(k).cloned()).unwrap();
    let own = common::app_db(pool).await;
    let kv = KvStore::init(Some(own.clone()), false).await;
    let st = AppState::with_app_db(cfg, Some(pool.clone()), Some(own), Arc::new(LiveHub::new()), kv).with_ai_test_base_urls(base, base, base);
    assert!(
        m.get("APERTURE_MASTER_KEY_FILE").is_some_and(|p| p.starts_with("/nonexistent")) || !dir.path().join("secrets.env").exists(),
        "the plaintext file is migrated and deleted"
    );
    TestApp { router: build_router(st.clone()), st, base: base.to_string(), _dir: dir }
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value, String) {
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
    let raw = String::from_utf8_lossy(&bytes).to_string();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), raw)
}

/// Posts a chat message and returns the parsed SSE events `(event, data)`.
async fn chat(app: &Router, body: Value) -> (StatusCode, Vec<(String, Value)>, String) {
    let (s, _, raw) = call(app, Method::POST, "/api/v1/ai/chat", Some(body)).await;
    let mut p = SseParser::default();
    let ev = p.push(&raw).into_iter().map(|(e, d)| (e, serde_json::from_str(&d).unwrap_or(Value::Null))).collect();
    (s, ev, raw)
}

fn kinds(ev: &[(String, Value)]) -> Vec<String> {
    ev.iter().map(|(e, _)| e.clone()).collect()
}

async fn reset(pool: &PgPool) {
    let own = common::app_db(pool).await;
    for q in [
        "DELETE FROM aperture.ai_messages",
        "DELETE FROM aperture.ai_conversations",
        "DELETE FROM aperture.ai_proposals",
        "DELETE FROM aperture.ai_audit",
        "DELETE FROM aperture.ai_usage",
        "DELETE FROM aperture.mcp_clients",
        "DELETE FROM aperture.cost_sources",
        "DELETE FROM aperture.settings WHERE key = 'ai' OR key LIKE 'departure:%' OR key LIKE 'smart_charge:%'",
    ] {
        let _ = sqlx::query(q).execute(own.pg()).await;
    }
    sqlx::query("UPDATE charging_processes SET cost = NULL WHERE id = $1").bind(CHARGE as i32).execute(pool).await.unwrap();
}

async fn enable(a: &TestApp, extra: Value) {
    let mut body = json!({"enabled": true});
    for (k, v) in extra.as_object().unwrap() {
        body[k] = v.clone();
    }
    let (s, v, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

async fn cost_of(pool: &PgPool, id: i64) -> Option<f64> {
    sqlx::query_scalar("SELECT cost::float8 FROM charging_processes WHERE id = $1").bind(id as i32).fetch_one(pool).await.unwrap()
}

fn ctx(a: &TestApp, precise: bool) -> ToolCtx {
    ToolCtx {
        st: a.st.clone(),
        privacy: Privacy { precise },
        default_car: None,
        origin: Origin::Chat { conversation_id: "conv_test".into() },
        call_id: None,
        currency: "USD".into(),
    }
}

macro_rules! db_or_skip {
    () => {
        match pool().await {
            Some(p) => p,
            None => return eprintln!("TEST_DATABASE_URL not set; skipping"),
        }
    };
}

// ------------------------------------------------------------------ tests

#[tokio::test]
async fn settings_and_key_handling() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;

    let (s, v, raw) = call(&a.router, Method::GET, "/api/v1/ai/settings", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["enabled"], false);
    assert_eq!(v["provider"], "anthropic");
    assert_eq!(v["model"], "claude-opus-5-5");
    assert_eq!(v["effort"], "medium");
    assert_eq!(v["share_precise_locations"], false);
    assert_eq!(v["mcp_enabled"], false);
    let provs = v["providers"].as_array().unwrap();
    let ids: Vec<&str> = provs.iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["anthropic", "openai", "gemini", "local"]);
    let anth = &provs[0];
    assert_eq!(anth["key"]["configured"], true);
    assert_eq!(anth["key"]["source"], "settings");
    assert!(anth["key"]["last4"].is_null(), "last4 is never returned (#54)");
    assert_eq!(anth["host"], "api.anthropic.com");
    let models: Vec<&str> = anth["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(models, ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]);
    assert_eq!(provs[3]["key_required"], false);
    assert_eq!(provs[3]["priced"], false, "local models have no known price");
    for k in ALL_KEYS {
        assert!(!raw.contains(k));
    }

    // disabled → JSON 409 before any upstream call
    let (s, v, _) = call(&a.router, Method::POST, "/api/v1/ai/chat", Some(json!({"message": "hi"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("ai_disabled")));

    // bad keys never reach the file; replace + clear work; CSRF required
    for bad in ["sk-live-notakey-xxxxxxxxxxxx", "sk-ant-x\nEVIL=1xxxxxxxxxxxxx", "sk-ant-has space-xxxxxxxxxx"] {
        let (s, _, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"api_key": bad}))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let (s, _, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"provider": "openai", "api_key": "not-an-openai-key-xxxxxxxx"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let req = Request::put("/api/v1/ai/settings").header("content-type", "application/json").body(Body::from("{}")).unwrap();
    assert_eq!(a.router.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    let other = "sk-ant-test-yyyyyyyyyyyyyyyyzzzz";
    let (s, v, raw) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"api_key": other, "model": "claude-sonnet-5-5", "monthly_cap_usd": 5}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["providers"][0]["key"]["last4"].is_null(), "last4 is never returned (#54)");
    assert_eq!(v["model"], "claude-sonnet-5-5");
    assert!(!raw.contains(other));
    // a custom model id is accepted (price unknown)
    let (_, v, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"provider": "gemini", "model": "gemini-custom-tuned"}))).await;
    assert_eq!((v["provider"].as_str(), v["model"].as_str(), v["providers"][2]["priced"].as_bool()), (Some("gemini"), Some("gemini-custom-tuned"), Some(false)));
    assert_eq!(v["providers"][0]["model"], "claude-sonnet-5-5", "models are per provider");
    let (_, v, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"provider": "anthropic", "clear_key": true}))).await;
    assert_eq!(v["providers"][0]["key"]["configured"], false);
    assert_eq!(v["providers"][1]["key"]["configured"], true, "clearing one provider's key keeps the others");
    let (s, v, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"monthly_cap_usd": 5000}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    // a public address is never accepted for the local server
    let (s, v, _) = call(&a.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"local_url": "http://203.0.113.7:11434"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("egress_blocked")), "{v}");
    // the DB never stores a key
    let stored: String = sqlx::query_scalar("SELECT value::text FROM aperture.settings WHERE key = 'ai'").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert!(!stored.contains("sk-"));
    // no key → 400 ai_not_configured, still no upstream call
    enable(&a, json!({"provider": "anthropic"})).await;
    let (s, v, _) = call(&a.router, Method::POST, "/api/v1/ai/chat", Some(json!({"message": "hi"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("ai_not_configured")));
    assert!(mock.requests().is_empty(), "no outbound call without a key or while disabled");
    assert_key_not_logged();
}

/// Only the selected provider is reachable: OpenAI selected → nothing goes to the
/// Anthropic route, and the egress guard refuses an Anthropic client outright.
#[tokio::test]
async fn openai_provider_tool_loop() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({"provider": "openai", "model": "gpt-6.2-sol", "effort": "high"})).await;
    assert!(aperture::ai::providers::client_for(aperture::ai::providers::ProviderId::Anthropic).is_err(), "only the selected provider is active");

    let item = |i: u64, it: Value| ("response.output_item.done", json!({"type": "response.output_item.done", "output_index": i, "item": it}));
    let added = |i: u64, it: Value| ("response.output_item.added", json!({"type": "response.output_item.added", "output_index": i, "item": it}));
    mock.push(Script::Sse(vec![
        ("response.created", json!({"type": "response.created", "response": {"status": "in_progress"}})),
        item(0, json!({"type": "reasoning", "id": "rs_1", "encrypted_content": "enc-1", "summary": []})),
        added(1, json!({"type": "function_call", "call_id": "call_a", "name": "list_geofences", "arguments": ""})),
        item(1, json!({"type": "function_call", "call_id": "call_a", "name": "list_geofences", "arguments": "{}"})),
        added(2, json!({"type": "function_call", "call_id": "call_b", "name": "propose_charge_cost", "arguments": ""})),
        item(2, json!({"type": "function_call", "call_id": "call_b", "name": "propose_charge_cost", "arguments": format!("{{\"charge_id\":{CHARGE},\"cost\":8.25,\"reason\":\"posted rate\"}}")})),
        ("response.completed", json!({"type": "response.completed", "response": {"status": "completed", "model": "gpt-6.2-sol", "output": [],
            "usage": {"input_tokens": 3000, "input_tokens_details": {"cached_tokens": 2000}, "output_tokens": 100}}})),
    ]));
    mock.push(Script::Sse(vec![
        ("response.output_text.delta", json!({"type": "response.output_text.delta", "output_index": 0, "delta": "I proposed 8.25 USD."})),
        item(0, json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "I proposed 8.25 USD."}]})),
        ("response.completed", json!({"type": "response.completed", "response": {"status": "completed", "output": [], "usage": {"input_tokens": 3500, "input_tokens_details": {"cached_tokens": 3000}, "output_tokens": 20}}})),
    ]));
    let (_, ev, _) = chat(&a.router, json!({"message": "price my last DC session"})).await;
    assert_eq!(ev.last().unwrap().1["stop_reason"], "end_turn", "{ev:?}");
    assert!(ev.iter().any(|(e, v)| e == "proposal" && v["proposal"]["kind"] == "charge_cost"));
    assert_eq!(cost_of(&pool, CHARGE).await, None, "proposals never write");
    let reqs = mock.requests();
    assert!(reqs.iter().all(|r| r.0 == "openai"));
    let (b1, b2) = (&reqs[0].2, &reqs[1].2);
    assert_eq!(b1["instructions"], SYSTEM_PROMPT);
    assert_eq!(b1["reasoning"]["effort"], "high");
    assert_eq!(b1["store"], false);
    assert!(b1["tools"].as_array().unwrap().iter().all(|t| t["strict"] == true && t["type"] == "function"));
    let input = b2["input"].as_array().unwrap();
    // reasoning item passed back, then both calls, then both outputs (in order)
    let kinds: Vec<&str> = input.iter().map(|i| i["type"].as_str().or(i["role"].as_str()).unwrap()).collect();
    assert_eq!(kinds, ["user", "reasoning", "function_call", "function_call", "function_call_output", "function_call_output"]);
    assert_eq!(input[1]["encrypted_content"], "enc-1");
    assert_eq!(input[4]["call_id"], "call_a");
    let (cr, priced): (i64, bool) = sqlx::query_as("SELECT sum(cache_read_tokens)::int8, bool_and(priced) FROM aperture.ai_usage WHERE provider = 'openai'").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!((cr, priced), (5000, true));
    assert_key_not_logged();
}

#[tokio::test]
async fn gemini_provider_tool_loop_keeps_thought_signatures() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({"provider": "gemini"})).await;
    mock.push(Script::Data(vec![
        json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "Checking."}]}}]}),
        json!({"candidates": [{"content": {"role": "model", "parts": [
            {"functionCall": {"name": "list_geofences", "args": {}, "id": "fc_1"}, "thoughtSignature": "SIG-1"},
            {"functionCall": {"name": "list_cars", "args": {}, "id": "fc_2"}}]}, "finishReason": "STOP"}],
         "usageMetadata": {"promptTokenCount": 2000, "cachedContentTokenCount": 0, "candidatesTokenCount": 30}, "modelVersion": "gemini-3.8-flash"}),
    ]));
    mock.push(Script::Data(vec![json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "You have 4 geofences."}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 2500, "cachedContentTokenCount": 1800, "candidatesTokenCount": 10}})]));
    let (_, ev, _) = chat(&a.router, json!({"message": "list my places"})).await;
    assert_eq!(ev.last().unwrap().1["stop_reason"], "end_turn", "{ev:?}");
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].0, "gemini:gemini-3.8-flash:streamGenerateContent");
    let b2 = &reqs[1].2;
    assert_eq!(b2["systemInstruction"]["parts"][0]["text"], SYSTEM_PROMPT);
    let model_turn = &b2["contents"][1];
    assert_eq!(model_turn["role"], "model");
    assert_eq!(model_turn["parts"][1]["thoughtSignature"], "SIG-1", "signature returned on the same part");
    assert!(model_turn["parts"][2].get("thoughtSignature").is_none());
    let results = &b2["contents"][2]["parts"];
    assert_eq!(results.as_array().unwrap().len(), 2, "all function responses in one turn");
    assert_eq!(results[0]["functionResponse"]["id"], "fc_1");
    assert_eq!(results[0]["functionResponse"]["name"], "list_geofences");
    let decl = &reqs[0].2["tools"][0]["functionDeclarations"];
    assert!(!decl.to_string().contains("additionalProperties"));
    assert_key_not_logged();
}

#[tokio::test]
async fn local_provider_is_unpriced_and_internal_only() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    // the mock runs on loopback, which the test build's egress escape allows
    enable(&a, json!({"provider": "local", "model": "llama3.1", "local_url": a.base, "monthly_cap_usd": 0.01})).await;
    let tc = |i: u64, id: &str, name: &str, args: &str| json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": i, "id": id, "type": "function", "function": {"name": name, "arguments": args}}]}}]});
    mock.push(Script::Data(vec![
        json!({"model": "llama3.1", "choices": [{"index": 0, "delta": {"role": "assistant", "content": "One moment."}}]}),
        tc(0, "call_1", "list_geofences", "{}"),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 900000, "completion_tokens": 900000}}),
        json!("[DONE]"),
    ]));
    mock.push(Script::Data(vec![
        json!({"choices": [{"index": 0, "delta": {"content": "Four geofences."}, "finish_reason": "stop"}]}),
        json!("[DONE]"),
    ]));
    let (_, ev, _) = chat(&a.router, json!({"message": "list my places"})).await;
    assert_eq!(ev.last().unwrap().1["stop_reason"], "end_turn", "unpriced usage never trips the cap: {ev:?}");
    let reqs = mock.requests();
    assert!(reqs.iter().all(|r| r.0 == "local"));
    assert!(reqs[0].1.get("authorization").is_none(), "no key configured for local");
    assert_eq!(reqs[0].2["messages"][0]["role"], "system");
    assert!(reqs[0].2["tools"][0]["function"].get("strict").is_none());
    assert_eq!(reqs[1].2["messages"].as_array().unwrap().last().unwrap()["role"], "tool");
    let (_, v, _) = call(&a.router, Method::GET, "/api/v1/ai/settings", None).await;
    assert_eq!(v["usage"]["unpriced_requests"], 2);
    assert_eq!(v["usage"]["spent_usd"], 0.0);
    let (_, h, _) = call(&a.router, Method::GET, "/api/v1/health", None).await;
    assert!(h["egress"]["internal"].as_array().unwrap().iter().any(|p| p == "ai_local"), "{h}");
    assert_eq!(h["egress"]["ai_host"], "local", "{h}");
    assert_key_not_logged();
}

#[tokio::test]
async fn loop_parallel_tools_request_shape_and_caching() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({})).await;

    mock.push(tool_turn(
        &[
            ("toolu_a", "search_charges", json!({"car_id": null, "from": "2026-10-01", "to": "2026-11-01", "kind": null, "place": null, "uncosted_only": null, "sort": null, "limit": 5})),
            ("toolu_b", "get_charge_stats", json!({"car_id": null, "from": "2026-10-01", "to": "2026-11-01", "bucket": "month"})),
            ("toolu_c", "no_such_tool", json!({})),
        ],
        usage(5000, 0, 4000),
    ));
    mock.push(text_turn("Charging cost you 42.00 USD last month.", "end_turn", usage(300, 4000, 200)));

    let (s, ev, _) = chat(&a.router, json!({"message": "What did charging cost me last month?", "timezone": "America/Los_Angeles"})).await;
    assert_eq!(s, StatusCode::OK);
    let k = kinds(&ev);
    assert_eq!(k.first().map(String::as_str), Some("conversation"));
    assert_eq!(k.last().map(String::as_str), Some("done"), "{ev:?}");
    let tools: Vec<&Value> = ev.iter().filter(|(e, _)| e == "tool").map(|(_, v)| v).collect();
    assert!(tools.iter().any(|t| t["id"] == "toolu_a" && t["status"] == "running" && t["label"] == "Charges"));
    assert!(tools.iter().any(|t| t["id"] == "toolu_a" && t["status"] == "ok"));
    assert!(tools.iter().any(|t| t["id"] == "toolu_c" && t["status"] == "error"));
    let text: String = ev.iter().filter(|(e, _)| e == "text").map(|(_, v)| v["delta"].as_str().unwrap()).collect();
    assert!(text.ends_with("Charging cost you 42.00 USD last month."));
    let done = &ev.last().unwrap().1;
    assert_eq!(done["stop_reason"], "end_turn");
    assert_eq!(done["usage"]["cache_read_input_tokens"], 4000);
    assert!(done["cost_usd"].as_f64().unwrap() > 0.0);

    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    for (_, h, b) in &reqs {
        assert_eq!(h["x-api-key"], KEY);
        assert_eq!(h["anthropic-version"], "2026-10-21");
        assert_eq!(h["anthropic-beta"], "server-side-fallback-2026-07-01");
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["stream"], true);
        assert!((16_000..=32_000).contains(&b["max_tokens"].as_u64().unwrap()));
        assert_eq!(b["thinking"], json!({"type": "adaptive"}));
        assert_eq!(b["output_config"], json!({"effort": "medium"}));
        assert_eq!(b["tool_choice"], json!({"type": "auto"}));
        assert_eq!(b["fallbacks"], "default");
        for f in ["temperature", "top_p", "top_k"] {
            assert!(b.get(f).is_none(), "{f} must not be sent");
        }
        assert!(!b.to_string().contains("budget_tokens"));
        // stable prefix: static system prompt with a cache breakpoint; sorted strict tools
        assert_eq!(b["system"][0]["text"], SYSTEM_PROMPT);
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        let names: Vec<&str> = b["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        assert!(b["tools"].as_array().unwrap().iter().all(|t| t["strict"] == true && t["input_schema"]["additionalProperties"] == false));
    }
    assert_eq!(reqs[0].2["tools"], reqs[1].2["tools"], "tool list is deterministic");
    // volatile context is in the user turn, not the system prompt
    let first_user = &reqs[0].2["messages"][0];
    assert!(first_user["content"][0]["text"].as_str().unwrap().contains("Current time (UTC)"));
    assert!(first_user["content"][0]["text"].as_str().unwrap().contains("America/Los_Angeles"));
    assert!(!SYSTEM_PROMPT.contains("Current time"));
    // second request: assistant content echoed unchanged (thinking + signature), then ONE user message with all results
    let msgs = reqs[1].2["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["content"][0], json!({"type": "thinking", "thinking": "", "signature": "sig-abc"}));
    assert_eq!(msgs[1]["content"][2]["input"]["limit"], 5);
    let results = msgs[2]["content"].as_array().unwrap();
    assert_eq!(msgs[2]["role"], "user");
    assert_eq!(results.len(), 3, "all tool results in one message");
    assert!(results.iter().all(|r| r["type"] == "tool_result"));
    let ids: Vec<&str> = results.iter().map(|r| r["tool_use_id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["toolu_a", "toolu_b", "toolu_c"]);
    assert_eq!(results[2]["is_error"], true);
    assert!(results[0].get("is_error").is_none());
    assert_eq!(results.last().unwrap()["cache_control"]["type"], "ephemeral", "second breakpoint on the last block");

    // usage recorded (cache reads visible), conversation stored and viewable
    let (cr, n): (i64, i64) = sqlx::query_as("SELECT sum(cache_read_tokens)::int8, count(*)::int8 FROM aperture.ai_usage").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!((cr, n), (4000, 2));
    let conv_id = ev[0].1["conversation_id"].as_str().unwrap().to_string();
    let (s, d, _) = call(&a.router, Method::GET, &format!("/api/v1/ai/conversations/{conv_id}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let m = d["messages"].as_array().unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[0]["role"], "user");
    assert_eq!(m[0]["text"], "What did charging cost me last month?");
    assert_eq!(m[1]["tools"].as_array().unwrap().len(), 3);
    assert!(m[1]["text"].as_str().unwrap().contains("42.00 USD"));
    let (s, v, _) = call(&a.router, Method::GET, "/api/v1/ai/settings", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["usage"]["requests"], 2);
    assert_eq!(v["usage"]["cache_read_tokens"], 4000);

    // a follow-up in the same conversation replays the stored history first
    mock.push(text_turn("You're welcome.", "end_turn", usage(10, 4500, 0)));
    let (_, ev2, _) = chat(&a.router, json!({"conversation_id": conv_id, "message": "Thanks"})).await;
    assert_eq!(kinds(&ev2).last().map(String::as_str), Some("done"));
    let r3 = &mock.requests()[2].2;
    assert_eq!(r3["messages"].as_array().unwrap().len(), 5);
    assert_eq!(r3["messages"][1], reqs[1].2["messages"][1], "stored assistant turn replayed unchanged");
    assert_key_not_logged();
}

#[tokio::test]
async fn iteration_cap() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({"model": "claude-haiku-5-5", "effort": "low"})).await;
    for i in 0..MAX_ITERATIONS + 3 {
        let id = format!("toolu_{i}");
        mock.push(tool_turn(&[(Box::leak(id.into_boxed_str()), "list_geofences", json!({}))], usage(100, 0, 0)));
    }
    let (_, ev, _) = chat(&a.router, json!({"message": "loop forever"})).await;
    assert_eq!(mock.requests().len(), MAX_ITERATIONS, "at most 12 model calls per message");
    assert!(ev.iter().any(|(e, v)| e == "notice" && v["code"] == "iteration_limit"));
    assert_eq!(ev.last().unwrap().1["stop_reason"], "iteration_limit");
    // Haiku: no fallback beta / fallbacks field
    let (_, h, b) = &mock.requests()[0];
    assert!(h.get("anthropic-beta").is_none());
    assert!(b.get("fallbacks").is_none());
    assert_eq!(b["model"], "claude-haiku-5-5");
    assert_eq!(b["output_config"]["effort"], "low");
    assert_key_not_logged();
}

#[tokio::test]
async fn refusal_max_tokens_and_api_errors() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({})).await;

    // refusal: error event, the turn is discarded
    let mut ev = vec![start(usage(10, 0, 0))];
    ev.extend(stop("refusal", 0, json!({"type": "refusal", "category": "cyber", "explanation": null})));
    mock.push(Script::Sse(ev));
    let (_, ev, _) = chat(&a.router, json!({"message": "something declined"})).await;
    let last = &ev.last().unwrap();
    assert_eq!((last.0.as_str(), last.1["code"].as_str()), ("error", Some("refusal")));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.ai_messages").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(n, 0, "refused turn not kept");

    // max_tokens in the middle of a tool call: discarded with an error
    let mut ev = vec![
        start(usage(10, 0, 0)),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_x", "name": "search_drives", "input": {}}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"limit\": "}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
    ];
    ev.extend(stop("max_tokens", 16000, Value::Null));
    mock.push(Script::Sse(ev));
    let (_, ev, _) = chat(&a.router, json!({"message": "long"})).await;
    assert_eq!(ev.last().unwrap().1["code"], "max_tokens");

    // max_tokens on plain text: kept, with a notice
    mock.push(text_turn("A very long answer", "max_tokens", usage(10, 0, 0)));
    let (_, ev, _) = chat(&a.router, json!({"message": "long text"})).await;
    assert!(ev.iter().any(|(e, v)| e == "notice" && v["code"] == "max_tokens"));
    assert_eq!(ev.last().unwrap().1["stop_reason"], "max_tokens");

    // 5xx is retried once, then surfaces as ai_unavailable
    let before = mock.requests().len();
    mock.push(Script::Status(529, json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})));
    mock.push(Script::Status(500, json!({"type": "error", "error": {"type": "api_error", "message": "boom"}})));
    let (_, ev, _) = chat(&a.router, json!({"message": "hi"})).await;
    assert_eq!(ev.last().unwrap().1["code"], "ai_unavailable");
    assert_eq!(mock.requests().len() - before, 2);

    // in-stream error event
    mock.push(Script::Sse(vec![start(usage(1, 0, 0)), ("error", json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}))]));
    let (_, ev, _) = chat(&a.router, json!({"message": "hi"})).await;
    assert_eq!(ev.last().unwrap().1["code"], "ai_unavailable");

    // 400 shows Anthropic's message; wrong key → ai_invalid_key
    mock.push(Script::Status(400, json!({"type": "error", "error": {"type": "invalid_request_error", "message": "messages: bad shape"}})));
    let (_, ev, _) = chat(&a.router, json!({"message": "hi"})).await;
    assert_eq!(ev.last().unwrap().1["code"], "ai_bad_request");
    assert!(ev.last().unwrap().1["message"].as_str().unwrap().contains("bad shape"));
    a.st.secrets.set(aperture::secrets_file::ANTHROPIC_API_KEY, Some("sk-ant-test-wrongwrongwrongwrong")).unwrap();
    let (_, ev, raw) = chat(&a.router, json!({"message": "hi"})).await;
    assert_eq!(ev.last().unwrap().1["code"], "ai_invalid_key");
    assert!(!raw.contains("wrongwrong"));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.ai_messages WHERE role = 'user' AND display IS NOT NULL").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(n, 1, "only the max_tokens text turn was kept");
    assert_key_not_logged();
    let l = logs();
    assert!(!String::from_utf8_lossy(&l.lock().unwrap()).contains("sk-ant-test-wrong"));
}

#[tokio::test]
async fn spend_cap_blocks_calls() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({"monthly_cap_usd": 0.05})).await;

    // the first call costs 0.06 USD (15k input tokens × $4/MTok) → the second is blocked
    mock.push(tool_turn(&[("toolu_1", "list_geofences", json!({}))], usage(15_000, 0, 0)));
    mock.push(text_turn("never sent", "end_turn", usage(1, 0, 0)));
    let (_, ev, _) = chat(&a.router, json!({"message": "hi"})).await;
    assert_eq!(mock.requests().len(), 1);
    assert!(ev.iter().any(|(e, v)| e == "error" && v["code"] == "spend_cap_reached"));
    assert_eq!(ev.last().unwrap().1["stop_reason"], "spend_cap");
    // now over the cap: rejected before streaming, no upstream call
    let (s, v, _) = call(&a.router, Method::POST, "/api/v1/ai/chat", Some(json!({"message": "again"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("spend_cap_reached")));
    assert_eq!(mock.requests().len(), 1);
    let (_, v, _) = call(&a.router, Method::GET, "/api/v1/ai/settings", None).await;
    assert!(v["usage"]["spent_usd"].as_f64().unwrap() >= 0.06);
    assert_eq!(v["usage"]["remaining_usd"], 0.0);
    // cap 0 blocks everything
    reset(&pool).await;
    enable(&a, json!({"monthly_cap_usd": 0})).await;
    let (s, _, _) = call(&a.router, Method::POST, "/api/v1/ai/chat", Some(json!({"message": "x"}))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_key_not_logged();
}

#[tokio::test]
async fn proposals_never_write_until_apply_and_undo() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    enable(&a, json!({})).await;

    // the model proposes a cost through the chat loop
    mock.push(tool_turn(
        &[("toolu_p", "propose_charge_cost", json!({"charge_id": CHARGE, "cost": 12.34, "reason": "Matches the station's posted rate"}))],
        usage(100, 0, 0),
    ));
    mock.push(text_turn("I proposed a cost of 12.34 USD; it waits for your approval.", "end_turn", usage(100, 0, 0)));
    let (_, ev, _) = chat(&a.router, json!({"message": "fix the unpriced session"})).await;
    let proposal = ev.iter().find(|(e, _)| e == "proposal").expect("proposal event").1["proposal"].clone();
    assert_eq!(proposal["kind"], "charge_cost");
    assert_eq!(proposal["status"], "pending");
    assert_eq!(proposal["after"]["cost"], 12.34);
    assert_eq!(proposal["source_label"], "Ion");
    let tool_result = &mock.requests()[1].2["messages"][2]["content"][0]["content"];
    assert!(tool_result.as_str().unwrap().contains("pending_user_approval"));
    assert_eq!(cost_of(&pool, CHARGE).await, None, "proposing never writes");
    let id = proposal["id"].as_str().unwrap().to_string();

    // the conversation view carries the proposal card
    let conv = ev[0].1["conversation_id"].as_str().unwrap();
    let (_, d, _) = call(&a.router, Method::GET, &format!("/api/v1/ai/conversations/{conv}"), None).await;
    assert_eq!(d["messages"][1]["proposals"][0]["id"], id.as_str());

    // apply needs the CSRF header
    let req = Request::post(format!("/api/v1/ai/proposals/{id}/apply")).body(Body::empty()).unwrap();
    assert_eq!(a.router.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(cost_of(&pool, CHARGE).await, None);

    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{id}/apply"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "applied");
    assert_eq!(v["undoable"], true);
    assert_eq!(cost_of(&pool, CHARGE).await, Some(12.34));
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{id}/apply"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("proposal_not_pending")));
    // the charge reports cost_source manual
    let (_, c, _) = call(&a.router, Method::GET, &format!("/api/v1/charges/{CHARGE}"), None).await;
    assert_eq!(c["cost_source"], "manual");

    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{id}/undo"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "undone");
    assert_eq!(cost_of(&pool, CHARGE).await, None);
    let (s, _, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{id}/undo"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // stale: the target changed between proposing and applying
    let c = ctx(&a, false);
    let out = a.st.ai.registry.call(&c, "propose_charge_cost", json!({"charge_id": CHARGE, "cost": 9.99, "reason": "r"})).await.unwrap();
    let stale_id = out.proposal.unwrap().id;
    sqlx::query("UPDATE charging_processes SET cost = 1.00 WHERE id = $1").bind(CHARGE as i32).execute(&pool).await.unwrap();
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{stale_id}/apply"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("proposal_stale")));
    assert_eq!(cost_of(&pool, CHARGE).await, Some(1.0), "nothing written on a stale apply");
    sqlx::query("UPDATE charging_processes SET cost = NULL WHERE id = $1").bind(CHARGE as i32).execute(&pool).await.unwrap();

    // dismiss
    let out = a.st.ai.registry.call(&c, "propose_charge_cost", json!({"charge_id": CHARGE, "cost": 3.0, "reason": "r"})).await.unwrap();
    let did = out.proposal.unwrap().id;
    let (_, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{did}/dismiss"), None).await;
    assert_eq!(v["status"], "dismissed");
    let (s, _, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{did}/apply"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(cost_of(&pool, CHARGE).await, None);

    // geofence create → apply → undo removes it again
    let n0: i64 = sqlx::query_scalar("SELECT count(*) FROM geofences").fetch_one(&pool).await.unwrap();
    let out = a
        .st
        .ai
        .registry
        .call(&c, "propose_geofence", json!({"action": "create", "geofence_id": null, "name": "Demo Office", "latitude": 37.7749, "longitude": -122.4194,
            "radius_m": 75, "billing_type": null, "cost_per_unit": 0.25, "session_fee": null, "clear_pricing": null, "reason": "frequent stop"}))
        .await
        .unwrap();
    let gid = out.proposal.unwrap().id;
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM geofences").fetch_one(&pool).await.unwrap(), n0);
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{gid}/apply"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM geofences").fetch_one(&pool).await.unwrap(), n0 + 1);
    let (s, _, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{gid}/undo"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM geofences").fetch_one(&pool).await.unwrap(), n0);

    // geofence update: stale when edited in between
    let out = a
        .st
        .ai
        .registry
        .call(&c, "propose_geofence", json!({"action": "update", "geofence_id": 2, "name": null, "latitude": null, "longitude": null,
            "radius_m": null, "billing_type": null, "cost_per_unit": 0.42, "session_fee": null, "clear_pricing": null, "reason": "work tariff"}))
        .await
        .unwrap();
    let uid = out.proposal.unwrap().id;
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{uid}/apply"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let cpu: Option<f64> = sqlx::query_scalar("SELECT cost_per_unit::float8 FROM geofences WHERE id = 2").fetch_one(&pool).await.unwrap();
    assert_eq!(cpu, Some(0.42));
    let (s, _, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{uid}/undo"), None).await;
    assert_eq!(s, StatusCode::OK);
    let cpu: Option<f64> = sqlx::query_scalar("SELECT cost_per_unit::float8 FROM geofences WHERE id = 2").fetch_one(&pool).await.unwrap();
    assert_eq!(cpu, None);

    // departure plan apply/undo
    let out = a
        .st
        .ai
        .registry
        .call(&c, "propose_departure_plan", json!({"car_id": 1, "enabled": true, "time": "07:15", "days": [1, 2, 3, 4, 5], "timezone": "America/Los_Angeles", "target_soc": 80, "reason": "commute"}))
        .await
        .unwrap();
    let pid = out.proposal.unwrap().id;
    let (_, d0, _) = call(&a.router, Method::GET, "/api/v1/cars/1/departure", None).await;
    assert_eq!(d0["enabled"], false);
    call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{pid}/apply"), None).await;
    let (_, d1, _) = call(&a.router, Method::GET, "/api/v1/cars/1/departure", None).await;
    assert_eq!((d1["enabled"].as_bool(), d1["time"].as_str(), d1["target_soc"].as_i64()), (Some(true), Some("07:15"), Some(80)));
    call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{pid}/undo"), None).await;
    let (_, d2, _) = call(&a.router, Method::GET, "/api/v1/cars/1/departure", None).await;
    assert_eq!(d2["enabled"], false);

    // smart charging: apply-only, never turns automation on, stale-checked
    let (_, sc0, _) = call(&a.router, Method::GET, "/api/v1/cars/1/smart-charge", None).await;
    assert_eq!(sc0["settings"]["enabled"], false, "{sc0}");
    assert_eq!(sc0["automation"]["available"], false);
    let out = a
        .st
        .ai
        .registry
        .call(&c, "propose_smart_charge_plan", json!({"car_id": 1, "enabled": true, "departure_time": "06:45", "target_soc": 70, "reason": "cheaper at night"}))
        .await
        .unwrap();
    let sp = out.proposal.unwrap();
    assert_eq!(sp.kind, "smart_charge_plan");
    let sid = sp.id;
    let (_, sc1, _) = call(&a.router, Method::GET, "/api/v1/cars/1/smart-charge", None).await;
    assert_eq!(sc1["settings"]["enabled"], false, "a proposal changes nothing");
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{sid}/apply"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["undoable"], false);
    let (_, sc2, _) = call(&a.router, Method::GET, "/api/v1/cars/1/smart-charge", None).await;
    assert_eq!((sc2["settings"]["enabled"].as_bool(), sc2["settings"]["automation"].as_bool()), (Some(true), Some(false)), "{sc2}");
    let (_, d3, _) = call(&a.router, Method::GET, "/api/v1/cars/1/departure", None).await;
    assert_eq!((d3["time"].as_str(), d3["target_soc"].as_i64()), (Some("06:45"), Some(70)));
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{sid}/undo"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("not_undoable")));
    let out = a
        .st
        .ai
        .registry
        .call(&c, "propose_smart_charge_plan", json!({"car_id": 1, "enabled": false, "departure_time": null, "target_soc": null, "reason": "x"}))
        .await
        .unwrap();
    let sid2 = out.proposal.unwrap().id;
    call(&a.router, Method::PUT, "/api/v1/cars/1/smart-charge", Some(json!({"default_power_kw": 11}))).await;
    call(&a.router, Method::PUT, "/api/v1/cars/1/departure", Some(json!({"enabled": true, "time": "05:00", "days": [], "timezone": "UTC", "target_soc": 70}))).await;
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{sid2}/apply"), None).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("proposal_stale")), "{v}");
    // The planner reads enabled schedules from aperture.geofence_tariffs (via the tariff API).
    let sched = json!({"timezone": "UTC", "default": {"type": "per_kwh", "price": 0.40},
        "rules": [{"name": "Night", "start": {"day": "mon", "time": "00:00"}, "end": {"day": "mon", "time": "05:00"}, "rate": {"type": "free"}}]});
    assert!(aperture::smart_charge::rates::for_geofence(&a.st, 2).await.is_none());
    let (s, v, _) = call(&a.router, Method::PUT, "/api/v1/geofences/2/tariff", Some(json!({"enabled": true, "schedule": sched}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let got = aperture::smart_charge::rates::for_geofence(&a.st, 2).await.expect("enabled schedule");
    assert_eq!(got.rules.len(), 1);
    call(&a.router, Method::PUT, "/api/v1/geofences/2/tariff", Some(json!({"enabled": false, "schedule": sched}))).await;
    assert!(aperture::smart_charge::rates::for_geofence(&a.st, 2).await.is_none(), "disabled schedules are not used");
    call(&a.router, Method::DELETE, "/api/v1/geofences/2/tariff", None).await;

    let read = a.st.ai.registry.call(&c, "get_smart_charge_plan", json!({"car_id": 1})).await.unwrap().value;
    assert!(read.get("status").is_some() && read["settings"].get("automation_enabled_by").is_none(), "{read}");

    // audit trail and list filter
    let (_, audit, _) = call(&a.router, Method::GET, "/api/v1/ai/audit", None).await;
    let actions: Vec<&str> = audit.as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap()).collect();
    for want in ["propose", "apply", "undo", "dismiss"] {
        assert!(actions.contains(&want), "{want}");
    }
    let (_, pend, _) = call(&a.router, Method::GET, "/api/v1/ai/proposals?status=pending", None).await;
    assert!(pend.as_array().unwrap().iter().all(|p| p["status"] == "pending"));
    assert_key_not_logged();
}

#[tokio::test]
async fn location_redaction() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, _mock) = start_mock().await;
    let a = app(&pool, &base).await;
    let coarse = ctx(&a, false);
    let precise = ctx(&a, true);
    let decimals = |x: f64| {
        let s = format!("{x}");
        s.split('.').nth(1).map(str::len).unwrap_or(0)
    };
    fn coords(v: &Value, out: &mut Vec<f64>) {
        match v {
            Value::Object(o) => {
                for (k, x) in o {
                    if (k == "latitude" || k == "longitude") && x.is_f64() {
                        out.push(x.as_f64().unwrap());
                    }
                    coords(x, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| coords(x, out)),
            _ => {}
        }
    }
    let reg = &a.st.ai.registry;
    for (tool, input) in [
        ("list_geofences", json!({})),
        ("search_charges", json!({"car_id": null, "from": null, "to": null, "kind": null, "place": null, "uncosted_only": null, "sort": null, "limit": 50})),
        ("search_drives", json!({"car_id": null, "from": null, "to": null, "place": null, "min_distance_km": null, "sort": null, "limit": 50})),
        ("get_live_state", json!({"car_id": null})),
        ("get_heatmap_summary", json!({"car_id": null, "from": null, "to": null, "metric": null, "top_n": 25})),
        ("get_charge_stats", json!({"car_id": null, "from": null, "to": null, "bucket": null})),
        ("get_charging_networks", json!({"car_id": null, "from": null, "to": null, "bucket": null})),
    ] {
        let v = reg.call(&coarse, tool, input.clone()).await.unwrap_or_else(|e| panic!("{tool}: {e:?}")).value;
        let text = v.to_string();
        for street in ["Example Street", "Sample Avenue", "Polk Street", "Embarcadero"] {
            assert!(!text.contains(street), "{tool} leaked a street address: {text}");
        }
        assert!(!text.contains("5YJ3E1EA0XF000000"), "{tool} leaked a VIN");
        let mut cs = vec![];
        coords(&v, &mut cs);
        assert!(cs.iter().all(|c| decimals(*c) <= 2), "{tool} has precise coordinates: {cs:?}");
        if tool == "get_heatmap_summary" {
            assert!(v["resolution"].as_u64().unwrap() <= 7);
        }
        let p = reg.call(&precise, tool, input).await.unwrap().value;
        if tool == "list_geofences" {
            let mut cs = vec![];
            coords(&p, &mut cs);
            assert!(cs.iter().any(|c| decimals(*c) > 2), "precise sharing keeps detail");
        }
    }
    let v = reg.call(&coarse, "list_cars", json!({})).await.unwrap().value;
    assert!(!v.to_string().to_lowercase().contains("vin"));
    // strict schemas reject unknown fields from MCP clients
    let e = reg.call(&coarse, "list_geofences", json!({"evil": 1})).await.unwrap_err();
    assert!(matches!(e, ToolError::Invalid(_)));
}

#[tokio::test]
async fn mcp_token_auth_and_tool_list() {
    use rmcp::{
        ServiceExt,
        model::CallToolRequestParams,
        transport::{StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig},
    };
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    let a = app(&pool, &base).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = a.router.clone();
    let server = tokio::spawn(async move { axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await });
    let url = format!("http://{addr}/mcp");
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}});

    // off by default
    let r = http.post(&url).header("accept", "application/json, text/event-stream").header("content-type", "application/json").body(init.to_string()).send().await.unwrap();
    assert_eq!(r.status(), 404);
    enable(&a, json!({"enabled": false, "mcp_enabled": true})).await;
    // no / bad token → 401 with WWW-Authenticate
    let r = http.post(&url).header("accept", "application/json, text/event-stream").header("content-type", "application/json").body(init.to_string()).send().await.unwrap();
    assert_eq!(r.status(), 401);
    assert!(r.headers().get("www-authenticate").unwrap().to_str().unwrap().starts_with("Bearer"));
    let r = http
        .post(&url)
        .bearer_auth("apmcp_00000000_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json").body(init.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);

    // create a client: the token is shown once, only a hash is stored
    let (s, created, _) = call(&a.router, Method::POST, "/api/v1/ai/mcp/clients", Some(json!({"name": "Claude Code"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let token = created["token"].as_str().unwrap().to_string();
    let cid = created["client"]["id"].as_str().unwrap().to_string();
    let hash: String = sqlx::query_scalar("SELECT token_hash FROM aperture.mcp_clients WHERE id = $1").bind(&cid).fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert!(hash.starts_with("$argon2") && !hash.contains(&token));
    let (_, list, raw) = call(&a.router, Method::GET, "/api/v1/ai/mcp/clients", None).await;
    assert!(!raw.contains(&token));
    assert!(list[0]["last_used_at"].is_null());

    // a browser Origin is rejected even with a valid token
    let r = http
        .post(&url)
        .bearer_auth(&token)
        .header("origin", "https://evil.example")
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json").body(init.to_string())
        .send()
        .await
        .unwrap();
    assert!(r.status().is_client_error(), "{}", r.status());

    // the official rmcp client: same tool list as the registry
    let transport = StreamableHttpClientTransport::from_config(StreamableHttpClientTransportConfig::with_uri(url.clone()).auth_header(token.clone()));
    let client = ().serve(transport).await.expect("mcp connect");
    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();
    let want: Vec<String> = a.st.ai.registry.iter().map(|t| t.name().to_string()).collect();
    assert_eq!(names, want);
    let ro = tools.iter().find(|t| t.name == "list_geofences").unwrap();
    assert_eq!(ro.annotations.as_ref().unwrap().read_only_hint, Some(true));
    let r = client.call_tool(CallToolRequestParams::new("list_geofences").with_arguments(serde_json::Map::new())).await.unwrap();
    assert_ne!(r.is_error, Some(true));
    assert!(r.structured_content.unwrap()["geofences"].as_array().unwrap().len() >= 2);
    // write tools only propose, from the MCP client
    let mut args = serde_json::Map::new();
    args.insert("charge_id".into(), json!(CHARGE));
    args.insert("cost".into(), json!(7.5));
    args.insert("reason".into(), json!("from MCP"));
    let r = client.call_tool(CallToolRequestParams::new("propose_charge_cost").with_arguments(args)).await.unwrap();
    let v = r.structured_content.unwrap();
    assert_eq!(v["status"], "pending_user_approval");
    assert_eq!(cost_of(&pool, CHARGE).await, None);
    let (_, pend, _) = call(&a.router, Method::GET, "/api/v1/ai/proposals?status=pending", None).await;
    assert_eq!(pend[0]["source"], "mcp");
    assert_eq!(pend[0]["source_label"], "MCP: Claude Code");
    let _ = client.cancel().await;

    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let (_, list, _) = call(&a.router, Method::GET, "/api/v1/ai/mcp/clients", None).await;
    assert!(!list[0]["last_used_at"].is_null(), "last used is tracked");

    // revoke → 401 even though the verification was cached
    let (s, _, _) = call(&a.router, Method::DELETE, &format!("/api/v1/ai/mcp/clients/{cid}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let r = http.post(&url).bearer_auth(&token).header("accept", "application/json, text/event-stream").header("content-type", "application/json").body(init.to_string()).send().await.unwrap();
    assert_eq!(r.status(), 401);
    // MCP never calls the AI provider
    assert!(mock.requests().is_empty());
    server.abort();
    let l = logs();
    assert!(!String::from_utf8_lossy(&l.lock().unwrap()).contains(&token), "MCP token leaked into the logs");
    assert_key_not_logged();
}

/// With car control off (or not compiled in), the car-command tool does not exist:
/// not in the registry, not in the model's tool list, not over MCP.
#[tokio::test]
async fn car_command_tool_absent_when_car_control_off() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    for env in [&[][..], &[("APERTURE_CAR_CONTROL", "off")][..]] {
        let a = app_with(&pool, &base, env).await;
        assert!(a.st.ai.registry.get("propose_car_command").is_none());
        enable(&a, json!({"provider": "anthropic"})).await;
        mock.push(text_turn("ok", "end_turn", usage(1, 0, 0)));
        chat(&a.router, json!({"message": "lock my car"})).await;
        let reqs = mock.requests();
        let body = &reqs.last().unwrap().2;
        let names: Vec<&str> = body["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(!names.contains(&"propose_car_command"), "{names:?}");
        assert!(names.contains(&"get_battery_health"), "insights tools are registered");
    }
}

#[cfg(feature = "car-control")]
#[tokio::test]
async fn car_command_proposal_applies_through_car_control() {
    use axum::extract::OriginalUri;
    const TOKEN: &str = "test-token-0123456789abcdef0123456789"; // gitleaks:allow (test literal, mock only)
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let (base, mock) = start_mock().await;
    // TeslaMateApi mock
    let seen: Arc<StdMutex<Vec<(String, Value)>>> = Arc::default();
    let s2 = seen.clone();
    let tm = Router::new().route(
        "/api/v1/cars/{id}/command/{cmd}",
        post(move |OriginalUri(u): OriginalUri, body: String| {
            let s2 = s2.clone();
            async move {
                s2.lock().unwrap().push((u.path().to_string(), serde_json::from_str(&body).unwrap_or(Value::Null)));
                Json(json!({"response": {"result": true, "reason": ""}}))
            }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tm_url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, tm).await.unwrap() });
    let a = app_with(&pool, &base, &[("APERTURE_CAR_CONTROL", "on"), ("TESLAMATEAPI_URL", &tm_url), ("TESLAMATEAPI_TOKEN", TOKEN)]).await;
    assert!(a.st.ai.registry.get("propose_car_command").is_some(), "registered when compiled in and enabled");
    enable(&a, json!({"provider": "anthropic"})).await;
    mock.push(tool_turn(&[("toolu_c", "propose_car_command", json!({"car_id": 1, "command": "set_charge_limit", "percent": 80,
        "charging_amps": null, "driver_temp_c": null, "passenger_temp_c": null, "reason": "road trip tomorrow"}))], usage(10, 0, 0)));
    mock.push(text_turn("Proposed; tap Apply to send it.", "end_turn", usage(10, 0, 0)));
    let (_, ev, _) = chat(&a.router, json!({"message": "charge to 80 for tomorrow"})).await;
    let p = ev.iter().find(|(e, _)| e == "proposal").expect("proposal").1["proposal"].clone();
    assert_eq!(p["kind"], "car_command");
    assert!(seen.lock().unwrap().is_empty(), "proposing never sends a command");
    let id = p["id"].as_str().unwrap();
    let (s, v, _) = call(&a.router, Method::POST, &format!("/api/v1/ai/proposals/{id}/apply"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["undoable"], false);
    let sent = seen.lock().unwrap().clone();
    assert_eq!(sent, vec![("/api/v1/cars/1/command/set_charge_limit".to_string(), json!({"percent": 80}))]);
    let (_, log, _) = call(&a.router, Method::GET, "/api/v1/commands/log", None).await;
    assert_eq!(log[0]["command"], "set_charge_limit");
    assert_eq!(log[0]["via"], "agent", "{log}");
    assert_key_not_logged();
}

#[tokio::test]
async fn history_encrypted_at_rest_or_memory_only_migration_and_rekey() {
    let pool = db_or_skip!();
    let _g = LOCK.lock().await;
    reset(&pool).await;
    let _ = sqlx::query("DELETE FROM aperture.tesla_charging_sessions").execute(common::app_db(&pool).await.pg()).await;
    let (base, mock) = start_mock().await;

    // With a master key: title and messages are stored as v1 envelopes, readable through the API.
    let a = app(&pool, &base).await;
    enable(&a, json!({})).await;
    mock.push(text_turn("The garage code answer is 42", "end_turn", usage(10, 0, 0)));
    let (_, ev, _) = chat(&a.router, json!({"message": "secret question about my garage"})).await;
    assert_eq!(ev.last().unwrap().0, "done", "{ev:?}");
    let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM aperture.ai_conversations").fetch_all(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(titles.len(), 1);
    assert!(titles[0].starts_with("v1:") && !titles[0].contains("about my garage"));
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT content::text, display::text FROM aperture.ai_messages").fetch_all(common::app_db(&pool).await.pg()).await.unwrap();
    assert!(rows.len() >= 2);
    for (c, d) in &rows {
        // Phrases with spaces: base64 never contains a space, so a match can't be a coincidence.
        assert!(c.starts_with("\"v1:") && !c.contains("about my garage") && !c.contains("answer is 42"), "{c}");
        assert!(d.as_deref().is_none_or(|d| d.starts_with("\"v1:") && !d.contains("about my garage")));
    }
    let (_, list, _) = call(&a.router, Method::GET, "/api/v1/ai/conversations", None).await;
    assert_eq!(list[0]["title"], "secret question about my garage");
    let id = list[0]["id"].as_str().unwrap().to_string();
    let (_, detail, _) = call(&a.router, Method::GET, &format!("/api/v1/ai/conversations/{id}"), None).await;
    let texts: Vec<&str> = detail["messages"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert_eq!(texts, vec!["secret question about my garage", "The garage code answer is 42"]);
    let (_, sec, _) = call(&a.router, Method::GET, "/api/v1/security", None).await;
    assert_eq!(sec["encryption"]["master_key"], "present");
    assert_eq!((sec["encryption"]["at_rest"].as_bool(), sec["encryption"]["ion_history"].as_bool()), (Some(true), Some(true)));
    assert!(!log_text().contains("garage"), "conversation content is never logged");

    // Without a master key: env keys work, nothing is persisted, saving a key is refused.
    let b = app_with(&pool, &base, &[("APERTURE_MASTER_KEY_FILE", "/nonexistent/aperture-test-master.key"), ("APERTURE_ANTHROPIC_API_KEY", KEY)]).await;
    let (_, sec, _) = call(&b.router, Method::GET, "/api/v1/security", None).await;
    assert_eq!(sec["encryption"]["master_key"], "missing");
    assert_eq!((sec["encryption"]["ion_history"].as_bool(), sec["encryption"]["plaintext_pending"].as_bool()), (Some(false), Some(true)));
    let (s, v, raw) = call(&b.router, Method::PUT, "/api/v1/ai/settings", Some(json!({"api_key": OKEY, "provider": "openai"}))).await;
    assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("encryption_key_missing")), "{v}");
    assert!(!raw.contains(OKEY));
    assert!(!b._dir.path().join("secrets.age").exists(), "never written without a key");
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.ai_messages").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    mock.push(text_turn("In memory only", "end_turn", usage(10, 0, 0)));
    let (_, ev, _) = chat(&b.router, json!({"message": "do not store this"})).await;
    assert_eq!(ev.last().unwrap().0, "done", "{ev:?}");
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM aperture.ai_messages").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(before, after, "no message rows without a master key");
    let (_, list, _) = call(&b.router, Method::GET, "/api/v1/ai/conversations", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["title"], "do not store this");

    // Migration: plaintext rows (written before the key existed) are encrypted in place.
    let own = common::app_db(&pool).await;
    sqlx::query("INSERT INTO aperture.ai_conversations (id, title, model) VALUES ('conv_legacy', 'old plaintext title', 'm')").execute(common::app_db(&pool).await.pg()).await.unwrap();
    sqlx::query(
        "INSERT INTO aperture.ai_messages (conversation_id, turn_id, role, content, display) VALUES ('conv_legacy', 't', 'user', \
         '[{\"type\":\"text\",\"text\":\"old plaintext msg\"}]', '{\"text\":\"old plaintext msg\"}')",
    )
    .execute(own.pg())
    .await
    .unwrap();
    let old = common::master_key(a._dir.path());
    let s = aperture::encrypted_fields::encrypt_plaintext(&own, old.fields()).await.unwrap();
    assert_eq!(s.rewritten, 3, "title, content, display");
    assert_eq!(aperture::encrypted_fields::encrypt_plaintext(&own, old.fields()).await.unwrap().rewritten, 0, "idempotent");
    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM aperture.ai_messages WHERE content::text LIKE '%plaintext%' OR display::text LIKE '%plaintext%'",
    )
    .fetch_one(own.pg())
    .await
    .unwrap();
    assert_eq!(plain, 0);
    let (_, detail, _) = call(&a.router, Method::GET, "/api/v1/ai/conversations/conv_legacy", None).await;
    assert_eq!(detail["conversation"]["title"], "old plaintext title");
    assert_eq!(detail["messages"][0]["text"], "old plaintext msg");

    // Rekey: everything moves to the new key; a second run has nothing to do.
    let new = aperture::vault::MasterKey::generate();
    let s = aperture::encrypted_fields::rekey(&own, old.fields(), new.fields()).await.unwrap();
    assert!(s.rewritten >= 5, "{s:?}");
    assert_eq!(aperture::encrypted_fields::rekey(&own, old.fields(), new.fields()).await.unwrap().rewritten, 0);
    let t: String = sqlx::query_scalar("SELECT title FROM aperture.ai_conversations WHERE id = 'conv_legacy'").fetch_one(common::app_db(&pool).await.pg()).await.unwrap();
    assert_eq!(new.fields().open_str(aperture::encrypted_fields::AI_TITLE.aad, &t).unwrap(), "old plaintext title");
    assert!(old.fields().open_str(aperture::encrypted_fields::AI_TITLE.aad, &t).is_err());
    assert_key_not_logged();
    reset(&pool).await;
}
