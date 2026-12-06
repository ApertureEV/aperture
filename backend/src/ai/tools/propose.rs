//! Proposal tools. None of these write TeslaMate or Aperture state: each one
//! validates its input, snapshots the current value (`before`) and stores a
//! pending proposal. Only the user can apply it (`POST /ai/proposals/:id/apply`).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, ToolError, ToolKind, ToolOutput, nullable, object, parse, string_enum, typed};
use crate::{
    ai::proposals::{self, Kind, NewProposal},
    db::{self, charges, geofences::{self, GeofenceInput}},
    settings::{DeparturePlan, DeparturePlanInput},
};

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ProposeChargeCost), Arc::new(ProposeGeofence), Arc::new(AcceptDcfcSuggestion), Arc::new(ProposeDeparturePlan)]
}

fn reason_prop() -> (&'static str, Value) {
    ("reason", typed("string", "One sentence the user sees: why you propose this"))
}

fn money(v: Option<f64>, currency: &str) -> String {
    match v {
        Some(x) => format!("{x:.2} {currency}"),
        None => "no cost".into(),
    }
}

// ------------------------------------------------------------ charge cost

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CostIn {
    charge_id: i64,
    cost: Option<f64>,
    reason: String,
}

tool!(
    ProposeChargeCost,
    "propose_charge_cost",
    "Proposed charge cost",
    ToolKind::Proposal,
    "Proposes setting (or clearing, with null) the cost of one charging session, in the app currency. Does NOT change \
     anything: it creates a proposal the user must apply in Aperture. Use it for sessions without a cost or with a \
     wrong one; explain how you got the number in `reason`.",
    object(&[
        ("charge_id", typed("integer", "Charging session id (from search_charges)")),
        ("cost", nullable("number", "New total cost in the app currency, ≥ 0; null clears the cost")),
        reason_prop(),
    ]),
    charge_cost
);

async fn charge_cost(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: CostIn = parse(input)?;
    if let Some(c) = i.cost
        && !(c.is_finite() && (0.0..1e9).contains(&c))
    {
        return Err(ToolError::Invalid("cost must be a non-negative number or null".into()));
    }
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let c = charges::get(pool, Some(ctx.app_pool()?), rk, i.charge_id).await?.ok_or_else(|| ToolError::NotFound(format!("charge {}", i.charge_id)))?;
    let cost = i.cost.map(|v| db::round(v, 2));
    if cost.map(|x| (x * 100.0).round()) == c.cost.map(|x| (x * 100.0).round()) {
        return Err(ToolError::Invalid("the session already has this cost".into()));
    }
    let place = ctx.privacy.place_name(&c.place).unwrap_or_else(|| "an unknown place".into());
    let date = c.start_date.0.format("%Y-%m-%d");
    let summary = format!(
        "Set the cost of the {} charge on {date} at {place} ({:.1} kWh) from {} to {}.",
        c.kind.unwrap_or("").to_uppercase(),
        c.energy_added_kwh.unwrap_or(0.0),
        money(c.cost, &ctx.currency),
        money(cost, &ctx.currency),
    )
    .replace("  ", " ");
    proposals::create(
        ctx,
        NewProposal {
            kind: Kind::ChargeCost,
            title: "Set charge cost".into(),
            summary,
            reason: Some(i.reason),
            payload: json!({"charge_id": c.id, "cost": cost}),
            before: Some(json!({"cost": c.cost, "cost_source": c.cost_source, "currency": ctx.currency})),
            after: Some(json!({"cost": cost, "currency": ctx.currency})),
            target_type: "charge",
            target_id: Some(c.id),
        },
    )
    .await
}

// ------------------------------------------------------------ geofence

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GeoIn {
    action: String,
    geofence_id: Option<i64>,
    name: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    radius_m: Option<f64>,
    billing_type: Option<String>,
    cost_per_unit: Option<f64>,
    session_fee: Option<f64>,
    clear_pricing: Option<bool>,
    reason: String,
}

tool!(
    ProposeGeofence,
    "propose_geofence",
    "Proposed geofence change",
    ToolKind::Proposal,
    "Proposes creating, updating or deleting a geofence (a named circle with an optional charging tariff). Does NOT \
     change anything: the user applies it in Aperture. create: name, latitude, longitude, radius_m required. update: \
     geofence_id plus only the fields to change (null = keep; clear_pricing=true removes the tariff). delete: \
     geofence_id only. Coordinates you see may be rounded to ~1 km; prefer updating tariffs and names, and say so in \
     `reason` when proposing a location.",
    object(&[
        ("action", string_enum(&["create", "update", "delete"], "What to do")),
        ("geofence_id", nullable("integer", "Existing geofence (update/delete); null for create")),
        ("name", nullable("string", "Name, 1..255 chars; null = keep")),
        ("latitude", nullable("number", "Centre latitude; null = keep")),
        ("longitude", nullable("number", "Centre longitude; null = keep")),
        ("radius_m", nullable("number", "Radius in metres, 1..32767; null = keep (create default 50)")),
        ("billing_type", {
            json!({"anyOf": [{"type": "string", "enum": ["per_kwh", "per_minute"]}, {"type": "null"}], "description": "Tariff unit; null = keep (create default per_kwh)"})
        }),
        ("cost_per_unit", nullable("number", "Price per kWh or per minute in the app currency; null = keep")),
        ("session_fee", nullable("number", "Fixed fee per session; null = keep")),
        ("clear_pricing", nullable("boolean", "true removes cost_per_unit and session_fee; null = false")),
        reason_prop(),
    ]),
    geofence
);

pub fn geofence_fields(i: &GeofenceInput) -> Value {
    json!({
        "name": i.name.trim(), "latitude": i.latitude, "longitude": i.longitude, "radius_m": i.radius,
        "billing_type": i.billing_type, "cost_per_unit": i.cost_per_unit, "session_fee": i.session_fee,
    })
}

async fn geofence(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: GeoIn = parse(input)?;
    let pool = ctx.pool()?;
    let current = match i.geofence_id {
        Some(id) => Some(geofences::get(pool, ctx.app_pool()?, id).await?.ok_or_else(|| ToolError::NotFound(format!("geofence {id}")))?),
        None => None,
    };
    let cur_input = current.as_ref().map(|g| GeofenceInput {
        name: g.name.clone(),
        latitude: g.latitude,
        longitude: g.longitude,
        radius: g.radius,
        billing_type: g.billing_type.clone(),
        cost_per_unit: g.cost_per_unit,
        session_fee: g.session_fee,
        id: Some(g.id),
    });
    let reason = Some(i.reason.clone());
    match i.action.as_str() {
        "create" => {
            let (Some(name), Some(lat), Some(lng)) = (i.name.clone(), i.latitude, i.longitude) else {
                return Err(ToolError::Invalid("create needs name, latitude and longitude".into()));
            };
            let g = GeofenceInput {
                name,
                latitude: lat,
                longitude: lng,
                radius: i.radius_m.unwrap_or(50.0),
                billing_type: i.billing_type.clone().unwrap_or_else(|| "per_kwh".into()),
                cost_per_unit: if i.clear_pricing == Some(true) { None } else { i.cost_per_unit },
                session_fee: if i.clear_pricing == Some(true) { None } else { i.session_fee },
                id: None,
            };
            g.validate().map_err(ToolError::Invalid)?;
            let impact = geofences::impact(pool, &g).await?;
            let mut after = geofence_fields(&g);
            after["charges_inside"] = json!(impact.charges_matched);
            after["drive_ends_inside"] = json!(impact.drives_end_matched);
            proposals::create(
                ctx,
                NewProposal {
                    kind: Kind::GeofenceCreate,
                    title: "Create geofence".into(),
                    summary: format!("Create the geofence “{}” ({} m radius).", g.name.trim(), g.radius.round()),
                    reason,
                    payload: json!({"input": g}),
                    before: None,
                    after: Some(after),
                    target_type: "geofence",
                    target_id: None,
                },
            )
            .await
        }
        "update" => {
            let (Some(cur), Some(g0)) = (cur_input, current.as_ref()) else {
                return Err(ToolError::Invalid("update needs geofence_id".into()));
            };
            let clear = i.clear_pricing == Some(true);
            let next = GeofenceInput {
                name: i.name.clone().unwrap_or_else(|| cur.name.clone()),
                latitude: i.latitude.unwrap_or(cur.latitude),
                longitude: i.longitude.unwrap_or(cur.longitude),
                radius: i.radius_m.unwrap_or(cur.radius),
                billing_type: i.billing_type.clone().unwrap_or_else(|| cur.billing_type.clone()),
                cost_per_unit: if clear { None } else { i.cost_per_unit.or(cur.cost_per_unit) },
                session_fee: if clear { None } else { i.session_fee.or(cur.session_fee) },
                id: Some(g0.id),
            };
            next.validate().map_err(ToolError::Invalid)?;
            if (GeofenceInput { id: None, ..next.clone() }) == (GeofenceInput { id: None, ..cur.clone() }) {
                return Err(ToolError::Invalid("nothing would change".into()));
            }
            proposals::create(
                ctx,
                NewProposal {
                    kind: Kind::GeofenceUpdate,
                    title: "Update geofence".into(),
                    summary: format!("Update the geofence “{}”.", g0.name),
                    reason,
                    payload: json!({"id": g0.id, "input": next}),
                    before: Some(geofence_fields(&cur)),
                    after: Some(geofence_fields(&next)),
                    target_type: "geofence",
                    target_id: Some(g0.id),
                },
            )
            .await
        }
        "delete" => {
            let (Some(cur), Some(g0)) = (cur_input, current.as_ref()) else {
                return Err(ToolError::Invalid("delete needs geofence_id".into()));
            };
            let mut before = geofence_fields(&cur);
            before["charges"] = json!(g0.stats.charges);
            proposals::create(
                ctx,
                NewProposal {
                    kind: Kind::GeofenceDelete,
                    title: "Delete geofence".into(),
                    summary: format!(
                        "Delete the geofence “{}” ({} charges and {} drive ends are assigned to it).",
                        g0.name, g0.stats.charges, g0.stats.drives_end
                    ),
                    reason,
                    payload: json!({"id": g0.id}),
                    before: Some(before),
                    after: None,
                    target_type: "geofence",
                    target_id: Some(g0.id),
                },
            )
            .await
        }
        other => Err(ToolError::Invalid(format!("unknown action {other}"))),
    }
}

// ------------------------------------------------------------ DCFC accept

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DcfcIn {
    charge_id: i64,
    reason: String,
}

tool!(
    AcceptDcfcSuggestion,
    "accept_dcfc_suggestion",
    "Proposed DCFC price",
    ToolKind::Proposal,
    "Proposes accepting a DCFC Tracker price suggestion for a DC session without a cost (see list_dcfc_suggestions). \
     Does NOT accept it: the user applies the proposal in Aperture, which writes the suggested cost (USD).",
    object(&[("charge_id", typed("integer", "Charging session id with a suggestion")), reason_prop()]),
    dcfc_accept
);

async fn dcfc_accept(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: DcfcIn = parse(input)?;
    let (pool, app) = (ctx.pool()?, ctx.app_pool()?);
    if !ctx.st.dcfc.ensure_schema(app, ctx.st.cfg.no_migrate).await {
        return Err(ToolError::Failed("the DCFC Tracker integration is not set up".into()));
    }
    let s = crate::dcfc::store::get(app, i.charge_id)
        .await?
        .ok_or_else(|| ToolError::NotFound(format!("no price suggestion for charge {}", i.charge_id)))?;
    if !matches!(s.status.as_str(), "pending" | "rejected" | "undone") {
        return Err(ToolError::Invalid(format!("the suggestion is {}", s.status.as_str())));
    }
    let rk = db::range_kind(pool).await?;
    let c = charges::get(pool, Some(ctx.app_pool()?), rk, i.charge_id).await?.ok_or_else(|| ToolError::NotFound(format!("charge {}", i.charge_id)))?;
    if c.cost.is_some() {
        return Err(ToolError::Invalid("the session already has a cost".into()));
    }
    proposals::create(
        ctx,
        NewProposal {
            kind: Kind::DcfcAccept,
            title: "Accept DCFC Tracker price".into(),
            summary: format!(
                "Set the cost of the DC charge on {} to {:.2} USD from {} ({:.2} USD/{}).",
                c.start_date.0.format("%Y-%m-%d"),
                s.cost,
                s.station_name,
                s.rate,
                s.unit
            ),
            reason: Some(i.reason),
            payload: json!({"charge_id": c.id}),
            before: Some(json!({"cost": null, "suggestion": s.status.as_str()})),
            after: Some(json!({"cost": s.cost, "currency": "USD", "station": s.station_name, "network": s.network})),
            target_type: "charge",
            target_id: Some(c.id),
        },
    )
    .await
}

// ------------------------------------------------------------ departure plan

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DepIn {
    car_id: Option<i64>,
    enabled: bool,
    time: String,
    days: Vec<i64>,
    timezone: String,
    target_soc: Option<i64>,
    reason: String,
}

tool!(
    ProposeDeparturePlan,
    "propose_departure_plan",
    "Proposed departure plan",
    ToolKind::Proposal,
    "Proposes the car's departure plan (\"Time to go\"): enabled, time HH:MM in `timezone`, weekdays (0 = Sunday … \
     6 = Saturday; empty = next occurrence only) and target SoC (1..100, null = the car's charge limit). Does NOT \
     change it: the user applies the proposal in Aperture.",
    object(&[
        super::car_id_prop(),
        ("enabled", typed("boolean", "Whether the plan is active")),
        ("time", typed("string", "Departure time HH:MM (24 h)")),
        ("days", json!({"type": "array", "items": {"type": "integer"}, "description": "Weekdays 0..6 (0 = Sunday)"})),
        ("timezone", typed("string", "IANA time zone, e.g. America/Los_Angeles")),
        ("target_soc", nullable("integer", "Target battery %, 1..100; null = charge limit")),
        reason_prop(),
    ]),
    departure
);

pub fn plan_fields(p: &DeparturePlan) -> Value {
    json!({"enabled": p.enabled, "time": p.time, "days": p.days, "timezone": p.timezone, "target_soc": p.target_soc})
}

async fn departure(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: DepIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    if let Some(pool) = ctx.st.db()
        && !db::cars::exists(pool, car).await?
    {
        return Err(ToolError::NotFound(format!("car {car}")));
    }
    let cur = DeparturePlan::load(&ctx.st.kv, car).await;
    // Preconditioning / charge-ready stay as the user set them (they drive car commands).
    let plan = DeparturePlan::from_input(
        car,
        DeparturePlanInput {
            enabled: i.enabled,
            time: i.time,
            days: i.days,
            timezone: i.timezone,
            target_soc: i.target_soc,
            precondition: cur.precondition,
            charge_ready: cur.charge_ready,
        },
    )
    .map_err(ToolError::Invalid)?;
    if cur == plan {
        return Err(ToolError::Invalid("the plan already looks like this".into()));
    }
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let days = if plan.days.is_empty() { "next occurrence".to_string() } else { plan.days.iter().map(|d| DAYS[*d as usize]).collect::<Vec<_>>().join(", ") };
    let summary = if plan.enabled {
        format!(
            "Leave at {} ({days}) with {}.",
            plan.time,
            plan.target_soc.map(|s| format!("{s}% charge")).unwrap_or_else(|| "the charge limit".into())
        )
    } else {
        "Turn the departure plan off.".into()
    };
    proposals::create(
        ctx,
        NewProposal {
            kind: Kind::DeparturePlan,
            title: "Update departure plan".into(),
            summary,
            reason: Some(i.reason),
            payload: json!({"car_id": car, "plan": plan}),
            before: Some(plan_fields(&cur)),
            after: Some(plan_fields(&plan)),
            target_type: "car",
            target_id: Some(car),
        },
    )
    .await
}
