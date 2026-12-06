//! Proposals: the only way the assistant (or an MCP client) can change
//! anything. Tools create them; the user applies, dismisses or undoes them.
//!
//! Apply/undo run in ONE transaction: re-check that the target still matches
//! the proposal's `before` snapshot (else `proposal_stale`), execute through
//! the same service functions as the normal endpoints, mark the proposal and
//! write an `aperture.ai_audit` row.

use crate::appdb::{AppDb, CommitOrder, Tx2};
use axum::http::StatusCode;
use chrono::Utc;
use serde_json::{Value, json};

use super::{
    random_id,
    store::{self, PROPOSAL_TTL_DAYS, ProposalRow, ProposalView},
    tools::{Origin, ToolCtx, ToolError, ToolOutput},
};
use crate::{
    db::geofences::{self, GeofenceInput},
    dcfc::store::{self as dcfc_store, ActionError},
    error::AppError,
    geofence_backend::GeofenceBackend,
    settings::DeparturePlan,
    state::AppState,
    tariff::{RateSchedule, store as tariff_store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ChargeCost,
    GeofenceCreate,
    GeofenceUpdate,
    GeofenceDelete,
    /// Set / enable / disable a time-of-use schedule (apply-only).
    GeofenceSchedule,
    DcfcAccept,
    DeparturePlan,
    /// Smart charging on/off (+ departure time/target). Apply-only: no undo; never turns automation on.
    SmartChargePlan,
    /// A car command (car-control builds with car control enabled only).
    CarCommand,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::ChargeCost => "charge_cost",
            Kind::GeofenceCreate => "geofence_create",
            Kind::GeofenceUpdate => "geofence_update",
            Kind::GeofenceDelete => "geofence_delete",
            Kind::GeofenceSchedule => "geofence_schedule",
            Kind::DcfcAccept => "dcfc_accept",
            Kind::DeparturePlan => "departure_plan",
            Kind::SmartChargePlan => "smart_charge_plan",
            Kind::CarCommand => "car_command",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "charge_cost" => Kind::ChargeCost,
            "geofence_create" => Kind::GeofenceCreate,
            "geofence_update" => Kind::GeofenceUpdate,
            "geofence_delete" => Kind::GeofenceDelete,
            "geofence_schedule" => Kind::GeofenceSchedule,
            "dcfc_accept" => Kind::DcfcAccept,
            "departure_plan" => Kind::DeparturePlan,
            "smart_charge_plan" => Kind::SmartChargePlan,
            "car_command" => Kind::CarCommand,
            _ => return None,
        })
    }
}

pub struct NewProposal {
    pub kind: Kind,
    pub title: String,
    pub summary: String,
    pub reason: Option<String>,
    /// What apply executes (precise values; never sent to the model as-is).
    pub payload: Value,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub target_type: &'static str,
    pub target_id: Option<i64>,
}

const NOTE: &str = "Nothing has been changed. The user reviews this proposal in Aperture and taps Apply or Dismiss. \
Do not say it was applied.";

/// Stores a pending proposal and returns the tool result.
pub async fn create(ctx: &ToolCtx, p: NewProposal) -> Result<ToolOutput, ToolError> {
    let pool = ctx.app_pool()?;
    if !ctx.st.ai.ensure_schema(pool, ctx.st.cfg.no_migrate).await {
        return Err(ToolError::Failed("proposal storage is unavailable".into()));
    }
    let (source, label, conversation_id) = match &ctx.origin {
        Origin::Chat { conversation_id } => ("chat", "Ion".to_string(), Some(conversation_id.clone())),
        Origin::Mcp { client_name } => ("mcp", client_name.clone(), None),
    };
    let row = ProposalRow {
        id: random_id("prop", 12),
        kind: p.kind.as_str().into(),
        status: "pending".into(),
        title: p.title,
        summary: p.summary,
        reason: p.reason.map(|r| r.chars().take(500).collect()),
        payload: p.payload,
        before: p.before,
        after: p.after,
        undo: None,
        target_type: p.target_type.into(),
        target_id: p.target_id,
        source: source.into(),
        source_label: label,
        conversation_id,
        tool_use_id: ctx.call_id.clone(),
        error: None,
        created_at: Utc::now(),
        applied_at: None,
    };
    store::insert_proposal(pool, &row).await?;
    let scrub = |v: &Option<Value>| {
        v.clone().map(|mut x| {
            ctx.privacy.scrub_object(&mut x);
            x
        })
    };
    let value = json!({
        "proposal_id": row.id,
        "status": "pending_user_approval",
        "title": row.title,
        "summary": row.summary,
        "before": scrub(&row.before),
        "after": scrub(&row.after),
        "note": NOTE,
    });
    Ok(ToolOutput { value, proposal: Some(row.view()) })
}

// ------------------------------------------------------------ errors

fn conflict(code: &'static str, msg: impl Into<String>) -> AppError {
    AppError::new(StatusCode::CONFLICT, code, msg)
}

fn stale(msg: &str) -> AppError {
    conflict("proposal_stale", format!("{msg}; ask again for a fresh proposal"))
}

fn bad_payload() -> AppError {
    AppError::internal("the proposal is malformed")
}

const GEOFENCE_KEYS: [&str; 7] = ["name", "latitude", "longitude", "radius_m", "billing_type", "cost_per_unit", "session_fee"];

fn same_fields(a: &Value, b: &Value, keys: &[&str]) -> bool {
    keys.iter().all(|k| match (&a[*k], &b[*k]) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() < 1e-6,
        (x, y) => x == y,
    })
}

async fn current_geofence(tx: &mut sqlx::PgConnection, id: i64) -> Result<Option<Value>, AppError> {
    Ok(geofences::input_for_update(tx, id).await?.map(|g| crate::ai::tools::geofence_fields(&g)))
}

fn plan_key_fields(p: &DeparturePlan) -> Value {
    crate::ai::tools::plan_fields(p)
}

async fn load(st: &AppState) -> Result<&AppDb, AppError> {
    let pool = st.app_pool()?;
    if !st.ai.ensure_schema(pool, st.cfg.no_migrate).await {
        return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "ai_storage_unavailable", "AI tables are not available"));
    }
    Ok(pool)
}

fn not_found() -> AppError {
    AppError::not_found("no such proposal")
}

// ------------------------------------------------------------ apply

/// Executes a pending proposal. The only code path that writes on the assistant's behalf.
pub async fn apply(st: &AppState, id: &str, actor: Option<&str>) -> Result<ProposalView, AppError> {
    let pool = load(st).await?;
    let tm = st.pool()?;
    let cost_sources = st.dcfc.ensure_schema(pool, st.cfg.no_migrate).await;
    // TeslaMate's tables and Aperture's: one transaction with a shared database, two otherwise
    // (commit order per kind, see `commit_order` below).
    let mut tx = Tx2::begin(tm, pool).await?;
    // Synced mirror: the geofence sync lock before any row lock (the sync takes it first too).
    let gb = GeofenceBackend::of(st).await;
    gb.lock(&mut tx).await?;
    let p = store::lock_proposal(tx.app(), id).await?.ok_or_else(not_found)?;
    if p.status != "pending" {
        return Err(conflict("proposal_not_pending", format!("the proposal is {}", p.status)));
    }
    if p.created_at + chrono::Duration::days(PROPOSAL_TTL_DAYS) < Utc::now() {
        store::set_proposal_status(tx.app(), id, "expired", None, false).await?;
        tx.commit(CommitOrder::TmFirst).await?;
        return Err(conflict("proposal_expired", "the proposal expired; ask again"));
    }
    let kind = Kind::parse(&p.kind).ok_or_else(bad_payload)?;
    let pl = &p.payload;
    if kind == Kind::CarCommand {
        // Sent through the car-commands service (allowlist, rate limit, command audit log),
        // confirmed by the user's tap on Apply.
        let detail = send_car_command(st, pl, actor).await?;
        store::set_proposal_status(tx.app(), id, "applied", None, true).await?;
        store::audit(tx.app(), actor, "apply", Some(id), Some(&p.kind), Some(&p.summary), Some(&detail)).await?;
        tx.commit(CommitOrder::TmFirst).await?;
        tracing::info!(proposal = id, kind = %p.kind, "AI proposal applied");
        return Ok(store::get_proposal(pool, id).await?.ok_or_else(not_found)?.view());
    }
    let before = p.before.clone().unwrap_or(Value::Null);
    if kind == Kind::SmartChargePlan {
        use crate::smart_charge::SmartChargeSettings;
        let car = pl["car_id"].as_i64().ok_or_else(bad_payload)?;
        let enabled = pl["enabled"].as_bool().ok_or_else(bad_payload)?;
        let dep: DeparturePlan = serde_json::from_value(pl["departure"].clone()).map_err(|_| bad_payload())?;
        let mut s = SmartChargeSettings::load(&st.kv, car).await;
        let cur_d = DeparturePlan::load(&st.kv, car).await;
        if crate::ai::tools::smart_fields(&s, &cur_d) != before {
            return Err(stale("smart charging or the departure plan changed since the proposal"));
        }
        s.enabled = enabled;
        if !enabled {
            s.automation = false;
        }
        let sv = serde_json::to_value(&s).map_err(|_| bad_payload())?;
        let dv = serde_json::to_value(&dep).map_err(|_| bad_payload())?;
        st.kv.put_in(tx.app(), &SmartChargeSettings::key(car), &sv).await?;
        st.kv.put_in(tx.app(), &DeparturePlan::key(car), &dv).await?;
        store::set_proposal_status(tx.app(), id, "applied", None, true).await?;
        store::audit(tx.app(), actor, "apply", Some(id), Some(&p.kind), Some(&p.summary), Some(&p.payload)).await?;
        tx.commit(CommitOrder::TmFirst).await?;
        st.kv.set_cached(&SmartChargeSettings::key(car), sv).await;
        st.kv.set_cached(&DeparturePlan::key(car), dv).await;
        tracing::info!(proposal = id, kind = %p.kind, "AI proposal applied");
        return Ok(store::get_proposal(pool, id).await?.ok_or_else(not_found)?.view());
    }
    let mut cache_after_commit: Option<(String, Value)> = None;
    let mut wake_tariffs = false;
    // With two databases, TeslaMate's change commits first unless it moves a value into
    // Aperture's database (a geofence's flat price into `saved_flat`). A crash in between then
    // leaves the change made and the proposal still pending: applying it again reports it
    // stale (its `before` no longer matches), and it can be dismissed.
    let mut order = CommitOrder::TmFirst;
    let undo: Value = match kind {
        Kind::ChargeCost => {
            let charge_id = pl["charge_id"].as_i64().ok_or_else(bad_payload)?;
            let cost = pl["cost"].as_f64();
            let prev = before["cost"].as_f64();
            let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2 AND cost IS NOT DISTINCT FROM $3::numeric")
                .bind(cost)
                .bind(charge_id)
                .bind(prev)
                .execute(tx.tm())
                .await?;
            if r.rows_affected() != 1 {
                return Err(stale("the session's cost changed since the proposal"));
            }
            if cost_sources {
                dcfc_store::set_manual_on(tx.app(), charge_id, cost).await?;
            }
            json!({"charge_id": charge_id, "restore": prev, "expect": cost, "restore_manual": before["cost_source"] == "manual"})
        }
        Kind::GeofenceCreate => {
            let input: GeofenceInput = serde_json::from_value(pl["input"].clone()).map_err(|_| bad_payload())?;
            input.validate().map_err(AppError::bad_request)?;
            let new_id = gb.create_in(st, &mut tx, &input).await?;
            json!({"id": new_id, "expect": crate::ai::tools::geofence_fields(&input)})
        }
        Kind::GeofenceUpdate => {
            let gid = pl["id"].as_i64().ok_or_else(bad_payload)?;
            let input: GeofenceInput = serde_json::from_value(pl["input"].clone()).map_err(|_| bad_payload())?;
            let cur = current_geofence(tx.tm(), gid).await?.ok_or_else(|| stale("the geofence no longer exists"))?;
            if !same_fields(&cur, &before, &GEOFENCE_KEYS) {
                return Err(stale("the geofence changed since the proposal"));
            }
            input.validate().map_err(AppError::bad_request)?;
            gb.update_in(st, &mut tx, gid, &input).await?;
            order = geofences::UPDATE_COMMIT_ORDER;
            json!({"id": gid, "restore": cur, "expect": crate::ai::tools::geofence_fields(&input)})
        }
        Kind::GeofenceDelete => {
            let gid = pl["id"].as_i64().ok_or_else(bad_payload)?;
            let cur = current_geofence(tx.tm(), gid).await?.ok_or_else(|| stale("the geofence no longer exists"))?;
            if !same_fields(&cur, &before, &GEOFENCE_KEYS) {
                return Err(stale("the geofence changed since the proposal"));
            }
            gb.delete_in(st, &mut tx, gid).await?;
            order = geofences::DELETE_COMMIT_ORDER;
            json!({"restore": cur})
        }
        Kind::GeofenceSchedule => {
            let gid = pl["geofence_id"].as_i64().ok_or_else(bad_payload)?;
            let enabled = pl["enabled"].as_bool().ok_or_else(bad_payload)?;
            let schedule: RateSchedule = serde_json::from_value(pl["schedule"].clone()).map_err(|_| bad_payload())?;
            if !st.tariffs.ensure_schema(pool, st.cfg.no_migrate).await {
                return Err(stale("time-of-use schedules are not available"));
            }
            // Lock order: the geofence (TeslaMate's side), then its schedule row (Aperture's).
            if geofences::input_for_update(tx.tm(), gid).await?.is_none() {
                return Err(stale("the geofence no longer exists"));
            }
            let cur: Option<(bool, Value)> =
                sqlx::query_as("SELECT enabled, schedule FROM aperture.geofence_tariffs WHERE geofence_id = $1 FOR UPDATE")
                    .bind(gid)
                    .fetch_optional(tx.app())
                    .await?;
            let cur_schedule: Option<RateSchedule> = cur.as_ref().and_then(|c| serde_json::from_value(c.1.clone()).ok());
            let was: Option<RateSchedule> = serde_json::from_value(pl["before_schedule"].clone()).ok();
            if cur.as_ref().map(|c| c.0) != pl["before_enabled"].as_bool() || cur_schedule != was {
                return Err(stale("the geofence's schedule changed since the proposal"));
            }
            schedule.validate().map_err(AppError::bad_request)?;
            if gb.set_tariff_in(st, &mut tx, gid, enabled, &schedule).await?.is_none() {
                return Err(stale("the geofence no longer exists"));
            }
            wake_tariffs = enabled;
            order = tariff_store::set_commit_order(enabled);
            // Apply-only: no undo record.
            Value::Null
        }
        Kind::DcfcAccept => {
            let charge_id = pl["charge_id"].as_i64().ok_or_else(bad_payload)?;
            if !cost_sources {
                return Err(stale("the DCFC integration is not available"));
            }
            order = dcfc_store::ACCEPT_COMMIT_ORDER;
            match dcfc_store::accept_in(&mut tx, charge_id).await? {
                Ok(_) => {}
                Err(ActionError::CostAlreadySet) => return Err(stale("the session has a cost now")),
                Err(ActionError::NotFound) => return Err(stale("the suggestion no longer exists")),
                Err(e) => return Err(stale(&format!("the suggestion changed ({e:?})"))),
            }
            json!({"charge_id": charge_id})
        }
        Kind::CarCommand | Kind::SmartChargePlan => unreachable!("handled above"),
        Kind::DeparturePlan => {
            let car = pl["car_id"].as_i64().ok_or_else(bad_payload)?;
            let plan: DeparturePlan = serde_json::from_value(pl["plan"].clone()).map_err(|_| bad_payload())?;
            let cur = DeparturePlan::load(&st.kv, car).await;
            if plan_key_fields(&cur) != before {
                return Err(stale("the departure plan changed since the proposal"));
            }
            let v = serde_json::to_value(&plan).map_err(|_| bad_payload())?;
            st.kv.put_in(tx.app(), &DeparturePlan::key(car), &v).await?;
            cache_after_commit = Some((DeparturePlan::key(car), v.clone()));
            json!({"car_id": car, "restore": cur, "expect": plan})
        }
    };
    store::set_proposal_status(tx.app(), id, "applied", (!undo.is_null()).then_some(&undo), true).await?;
    store::audit(tx.app(), actor, "apply", Some(id), Some(&p.kind), Some(&p.summary), Some(&p.payload)).await?;
    tx.commit(order).await?;
    gb.after_commit(st).await;
    if let Some((k, v)) = cache_after_commit {
        st.kv.set_cached(&k, v).await;
    }
    if wake_tariffs {
        st.tariffs.wake();
    }
    tracing::info!(proposal = id, kind = %p.kind, "AI proposal applied");
    let row = store::get_proposal(pool, id).await?.ok_or_else(not_found)?;
    Ok(row.view())
}

// ------------------------------------------------------------ undo

pub async fn undo(st: &AppState, id: &str, actor: Option<&str>) -> Result<ProposalView, AppError> {
    let pool = load(st).await?;
    let tm = st.pool()?;
    let cost_sources = st.dcfc.ensure_schema(pool, st.cfg.no_migrate).await;
    let mut tx = Tx2::begin(tm, pool).await?;
    let gb = GeofenceBackend::of(st).await;
    gb.lock(&mut tx).await?;
    let p = store::lock_proposal(tx.app(), id).await?.ok_or_else(not_found)?;
    let (true, Some(u)) = (p.status == "applied", p.undo.clone()) else {
        return Err(conflict("not_undoable", format!("the proposal is {}", p.status)));
    };
    let kind = Kind::parse(&p.kind).ok_or_else(bad_payload)?;
    let mut cache_after_commit: Option<(String, Value)> = None;
    // As in `apply`: TeslaMate's side first unless a value moves into Aperture's database.
    let mut order = CommitOrder::TmFirst;
    match kind {
        Kind::CarCommand => return Err(conflict("not_undoable", "car commands cannot be undone")),
        Kind::GeofenceSchedule => return Err(conflict("not_undoable", "schedule proposals are apply-only")),
        Kind::SmartChargePlan => return Err(conflict("not_undoable", "smart charging proposals are apply-only")),
        Kind::ChargeCost => {
            let charge_id = u["charge_id"].as_i64().ok_or_else(bad_payload)?;
            let restore = u["restore"].as_f64();
            let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2 AND cost IS NOT DISTINCT FROM $3::numeric")
                .bind(restore)
                .bind(charge_id)
                .bind(u["expect"].as_f64())
                .execute(tx.tm())
                .await?;
            if r.rows_affected() != 1 {
                return Err(stale("the session's cost was changed after applying"));
            }
            if cost_sources {
                let manual = if u["restore_manual"] == true { restore } else { None };
                dcfc_store::set_manual_on(tx.app(), charge_id, manual).await?;
            }
        }
        Kind::GeofenceCreate => {
            let gid = u["id"].as_i64().ok_or_else(bad_payload)?;
            let cur = current_geofence(tx.tm(), gid).await?.ok_or_else(|| stale("the geofence no longer exists"))?;
            if !same_fields(&cur, &u["expect"], &GEOFENCE_KEYS) {
                return Err(stale("the geofence was edited after applying"));
            }
            gb.delete_in(st, &mut tx, gid).await?;
            order = geofences::DELETE_COMMIT_ORDER;
        }
        Kind::GeofenceUpdate => {
            let gid = u["id"].as_i64().ok_or_else(bad_payload)?;
            let cur = current_geofence(tx.tm(), gid).await?.ok_or_else(|| stale("the geofence no longer exists"))?;
            if !same_fields(&cur, &u["expect"], &GEOFENCE_KEYS) {
                return Err(stale("the geofence was edited after applying"));
            }
            gb.update_in(st, &mut tx, gid, &fields_to_input(&u["restore"])?).await?;
            order = geofences::UPDATE_COMMIT_ORDER;
        }
        Kind::GeofenceDelete => {
            let input = fields_to_input(&u["restore"])?;
            gb.create_in(st, &mut tx, &input).await?;
        }
        Kind::DcfcAccept => {
            let charge_id = u["charge_id"].as_i64().ok_or_else(bad_payload)?;
            order = dcfc_store::UNDO_COMMIT_ORDER;
            match dcfc_store::undo_in(&mut tx, charge_id).await? {
                Ok(()) => {}
                Err(ActionError::CostChanged) => return Err(stale("the session's cost was changed after applying")),
                Err(e) => return Err(stale(&format!("the suggestion changed ({e:?})"))),
            }
        }
        Kind::DeparturePlan => {
            let car = u["car_id"].as_i64().ok_or_else(bad_payload)?;
            let restore: DeparturePlan = serde_json::from_value(u["restore"].clone()).map_err(|_| bad_payload())?;
            let expect: DeparturePlan = serde_json::from_value(u["expect"].clone()).map_err(|_| bad_payload())?;
            if DeparturePlan::load(&st.kv, car).await != expect {
                return Err(stale("the departure plan was edited after applying"));
            }
            let v = serde_json::to_value(&restore).map_err(|_| bad_payload())?;
            st.kv.put_in(tx.app(), &DeparturePlan::key(car), &v).await?;
            cache_after_commit = Some((DeparturePlan::key(car), v));
        }
    }
    store::set_proposal_status(tx.app(), id, "undone", None, false).await?;
    store::audit(tx.app(), actor, "undo", Some(id), Some(&p.kind), Some(&p.summary), None).await?;
    tx.commit(order).await?;
    gb.after_commit(st).await;
    if let Some((k, v)) = cache_after_commit {
        st.kv.set_cached(&k, v).await;
    }
    tracing::info!(proposal = id, kind = %p.kind, "AI proposal undone");
    Ok(store::get_proposal(pool, id).await?.ok_or_else(not_found)?.view())
}

/// Executes a car-command proposal via `CarControl::execute`.
#[cfg(feature = "car-control")]
async fn send_car_command(st: &AppState, pl: &Value, actor: Option<&str>) -> Result<Value, AppError> {
    use crate::control::{CarCommand, CommandError, CommandName, ConfirmedBy};
    let Some(control) = st.control.as_ref() else {
        return Err(conflict("car_control_disabled", "car control is turned off; the command was not sent"));
    };
    // Ultra Secure Mode / the Vehicle Controls switch (also enforced again in `execute`).
    crate::control::check_runtime().map_err(|b| conflict("vehicle_controls_blocked", b.message()))?;
    let name = pl["command"].as_str().and_then(CommandName::parse).ok_or_else(bad_payload)?;
    let car = pl["car_id"].as_i64().ok_or_else(bad_payload)?;
    let cmd = CarCommand::from_params(name, Some(&pl["params"])).map_err(AppError::bad_request)?;
    let by = ConfirmedBy { user: actor.map(str::to_string), via: "agent" };
    match control.execute(car, cmd, by).await {
        Ok(r) if r.ok => Ok(json!({"command_log_id": r.id, "ok": true})),
        Ok(r) => Err(AppError::new(StatusCode::BAD_GATEWAY, "command_failed", r.reason.unwrap_or_else(|| "the car rejected the command".into()))),
        Err(CommandError::NotAllowed(_)) => Err(conflict("command_not_allowed", "this command is not allowed by the car-control settings")),
        Err(CommandError::RateLimited { retry_after }) => Err(AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            format!("wait {} s before the next command", retry_after.as_secs().max(1)),
        )),
        Err(CommandError::AuditUnavailable) => Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "audit_unavailable", "the command log is unavailable; nothing was sent")),
        Err(CommandError::Upstream(e)) => Err(AppError::new(StatusCode::BAD_GATEWAY, "command_failed", e.to_string())),
        Err(CommandError::Blocked(b)) => Err(conflict("vehicle_controls_blocked", b.message())),
    }
}

#[cfg(not(feature = "car-control"))]
async fn send_car_command(_st: &AppState, _pl: &Value, _actor: Option<&str>) -> Result<Value, AppError> {
    Err(conflict("car_control_disabled", "car control is not compiled into this build; the command was not sent"))
}

fn fields_to_input(v: &Value) -> Result<GeofenceInput, AppError> {
    Ok(GeofenceInput {
        name: v["name"].as_str().ok_or_else(bad_payload)?.to_string(),
        latitude: v["latitude"].as_f64().ok_or_else(bad_payload)?,
        longitude: v["longitude"].as_f64().ok_or_else(bad_payload)?,
        radius: v["radius_m"].as_f64().ok_or_else(bad_payload)?,
        billing_type: v["billing_type"].as_str().unwrap_or("per_kwh").to_string(),
        cost_per_unit: v["cost_per_unit"].as_f64(),
        session_fee: v["session_fee"].as_f64(),
        id: None,
    })
}

// ------------------------------------------------------------ dismiss

pub async fn dismiss(st: &AppState, id: &str, actor: Option<&str>) -> Result<ProposalView, AppError> {
    let pool = load(st).await?;
    let mut tx = pool.pg().begin().await?;
    let p = store::lock_proposal(&mut tx, id).await?.ok_or_else(not_found)?;
    if p.status != "pending" {
        return Err(conflict("proposal_not_pending", format!("the proposal is {}", p.status)));
    }
    store::set_proposal_status(&mut tx, id, "dismissed", None, false).await?;
    store::audit(&mut tx, actor, "dismiss", Some(id), Some(&p.kind), Some(&p.summary), None).await?;
    tx.commit().await?;
    Ok(store::get_proposal(pool, id).await?.ok_or_else(not_found)?.view())
}
