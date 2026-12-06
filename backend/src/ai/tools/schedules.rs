//! Time-of-use schedule tools: `get_geofence_schedules` (read) and
//! `propose_geofence_schedule` (proposal; apply-only, not undoable).

use std::sync::Arc;

use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, ToolError, ToolKind, ToolOutput, nullable, object, parse, typed};
use crate::{
    ai::proposals::{self, Kind, NewProposal},
    db::geofences,
    tariff::{Rate, RateSchedule, store as tariff_store},
};

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(GetGeofenceSchedules), Arc::new(ProposeGeofenceSchedule)]
}

pub fn rate_text(r: Rate, currency: &str) -> String {
    match r {
        Rate::Free => "free".into(),
        Rate::PerKwh(p) => format!("{p:.2} {currency}/kWh"),
        Rate::PerMinute(p) => format!("{p:.2} {currency}/min"),
    }
}

fn hours_text(h: f64) -> String {
    if (h - h.round()).abs() < 0.01 { format!("{} h", h.round()) } else { format!("{h:.1} h") }
}

/// "free 48 h, 0.31 USD/kWh otherwise" for the current local week.
pub fn week_text(s: &RateSchedule, currency: &str) -> String {
    let (from, to) = s.week_of(Utc::now());
    let hours = s.hours_by_rate(from, to);
    let Some(((main, _), rest)) = hours.split_first() else { return String::new() };
    if rest.is_empty() {
        return format!("{} all week", rate_text(*main, currency));
    }
    let parts: Vec<String> = rest.iter().map(|(r, h)| format!("{} {}", rate_text(*r, currency), hours_text(*h))).collect();
    format!("{}, {} otherwise", parts.join(", "), rate_text(*main, currency))
}

async fn tables(ctx: &ToolCtx) -> Result<(&sqlx::PgPool, &crate::appdb::AppDb), ToolError> {
    let (pool, app) = (ctx.pool()?, ctx.app_pool()?);
    if !ctx.st.tariffs.ensure_schema(app, ctx.st.cfg.no_migrate).await {
        return Err(ToolError::Failed("time-of-use schedules are not available".into()));
    }
    Ok((pool, app))
}

// ------------------------------------------------------------ read

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetIn {
    geofence_id: Option<i64>,
}

tool!(
    GetGeofenceSchedules,
    "get_geofence_schedules",
    "Charging schedules",
    ToolKind::Read,
    "Time-of-use charging prices of geofences: pricing mode (flat = TeslaMate's single price, schedule, free), whether \
     the schedule is enabled, the full schedule (IANA timezone, default rate, rules with weekly local start/end, months, \
     rate and priority, session fee), the flat TeslaMate tariff, and this week's hours per rate. Rates are in the app \
     currency.",
    object(&[("geofence_id", nullable("integer", "One geofence; null = all geofences"))]),
    get_schedules
);

async fn get_schedules(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: GetIn = parse(input)?;
    let (pool, app) = tables(ctx).await?;
    let mut list = geofences::list(pool, app).await?;
    if let Some(id) = i.geofence_id {
        list.retain(|g| g.id == id);
        if list.is_empty() {
            return Err(ToolError::NotFound(format!("geofence {id}")));
        }
    }
    let out: Vec<Value> = list
        .iter()
        .map(|g| {
            let t = g.tariff.as_ref();
            let enabled = t.is_some_and(|t| t.enabled);
            let flat = match t.and_then(|t| if t.enabled { t.saved_flat.clone() } else { None }) {
                Some(f) => json!({"billing_type": f.billing_type, "cost_per_unit": f.cost_per_unit, "session_fee": f.session_fee}),
                None => json!({"billing_type": g.billing_type, "cost_per_unit": g.cost_per_unit, "session_fee": g.session_fee}),
            };
            let mode = match t {
                Some(t) if t.enabled && t.schedule.always_free() => "free",
                Some(t) if t.enabled => "schedule",
                _ => "flat",
            };
            json!({
                "id": g.id, "name": g.name, "pricing": mode, "schedule_enabled": enabled,
                "schedule": t.map(|t| serde_json::to_value(&t.schedule).unwrap_or_default()),
                "this_week": t.map(|t| week_text(&t.schedule, &ctx.currency)),
                "flat": flat,
            })
        })
        .collect();
    Ok(json!({"currency": ctx.currency, "geofences": out}).into())
}

// ------------------------------------------------------------ proposal

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeIn {
    geofence_id: i64,
    enabled: bool,
    schedule: Option<RateSchedule>,
    reason: String,
}

fn rate_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["type", "price"],
        "properties": {
            "type": {"type": "string", "enum": ["free", "per_kwh", "per_minute"]},
            "price": {"type": ["number", "null"], "description": "Price in the app currency per kWh or per minute; null for free"},
        },
    })
}

fn week_time_schema(what: &str) -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["day", "time"], "description": what,
        "properties": {
            "day": {"type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]},
            "time": {"type": "string", "description": "Local time HH:MM (00:00..23:59)"},
        },
    })
}

fn schedule_schema() -> Value {
    let rule = json!({
        "type": "object", "additionalProperties": false,
        "required": ["name", "start", "end", "months", "rate", "priority"],
        "properties": {
            "name": {"type": "string", "description": "Short label, e.g. Free weekend"},
            "start": week_time_schema("Start (inclusive) on the weekly clock"),
            "end": week_time_schema("End (exclusive); at or before start wraps, e.g. fri 21:00 → sun 21:00 = 48 h"),
            "months": {"anyOf": [{"type": "array", "items": {"type": "integer"}}, {"type": "null"}], "description": "Months 1..12; null = all year"},
            "rate": rate_schema(),
            "priority": {"type": "integer", "description": "Higher wins when rules overlap; 0 normally"},
        },
    });
    json!({
        "anyOf": [{
            "type": "object", "additionalProperties": false, "required": ["timezone", "default", "rules", "session_fee"],
            "properties": {
                "timezone": {"type": "string", "description": "IANA zone of the rule times, e.g. America/Los_Angeles"},
                "default": rate_schema(),
                "rules": {"type": "array", "items": rule, "description": "Daily windows need one rule per day (e.g. seven 23:00 → 07:00 rules)"},
                "session_fee": {"type": ["number", "null"], "description": "Fixed fee per session; null = none"},
            },
        }, {"type": "null"}],
        "description": "The full schedule; null keeps the current one (e.g. to only enable or disable it)",
    })
}

tool!(
    ProposeGeofenceSchedule,
    "propose_geofence_schedule",
    "Proposed charging schedule",
    ToolKind::Proposal,
    "Proposes a time-of-use charging price schedule for a geofence, or enabling/disabling its schedule. Does NOT \
     change anything: the user applies it in Aperture (apply-only, it cannot be undone from the proposal). While a \
     schedule is enabled Aperture prices sessions there itself (each kWh at the rate in force when it was added) and \
     keeps TeslaMate's flat price aside; disabling restores the flat price. Call get_geofence_schedules first. Example \
     \"free Friday 21:00 to Sunday 21:00, else 0.31/kWh\": default per_kwh 0.31 and one free rule fri 21:00 → sun 21:00. \
     Always free: default free and no rules.",
    object(&[
        ("geofence_id", typed("integer", "Geofence id (from list_geofences or get_geofence_schedules)")),
        ("enabled", typed("boolean", "Whether the schedule should be in force")),
        ("schedule", schedule_schema()),
        ("reason", typed("string", "One sentence the user sees: why you propose this")),
    ]),
    propose
);

fn fields(enabled: bool, s: Option<&RateSchedule>, currency: &str) -> Value {
    match s {
        Some(s) => json!({
            "schedule": if enabled { "enabled" } else { "disabled" },
            "default_rate": rate_text(s.default, currency),
            "rules": s.rules.iter().map(|r| format!("{}: {} {} → {} {}, {}", r.name,
                crate::tariff::weekday_name(r.start.day), hhmm(r.start.minutes),
                crate::tariff::weekday_name(r.end.day), hhmm(r.end.minutes), rate_text(r.rate, currency))).collect::<Vec<_>>().join("; "),
            "session_fee": s.session_fee,
            "this_week": week_text(s, currency),
            "timezone": s.timezone,
        }),
        None => json!({"schedule": "none"}),
    }
}

fn hhmm(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

async fn propose(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: ProposeIn = parse(input)?;
    let (pool, app) = tables(ctx).await?;
    let g = geofences::get(pool, app, i.geofence_id).await?.ok_or_else(|| ToolError::NotFound(format!("geofence {}", i.geofence_id)))?;
    let cur = tariff_store::get(app, g.id).await?;
    let schedule = match (i.schedule, &cur) {
        (Some(s), _) => s,
        (None, Some(c)) => c.schedule.clone(),
        (None, None) => return Err(ToolError::Invalid("this geofence has no schedule yet; provide one".into())),
    };
    schedule.validate().map_err(ToolError::Invalid)?;
    let before_enabled = cur.as_ref().is_some_and(|c| c.enabled);
    if cur.as_ref().is_some_and(|c| c.enabled == i.enabled && c.schedule == schedule) {
        return Err(ToolError::Invalid("nothing would change".into()));
    }
    let summary = match (i.enabled, before_enabled) {
        (true, _) => format!("Price charging at “{}” by schedule: {}.", g.name, week_text(&schedule, &ctx.currency)),
        (false, true) => format!("Turn off the schedule at “{}” and restore its flat TeslaMate price.", g.name),
        (false, false) => format!("Save a (disabled) charging schedule for “{}”.", g.name),
    };
    proposals::create(
        ctx,
        NewProposal {
            kind: Kind::GeofenceSchedule,
            title: "Set charging schedule".into(),
            summary,
            reason: Some(i.reason),
            payload: json!({
                "geofence_id": g.id, "enabled": i.enabled, "schedule": schedule,
                "before_enabled": cur.as_ref().map(|c| c.enabled), "before_schedule": cur.as_ref().map(|c| &c.schedule),
            }),
            before: Some(fields(before_enabled, cur.as_ref().map(|c| &c.schedule), &ctx.currency)),
            after: Some(fields(i.enabled, Some(&schedule), &ctx.currency)),
            target_type: "geofence",
            target_id: Some(g.id),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ai::tools::strict_ok, tariff::{RateRule, WeekTime}};
    use chrono::Weekday;

    #[test]
    fn schemas_are_strict() {
        assert!(strict_ok(&GetGeofenceSchedules.input_schema()));
        assert!(strict_ok(&ProposeGeofenceSchedule.input_schema()));
    }

    #[test]
    fn model_shaped_input_parses() {
        let v = json!({"geofence_id": 1, "enabled": true, "reason": "r", "schedule": {
            "timezone": "America/Los_Angeles", "default": {"type": "per_kwh", "price": 0.31}, "session_fee": null,
            "rules": [{"name": "Free weekend", "start": {"day": "fri", "time": "21:00"}, "end": {"day": "sun", "time": "21:00"},
                       "months": null, "rate": {"type": "free", "price": null}, "priority": 0}]}});
        let i: ProposeIn = parse(v).unwrap();
        let s = i.schedule.unwrap();
        assert_eq!(s.rules[0].rate, Rate::Free);
        assert!(s.validate().is_ok());
    }

    #[test]
    fn week_text_reads_like_the_ui() {
        let s = RateSchedule {
            timezone: "America/Los_Angeles".into(),
            default: Rate::PerKwh(0.31),
            rules: vec![RateRule {
                name: "Free weekend".into(),
                start: WeekTime::new(Weekday::Fri, 21, 0),
                end: WeekTime::new(Weekday::Sun, 21, 0),
                months: None,
                rate: Rate::Free,
                priority: 0,
            }],
            session_fee: None,
        };
        let t = week_text(&s, "USD");
        // 47/49 h in a DST week, 48 h otherwise.
        assert!(t.starts_with("free 4") && t.ends_with("h, 0.31 USD/kWh otherwise"), "{t}");
        assert_eq!(week_text(&RateSchedule::flat("UTC", Rate::Free), "USD"), "free all week");
    }
}
