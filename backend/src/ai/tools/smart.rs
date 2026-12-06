//! Smart charging for Ion: read the current plan, propose a plan (apply-only).
//! Neither tool can send a command or turn automation on.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, ToolError, ToolKind, ToolOutput, nullable, object, parse, typed};
use crate::{
    ai::proposals::{self, Kind, NewProposal},
    db,
    settings::{DeparturePlan, DeparturePlanInput},
    smart_charge::{self, SmartChargeSettings, Status},
};

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(GetSmartChargePlan), Arc::new(ProposeSmartChargePlan)]
}

async fn known_car(ctx: &ToolCtx, car_id: Option<i64>) -> Result<i64, ToolError> {
    let car = ctx.car(car_id).await?;
    if let Some(pool) = ctx.st.db()
        && !db::cars::exists(pool, car).await?
    {
        return Err(ToolError::NotFound(format!("car {car}")));
    }
    Ok(car)
}

fn money(v: f64, currency: &str) -> String {
    format!("{v:.2} {currency}")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CarOnly {
    car_id: Option<i64>,
}

tool!(
    GetSmartChargePlan,
    "get_smart_charge_plan",
    "Read smart charging plan",
    ToolKind::Read,
    "The car's smart charging plan for the next departure: status, the charging windows chosen from the rate schedule \
     of the geofence the car is in (free / cheap / regular), estimated cost, savings vs charging now, whether the target \
     is reached by departure, and the automation state. Times are ISO-8601 UTC; `timezone` is the user's zone.",
    object(&[super::car_id_prop()]),
    get_plan
);

async fn get_plan(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: CarOnly = parse(input)?;
    let car = known_car(ctx, i.car_id).await?;
    let v = smart_charge::view(&ctx.st, car, chrono::Utc::now()).await;
    let mut out = serde_json::to_value(&v).map_err(|e| ToolError::Failed(e.to_string()))?;
    // Who confirmed automation is not the model's business.
    if let Some(s) = out.get_mut("settings").and_then(Value::as_object_mut) {
        s.remove("automation_enabled_by");
    }
    out["currency"] = json!(ctx.currency);
    ctx.privacy.scrub_object(&mut out);
    Ok(out.into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeIn {
    car_id: Option<i64>,
    enabled: bool,
    departure_time: Option<String>,
    target_soc: Option<i64>,
    reason: String,
}

tool!(
    ProposeSmartChargePlan,
    "propose_smart_charge_plan",
    "Proposed smart charging",
    ToolKind::Proposal,
    "Proposes turning smart charging on or off for the car, optionally with a new departure time (HH:MM) and target \
     SoC (50..100). The plan then charges in the cheapest / free windows of the rate schedule of the geofence the car is \
     in. Does NOT change anything and never starts automatic charging: the user applies the proposal in Aperture.",
    object(&[
        super::car_id_prop(),
        ("enabled", typed("boolean", "Smart charging on or off")),
        ("departure_time", nullable("string", "New departure time HH:MM (24 h); null = keep")),
        ("target_soc", nullable("integer", "New target battery %, 50..100; null = keep")),
        ("reason", typed("string", "One sentence the user sees: why you propose this")),
    ]),
    propose
);

pub fn fields(s: &SmartChargeSettings, d: &DeparturePlan) -> Value {
    json!({"smart_charging": s.enabled, "departure_time": d.time, "target_soc": d.target_soc})
}

async fn propose(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: ProposeIn = parse(input)?;
    let car = known_car(ctx, i.car_id).await?;
    if let Some(t) = i.target_soc
        && !(50..=100).contains(&t)
    {
        return Err(ToolError::Invalid("target_soc must be 50..100".into()));
    }
    let mut inputs = smart_charge::gather(&ctx.st, car).await;
    let cur_s = inputs.settings.clone();
    let cur_d = inputs.departure.clone();
    let mut s = cur_s.clone();
    s.enabled = i.enabled;
    if !i.enabled {
        s.automation = false;
    }
    let d = DeparturePlan::from_input(
        car,
        DeparturePlanInput {
            // Smart charging plans for the next departure, so the planner must be on with it.
            enabled: cur_d.enabled || i.enabled,
            time: i.departure_time.unwrap_or_else(|| cur_d.time.clone()),
            days: cur_d.days.iter().map(|d| i64::from(*d)).collect(),
            timezone: cur_d.timezone.clone(),
            target_soc: i.target_soc.or(cur_d.target_soc.map(i64::from)),
            precondition: cur_d.precondition,
            charge_ready: cur_d.charge_ready,
        },
    )
    .map_err(ToolError::Invalid)?;
    if s == cur_s && d == cur_d {
        return Err(ToolError::Invalid("smart charging already looks like this".into()));
    }
    // Preview the plan the user would get (re-gathered geofence data is reused).
    inputs.settings = s.clone();
    inputs.departure = d.clone();
    let ev = smart_charge::evaluate(&inputs, chrono::Utc::now());
    let cur = &ctx.currency;
    let summary = if !s.enabled {
        "Turn smart charging off.".to_string()
    } else {
        match (&ev.status, &ev.plan) {
            (Status::Planned, Some(p)) if p.meets_target => format!(
                "Smart charging on: {}. About {}, {} less than charging now.",
                p.advice,
                money(p.cost, cur),
                money(p.savings, cur)
            ),
            (Status::Planned, Some(p)) => format!("Smart charging on. {}.", p.advice),
            _ => format!("Smart charging on. {}", ev.reason.clone().unwrap_or_default()).trim().to_string(),
        }
    };
    let before = fields(&cur_s, &cur_d);
    let after = fields(&s, &d);
    proposals::create(
        ctx,
        NewProposal {
            kind: Kind::SmartChargePlan,
            title: if s.enabled { "Use smart charging".into() } else { "Turn off smart charging".into() },
            summary,
            reason: Some(i.reason),
            payload: json!({"car_id": car, "enabled": s.enabled, "departure": d}),
            before: Some(before),
            after: Some(after),
            target_type: "car",
            target_id: Some(car),
        },
    )
    .await
}
