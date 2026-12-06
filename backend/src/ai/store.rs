//! Aperture-owned tables for Ion and the MCP server (schema `aperture`).

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, postgres::PgRow};

use crate::time::Ts;

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.ai_conversations (
        id text PRIMARY KEY,
        title text NOT NULL,
        car_id bigint,
        model text NOT NULL,
        spent_usd double precision NOT NULL DEFAULT 0,
        created_at timestamptz NOT NULL DEFAULT now(),
        updated_at timestamptz NOT NULL DEFAULT now())",
    "CREATE TABLE IF NOT EXISTS aperture.ai_messages (
        id bigserial PRIMARY KEY,
        conversation_id text NOT NULL REFERENCES aperture.ai_conversations(id) ON DELETE CASCADE,
        turn_id text NOT NULL,
        role text NOT NULL CHECK (role IN ('user', 'assistant')),
        content jsonb NOT NULL,
        display jsonb,
        created_at timestamptz NOT NULL DEFAULT now())",
    "CREATE INDEX IF NOT EXISTS ai_messages_conv_idx ON aperture.ai_messages (conversation_id, id)",
    "CREATE TABLE IF NOT EXISTS aperture.ai_proposals (
        id text PRIMARY KEY,
        kind text NOT NULL,
        status text NOT NULL CHECK (status IN ('pending', 'applied', 'dismissed', 'undone', 'expired')),
        title text NOT NULL,
        summary text NOT NULL,
        reason text,
        payload jsonb NOT NULL,
        before jsonb,
        after jsonb,
        undo jsonb,
        target_type text NOT NULL,
        target_id bigint,
        source text NOT NULL CHECK (source IN ('chat', 'mcp')),
        source_label text NOT NULL,
        conversation_id text,
        tool_use_id text,
        error text,
        created_at timestamptz NOT NULL DEFAULT now(),
        applied_at timestamptz,
        updated_at timestamptz NOT NULL DEFAULT now())",
    "CREATE INDEX IF NOT EXISTS ai_proposals_status_idx ON aperture.ai_proposals (status, created_at)",
    "CREATE TABLE IF NOT EXISTS aperture.ai_audit (
        id bigserial PRIMARY KEY,
        at timestamptz NOT NULL DEFAULT now(),
        actor text,
        action text NOT NULL,
        proposal_id text,
        kind text,
        summary text,
        detail jsonb)",
    "CREATE TABLE IF NOT EXISTS aperture.ai_usage (
        id bigserial PRIMARY KEY,
        at timestamptz NOT NULL DEFAULT now(),
        month text NOT NULL,
        conversation_id text,
        model text NOT NULL,
        input_tokens bigint NOT NULL,
        output_tokens bigint NOT NULL,
        cache_read_tokens bigint NOT NULL,
        cache_write_tokens bigint NOT NULL,
        cost_usd double precision NOT NULL)",
    "ALTER TABLE aperture.ai_usage ADD COLUMN IF NOT EXISTS provider text NOT NULL DEFAULT 'anthropic'",
    "ALTER TABLE aperture.ai_usage ADD COLUMN IF NOT EXISTS priced boolean NOT NULL DEFAULT true",
    "CREATE INDEX IF NOT EXISTS ai_usage_month_idx ON aperture.ai_usage (month)",
    "CREATE TABLE IF NOT EXISTS aperture.mcp_clients (
        id text PRIMARY KEY,
        name text NOT NULL,
        token_hash text NOT NULL,
        token_prefix text NOT NULL,
        created_at timestamptz NOT NULL DEFAULT now(),
        last_used_at timestamptz,
        revoked_at timestamptz)",
];

pub async fn ensure_schema(pool: &crate::appdb::AppDb) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(pool.pg(), DDL).await?;
    Ok(())
}

pub fn month_of(t: DateTime<Utc>) -> String {
    t.format("%Y-%m").to_string()
}

// ------------------------------------------------------------ conversations

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
#[schema(as = AiConversation)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub car_id: Option<i64>,
    pub model: String,
    pub spent_usd: f64,
    pub created_at: Ts,
    pub updated_at: Ts,
}

fn read_conv(r: &PgRow) -> Result<Conversation, sqlx::Error> {
    Ok(Conversation {
        id: r.try_get("id")?,
        title: r.try_get("title")?,
        car_id: r.try_get("car_id")?,
        model: r.try_get("model")?,
        spent_usd: (r.try_get::<f64, _>("spent_usd")? * 10_000.0).round() / 10_000.0,
        created_at: Ts(r.try_get("created_at")?),
        updated_at: Ts(r.try_get("updated_at")?),
    })
}

const CONV_COLS: &str = "id, title, car_id, model, spent_usd, created_at, updated_at";

pub async fn create_conversation(pool: &crate::appdb::AppDb, id: &str, title: &str, car_id: Option<i64>, model: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO aperture.ai_conversations (id, title, car_id, model) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(title)
        .bind(car_id)
        .bind(model)
        .execute(pool.pg())
        .await?;
    Ok(())
}

pub async fn get_conversation(pool: &crate::appdb::AppDb, id: &str) -> Result<Option<Conversation>, sqlx::Error> {
    sqlx::query(crate::sqlf!("SELECT {CONV_COLS} FROM aperture.ai_conversations WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool.pg())
        .await?
        .as_ref()
        .map(read_conv)
        .transpose()
}

pub async fn list_conversations(pool: &crate::appdb::AppDb, limit: i64) -> Result<Vec<Conversation>, sqlx::Error> {
    sqlx::query(crate::sqlf!("SELECT {CONV_COLS} FROM aperture.ai_conversations ORDER BY updated_at DESC LIMIT $1"))
        .bind(limit)
        .fetch_all(pool.pg())
        .await?
        .iter()
        .map(read_conv)
        .collect()
}

pub async fn delete_conversation(pool: &crate::appdb::AppDb, id: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM aperture.ai_conversations WHERE id = $1").bind(id).execute(pool.pg()).await?.rows_affected() == 1)
}

pub async fn touch_conversation(pool: &crate::appdb::AppDb, id: &str, model: &str, add_usd: f64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE aperture.ai_conversations SET updated_at = now(), model = $2, spent_usd = spent_usd + $3 WHERE id = $1")
        .bind(id)
        .bind(model)
        .bind(add_usd)
        .execute(pool.pg())
        .await?;
    Ok(())
}

// ------------------------------------------------------------ messages

#[derive(Clone, Debug)]
pub struct StoredMessage {
    pub turn_id: String,
    pub role: String,
    pub content: Value,
    pub display: Option<Value>,
    pub created_at: DateTime<Utc>,
}

pub async fn append_message(
    pool: &crate::appdb::AppDb,
    conversation_id: &str,
    turn_id: &str,
    role: &str,
    content: &Value,
    display: Option<&Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO aperture.ai_messages (conversation_id, turn_id, role, content, display) VALUES ($1, $2, $3, $4, $5)")
        .bind(conversation_id)
        .bind(turn_id)
        .bind(role)
        .bind(content)
        .bind(display)
        .execute(pool.pg())
        .await?;
    Ok(())
}

pub async fn messages(pool: &crate::appdb::AppDb, conversation_id: &str) -> Result<Vec<StoredMessage>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT turn_id, role, content, display, created_at FROM aperture.ai_messages WHERE conversation_id = $1 ORDER BY id",
    )
    .bind(conversation_id)
    .fetch_all(pool.pg())
    .await?;
    rows.iter()
        .map(|r| {
            Ok(StoredMessage {
                turn_id: r.try_get("turn_id")?,
                role: r.try_get("role")?,
                content: r.try_get("content")?,
                display: r.try_get("display")?,
                created_at: r.try_get("created_at")?,
            })
        })
        .collect()
}

/// Drops a whole turn (refusal / unusable response): the history goes back to
/// the previous consistent prefix, so later requests stay append-only.
pub async fn delete_turn(pool: &crate::appdb::AppDb, conversation_id: &str, turn_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM aperture.ai_messages WHERE conversation_id = $1 AND turn_id = $2")
        .bind(conversation_id)
        .bind(turn_id)
        .execute(pool.pg())
        .await?;
    Ok(())
}

// ------------------------------------------------------------ usage

#[derive(Serialize, Clone, Debug, Default, utoipa::ToSchema)]
pub struct MonthUsage {
    pub month: String,
    pub spent_usd: f64,
    pub cap_usd: f64,
    pub remaining_usd: f64,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    /// Calls whose model has no known price (local / custom models): not counted in `spent_usd`.
    pub unpriced_requests: i64,
}

pub async fn record_usage(
    pool: &crate::appdb::AppDb,
    conversation_id: Option<&str>,
    provider: super::providers::ProviderId,
    model: &str,
    u: &super::providers::Usage,
    cost_usd: Option<f64>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.ai_usage (month, conversation_id, model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, provider, priced) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(month_of(Utc::now()))
    .bind(conversation_id)
    .bind(model)
    .bind(u.input_tokens as i64)
    .bind(u.output_tokens as i64)
    .bind(u.cache_read_input_tokens as i64)
    .bind(u.cache_creation_input_tokens as i64)
    .bind(cost_usd.unwrap_or(0.0))
    .bind(provider.as_str())
    .bind(cost_usd.is_some())
    .execute(pool.pg())
    .await?;
    Ok(())
}

pub async fn month_usage(pool: &crate::appdb::AppDb, cap_usd: f64) -> Result<MonthUsage, sqlx::Error> {
    let month = month_of(Utc::now());
    let r = sqlx::query(
        "SELECT count(*)::int8 AS n, COALESCE(sum(cost_usd), 0)::float8 AS cost, COALESCE(sum(input_tokens), 0)::int8 AS i, \
         COALESCE(sum(output_tokens), 0)::int8 AS o, COALESCE(sum(cache_read_tokens), 0)::int8 AS cr, \
         COALESCE(sum(cache_write_tokens), 0)::int8 AS cw, count(*) FILTER (WHERE NOT priced)::int8 AS unpriced \
         FROM aperture.ai_usage WHERE month = $1",
    )
    .bind(&month)
    .fetch_one(pool.pg())
    .await?;
    let spent: f64 = r.try_get("cost")?;
    Ok(MonthUsage {
        month,
        spent_usd: (spent * 10_000.0).round() / 10_000.0,
        cap_usd,
        remaining_usd: ((cap_usd - spent).max(0.0) * 10_000.0).round() / 10_000.0,
        requests: r.try_get("n")?,
        input_tokens: r.try_get("i")?,
        output_tokens: r.try_get("o")?,
        cache_read_tokens: r.try_get("cr")?,
        cache_write_tokens: r.try_get("cw")?,
        unpriced_requests: r.try_get("unpriced")?,
    })
}

// ------------------------------------------------------------ proposals

pub const PROPOSAL_TTL_DAYS: i64 = 7;

#[derive(Clone, Debug)]
pub struct ProposalRow {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub summary: String,
    pub reason: Option<String>,
    pub payload: Value,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub undo: Option<Value>,
    pub target_type: String,
    pub target_id: Option<i64>,
    pub source: String,
    pub source_label: String,
    pub conversation_id: Option<String>,
    pub tool_use_id: Option<String>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub applied_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct Target {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Option<i64>,
}

/// `AiProposal` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
#[schema(as = AiProposal)]
pub struct ProposalView {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub summary: String,
    pub reason: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub target: Target,
    pub undoable: bool,
    pub source: String,
    pub source_label: String,
    pub conversation_id: Option<String>,
    pub error: Option<String>,
    pub created_at: Ts,
    pub applied_at: Option<Ts>,
    pub expires_at: Ts,
}

impl ProposalRow {
    pub fn view(&self) -> ProposalView {
        ProposalView {
            id: self.id.clone(),
            kind: self.kind.clone(),
            status: self.status.clone(),
            title: self.title.clone(),
            summary: self.summary.clone(),
            reason: self.reason.clone(),
            before: self.before.clone(),
            after: self.after.clone(),
            target: Target { kind: self.target_type.clone(), id: self.target_id },
            undoable: self.status == "applied" && self.undo.is_some(),
            source: self.source.clone(),
            source_label: self.source_label.clone(),
            conversation_id: self.conversation_id.clone(),
            error: self.error.clone(),
            created_at: Ts(self.created_at),
            applied_at: self.applied_at.map(Ts),
            expires_at: Ts(self.created_at + Duration::days(PROPOSAL_TTL_DAYS)),
        }
    }
}

const PROPOSAL_COLS: &str = "id, kind, status, title, summary, reason, payload, before, after, undo, target_type, target_id, \
    source, source_label, conversation_id, tool_use_id, error, created_at, applied_at";

pub fn read_proposal(r: &PgRow) -> Result<ProposalRow, sqlx::Error> {
    Ok(ProposalRow {
        id: r.try_get("id")?,
        kind: r.try_get("kind")?,
        status: r.try_get("status")?,
        title: r.try_get("title")?,
        summary: r.try_get("summary")?,
        reason: r.try_get("reason")?,
        payload: r.try_get("payload")?,
        before: r.try_get("before")?,
        after: r.try_get("after")?,
        undo: r.try_get("undo")?,
        target_type: r.try_get("target_type")?,
        target_id: r.try_get("target_id")?,
        source: r.try_get("source")?,
        source_label: r.try_get("source_label")?,
        conversation_id: r.try_get("conversation_id")?,
        tool_use_id: r.try_get("tool_use_id")?,
        error: r.try_get("error")?,
        created_at: r.try_get("created_at")?,
        applied_at: r.try_get("applied_at")?,
    })
}

pub async fn insert_proposal(pool: &crate::appdb::AppDb, p: &ProposalRow) -> Result<(), sqlx::Error> {
    let mut tx = pool.pg().begin().await?;
    sqlx::query(
        "INSERT INTO aperture.ai_proposals (id, kind, status, title, summary, reason, payload, before, after, target_type, target_id, \
         source, source_label, conversation_id, tool_use_id) VALUES ($1, $2, 'pending', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(&p.id)
    .bind(&p.kind)
    .bind(&p.title)
    .bind(&p.summary)
    .bind(&p.reason)
    .bind(&p.payload)
    .bind(&p.before)
    .bind(&p.after)
    .bind(&p.target_type)
    .bind(p.target_id)
    .bind(&p.source)
    .bind(&p.source_label)
    .bind(&p.conversation_id)
    .bind(&p.tool_use_id)
    .execute(&mut *tx)
    .await?;
    audit(&mut tx, Some(&p.source_label), "propose", Some(&p.id), Some(&p.kind), Some(&p.summary), None).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn get_proposal(pool: &crate::appdb::AppDb, id: &str) -> Result<Option<ProposalRow>, sqlx::Error> {
    sqlx::query(crate::sqlf!("SELECT {PROPOSAL_COLS} FROM aperture.ai_proposals WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool.pg())
        .await?
        .as_ref()
        .map(read_proposal)
        .transpose()
}

pub async fn lock_proposal(conn: &mut sqlx::PgConnection, id: &str) -> Result<Option<ProposalRow>, sqlx::Error> {
    sqlx::query(crate::sqlf!("SELECT {PROPOSAL_COLS} FROM aperture.ai_proposals WHERE id = $1 FOR UPDATE"))
        .bind(id)
        .fetch_optional(conn)
        .await?
        .as_ref()
        .map(read_proposal)
        .transpose()
}

pub async fn list_proposals(
    pool: &crate::appdb::AppDb,
    status: Option<&str>,
    conversation_id: Option<&str>,
    limit: i64,
) -> Result<Vec<ProposalRow>, sqlx::Error> {
    sqlx::query(crate::sqlf!(
        "SELECT {PROPOSAL_COLS} FROM aperture.ai_proposals WHERE ($1::text IS NULL OR status = $1) \
         AND ($2::text IS NULL OR conversation_id = $2) ORDER BY created_at DESC LIMIT $3"
    ))
    .bind(status)
    .bind(conversation_id)
    .bind(limit)
    .fetch_all(pool.pg())
    .await?
    .iter()
    .map(read_proposal)
    .collect()
}

/// Marks pending proposals older than the TTL as expired.
pub async fn expire_proposals(pool: &crate::appdb::AppDb) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE aperture.ai_proposals SET status = 'expired', updated_at = now() \
         WHERE status = 'pending' AND created_at < now() - make_interval(days => $1::int)",
    )
    .bind(PROPOSAL_TTL_DAYS as i32)
    .execute(pool.pg())
    .await?;
    Ok(())
}

pub async fn set_proposal_status(
    conn: &mut sqlx::PgConnection,
    id: &str,
    status: &str,
    undo: Option<&Value>,
    applied: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE aperture.ai_proposals SET status = $2, undo = COALESCE($3, undo), \
         applied_at = CASE WHEN $4 THEN now() ELSE applied_at END, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(undo)
    .bind(applied)
    .execute(conn)
    .await?;
    Ok(())
}

// ------------------------------------------------------------ audit

pub async fn audit(
    conn: &mut sqlx::PgConnection,
    actor: Option<&str>,
    action: &str,
    proposal_id: Option<&str>,
    kind: Option<&str>,
    summary: Option<&str>,
    detail: Option<&Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.ai_audit (actor, action, proposal_id, kind, summary, detail) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(actor)
    .bind(action)
    .bind(proposal_id)
    .bind(kind)
    .bind(summary)
    .bind(detail)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
#[schema(as = AiAuditEntry)]
pub struct AuditEntry {
    pub id: i64,
    pub at: Ts,
    pub actor: Option<String>,
    pub action: String,
    pub proposal_id: Option<String>,
    pub kind: Option<String>,
    pub summary: Option<String>,
}

pub async fn list_audit(pool: &crate::appdb::AppDb, limit: i64) -> Result<Vec<AuditEntry>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, at, actor, action, proposal_id, kind, summary FROM aperture.ai_audit ORDER BY id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool.pg())
    .await?;
    rows.iter()
        .map(|r| {
            Ok(AuditEntry {
                id: r.try_get("id")?,
                at: Ts(r.try_get("at")?),
                actor: r.try_get("actor")?,
                action: r.try_get("action")?,
                proposal_id: r.try_get("proposal_id")?,
                kind: r.try_get("kind")?,
                summary: r.try_get("summary")?,
            })
        })
        .collect()
}

// ------------------------------------------------------------ MCP clients

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct McpClient {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub created_at: Ts,
    pub last_used_at: Option<Ts>,
    pub revoked_at: Option<Ts>,
}

fn read_client(r: &PgRow) -> Result<McpClient, sqlx::Error> {
    Ok(McpClient {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        token_prefix: r.try_get("token_prefix")?,
        created_at: Ts(r.try_get("created_at")?),
        last_used_at: r.try_get::<Option<DateTime<Utc>>, _>("last_used_at")?.map(Ts),
        revoked_at: r.try_get::<Option<DateTime<Utc>>, _>("revoked_at")?.map(Ts),
    })
}

pub async fn insert_client(pool: &crate::appdb::AppDb, id: &str, name: &str, hash: &str, prefix: &str) -> Result<McpClient, sqlx::Error> {
    let r = sqlx::query(
        "INSERT INTO aperture.mcp_clients (id, name, token_hash, token_prefix) VALUES ($1, $2, $3, $4) \
         RETURNING id, name, token_prefix, created_at, last_used_at, revoked_at",
    )
    .bind(id)
    .bind(name)
    .bind(hash)
    .bind(prefix)
    .fetch_one(pool.pg())
    .await?;
    read_client(&r)
}

pub async fn list_clients(pool: &crate::appdb::AppDb) -> Result<Vec<McpClient>, sqlx::Error> {
    sqlx::query("SELECT id, name, token_prefix, created_at, last_used_at, revoked_at FROM aperture.mcp_clients ORDER BY created_at DESC")
        .fetch_all(pool.pg())
        .await?
        .iter()
        .map(read_client)
        .collect()
}

/// `(name, argon2 hash)` of an active (not revoked) client.
pub async fn active_client(pool: &crate::appdb::AppDb, id: &str) -> Result<Option<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT name, token_hash FROM aperture.mcp_clients WHERE id = $1 AND revoked_at IS NULL")
        .bind(id)
        .fetch_optional(pool.pg())
        .await
}

pub async fn revoke_client(pool: &crate::appdb::AppDb, id: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("UPDATE aperture.mcp_clients SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(id)
        .execute(pool.pg())
        .await?
        .rows_affected()
        == 1)
}

pub async fn touch_client(pool: &crate::appdb::AppDb, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE aperture.mcp_clients SET last_used_at = now() WHERE id = $1 \
         AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
    )
    .bind(id)
    .execute(pool.pg())
    .await?;
    Ok(())
}
