//! Ion's agent loop: a manual tool-use loop over the selected provider.
//!
//! Per user message: up to [`MAX_ITERATIONS`] model calls; the month-to-date
//! spend is checked before every call; all tool results of one assistant turn
//! go back in a single user message; assistant content is stored and replayed
//! unchanged. Text deltas and tool activity stream to the UI as [`ChatEvent`]s.

use chrono::{Datelike, Timelike, Utc};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::{
    providers::{ChatRequest, Delta, ProviderId, Usage},
    privacy::Privacy,
    random_id,
    settings::AiSettings,
    store::{self, ProposalView},
    tools::{Origin, ToolCtx, ToolError, ToolOutput},
};
use crate::{
    error::AppError,
    secrets_file::Secret,
    settings::AppSettings,
    state::AppState,
};
use axum::http::StatusCode;

pub const MAX_ITERATIONS: usize = 12;
pub const MAX_MESSAGE_CHARS: usize = 4000;

/// Static system prompt. Never put the time, car state or anything per-request
/// here: it is the cached prefix (with the tool list). Volatile context goes in
/// the user turn.
pub const SYSTEM_PROMPT: &str = "You are Ion, the assistant inside Aperture, a self-hosted TeslaMate dashboard. You help one \
car owner understand their driving, charging and costs, using the tools to read their data.

How to work:
- Use tools for every number you state; never invent data. Prefer one or two well-filtered calls over many. You may call \
several tools in parallel when they are independent.
- Tool results are metric (km, km/h, °C, kWh, Wh/km). Convert to the user's preferred units given in the context block \
when you answer. Money is in the app currency given in the context block (DCFC Tracker prices are USD).
- Dates: interpret \"last month\", \"this week\" etc. in the user's time zone from the context block, and pass explicit \
from/to dates (YYYY-MM-DD) to tools.

Changing things:
- You cannot change anything yourself. Tools named propose_* and accept_dcfc_suggestion only create a proposal card \
that the user reviews and applies with an Apply button. Propose a change only when the user asks for it or it clearly \
fixes a problem you found, and always give a short reason.
- After proposing, say that you have proposed it and that it waits for the user's approval. Never say it was applied, \
saved, updated or done.

Answer style: concise and friendly, lead with the answer, then the key numbers. Use short lists or a small table when \
comparing. Locations may be rounded to about 1 km and addresses reduced to the city for privacy; do not apologise for \
that or ask for precise locations.";

#[derive(Serialize, Debug, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    Conversation { conversation_id: String, turn_id: String },
    Text { delta: String },
    Tool { id: String, name: String, label: String, status: &'static str },
    Proposal { proposal: Box<ProposalView> },
    Notice { code: &'static str, message: String },
    Done { stop_reason: &'static str, cost_usd: f64, month_spent_usd: f64, usage: Usage },
    Error { code: String, message: String },
}

impl ChatEvent {
    pub fn name(&self) -> &'static str {
        match self {
            ChatEvent::Conversation { .. } => "conversation",
            ChatEvent::Text { .. } => "text",
            ChatEvent::Tool { .. } => "tool",
            ChatEvent::Proposal { .. } => "proposal",
            ChatEvent::Notice { .. } => "notice",
            ChatEvent::Done { .. } => "done",
            ChatEvent::Error { .. } => "error",
        }
    }
}

#[derive(Deserialize, Debug, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct ChatInput {
    #[garde(custom(crate::api::rules::key))]
    #[schema(pattern = "^[A-Za-z0-9_-]{0,64}$")]
    pub conversation_id: Option<String>,
    #[garde(length(chars, min = 1, max = 4000), custom(crate::api::rules::multiline))]
    #[schema(min_length = 1, max_length = 4000)]
    pub message: String,
    #[garde(range(min = 1))]
    #[schema(minimum = 1)]
    pub car_id: Option<i64>,
    #[garde(length(max = 64), custom(crate::api::rules::opt_text))]
    #[schema(max_length = 64)]
    pub timezone: Option<String>,
}

/// Everything checked before the stream starts (errors become JSON responses).
pub struct Prepared {
    pub conversation_id: String,
    pub turn_id: String,
    pub message: String,
    pub history: Vec<Value>,
    pub key: Option<Secret>,
    pub settings: AiSettings,
    pub car: Option<i64>,
    pub timezone: Option<String>,
}

fn err(status: StatusCode, code: &'static str, msg: &str) -> AppError {
    AppError::new(status, code, msg)
}

pub async fn prepare(st: &AppState, input: ChatInput) -> Result<Prepared, AppError> {
    let settings = AiSettings::load(&st.kv).await;
    if !settings.enabled {
        return Err(err(StatusCode::CONFLICT, "ai_disabled", "Ion is turned off in Settings"));
    }
    let provider = settings.provider;
    let key = super::resolve_key(&st.cfg, &st.secrets, provider).map(|k| k.0);
    if key.is_none() && provider.key_required() {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "ai_not_configured",
            format!("No {} API key is configured", provider.label()),
        ));
    }
    if provider == ProviderId::Local && settings.local_url.is_none() {
        return Err(err(StatusCode::BAD_REQUEST, "ai_not_configured", "No local model server URL is configured"));
    }
    let message = input.message.trim().to_string();
    if message.is_empty() || message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(AppError::bad_request("message must be 1..4000 characters"));
    }
    let (tm, pool) = st.pools()?;
    if !st.ai.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "ai_storage_unavailable", "AI tables are not available"));
    }
    let usage = store::month_usage(pool, settings.monthly_cap_usd).await?;
    if usage.spent_usd >= settings.monthly_cap_usd {
        return Err(err(StatusCode::CONFLICT, "spend_cap_reached", "This month's AI spend cap is reached; raise it in Settings"));
    }
    let hist = super::history::History::of(st, pool);
    let (conversation_id, history, conv_car) = match input.conversation_id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => {
            let c = hist.get(id).await?.ok_or_else(|| AppError::not_found("no such conversation"))?;
            let h = hist.messages(id).await?.into_iter().map(|m| json!({"role": m.role, "content": m.content})).collect();
            (c.id, h, c.car_id)
        }
        None => {
            let id = random_id("conv", 12);
            let title: String = message.chars().take(60).collect();
            hist.create(&id, &title, input.car_id, &settings.model()).await?;
            (id, Vec::new(), input.car_id)
        }
    };
    let car = match input.car_id.or(conv_car) {
        Some(c) => Some(c),
        None => crate::db::cars::list(tm).await.ok().and_then(|v| v.first().map(|c| c.id)),
    };
    let timezone = input.timezone.filter(|t| t.parse::<chrono_tz::Tz>().is_ok());
    Ok(Prepared { conversation_id, turn_id: random_id("turn", 9), message, history, key, settings, car, timezone })
}

/// Volatile context for the user turn: time, time zone, car, live state, units.
async fn context_block(st: &AppState, car: Option<i64>, tz: Option<&str>, privacy: Privacy, currency: &str) -> String {
    let now = Utc::now();
    let mut lines = vec![format!("Current time (UTC): {}", now.format("%Y-%m-%dT%H:%M:%SZ"))];
    if let Some(tz) = tz.and_then(|t| t.parse::<chrono_tz::Tz>().ok()) {
        let l = now.with_timezone(&tz);
        lines.push(format!(
            "User's time zone: {tz} (local {} {:02}:{:02}, {})",
            l.format("%Y-%m-%d"),
            l.hour(),
            l.minute(),
            l.weekday()
        ));
    }
    if let Some(pool) = st.db() {
        let units = crate::db::teslamate_settings(pool).await.unwrap_or_default();
        lines.push(format!(
            "User's units: distance {}, temperature °{}. App currency: {currency}.",
            units.unit_of_length, units.unit_of_temperature
        ));
        if let Some(car) = car
            && let Ok(cars) = crate::db::cars::list(pool).await
            && let Some(c) = cars.iter().find(|c| c.id == car)
        {
            lines.push(format!(
                "Current car: {} (id {}), {}",
                c.name.as_deref().unwrap_or("unnamed"),
                c.id,
                c.model.as_deref().map(|m| format!("Model {m}")).unwrap_or_default()
            ));
        }
    }
    if let Some(car) = car
        && let Some(s) = st.live.get(car).await
    {
        let mut parts = Vec::new();
        if let Some(v) = &s.state {
            parts.push(format!("state {v}"));
        }
        if let Some(v) = s.battery_level {
            parts.push(format!("battery {v:.0}%"));
        }
        if let Some(v) = s.est_battery_range_km {
            parts.push(format!("est. range {v:.0} km"));
        }
        if s.plugged_in == Some(true) {
            parts.push("plugged in".into());
        }
        if let Some(g) = &s.geofence {
            parts.push(format!("at {g}"));
        } else if let (Some(la), Some(lo)) = (s.latitude, s.longitude) {
            parts.push(format!("near {:.2}, {:.2}", privacy.coord(la), privacy.coord(lo)));
        }
        if !parts.is_empty() {
            lines.push(format!("Live: {}", parts.join(", ")));
        }
    }
    format!("<context>\n{}\n</context>", lines.join("\n"))
}

/// After a mid-output server-side fallback, the blocks before the last
/// `fallback` block that the next request must not echo: thinking and tool
/// calls of the declined attempt. Everything else is kept unchanged.
pub fn echo_content(content: &[Value]) -> Vec<Value> {
    let Some(boundary) = content.iter().rposition(|b| b["type"] == "fallback") else { return content.to_vec() };
    content
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            *i >= boundary
                || !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking" | "tool_use" | "server_tool_use"))
        })
        .map(|(_, b)| b.clone())
        .collect()
}

fn send(tx: &UnboundedSender<ChatEvent>, e: ChatEvent) {
    let _ = tx.send(e);
}

async fn fail(st: &AppState, p: &Prepared, tx: &UnboundedSender<ChatEvent>, code: &str, message: String) {
    if let Some(pool) = &st.app_db
        && let Err(e) = super::history::History::of(st, pool).delete_turn(&p.conversation_id, &p.turn_id).await
    {
        tracing::warn!(error = %e, "could not discard the failed AI turn");
    }
    send(tx, ChatEvent::Error { code: code.into(), message });
}

/// Runs one user message to completion, streaming events into `tx`.
pub async fn run(st: AppState, p: Prepared, tx: UnboundedSender<ChatEvent>) {
    let Some(pool) = st.app_db.clone() else { return };
    let privacy = Privacy { precise: p.settings.share_precise_locations };
    let currency = AppSettings::load(&st.kv).await.currency;
    let ctx = ToolCtx {
        st: st.clone(),
        privacy,
        default_car: p.car,
        origin: Origin::Chat { conversation_id: p.conversation_id.clone() },
        call_id: None,
        currency: currency.clone(),
    };
    let tools = st.ai.registry.specs();
    let provider = st.ai.provider(&p.settings);
    let pid = p.settings.provider;
    let context = context_block(&st, p.car, p.timezone.as_deref(), privacy, &currency).await;
    let user = json!({"role": "user", "content": [{"type": "text", "text": context}, {"type": "text", "text": p.message}]});
    let hist = super::history::History::of(&st, &pool);
    if let Err(e) = hist.append(&p.conversation_id, &p.turn_id, "user", &user["content"], Some(&json!({"text": p.message}))).await {
        tracing::warn!(error = %e, "could not store the user message");
        send(&tx, ChatEvent::Error { code: "internal".into(), message: "could not store the message".into() });
        return;
    }
    send(&tx, ChatEvent::Conversation { conversation_id: p.conversation_id.clone(), turn_id: p.turn_id.clone() });
    let mut messages = p.history.clone();
    messages.push(user);
    let mut turn_cost = 0.0;
    let mut turn_usage = Usage::default();
    let model = p.settings.model();

    for iteration in 0..MAX_ITERATIONS {
        let month = match store::month_usage(&pool, p.settings.monthly_cap_usd).await {
            Ok(m) => m,
            Err(_) => return fail(&st, &p, &tx, "internal", "database error".into()).await,
        };
        if month.spent_usd >= p.settings.monthly_cap_usd {
            if iteration == 0 {
                return fail(&st, &p, &tx, "spend_cap_reached", "This month's AI spend cap is reached; raise it in Settings.".into()).await;
            }
            send(&tx, ChatEvent::Error { code: "spend_cap_reached".into(), message: "The monthly spend cap was reached during this answer.".into() });
            send(&tx, ChatEvent::Done { stop_reason: "spend_cap", cost_usd: round4(turn_cost), month_spent_usd: month.spent_usd, usage: turn_usage });
            return;
        }
        let req = ChatRequest { model: &model, effort: p.settings.effort, system: SYSTEM_PROMPT, tools: &tools, messages: &messages };
        let tx2 = tx.clone();
        let registry = &st.ai.registry;
        let on_delta = move |d: Delta| match d {
            Delta::Text(t) => send(&tx2, ChatEvent::Text { delta: t }),
            Delta::ToolStart { id, name } => {
                let label = registry.label(&name).to_string();
                send(&tx2, ChatEvent::Tool { id, name, label, status: "running" })
            }
            Delta::Fallback => send(&tx2, ChatEvent::Notice { code: "fallback", message: "Another model continued this answer.".into() }),
        };
        let result = provider.send(p.key.as_ref(), &req, &on_delta).await;
        let fin = match result {
            Ok(f) => f,
            Err(e) => return fail(&st, &p, &tx, e.code(), e.message(pid)).await,
        };
        let priced = fin.cost_usd(pid);
        let cost = priced.unwrap_or(0.0);
        let usage = fin.total_usage();
        turn_cost += cost;
        turn_usage.add(&usage);
        tracing::info!(
            provider = pid.as_str(),
            model = %fin.model,
            iteration,
            stop_reason = fin.stop_reason.as_deref().unwrap_or(""),
            input_tokens = usage.input_tokens,
            output_tokens = usage.output_tokens,
            cache_read_input_tokens = usage.cache_read_input_tokens,
            cache_creation_input_tokens = usage.cache_creation_input_tokens,
            cost_usd = cost,
            priced = priced.is_some(),
            "AI call"
        );
        if let Err(e) = store::record_usage(&pool, Some(&p.conversation_id), pid, &fin.model, &usage, priced).await {
            tracing::warn!(error = %e, "could not record AI usage");
        }
        let _ = hist.touch(&p.conversation_id, &model, cost).await;

        let stop = fin.stop_reason.clone().unwrap_or_default();
        let content = echo_content(&fin.content);
        let has_tool_use = content.iter().any(|b| b["type"] == "tool_use");
        let month_spent = || async { store::month_usage(&pool, p.settings.monthly_cap_usd).await.map(|m| m.spent_usd).unwrap_or(0.0) };
        match stop.as_str() {
            "refusal" => {
                let cat = fin.stop_details.as_ref().and_then(|d| d["category"].as_str()).map(|c| format!(" ({c})")).unwrap_or_default();
                return fail(&st, &p, &tx, "refusal", format!("Claude declined to answer this request{cat}. Try rephrasing it.")).await;
            }
            "max_tokens" if has_tool_use => {
                return fail(&st, &p, &tx, "max_tokens", "The answer was too long and was cut off. Try a narrower question.".into()).await;
            }
            "tool_use" => {
                let assistant = json!({"role": "assistant", "content": content});
                if hist.append(&p.conversation_id, &p.turn_id, "assistant", &assistant["content"], None).await.is_err() {
                    return fail(&st, &p, &tx, "internal", "database error".into()).await;
                }
                let calls: Vec<&Value> = content.iter().filter(|b| b["type"] == "tool_use").collect();
                let reg = &st.ai.registry;
                let results = join_all(calls.iter().map(|b| {
                    let id = b["id"].as_str().unwrap_or_default().to_string();
                    let name = b["name"].as_str().unwrap_or_default().to_string();
                    let input = b["input"].clone();
                    let bad = fin.bad_tool_inputs.contains(&id);
                    let mut c = ctx.clone();
                    c.call_id = Some(id.clone());
                    async move {
                        let out = if bad {
                            Err(ToolError::Invalid("the tool input was not valid JSON".into()))
                        } else {
                            reg.call(&c, &name, input).await
                        };
                        (id, name, out)
                    }
                }))
                .await;
                let mut blocks = Vec::new();
                for (id, name, out) in results {
                    let label = st.ai.registry.label(&name).to_string();
                    match out {
                        Ok(ToolOutput { value, proposal }) => {
                            send(&tx, ChatEvent::Tool { id: id.clone(), name, label, status: "ok" });
                            if let Some(pv) = proposal {
                                send(&tx, ChatEvent::Proposal { proposal: Box::new(pv) });
                            }
                            blocks.push(json!({"type": "tool_result", "tool_use_id": id, "content": value.to_string()}));
                        }
                        Err(e) => {
                            send(&tx, ChatEvent::Tool { id: id.clone(), name, label, status: "error" });
                            blocks.push(json!({"type": "tool_result", "tool_use_id": id, "content": e.message(), "is_error": true}));
                        }
                    }
                }
                // All results of this assistant turn in ONE user message.
                let results_msg = json!({"role": "user", "content": blocks});
                if hist.append(&p.conversation_id, &p.turn_id, "user", &results_msg["content"], None).await.is_err() {
                    return fail(&st, &p, &tx, "internal", "database error".into()).await;
                }
                messages.push(assistant);
                messages.push(results_msg);
                if iteration + 1 == MAX_ITERATIONS {
                    send(&tx, ChatEvent::Notice { code: "iteration_limit", message: format!("Stopped after {MAX_ITERATIONS} steps.") });
                    let spent = month_spent().await;
                    send(&tx, ChatEvent::Done { stop_reason: "iteration_limit", cost_usd: round4(turn_cost), month_spent_usd: spent, usage: turn_usage });
                    return;
                }
            }
            _ => {
                // end_turn, stop_sequence, pause_turn, max_tokens without a pending tool call
                if hist.append(&p.conversation_id, &p.turn_id, "assistant", &Value::Array(content), None).await.is_err() {
                    return fail(&st, &p, &tx, "internal", "database error".into()).await;
                }
                let reason = if stop == "max_tokens" {
                    send(&tx, ChatEvent::Notice { code: "max_tokens", message: "The answer reached the length limit and may be cut off.".into() });
                    "max_tokens"
                } else {
                    "end_turn"
                };
                let spent = month_spent().await;
                send(&tx, ChatEvent::Done { stop_reason: reason, cost_usd: round4(turn_cost), month_spent_usd: spent, usage: turn_usage });
                return;
            }
        }
    }
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

// ------------------------------------------------------------ history view

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct ToolActivity {
    pub id: String,
    pub name: String,
    pub label: String,
    pub ok: Option<bool>,
}

/// `AiMessage` in docs/API.md: one bubble per user message and one per answer.
#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct MessageView {
    pub id: String,
    pub role: &'static str,
    pub text: String,
    pub tools: Vec<ToolActivity>,
    pub proposals: Vec<ProposalView>,
    pub created_at: crate::time::Ts,
    pub stop_reason: Option<&'static str>,
}

/// Groups stored API messages into chat bubbles.
pub fn view_messages(st: &AppState, msgs: &[store::StoredMessage], proposals: &[store::ProposalRow]) -> Vec<MessageView> {
    let mut out: Vec<MessageView> = Vec::new();
    for m in msgs {
        if m.role == "user" {
            if let Some(text) = m.display.as_ref().and_then(|d| d["text"].as_str()) {
                out.push(MessageView {
                    id: format!("{}:user", m.turn_id),
                    role: "user",
                    text: text.into(),
                    tools: vec![],
                    proposals: vec![],
                    created_at: crate::time::Ts(m.created_at),
                    stop_reason: None,
                });
                continue;
            }
            // tool results: mark the matching tool chips
            if let (Some(last), Some(blocks)) = (out.last_mut(), m.content.as_array()) {
                for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
                    if let Some(t) = last.tools.iter_mut().find(|t| b["tool_use_id"] == t.id.as_str()) {
                        t.ok = Some(b["is_error"] != true);
                    }
                }
            }
            continue;
        }
        let needs_new = out.last().is_none_or(|l| l.role != "assistant" || !l.id.starts_with(&m.turn_id));
        if needs_new {
            out.push(MessageView {
                id: format!("{}:assistant", m.turn_id),
                role: "assistant",
                text: String::new(),
                tools: vec![],
                proposals: vec![],
                created_at: crate::time::Ts(m.created_at),
                stop_reason: Some("end_turn"),
            });
        }
        let last = out.last_mut().expect("pushed");
        for b in m.content.as_array().into_iter().flatten() {
            match b["type"].as_str() {
                Some("text") => {
                    if !last.text.is_empty() && !last.text.ends_with('\n') {
                        last.text.push_str("\n\n");
                    }
                    last.text.push_str(b["text"].as_str().unwrap_or_default());
                }
                Some("tool_use") => {
                    let id = b["id"].as_str().unwrap_or_default().to_string();
                    let name = b["name"].as_str().unwrap_or_default().to_string();
                    for pr in proposals.iter().filter(|p| p.tool_use_id.as_deref() == Some(id.as_str())) {
                        last.proposals.push(pr.view());
                    }
                    last.tools.push(ToolActivity { label: st.ai.registry.label(&name).into(), id, name, ok: None });
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn echo_drops_declined_attempt_blocks() {
        let content = vec![
            json!({"type": "thinking", "thinking": "", "signature": "a"}),
            json!({"type": "text", "text": "partial"}),
            json!({"type": "tool_use", "id": "t0", "name": "x", "input": {}}),
            json!({"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-4-8"}}),
            json!({"type": "thinking", "thinking": "", "signature": "b"}),
            json!({"type": "tool_use", "id": "t1", "name": "y", "input": {}}),
        ];
        let e = echo_content(&content);
        let types: Vec<&str> = e.iter().map(|b| b["type"].as_str().unwrap()).collect();
        assert_eq!(types, ["text", "fallback", "thinking", "tool_use"]);
        assert_eq!(e[3]["id"], "t1");
        let plain = vec![json!({"type": "thinking", "thinking": ""}), json!({"type": "text", "text": "x"})];
        assert_eq!(echo_content(&plain), plain);
    }

    #[test]
    fn system_prompt_is_static() {
        assert!(!SYSTEM_PROMPT.contains("{"));
        assert!(SYSTEM_PROMPT.contains("Never say it was applied"));
    }
}
