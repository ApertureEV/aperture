//! Ion: Aperture's in-app assistant, on the AI provider the user selects
//! (Anthropic by default, OpenAI, Google Gemini, or a local OpenAI-compatible
//! server), plus an MCP server that exposes the same tools (PLAN.md §5e, docs/API.md).
//!
//! * Egress: only the Rust backend talks to the selected provider, through the
//!   egress guard (`egress::external` with the provider's fixed host, or
//!   `egress::internal` for Local), and only while Ion is enabled.
//! * Safety: write tools only create proposals; the user applies them.
//! * Privacy: tool results pass through [`privacy::Privacy`].

pub mod agent;
pub mod history;
pub mod mcp;
pub mod privacy;
pub mod proposals;
pub mod providers;
pub mod settings;
pub mod store;
pub mod tools;

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};

use tokio::sync::OnceCell;

use crate::{
    config::Config,
    dcfc::KeySource,
    secrets_file::{Secret, SecretsFile},
};
use providers::{Provider, ProviderId};

/// How long a verified MCP token is trusted without re-running argon2.
pub const TOKEN_CACHE_TTL: Duration = Duration::from_secs(300);

pub struct Ai {
    pub anthropic: providers::anthropic::Client,
    pub openai: providers::openai::Client,
    pub gemini: providers::gemini::Client,
    pub registry: tools::Registry,
    schema: OnceCell<bool>,
    /// sha256(token) → (client id, client name, verified at)
    token_cache: Mutex<HashMap<[u8; 32], (String, String, Instant)>>,
    /// Conversations kept in memory when there is no master key (nothing persisted).
    pub memory: history::MemHistory,
}

impl std::fmt::Debug for Ai {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai").finish_non_exhaustive()
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self::new(tools::RegistryOptions::default())
    }
}

impl Ai {
    pub fn new(opts: tools::RegistryOptions) -> Self {
        Self {
            anthropic: Default::default(),
            openai: Default::default(),
            gemini: Default::default(),
            registry: tools::Registry::build(opts),
            schema: OnceCell::new(),
            token_cache: Mutex::new(HashMap::new()),
            memory: history::MemHistory::default(),
        }
    }
}

impl Ai {
    /// Test hook (debug builds only, like `egress::testing`): points the cloud
    /// providers at local mock servers. Production always uses the fixed hosts.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn with_test_base_urls(opts: tools::RegistryOptions, anthropic: &str, openai: &str, gemini: &str) -> Self {
        let mut a = Self::new(opts);
        a.anthropic.base = anthropic.trim_end_matches('/').into();
        a.openai.base = openai.trim_end_matches('/').into();
        a.gemini.base = gemini.trim_end_matches('/').into();
        a
    }

    /// The provider implementation for `settings` (Local is bound to its URL).
    pub fn provider<'a>(&'a self, settings: &settings::AiSettings) -> Box<dyn Provider + 'a> {
        struct Ref<'a, P: Provider>(&'a P);
        impl<P: Provider> Provider for Ref<'_, P> {
            fn id(&self) -> ProviderId {
                self.0.id()
            }
            fn send<'b>(
                &'b self,
                key: Option<&'b Secret>,
                req: &'b providers::ChatRequest<'b>,
                on_delta: providers::DeltaFn<'b>,
            ) -> futures_util::future::BoxFuture<'b, Result<providers::Final, providers::ApiError>> {
                self.0.send(key, req, on_delta)
            }
        }
        match settings.provider {
            ProviderId::Anthropic => Box::new(Ref(&self.anthropic)),
            ProviderId::OpenAi => Box::new(Ref(&self.openai)),
            ProviderId::Gemini => Box::new(Ref(&self.gemini)),
            ProviderId::Local => Box::new(providers::local::Local { url: settings.local_url.clone().unwrap_or_default() }),
        }
    }

    /// Creates the AI tables once (unless `no_migrate`). Returns whether they are usable.
    pub async fn ensure_schema(&self, app: &crate::appdb::AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.ai_proposals LIMIT 1").execute(pool).await.is_ok();
                }
                match store::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create AI tables; Ion is unavailable");
                        false
                    }
                }
            })
            .await
    }

    pub fn cached_token(&self, digest: &[u8; 32]) -> Option<(String, String)> {
        let g = self.token_cache.lock().ok()?;
        g.get(digest).filter(|(_, _, at)| at.elapsed() < TOKEN_CACHE_TTL).map(|(id, name, _)| (id.clone(), name.clone()))
    }

    pub fn cache_token(&self, digest: [u8; 32], id: String, name: String) {
        if let Ok(mut g) = self.token_cache.lock() {
            g.retain(|_, (_, _, at)| at.elapsed() < TOKEN_CACHE_TTL);
            g.insert(digest, (id, name, Instant::now()));
        }
    }

    /// Drops cached verifications for a revoked client.
    pub fn forget_client(&self, id: &str) {
        if let Ok(mut g) = self.token_cache.lock() {
            g.retain(|_, (cid, _, _)| cid != id);
        }
    }
}

/// A provider's effective API key: real process env (or `_FILE`) first, then `secrets.age`.
pub fn resolve_key(cfg: &Config, secrets: &SecretsFile, p: ProviderId) -> Option<(Secret, KeySource)> {
    if let Some(k) = cfg.ai_keys.get(p.key_var()) {
        return Some((k.clone(), KeySource::of(cfg, p.key_var())));
    }
    secrets.get(p.key_var()).map(|k| (k, KeySource::Settings))
}

/// Tells the egress guard which AI provider is active (None while Ion is off).
/// Called at startup and whenever Ion settings change.
pub fn sync_egress(s: &settings::AiSettings) {
    crate::egress::select_ai_provider(s.active_provider().map(ProviderId::egress));
}

/// `prefix_` + `n` random bytes, base64url.
pub fn random_id(prefix: &str, n: usize) -> String {
    let mut b = vec![0u8; n];
    SystemRandom::new().fill(&mut b).expect("system RNG");
    format!("{prefix}_{}", URL_SAFE_NO_PAD.encode(b))
}

pub fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    SystemRandom::new().fill(&mut b).expect("system RNG");
    b.iter().map(|x| format!("{x:02x}")).collect()
}
