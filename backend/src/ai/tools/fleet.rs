//! Ion read tools for the optional Tesla Fleet connection: Tesla-billed Supercharger sessions
//! and FSD miles. Read-only; no tool here talks to the provider.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, ToolError, ToolKind, ToolOutput, car_id_prop, nullable, nullable_enum, object, parse};
use crate::fleet::{self, settings::FleetSettings, store};

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ListTeslaCharges), Arc::new(GetFsdSummary)]
}

const STATUSES: [&str; 7] = ["applied", "matched", "unmatched", "ambiguous", "skipped_manual", "needs_fx", "no_car"];

/// Coarse privacy: a bill's site "City, ST - Name" → "City"; location without the postcode.
fn coarse_site(s: Option<&str>) -> Option<String> {
    s.and_then(|x| x.split(',').next()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

fn coarse_location(s: Option<&str>) -> Option<String> {
    s.map(|x| x.split_whitespace().filter(|w| !w.chars().any(|c| c.is_ascii_digit())).collect::<Vec<_>>().join(" "))
        .filter(|x| !x.is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListIn {
    status: Option<String>,
    limit: Option<i64>,
}

tool!(
    ListTeslaCharges,
    "list_tesla_charges",
    "List Tesla-billed charging",
    ToolKind::Read,
    "Supercharger sessions billed by Tesla (imported from Tesla's charging history through the optional Tesla Fleet \
     connection), newest first: site, time, billed total and currency, billed kWh, the matched TeslaMate charge_id and \
     the match status (applied = the billed amount is the session's cost; skipped_manual = a manual cost was kept; \
     needs_fx = no exchange rate for the bill's currency). `connected` is false when no provider is set up.",
    object(&[
        ("status", nullable_enum(&STATUSES, "Only sessions with this status; null = all")),
        ("limit", nullable("integer", "1..100, default 20")),
    ]),
    list_charges
);

async fn list_charges(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: ListIn = parse(input)?;
    let limit = i.limit.unwrap_or(20);
    if !(1..=100).contains(&limit) {
        return Err(ToolError::Invalid("limit must be 1..100".into()));
    }
    let s = FleetSettings::load(&ctx.st.kv).await;
    let pool = ctx.app_pool()?;
    let items = if ctx.st.fleet.ensure_schema(pool, ctx.st.cfg.no_migrate).await {
        store::list(pool, i.status.as_deref(), limit).await?
    } else {
        vec![]
    };
    let precise = ctx.privacy.precise;
    let rows: Vec<Value> = items
        .into_iter()
        .map(|x| {
            json!({
                "start": x.start, "end": x.end,
                "site": if precise { x.site_name.clone() } else { coarse_site(x.site_name.as_deref()) },
                "location": if precise { x.location.clone() } else { coarse_location(x.location.as_deref()) },
                "total": x.total, "currency": x.currency, "energy_kwh": x.energy_kwh, "minutes": x.minutes,
                "charge_id": x.charge_id, "status": x.status, "applied_cost": x.applied_cost, "fx": x.fx,
            })
        })
        .collect();
    Ok(json!({
        "connected": fleet::configured(&ctx.st, &s),
        "provider": s.provider.as_str(),
        "app_currency": ctx.currency,
        "sessions": rows,
    })
    .into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FsdIn {
    car_id: Option<i64>,
    period: Option<String>,
}

tool!(
    GetFsdSummary,
    "get_fsd_summary",
    "Read FSD miles",
    ToolKind::Read,
    "FSD (Full Self-Driving) distance for a period: total FSD km and share of driven distance, per month and per drive \
     (newest 20). Source: the Fleet Telemetry counter SelfDrivingMilesSinceReset via Teslemetry, in 1-mile steps. This is \
     an APPROXIMATION: it tells how many FSD miles were added and roughly when, not when FSD was engaged (there is no \
     engagement-state data). Always say so when quoting it. `available` is false when no samples exist (Teslemetry with \
     FSD miles on, HW4 and firmware 2025.44.25.5+ are needed). Distances are km.",
    object(&[car_id_prop(), ("period", nullable("string", "YYYY, YYYY-MM, last_30_days or all; null = all"))]),
    fsd_summary
);

async fn fsd_summary(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: FsdIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let (label, (from, to)) = super::insights::period_window(i.period.as_deref(), chrono::Utc::now())?;
    let mut sum = fleet::summary(&ctx.st, car, from, to).await?;
    sum.drives.truncate(20);
    let mut out = serde_json::to_value(&sum).map_err(|e| ToolError::Failed(e.to_string()))?;
    out["period"] = json!(label);
    out["note"] = json!("approximation from a 1-mile counter; not FSD engagement state");
    Ok(out.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_places() {
        assert_eq!(coarse_site(Some("San Francisco, CA - Sample Avenue")).as_deref(), Some("San Francisco"));
        assert_eq!(coarse_location(Some("CA 94103, USA")).as_deref(), Some("CA USA"));
        assert_eq!(coarse_site(None), None);
    }
}
