//! `/api/v1/ai/*`: Ion settings, chat (SSE), conversations, proposals
//! (apply / dismiss / undo), audit log and MCP clients.
//! Provider API keys are write-only: no response ever contains them.

use std::{convert::Infallible, time::Duration};

use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use serde::{Deserialize, Serialize};
use tokio_stream::{StreamExt, wrappers::UnboundedReceiverStream};

use super::{ApiJson, ApiQuery, Key, rules};
use crate::{
    ai::{
        self, agent, mcp, proposals,
        providers::{self, ModelInfo, ProviderId},
        settings::{AiSettings, AiSettingsPatch},
        store,
    },
    auth::AuthUser,
    dcfc::KeySource,
    egress::{self, AiProvider, Purpose},
    error::{ApiResult, AppError},
    secrets_file::SecretsError,
    state::AppState,
};

// ------------------------------------------------------------ settings

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiKeyView)]
pub struct KeyView {
    configured: bool,
    source: Option<KeySource>,
    last4: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiProviderView)]
pub struct ProviderView {
    id: ProviderId,
    label: &'static str,
    /// Fixed host (cloud providers); `null` for Local.
    host: Option<&'static str>,
    key_required: bool,
    key: KeyView,
    /// The model Ion uses with this provider.
    model: String,
    /// Curated models with prices (empty for Local).
    models: &'static [ModelInfo],
    /// Whether `model`'s price is known (else the spend cap cannot count it).
    priced: bool,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiSettings)]
pub struct AiView {
    enabled: bool,
    provider: ProviderId,
    model: String,
    local_url: Option<String>,
    effort: ai::settings::Effort,
    monthly_cap_usd: f64,
    share_precise_locations: bool,
    mcp_enabled: bool,
    providers: Vec<ProviderView>,
    /// Keys can be saved from Settings (state dir writable).
    keys_writable: bool,
    state_dir: String,
    usage: store::MonthUsage,
}

async fn view(st: &AppState) -> ApiResult<AiView> {
    let s = AiSettings::load(&st.kv).await;
    let secrets = st.secrets.clone();
    let writable = tokio::task::spawn_blocking(move || secrets.is_writable()).await.unwrap_or(false);
    let usage = match &st.app_db {
        Some(pool) if st.ai.ensure_schema(pool, st.cfg.no_migrate).await => {
            store::month_usage(pool, s.monthly_cap_usd).await.unwrap_or_default()
        }
        _ => store::MonthUsage { month: store::month_of(chrono::Utc::now()), cap_usd: s.monthly_cap_usd, remaining_usd: s.monthly_cap_usd, ..Default::default() },
    };
    let providers = ProviderId::ALL
        .iter()
        .map(|&p| {
            let key = ai::resolve_key(&st.cfg, &st.secrets, p);
            let model = s.model_for(p);
            ProviderView {
                id: p,
                label: p.label(),
                host: p.egress().host(),
                key_required: p.key_required(),
                key: KeyView { configured: key.is_some(), source: key.as_ref().map(|k| k.1), last4: None },
                priced: providers::price_of(p, &model).is_some(),
                model,
                models: providers::curated(p),
            }
        })
        .collect();
    Ok(AiView {
        enabled: s.enabled,
        provider: s.provider,
        model: s.model(),
        local_url: s.local_url.clone(),
        effort: s.effort,
        monthly_cap_usd: s.monthly_cap_usd,
        share_precise_locations: s.share_precise_locations,
        mcp_enabled: s.mcp_enabled,
        providers,
        keys_writable: writable,
        state_dir: st.cfg.state_dir.display().to_string(),
        usage,
    })
}

/// Ion settings, providers and this month's usage. Keys are never returned.
#[utoipa::path(get, path = "/api/v1/ai/settings", tag = "ai", responses((status = 200, description = "Ion settings", body = AiView)))]
pub async fn get_settings(State(st): State<AppState>) -> ApiResult<Json<AiView>> {
    Ok(Json(view(&st).await?))
}

/// Change Ion settings; save or clear a provider key (write-only).
#[utoipa::path(
    put,
    path = "/api/v1/ai/settings",
    tag = "ai",
    request_body = AiSettingsPatch,
    responses((status = 200, description = "Ion settings", body = AiView), (status = 409, description = "`env_only`, `key_set_via_env` or `state_not_writable`", body = crate::error::ErrorBody))
)]
pub async fn put_settings(State(st): State<AppState>, ApiJson(p): ApiJson<AiSettingsPatch>) -> ApiResult<Json<AiView>> {
    AiSettings::validate(&p).map_err(AppError::bad_request)?;
    let clear = p.clear_key == Some(true);
    let mut s = AiSettings::load(&st.kv).await;
    let key_provider = p.provider.unwrap_or(s.provider);
    if let Some(u) = p.local_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        // The local model server must be on the internal network (egress policy).
        egress::validate_internal_url(Purpose::AiProvider(AiProvider::Local), u).await?;
    }
    if p.api_key.is_some() || clear {
        let var = key_provider.key_var();
        crate::secrets_file::ensure_ui_secrets(&st.cfg, var)?;
        if st.cfg.ai_keys.contains_key(var) {
            return Err(AppError::new(StatusCode::CONFLICT, "key_set_via_env", format!("The API key is set via the {var} environment variable")));
        }
        let value = p.api_key.as_deref().map(str::trim).map(str::to_string);
        let secrets = st.secrets.clone();
        let res = tokio::task::spawn_blocking(move || secrets.set(var, value.as_deref()))
            .await
            .map_err(|_| AppError::internal("internal error"))?;
        match res {
            Ok(()) => {}
            Err(SecretsError::NotWritable) => {
                return Err(AppError::new(
                    StatusCode::CONFLICT,
                    "state_not_writable",
                    format!("Mount a volume at {} to save keys from Settings, or set {var}", st.cfg.state_dir.display()),
                ));
            }
            Err(SecretsError::Invalid(m)) => return Err(AppError::bad_request(m)),
            Err(e) => return Err(crate::secrets_file::encryption_error(&e).unwrap_or_else(|| AppError::internal("internal error"))),
        }
        tracing::info!(provider = key_provider.as_str(), action = if clear { "cleared" } else { "saved" }, "AI provider key updated in secrets.age");
    }
    s.apply(&p);
    s.save(&st.kv).await;
    ai::sync_egress(&s);
    Ok(Json(view(&st).await?))
}

// ------------------------------------------------------------ chat

async fn ready(st: &AppState) -> ApiResult<&crate::appdb::AppDb> {
    let pool = st.app_pool()?;
    if !st.ai.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "ai_storage_unavailable", "AI tables are not available"));
    }
    Ok(pool)
}

/// Ask Ion. Answers as `text/event-stream` (events `start`, `delta`, `tool`, `proposal`,
/// `done`, `error`; see docs/API.md "Ion").
#[utoipa::path(
    post,
    path = "/api/v1/ai/chat",
    tag = "ai",
    request_body = agent::ChatInput,
    responses((status = 200, description = "Server-sent events", content_type = "text/event-stream", body = String))
)]
pub async fn chat(State(st): State<AppState>, ApiJson(input): ApiJson<agent::ChatInput>) -> ApiResult<Response> {
    let prepared = agent::prepare(&st, input).await?;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    // The loop keeps running (and storing) even if the browser goes away.
    tokio::spawn(agent::run(st.clone(), prepared, tx));
    let stream = UnboundedReceiverStream::new(rx).map(|e| {
        let data = serde_json::to_string(&e).unwrap_or_else(|_| "{}".into());
        Ok::<_, Infallible>(Event::default().event(e.name()).data(data))
    });
    let mut resp = Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok(resp)
}

// ------------------------------------------------------------ conversations

/// Recent Ion conversations.
#[utoipa::path(get, path = "/api/v1/ai/conversations", tag = "ai", responses((status = 200, description = "Conversations", body = Vec<store::Conversation>)))]
pub async fn list_conversations(State(st): State<AppState>) -> ApiResult<Json<Vec<store::Conversation>>> {
    let pool = ready(&st).await?;
    Ok(Json(crate::ai::history::History::of(&st, pool).list(50).await?))
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiConversationDetail)]
pub struct ConversationDetail {
    conversation: store::Conversation,
    messages: Vec<agent::MessageView>,
}

/// One conversation with its messages.
#[utoipa::path(
    get,
    path = "/api/v1/ai/conversations/{id}",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "Conversation id")),
    responses((status = 200, description = "The conversation", body = ConversationDetail), (status = 404, description = "No such conversation", body = crate::error::ErrorBody))
)]
pub async fn get_conversation(State(st): State<AppState>, Key(id): Key) -> ApiResult<Json<ConversationDetail>> {
    let pool = ready(&st).await?;
    let hist = crate::ai::history::History::of(&st, pool);
    let conversation = hist.get(&id).await?.ok_or_else(|| AppError::not_found("no such conversation"))?;
    let msgs = hist.messages(&id).await?;
    let props = store::list_proposals(pool, None, Some(&id), 500).await?;
    Ok(Json(ConversationDetail { messages: agent::view_messages(&st, &msgs, &props), conversation }))
}

/// Delete a conversation.
#[utoipa::path(
    delete,
    path = "/api/v1/ai/conversations/{id}",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "Conversation id")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "No such conversation", body = crate::error::ErrorBody))
)]
pub async fn delete_conversation(State(st): State<AppState>, Key(id): Key) -> ApiResult<StatusCode> {
    let pool = ready(&st).await?;
    if crate::ai::history::History::of(&st, pool).delete(&id).await? { Ok(StatusCode::NO_CONTENT) } else { Err(AppError::not_found("no such conversation")) }
}

// ------------------------------------------------------------ proposals

/// `all` | `pending` | `applied` | `dismissed` | `undone` | `expired`
#[derive(Deserialize, Clone, Copy, Debug, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProposalStatusFilter {
    All,
    Pending,
    Applied,
    Dismissed,
    Undone,
    Expired,
}

#[derive(Deserialize, Default, utoipa::IntoParams, garde::Validate)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ProposalQuery {
    /// Default `all`.
    #[garde(skip)]
    #[param(inline)]
    status: Option<ProposalStatusFilter>,
    #[garde(custom(rules::key))]
    #[param(pattern = "^[A-Za-z0-9_-]{1,64}$")]
    conversation_id: Option<String>,
}

/// Change proposals (newest first).
#[utoipa::path(get, path = "/api/v1/ai/proposals", tag = "ai", params(ProposalQuery), responses((status = 200, description = "Proposals", body = Vec<store::ProposalView>)))]
pub async fn list_proposals(State(st): State<AppState>, ApiQuery(q): ApiQuery<ProposalQuery>) -> ApiResult<Json<Vec<store::ProposalView>>> {
    let pool = ready(&st).await?;
    store::expire_proposals(pool).await?;
    let status = match q.status.unwrap_or(ProposalStatusFilter::All) {
        ProposalStatusFilter::All => None,
        ProposalStatusFilter::Pending => Some("pending"),
        ProposalStatusFilter::Applied => Some("applied"),
        ProposalStatusFilter::Dismissed => Some("dismissed"),
        ProposalStatusFilter::Undone => Some("undone"),
        ProposalStatusFilter::Expired => Some("expired"),
    };
    let conversation_id = q.conversation_id.as_deref().filter(|s| !s.is_empty());
    let rows = store::list_proposals(pool, status, conversation_id, 100).await?;
    Ok(Json(rows.iter().map(|r| r.view()).collect()))
}

fn actor(u: &Option<Extension<AuthUser>>) -> Option<String> {
    Some(u.as_ref().and_then(|e| e.0.0.clone()).unwrap_or_else(|| "user".into()))
}

/// Apply a proposal.
#[utoipa::path(
    post,
    path = "/api/v1/ai/proposals/{id}/apply",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "Proposal id")),
    responses(
        (status = 200, description = "The proposal", body = store::ProposalView),
        (status = 404, description = "No such proposal", body = crate::error::ErrorBody),
        (status = 409, description = "The proposal is not in a state that allows this", body = crate::error::ErrorBody),
    )
)]
pub async fn apply_proposal(
    State(st): State<AppState>,
    user: Option<Extension<AuthUser>>,
    Key(id): Key,
) -> ApiResult<Json<store::ProposalView>> {
    Ok(Json(proposals::apply(&st, &id, actor(&user).as_deref()).await?))
}

/// Dismiss a proposal.
#[utoipa::path(
    post,
    path = "/api/v1/ai/proposals/{id}/dismiss",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "Proposal id")),
    responses(
        (status = 200, description = "The proposal", body = store::ProposalView),
        (status = 404, description = "No such proposal", body = crate::error::ErrorBody),
        (status = 409, description = "The proposal is not in a state that allows this", body = crate::error::ErrorBody),
    )
)]
pub async fn dismiss_proposal(
    State(st): State<AppState>,
    user: Option<Extension<AuthUser>>,
    Key(id): Key,
) -> ApiResult<Json<store::ProposalView>> {
    Ok(Json(proposals::dismiss(&st, &id, actor(&user).as_deref()).await?))
}

/// Undo a proposal.
#[utoipa::path(
    post,
    path = "/api/v1/ai/proposals/{id}/undo",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "Proposal id")),
    responses(
        (status = 200, description = "The proposal", body = store::ProposalView),
        (status = 404, description = "No such proposal", body = crate::error::ErrorBody),
        (status = 409, description = "The proposal is not in a state that allows this", body = crate::error::ErrorBody),
    )
)]
pub async fn undo_proposal(
    State(st): State<AppState>,
    user: Option<Extension<AuthUser>>,
    Key(id): Key,
) -> ApiResult<Json<store::ProposalView>> {
    Ok(Json(proposals::undo(&st, &id, actor(&user).as_deref()).await?))
}

/// The AI audit log (tool calls, applies, undos), newest first.
#[utoipa::path(get, path = "/api/v1/ai/audit", tag = "ai", responses((status = 200, description = "Audit entries", body = Vec<store::AuditEntry>)))]
pub async fn audit(State(st): State<AppState>) -> ApiResult<Json<Vec<store::AuditEntry>>> {
    let pool = ready(&st).await?;
    Ok(Json(store::list_audit(pool, 200).await?))
}

// ------------------------------------------------------------ MCP clients

/// MCP clients (tokens are never returned after creation).
#[utoipa::path(get, path = "/api/v1/ai/mcp/clients", tag = "ai", responses((status = 200, description = "Clients", body = Vec<store::McpClient>)))]
pub async fn list_clients(State(st): State<AppState>) -> ApiResult<Json<Vec<store::McpClient>>> {
    let pool = ready(&st).await?;
    Ok(Json(store::list_clients(pool).await?))
}

#[derive(Deserialize, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
#[schema(as = McpClientInput)]
pub struct NewClient {
    /// 1..60 characters.
    #[garde(length(chars, min = 1, max = 60), custom(rules::name))]
    #[schema(min_length = 1, max_length = 60)]
    name: String,
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = McpClientCreated)]
pub struct ClientCreated {
    client: store::McpClient,
    /// Shown once; only the argon2 hash is stored.
    token: String,
}

/// Create an MCP client; the token is shown once.
#[utoipa::path(
    post,
    path = "/api/v1/ai/mcp/clients",
    tag = "ai",
    request_body = NewClient,
    responses((status = 201, description = "Created", body = ClientCreated))
)]
pub async fn create_client(State(st): State<AppState>, ApiJson(b): ApiJson<NewClient>) -> ApiResult<(StatusCode, Json<ClientCreated>)> {
    let name = b.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(AppError::bad_request("name must be 1..60 characters"));
    }
    if super::has_angle_brackets(&name) {
        return Err(AppError::bad_request(format!("name {}", super::ANGLE_BRACKETS_MSG)));
    }
    let pool = ready(&st).await?;
    let (id, token) = mcp::new_token();
    let t = token.clone();
    let hash = tokio::task::spawn_blocking(move || mcp::hash_token(&t)).await.map_err(|_| AppError::internal("internal error"))?;
    if hash.is_empty() {
        return Err(AppError::internal("could not hash the token"));
    }
    let client = store::insert_client(pool, &id, &name, &hash, &format!("{}{id}", mcp::TOKEN_PREFIX)).await?;
    tracing::info!(client = %name, "MCP client created");
    Ok((StatusCode::CREATED, Json(ClientCreated { client, token })))
}

/// Revoke an MCP client.
#[utoipa::path(
    delete,
    path = "/api/v1/ai/mcp/clients/{id}",
    tag = "ai",
    params(("id" = String, Path, pattern = "^[A-Za-z0-9_-]{1,64}$", description = "MCP client id")),
    responses((status = 204, description = "Revoked"), (status = 404, description = "No such active client", body = crate::error::ErrorBody))
)]
pub async fn revoke_client(State(st): State<AppState>, Key(id): Key) -> ApiResult<StatusCode> {
    let pool = ready(&st).await?;
    if !store::revoke_client(pool, &id).await? {
        return Err(AppError::not_found("no such active MCP client"));
    }
    st.ai.forget_client(&id);
    tracing::info!(client_id = %id, "MCP client revoked");
    Ok(StatusCode::NO_CONTENT)
}
