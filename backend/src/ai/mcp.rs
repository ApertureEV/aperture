//! MCP server at `/mcp` (official Rust SDK `rmcp`, Streamable HTTP, stateless).
//!
//! It exposes the same [`super::tools::Registry`] as Ion; proposal
//! tools only create proposals that the user applies in the UI. Inbound only:
//! the MCP server makes no outbound calls.
//!
//! Access: off unless enabled in Settings; the normal auth layer applies
//! first (except `password`/`none` modes, where an MCP client has no session
//! cookie), then a per-client bearer token (`apmcp_<id>_<secret>`, argon2
//! hash stored, verified results cached for a few minutes).

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool as McpTool, ToolAnnotations,
    },
    service::RequestContext,
    transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager},
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    privacy::Privacy,
    settings::AiSettings,
    store,
    tools::{Origin, ToolCtx, ToolKind},
};
use crate::{auth, config::AuthMode, error::AppError, settings::AppSettings, state::AppState};

pub const TOKEN_PREFIX: &str = "apmcp_";

/// The authenticated MCP client, put into request extensions by [`guard`].
#[derive(Clone, Debug)]
pub struct McpCaller {
    pub id: String,
    pub name: String,
}

// ------------------------------------------------------------ tokens

/// A new token and its argon2 hash: `apmcp_<8 hex id>_<43 char secret>`.
pub fn new_token() -> (String, String) {
    let id = super::random_hex(4);
    // random_id("", n) is "_<base64url>"
    let secret = super::random_id("", 32);
    (id.clone(), format!("{TOKEN_PREFIX}{id}{secret}"))
}

pub fn hash_token(token: &str) -> String {
    use argon2::{Argon2, PasswordHasher};
    Argon2::default().hash_password(token.as_bytes()).map(|h| h.to_string()).unwrap_or_default()
}

fn verify_hash(hash: &str, token: &str) -> bool {
    crate::auth::verify_password(hash, token)
}

/// `(client id)` parsed from a token's shape, or `None`.
pub fn token_id(token: &str) -> Option<&str> {
    let rest = token.strip_prefix(TOKEN_PREFIX)?;
    let (id, secret) = rest.split_once('_')?;
    (id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit()) && secret.len() >= 32).then_some(id)
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Verifies a bearer token. Returns the caller, or `None` (unknown, revoked or wrong).
pub async fn verify(st: &AppState, token: &str) -> Result<Option<McpCaller>, AppError> {
    let Some(id) = token_id(token) else { return Ok(None) };
    let d = digest(token);
    let pool = st.app_pool()?;
    if let Some((cid, name)) = st.ai.cached_token(&d) {
        // Revocation must win over the cache: a cheap indexed lookup.
        if store::active_client(pool, &cid).await?.is_some() {
            return Ok(Some(McpCaller { id: cid, name }));
        }
        st.ai.forget_client(&cid);
        return Ok(None);
    }
    let Some((name, hash)) = store::active_client(pool, id).await? else { return Ok(None) };
    let t = token.to_string();
    let ok = tokio::task::spawn_blocking(move || verify_hash(&hash, &t)).await.unwrap_or(false);
    if !ok {
        return Ok(None);
    }
    st.ai.cache_token(d, id.to_string(), name.clone());
    Ok(Some(McpCaller { id: id.to_string(), name }))
}

fn unauthorized(msg: &str) -> Response {
    let mut r = AppError::unauthorized(msg).into_response();
    r.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer realm=\"aperture-mcp\""));
    r
}

/// Gate in front of the MCP service: enabled? normal auth? valid bearer token?
pub async fn guard(State(st): State<AppState>, mut req: Request, next: Next) -> Response {
    if !AiSettings::load(&st.kv).await.mcp_enabled {
        return AppError::new(StatusCode::NOT_FOUND, "mcp_disabled", "the MCP server is turned off in Settings").into_response();
    }
    let Some(pool) = st.app_db.as_ref() else { return AppError::db_unavailable().into_response() };
    if !st.ai.ensure_schema(pool, st.cfg.no_migrate).await {
        return AppError::new(StatusCode::SERVICE_UNAVAILABLE, "ai_storage_unavailable", "AI tables are not available").into_response();
    }
    // The existing auth layer (Tailscale identity, Cloudflare Access, SSO proxy) still applies.
    if !matches!(st.cfg.auth, AuthMode::Password | AuthMode::None)
        && let Err(e) = auth::identify(&st, req.headers(), auth::peer_ip(req.extensions())).await
    {
        return e.into_response();
    }
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
        .map(str::to_string);
    let Some(token) = token else { return unauthorized("missing bearer token") };
    let caller = match verify(&st, &token).await {
        Ok(Some(c)) => c,
        Ok(None) => return unauthorized("invalid or revoked MCP token"),
        Err(e) => return e.into_response(),
    };
    let pool = pool.clone();
    let id = caller.id.clone();
    tokio::spawn(async move {
        let _ = store::touch_client(&pool, &id).await;
    });
    req.extensions_mut().insert(caller);
    next.run(req).await
}

// ------------------------------------------------------------ server

#[derive(Clone)]
pub struct McpServer {
    st: AppState,
}

const INSTRUCTIONS: &str = "Aperture: a self-hosted TeslaMate dashboard. Read tools return the owner's driving, charging \
and cost data (metric units). Tools named propose_* and accept_dcfc_suggestion NEVER change anything: they create a \
proposal that the owner must review and apply in the Aperture web UI. Always tell the user a change is proposed and \
waiting for their approval, never that it was applied.";

fn to_mcp_tool(t: &Arc<dyn super::tools::Tool>) -> McpTool {
    let schema = match t.input_schema() {
        Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    let ro = t.kind() == ToolKind::Read;
    let mut tool = McpTool::new(t.name(), t.description(), Arc::new(schema));
    tool.title = Some(t.label().to_string());
    tool.annotations = Some(ToolAnnotations::from_raw(Some(t.label().to_string()), Some(ro), Some(false), Some(ro), Some(false)));
    tool
}

impl McpServer {
    pub fn tools(&self) -> Vec<McpTool> {
        self.st.ai.registry.iter().map(to_mcp_tool).collect()
    }
}

impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("aperture", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }

    fn get_tool(&self, name: &str) -> Option<McpTool> {
        self.st.ai.registry.get(name).map(to_mcp_tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let caller = context
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|p| p.extensions.get::<McpCaller>().cloned())
            .ok_or_else(|| ErrorData::internal_error("unauthenticated MCP request", None))?;
        if self.st.ai.registry.get(&request.name).is_none() {
            return Err(ErrorData::invalid_params(format!("unknown tool {}", request.name), None));
        }
        let settings = AiSettings::load(&self.st.kv).await;
        let ctx = ToolCtx {
            st: self.st.clone(),
            privacy: Privacy { precise: settings.share_precise_locations },
            default_car: None,
            origin: Origin::Mcp { client_name: format!("MCP: {}", caller.name) },
            call_id: None,
            currency: AppSettings::load(&self.st.kv).await.currency,
        };
        let input = Value::Object(request.arguments.unwrap_or_default());
        tracing::info!(client = %caller.name, tool = %request.name, "MCP tool call");
        Ok(match self.st.ai.registry.call(&ctx, &request.name, input).await {
            Ok(out) => {
                let mut r = CallToolResult::success(vec![ContentBlock::text(out.value.to_string())]);
                r.structured_content = Some(out.value);
                r.into()
            }
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e.message())]).into(),
        })
    }
}

/// `/mcp`, already bound to the state (merge after `with_state`).
pub fn router(st: AppState) -> Router {
    let st2 = st.clone();
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        // Host checks are for unauthenticated local servers; this one sits behind
        // the auth layer + bearer tokens, and is reached by its tailnet/SSO name.
        .disable_allowed_hosts()
        // MCP clients send no Origin; any browser Origin is rejected.
        .enforce_origin_validation();
    let service: StreamableHttpService<McpServer, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(McpServer { st: st2.clone() }), Arc::new(LocalSessionManager::default()), config);
    Router::new().nest_service("/mcp", service).layer(middleware::from_fn_with_state(st, guard))
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn token_shape() {
        let (id, token) = new_token();
        assert_eq!(token_id(&token), Some(id.as_str()));
        assert!(token.starts_with("apmcp_"));
        assert_eq!(token_id("apmcp_zzzzzzzz_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), None);
        assert_eq!(token_id("Bearer x"), None);
        let h = hash_token(&token);
        assert!(h.starts_with("$argon2"));
        assert!(verify_hash(&h, &token));
        assert!(!verify_hash(&h, "apmcp_00000000_wrong"));
    }
}
