//! The tool registry shared by Ion (the in-app agent) and the MCP
//! server. One trait, one registry: both surfaces see the same tools.
//!
//! * **Read** tools only query TeslaMate / Aperture data, through
//!   [`super::privacy::Privacy`].
//! * **Proposal** tools never write TeslaMate or Aperture state. They store a
//!   proposal (`aperture.ai_proposals`) that only the user can apply, via
//!   `POST /api/v1/ai/proposals/:id/apply`.
//!
//! Insights are read tools over `crate::insights`. Car commands are proposal
//! tools that exist only in `car-control` builds AND only when car control is
//! switched on at run time (see [`RegistryOptions`]); otherwise they are not in
//! the tool list at all.

/// Declares a unit struct implementing [`Tool`] with an async `run(ctx, input)` fn.
macro_rules! tool {
    ($ty:ident, $name:literal, $label:literal, $kind:expr, $desc:expr, $schema:expr, $run:path) => {
        pub struct $ty;
        impl $crate::ai::tools::Tool for $ty {
            fn name(&self) -> &'static str {
                $name
            }
            fn label(&self) -> &'static str {
                $label
            }
            fn description(&self) -> &'static str {
                $desc
            }
            fn input_schema(&self) -> serde_json::Value {
                $schema
            }
            fn kind(&self) -> $crate::ai::tools::ToolKind {
                $kind
            }
            fn call<'a>(
                &'a self,
                ctx: &'a $crate::ai::tools::ToolCtx,
                input: serde_json::Value,
            ) -> futures_util::future::BoxFuture<'a, Result<$crate::ai::tools::ToolOutput, $crate::ai::tools::ToolError>> {
                Box::pin($run(ctx, input))
            }
        }
    };
}

#[cfg(feature = "car-control")]
mod commands;
mod fleet;
mod insights;
mod propose;
mod range;
mod read;
mod schedules;
mod vehicle;
mod smart;

pub use propose::{geofence_fields, plan_fields};
pub use smart::fields as smart_fields;

use std::{collections::BTreeMap, sync::Arc};

use futures_util::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::{privacy::Privacy, store::ProposalView};
use crate::{error::AppError, state::AppState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    /// Creates a proposal; never writes.
    Proposal,
}

/// Who is calling a tool.
#[derive(Clone, Debug)]
pub enum Origin {
    Chat { conversation_id: String },
    Mcp { client_name: String },
}

#[derive(Clone)]
pub struct ToolCtx {
    pub st: AppState,
    pub privacy: Privacy,
    /// Car used when a tool's `car_id` is null.
    pub default_car: Option<i64>,
    pub origin: Origin,
    /// The `tool_use` id (chat) this call answers.
    pub call_id: Option<String>,
    pub currency: String,
}

impl ToolCtx {
    /// The TeslaMate data.
    pub fn pool(&self) -> Result<&sqlx::PgPool, ToolError> {
        self.st.db().ok_or_else(|| ToolError::Failed("the database is not available".into()))
    }

    /// Aperture's own tables.
    pub fn app_pool(&self) -> Result<&crate::appdb::AppDb, ToolError> {
        self.st.app_db.as_ref().ok_or_else(|| ToolError::Failed("the database is not available".into()))
    }

    pub async fn car(&self, car_id: Option<i64>) -> Result<i64, ToolError> {
        if let Some(id) = car_id {
            return Ok(id);
        }
        if let Some(id) = self.default_car {
            return Ok(id);
        }
        let pool = self.pool()?;
        crate::db::cars::list(pool)
            .await
            .map_err(ToolError::from)?
            .first()
            .map(|c| c.id)
            .ok_or_else(|| ToolError::NotFound("no car found".into()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolError {
    /// The input does not fit the schema or a rule.
    Invalid(String),
    NotFound(String),
    Failed(String),
}

impl ToolError {
    pub fn message(&self) -> String {
        match self {
            ToolError::Invalid(m) => format!("invalid input: {m}"),
            ToolError::NotFound(m) => format!("not found: {m}"),
            ToolError::Failed(m) => m.clone(),
        }
    }
}

impl From<sqlx::Error> for ToolError {
    fn from(e: sqlx::Error) -> Self {
        tracing::warn!(error = %e, "AI tool database error");
        ToolError::Failed("database error".into())
    }
}

impl From<AppError> for ToolError {
    fn from(e: AppError) -> Self {
        ToolError::Failed(e.message)
    }
}

/// A tool's result: JSON for the model, plus the proposal it created (if any).
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub value: Value,
    pub proposal: Option<ProposalView>,
}

impl From<Value> for ToolOutput {
    fn from(value: Value) -> Self {
        Self { value, proposal: None }
    }
}

pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    /// Short label for the UI chip ("used tool: …").
    fn label(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// Strict JSON schema: `additionalProperties: false`, every property required.
    fn input_schema(&self) -> Value;
    fn kind(&self) -> ToolKind;
    fn call<'a>(&'a self, ctx: &'a ToolCtx, input: Value) -> BoxFuture<'a, Result<ToolOutput, ToolError>>;
}

/// Feature switches that decide which tools exist.
#[derive(Clone, Debug, Default)]
pub struct RegistryOptions {
    /// Allowlisted car commands when car control is compiled in AND enabled;
    /// empty = no car-command tool.
    #[cfg(feature = "car-control")]
    pub car_commands: Vec<crate::control::CommandName>,
}

impl RegistryOptions {
    /// From the running app: car commands only when `AppState.control` exists.
    pub fn from_state(#[allow(unused_variables)] control_commands: Option<Vec<String>>) -> Self {
        Self {
            #[cfg(feature = "car-control")]
            car_commands: control_commands
                .unwrap_or_default()
                .iter()
                .filter_map(|c| crate::control::CommandName::parse(c))
                .collect(),
        }
    }
}

#[derive(Clone, Default)]
pub struct Registry {
    tools: BTreeMap<&'static str, Arc<dyn Tool>>,
}

impl Registry {
    pub fn build(opts: RegistryOptions) -> Self {
        let mut r = Self::default();
        for t in read::all() {
            r.register(t);
        }
        for t in schedules::all() {
            r.register(t);
        }
        for t in insights::all() {
            r.register(t);
        }
        for t in vehicle::all() {
            r.register(t);
        }
        for t in range::all() {
            r.register(t);
        }
        for t in propose::all() {
            r.register(t);
        }
        for t in smart::all() {
            r.register(t);
        }
        for t in fleet::all() {
            r.register(t);
        }
        #[cfg(feature = "car-control")]
        if let Some(t) = commands::ProposeCarCommand::new(&opts.car_commands) {
            r.register(Arc::new(t));
        }
        #[cfg(not(feature = "car-control"))]
        let _ = opts;
        r
    }

    pub fn register(&mut self, t: Arc<dyn Tool>) {
        debug_assert!(strict_ok(&t.input_schema()), "{} schema is not strict", t.name());
        self.tools.insert(t.name(), t);
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.get(name)
    }

    /// Tools sorted by name (deterministic: keeps the prompt cache warm).
    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn Tool>> {
        self.tools.values()
    }

    pub fn label(&self, name: &str) -> &'static str {
        self.tools.get(name).map(|t| t.label()).unwrap_or("Tool")
    }

    /// Tool definitions for providers, sorted by name.
    pub fn specs(&self) -> Vec<super::providers::ToolSpec> {
        self.iter().map(|t| super::providers::ToolSpec { name: t.name(), description: t.description(), schema: t.input_schema() }).collect()
    }

    pub async fn call(&self, ctx: &ToolCtx, name: &str, input: Value) -> Result<ToolOutput, ToolError> {
        let Some(t) = self.get(name) else { return Err(ToolError::NotFound(format!("no tool named {name}"))) };
        t.call(ctx, input).await
    }
}

/// Checks the strict-mode rules on an object schema (recursively).
pub fn strict_ok(schema: &Value) -> bool {
    match schema.get("type") {
        Some(Value::String(t)) if t == "object" => {
            let props = schema.get("properties").and_then(Value::as_object);
            let req = schema.get("required").and_then(Value::as_array);
            let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));
            match (props, req) {
                (Some(p), Some(r)) => {
                    closed && p.len() == r.len() && r.iter().all(|k| k.as_str().is_some_and(|k| p.contains_key(k))) && p.values().all(strict_ok)
                }
                _ => false,
            }
        }
        _ => {
            if let Some(items) = schema.get("items") {
                return strict_ok(items);
            }
            if let Some(any) = schema.get("anyOf").and_then(Value::as_array) {
                return any.iter().all(strict_ok);
            }
            true
        }
    }
}

// ------------------------------------------------------------ schema helpers

/// A strict object schema: every property required, no extras.
pub fn object(props: &[(&str, Value)]) -> Value {
    let mut p = Map::new();
    for (k, v) in props {
        p.insert((*k).to_string(), v.clone());
    }
    json!({
        "type": "object",
        "properties": p,
        "required": props.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        "additionalProperties": false,
    })
}

pub fn nullable(ty: &str, description: &str) -> Value {
    json!({"type": [ty, "null"], "description": description})
}

pub fn typed(ty: &str, description: &str) -> Value {
    json!({"type": ty, "description": description})
}

pub fn nullable_enum(values: &[&str], description: &str) -> Value {
    json!({"anyOf": [{"type": "string", "enum": values}, {"type": "null"}], "description": description})
}

pub fn string_enum(values: &[&str], description: &str) -> Value {
    json!({"type": "string", "enum": values, "description": description})
}

pub fn car_id_prop() -> (&'static str, Value) {
    ("car_id", nullable("integer", "Car id; null for the current car"))
}

/// Parses tool input, mapping serde errors to [`ToolError::Invalid`].
pub fn parse<T: DeserializeOwned>(input: Value) -> Result<T, ToolError> {
    serde_json::from_value(input).map_err(|e| ToolError::Invalid(e.to_string()))
}

pub fn day_or_iso(s: Option<&str>, name: &str) -> Result<Option<chrono::DateTime<chrono::Utc>>, ToolError> {
    match s.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(v) => crate::time::parse_iso(v)
            .map(Some)
            .ok_or_else(|| ToolError::Invalid(format!("{name} must be a date (YYYY-MM-DD) or ISO-8601 timestamp"))),
    }
}

pub fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_sorted_strict_and_complete() {
        let r = Registry::build(RegistryOptions::default());
        let names: Vec<&str> = r.iter().map(|t| t.name()).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        for want in [
            "accept_dcfc_suggestion", "compare_periods", "explain_drive_efficiency", "get_charge_stats", "get_charging_networks", "get_drive_stats",
            "get_heatmap_summary", "get_live_state", "list_cars", "list_dcfc_suggestions", "list_geofences",
            "propose_charge_cost", "propose_departure_plan", "propose_geofence", "search_charges", "search_drives",
            "get_battery_health", "get_vampire_drain", "get_energy_breakdown", "get_savings", "get_cost_savings", "list_trips", "get_recap",
            "get_geofence_schedules", "propose_geofence_schedule",
            "get_vehicle_profile", "get_charging_advice",
            "get_smart_charge_plan", "propose_smart_charge_plan", "can_i_make_it",
            "list_tesla_charges", "get_fsd_summary",
        ] {
            assert!(names.contains(&want), "missing {want}");
        }
        for t in r.iter() {
            assert!(strict_ok(&t.input_schema()), "{} schema not strict", t.name());
            let is_proposal = t.name().starts_with("propose_") || t.name() == "accept_dcfc_suggestion";
            assert_ne!(t.name(), "propose_car_command", "no car-command tool while car control is off");
            assert_eq!(t.kind() == ToolKind::Proposal, is_proposal, "{}", t.name());
        }
        // deterministic: same bytes every time
        let a: Vec<String> = r.specs().iter().map(|s| format!("{}{}{}", s.name, s.description, s.schema)).collect();
        let b: Vec<String> = Registry::build(RegistryOptions::default()).specs().iter().map(|s| format!("{}{}{}", s.name, s.description, s.schema)).collect();
        assert_eq!(a, b);
    }

    #[cfg(feature = "car-control")]
    #[test]
    fn car_command_tool_only_when_enabled() {
        use crate::control::CommandName;
        let off = Registry::build(RegistryOptions { car_commands: vec![] });
        assert!(off.get("propose_car_command").is_none());
        let on = Registry::build(RegistryOptions { car_commands: vec![CommandName::SetChargeLimit, CommandName::DoorLock, CommandName::SetScheduledDeparture] });
        let t = on.get("propose_car_command").expect("registered when enabled");
        assert_eq!(t.kind(), ToolKind::Proposal);
        assert!(strict_ok(&t.input_schema()));
        let names = t.input_schema()["properties"]["command"]["enum"].clone();
        assert_eq!(names, json!(["set_charge_limit", "door_lock"]), "only allowlisted, departure has its own proposal");
        let only_departure = Registry::build(RegistryOptions { car_commands: vec![CommandName::SetScheduledDeparture] });
        assert!(only_departure.get("propose_car_command").is_none());
    }

    #[test]
    fn strict_checker() {
        assert!(strict_ok(&object(&[("a", nullable("integer", "x"))])));
        assert!(!strict_ok(&json!({"type": "object", "properties": {"a": {"type": "integer"}}, "required": []})));
        assert!(!strict_ok(&json!({"type": "object", "properties": {}, "required": []})), "missing additionalProperties");
    }
}
