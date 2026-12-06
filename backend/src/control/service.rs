//! The one place a command is executed. HTTP handlers and (later) the AI agent's
//! "Apply" both go through [`CarControl::execute`].

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde::Serialize;


use super::{
    client::{TeslaMateApi, UpstreamError},
    command::{CarCommand, CommandName, TeslaMateApiConfig},
    store::{CommandLogEntry, CommandLogStore},
};

/// Proof that a person confirmed this exact command. Only construct it after
/// the user explicitly confirmed (`confirm: true` from the UI's confirmation
/// sheet, or the user pressing "Apply" on an AI proposal). An AI agent must
/// never construct one on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedBy {
    /// The authenticated user (`None` in `APERTURE_AUTH=none`).
    pub user: Option<String>,
    /// Where the confirmation came from: `"ui"`, later `"agent"` (an applied proposal).
    pub via: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct CommandResult {
    /// Audit log id.
    pub id: i64,
    pub car_id: i64,
    pub command: &'static str,
    pub ok: bool,
    pub reason: Option<String>,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommandError {
    NotAllowed(CommandName),
    RateLimited { retry_after: Duration },
    /// The audit row could not be written, so nothing was sent.
    AuditUnavailable,
    Upstream(UpstreamError),
    /// Vehicle controls are blocked at run time (Ultra Secure Mode or the Vehicle Controls
    /// switch). Nothing was logged or sent.
    Blocked(super::RuntimeBlock),
}

pub struct CarControl {
    cfg: TeslaMateApiConfig,
    api: TeslaMateApi,
    last: Mutex<HashMap<i64, Instant>>,
    pub log: CommandLogStore,
}

impl std::fmt::Debug for CarControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CarControl").field("cfg", &self.cfg).finish_non_exhaustive()
    }
}

impl CarControl {
    /// The only place a TeslaMateApi client is built (an `egress::internal` client).
    pub fn new(cfg: TeslaMateApiConfig, pool: Option<crate::appdb::AppDb>, no_migrate: bool) -> Result<Self, crate::egress::EgressError> {
        Ok(Self {
            api: TeslaMateApi::new(&cfg)?,
            cfg,
            last: Mutex::new(HashMap::new()),
            log: CommandLogStore::new(pool, no_migrate),
        })
    }

    pub fn allows(&self, c: CommandName) -> bool {
        self.cfg.allows(c)
    }

    pub fn commands(&self) -> &[CommandName] {
        &self.cfg.commands
    }

    /// Reserves the per-car slot (at most one command per `min_interval`).
    fn take_slot(&self, car_id: i64) -> Result<(), CommandError> {
        let mut last = self.last.lock().map_err(|_| CommandError::AuditUnavailable)?;
        let now = Instant::now();
        if let Some(prev) = last.get(&car_id) {
            let since = now.duration_since(*prev);
            if since < self.cfg.min_interval {
                return Err(CommandError::RateLimited { retry_after: self.cfg.min_interval - since });
            }
        }
        last.insert(car_id, now);
        Ok(())
    }

    /// Sends one confirmed command: run-time gate → allowlist → rate limit → audit (`pending`)
    /// → TeslaMateApi → audit (result).
    pub async fn execute(&self, car_id: i64, cmd: CarCommand, confirmed_by: ConfirmedBy) -> Result<CommandResult, CommandError> {
        // Run-time gate first: while blocked nothing is logged, rate-limited or sent.
        super::check_runtime().map_err(CommandError::Blocked)?;
        let name = cmd.name();
        if !self.allows(name) {
            return Err(CommandError::NotAllowed(name));
        }
        self.take_slot(car_id)?;
        let params = cmd.params();
        let id = self
            .log
            .begin(car_id, confirmed_by.user.as_deref(), confirmed_by.via, name.as_str(), &params)
            .await
            .map_err(|_| CommandError::AuditUnavailable)?;
        tracing::info!(id, car_id, command = name.as_str(), user = ?confirmed_by.user, via = confirmed_by.via, "sending car command");
        let started = Instant::now();
        let res = self.api.send(car_id, &cmd).await;
        let ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
        match res {
            Ok(reply) => {
                let result = if reply.ok { "ok" } else { "failed" };
                self.log.finish(id, result, reply.reason.as_deref(), ms).await;
                tracing::info!(id, car_id, command = name.as_str(), result, reason = ?reply.reason, "car command done");
                Ok(CommandResult { id, car_id, command: name.as_str(), ok: reply.ok, reason: reply.reason, at: Utc::now() })
            }
            Err(e) => {
                self.log.finish(id, "error", Some(e.code()), ms).await;
                tracing::warn!(id, car_id, command = name.as_str(), error = %e, "car command not delivered");
                Err(CommandError::Upstream(e))
            }
        }
    }

    pub async fn history(&self, car_id: Option<i64>, limit: i64) -> Result<Vec<CommandLogEntry>, sqlx::Error> {
        self.log.list(car_id, limit).await
    }
}
