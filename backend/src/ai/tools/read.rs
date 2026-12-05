//! Read-only tools. Every location passes through the context's [`Privacy`].

use std::{str::FromStr, sync::Arc};

use h3o::{CellIndex, LatLng};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Tool, ToolCtx, ToolError, ToolKind, ToolOutput, car_id_prop, day_or_iso, nullable, nullable_enum, object, parse, r2, typed,
};
use crate::{
    ai::privacy::Privacy,
    db::{
        self,
        charges::{self, ChargeFilter, ChargeSummary},
        drives::{self, Bucket, DriveFilter, DriveSummary},
        geofences,
    },
    heatmap::{self, Aggregator},
    settings::AppSettings,
};

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(GetLiveState),
        Arc::new(ListCars),
        Arc::new(SearchDrives),
        Arc::new(SearchCharges),
        Arc::new(GetDriveStats),
        Arc::new(GetChargeStats),
        Arc::new(GetChargingNetworks),
        Arc::new(GetHeatmapSummary),
        Arc::new(ListGeofences),
        Arc::new(ListDcfcSuggestions),
        Arc::new(ComparePeriods),
        Arc::new(ExplainDriveEfficiency),
    ]
}

/// Removes `null` members (saves tokens; absent = unknown).
fn compact(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null());
    }
    v
}

fn r1(v: Option<f64>) -> Option<f64> {
    v.map(|x| (x * 10.0).round() / 10.0)
}

fn from_to_props() -> [(&'static str, Value); 2] {
    [
        ("from", nullable("string", "Start (inclusive), YYYY-MM-DD or ISO-8601 UTC; null = no lower bound")),
        ("to", nullable("string", "End (exclusive), YYYY-MM-DD or ISO-8601 UTC; null = no upper bound")),
    ]
}

/// Input of tools without parameters (rejects unknown fields).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

// ------------------------------------------------------------ live state

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CarOnly {
    car_id: Option<i64>,
}

tool!(
    GetLiveState,
    "get_live_state",
    "Live state",
    ToolKind::Read,
    "Current state of the car from TeslaMate (MQTT, else the latest database row): state, battery level, range (km), \
     charging, plugged in, locks, climate, temperatures (°C), tyre pressures (bar), location (rounded unless precise \
     sharing is on), geofence and active navigation.",
    object(&[car_id_prop()]),
    live_state
);

async fn live_state(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: CarOnly = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let state = match ctx.st.live.get(car).await {
        Some(s) => Some(s),
        None => db::state::fallback(ctx.pool()?, car).await?,
    };
    let s = state.ok_or_else(|| ToolError::NotFound(format!("no state for car {car}")))?;
    let mut v = compact(serde_json::to_value(&s).map_err(|_| ToolError::Failed("serialization".into()))?);
    if let Some(o) = v.as_object_mut() {
        // Miles duplicate km; the display name is in list_cars.
        o.remove("active_route_miles_to_arrival");
    }
    ctx.privacy.scrub_object(&mut v);
    Ok(json!({"car_id": car, "state": v}).into())
}

// ------------------------------------------------------------ cars

tool!(
    ListCars,
    "list_cars",
    "Cars",
    ToolKind::Read,
    "Cars in TeslaMate: id, name, model, trim, rated efficiency (kWh/km), estimated usable battery capacity (kWh) and \
     whether Supercharging is free. Never includes the VIN.",
    object(&[]),
    list_cars
);

async fn list_cars(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let _: Empty = parse(input)?;
    let pool = ctx.pool()?;
    let cars = db::cars::list(pool).await?;
    let mut out = Vec::new();
    for c in cars {
        let cap = charges::battery_capacity_kwh(pool, c.id).await.unwrap_or(None);
        out.push(compact(json!({
            "id": c.id, "name": c.name, "model": c.model, "trim": c.trim_badging,
            "efficiency_kwh_per_km": c.efficiency, "battery_capacity_kwh": cap, "free_supercharging": c.free_supercharging,
        })));
    }
    Ok(json!({"cars": out}).into())
}

// ------------------------------------------------------------ drives

fn drive_json(p: &Privacy, d: &DriveSummary) -> Value {
    let avg_speed = match (d.distance_km, d.duration_min) {
        (Some(km), Some(min)) if min > 0.0 => Some((km / (min / 60.0) * 10.0).round() / 10.0),
        _ => None,
    };
    compact(json!({
        "id": d.id,
        "start": d.start_date,
        "end": d.end_date,
        "duration_min": r1(d.duration_min),
        "from": p.place_name(&d.start),
        "to": p.place_name(&d.end),
        "distance_km": r1(d.distance_km),
        "energy_kwh": d.energy_kwh.map(r2),
        "efficiency_wh_km": r1(d.efficiency_wh_km),
        "avg_speed_kmh": avg_speed,
        "speed_max_kmh": d.speed_max,
        "outside_temp_c": r1(d.outside_temp_avg),
        "inside_temp_c": r1(d.inside_temp_avg),
        "ascent_m": d.ascent,
        "descent_m": d.descent,
        "soc_start": d.start_battery_level,
        "soc_end": d.end_battery_level,
    }))
}

fn matches_place(p: &db::Place, q: &str) -> bool {
    let q = q.to_lowercase();
    [p.geofence_name.as_deref(), p.address.as_deref()].into_iter().flatten().any(|s| s.to_lowercase().contains(&q))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrivesIn {
    car_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    place: Option<String>,
    min_distance_km: Option<f64>,
    sort: Option<String>,
    limit: Option<i64>,
}

tool!(
    SearchDrives,
    "search_drives",
    "Drives",
    ToolKind::Read,
    "List or search drives. Filter by date window, a place name (geofence or city, matches start or end) and minimum \
     distance; sort by newest, oldest, least_efficient (highest Wh/km), most_efficient or longest. Returns the matching \
     count, totals and up to `limit` drives (distance km, energy kWh, efficiency Wh/km, speeds, temperatures, elevation).",
    object(&[
        car_id_prop(),
        from_to_props()[0].clone(),
        from_to_props()[1].clone(),
        ("place", nullable("string", "Case-insensitive place filter (start or end); null = any")),
        ("min_distance_km", nullable("number", "Only drives at least this long; null = any")),
        ("sort", nullable_enum(&["newest", "oldest", "least_efficient", "most_efficient", "longest"], "Order; null = newest")),
        ("limit", nullable("integer", "Max drives returned, 1..50; null = 15")),
    ]),
    search_drives
);

async fn search_drives(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: DrivesIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = DriveFilter {
        car_id: Some(car),
        from: day_or_iso(i.from.as_deref(), "from")?,
        to: day_or_iso(i.to.as_deref(), "to")?,
        ..Default::default()
    };
    let mut list: Vec<DriveSummary> = drives::all(pool, rk, &f).await?;
    if let Some(q) = i.place.as_deref().filter(|q| !q.trim().is_empty()) {
        list.retain(|d| matches_place(&d.start, q) || matches_place(&d.end, q));
    }
    if let Some(min) = i.min_distance_km {
        list.retain(|d| d.distance_km.unwrap_or(0.0) >= min);
    }
    let key = |d: &DriveSummary| d.efficiency_wh_km.filter(|_| d.distance_km.unwrap_or(0.0) >= 1.0);
    match i.sort.as_deref().unwrap_or("newest") {
        "oldest" => list.sort_by_key(|d| d.start_date),
        "least_efficient" => {
            list.retain(|d| key(d).is_some());
            list.sort_by(|a, b| key(b).unwrap_or(0.0).total_cmp(&key(a).unwrap_or(0.0)));
        }
        "most_efficient" => {
            list.retain(|d| key(d).is_some());
            list.sort_by(|a, b| key(a).unwrap_or(0.0).total_cmp(&key(b).unwrap_or(0.0)));
        }
        "longest" => list.sort_by(|a, b| b.distance_km.unwrap_or(0.0).total_cmp(&a.distance_km.unwrap_or(0.0))),
        "newest" => list.sort_by_key(|d| std::cmp::Reverse(d.start_date)),
        other => return Err(ToolError::Invalid(format!("unknown sort {other}"))),
    }
    let limit = i.limit.unwrap_or(15).clamp(1, 50) as usize;
    let km: f64 = list.iter().filter_map(|d| d.distance_km).sum();
    let (ekm, kwh) = list
        .iter()
        .filter_map(|d| Some((d.distance_km?, d.energy_kwh?)))
        .fold((0.0, 0.0), |(a, b), (k, e)| (a + k, b + e));
    Ok(json!({
        "car_id": car,
        "matched": list.len(),
        "totals": {"distance_km": r2(km), "energy_kwh": r2(kwh), "efficiency_wh_km": (ekm > 0.5).then(|| r1(Some(kwh * 1000.0 / ekm)))},
        "drives": list.iter().take(limit).map(|d| drive_json(&ctx.privacy, d)).collect::<Vec<_>>(),
    })
    .into())
}

// ------------------------------------------------------------ charges

fn charge_json(p: &Privacy, c: &ChargeSummary) -> Value {
    compact(json!({
        "id": c.id,
        "start": c.start_date,
        "duration_min": r1(c.duration_min),
        "place": p.place_name(&c.place),
        "geofence_id": c.place.geofence_id,
        "kind": c.kind,
        "fast_charger_brand": c.fast_charger_brand,
        "network": c.network.as_ref().map(|n| n.name.as_str()),
        "energy_added_kwh": c.energy_added_kwh.map(r2),
        "energy_used_kwh": c.energy_used_kwh.map(r2),
        "soc_start": c.start_battery_level,
        "soc_end": c.end_battery_level,
        "power_max_kw": c.power_max_kw,
        "cost": c.cost,
        "cost_per_kwh": c.cost_per_kwh,
        "cost_source": c.cost_source,
        "price_suggestion": c.price_suggestion.as_ref().map(|s| json!({"cost": s.cost, "station": s.station_name, "status": s.status})),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChargesIn {
    car_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    kind: Option<String>,
    place: Option<String>,
    uncosted_only: Option<bool>,
    sort: Option<String>,
    limit: Option<i64>,
}

tool!(
    SearchCharges,
    "search_charges",
    "Charges",
    ToolKind::Read,
    "List or search charging sessions. Filter by date window, kind (ac/dc), place name and `uncosted_only` (sessions \
     with no cost yet); sort by newest, oldest, most_expensive, most_energy or highest_price_per_kwh. Returns the \
     matching count, totals (kWh, cost in the app currency) and up to `limit` sessions with cost source, charging network and any DCFC \
     Tracker price suggestion.",
    object(&[
        car_id_prop(),
        from_to_props()[0].clone(),
        from_to_props()[1].clone(),
        ("kind", nullable_enum(&["ac", "dc"], "AC or DC only; null = both")),
        ("place", nullable("string", "Case-insensitive place filter; null = any")),
        ("uncosted_only", nullable("boolean", "Only sessions whose cost is unknown; null = false")),
        ("sort", nullable_enum(&["newest", "oldest", "most_expensive", "most_energy", "highest_price_per_kwh"], "Order; null = newest")),
        ("limit", nullable("integer", "Max sessions returned, 1..50; null = 15")),
    ]),
    search_charges
);

async fn search_charges(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: ChargesIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = ChargeFilter {
        car_id: Some(car),
        from: day_or_iso(i.from.as_deref(), "from")?,
        to: day_or_iso(i.to.as_deref(), "to")?,
        kind: i.kind.clone(),
        ..Default::default()
    };
    let mut list = charges::all(pool, rk, &f).await?;
    if let Some(q) = i.place.as_deref().filter(|q| !q.trim().is_empty()) {
        list.retain(|c| matches_place(&c.place, q));
    }
    if i.uncosted_only == Some(true) {
        list.retain(|c| c.cost.is_none() && c.end_date.is_some());
    }
    match i.sort.as_deref().unwrap_or("newest") {
        "oldest" => list.sort_by_key(|c| c.start_date),
        "newest" => list.sort_by_key(|c| std::cmp::Reverse(c.start_date)),
        "most_expensive" => list.sort_by(|a, b| b.cost.unwrap_or(-1.0).total_cmp(&a.cost.unwrap_or(-1.0))),
        "most_energy" => list.sort_by(|a, b| b.energy_added_kwh.unwrap_or(0.0).total_cmp(&a.energy_added_kwh.unwrap_or(0.0))),
        "highest_price_per_kwh" => list.sort_by(|a, b| b.cost_per_kwh.unwrap_or(-1.0).total_cmp(&a.cost_per_kwh.unwrap_or(-1.0))),
        other => return Err(ToolError::Invalid(format!("unknown sort {other}"))),
    }
    let limit = i.limit.unwrap_or(15).clamp(1, 50) as usize;
    // Price suggestions / cost sources for the returned page only.
    let mut page: Vec<ChargeSummary> = list.iter().take(limit).cloned().collect();
    crate::dcfc::store::annotate(ctx.app_pool()?, &mut page).await;
    let kwh: f64 = list.iter().filter_map(|c| c.energy_added_kwh).sum();
    let cost: f64 = list.iter().filter_map(|c| c.cost).sum();
    let uncosted = list.iter().filter(|c| c.cost.is_none()).count();
    Ok(json!({
        "car_id": car,
        "currency": ctx.currency,
        "matched": list.len(),
        "totals": {"energy_added_kwh": r2(kwh), "cost": r2(cost), "sessions_without_cost": uncosted},
        "charges": page.iter().map(|c| charge_json(&ctx.privacy, c)).collect::<Vec<_>>(),
    })
    .into())
}

// ------------------------------------------------------------ stats

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatsIn {
    car_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    bucket: Option<String>,
}

fn stats_schema() -> Value {
    object(&[
        car_id_prop(),
        from_to_props()[0].clone(),
        from_to_props()[1].clone(),
        ("bucket", nullable_enum(&["day", "week", "month", "year"], "Time bucket; null = month")),
    ])
}

/// Keeps only the last `n` entries of an array member.
fn tail(v: &mut Value, key: &str, n: usize) {
    if let Some(a) = v.get_mut(key).and_then(Value::as_array_mut)
        && a.len() > n
    {
        a.drain(..a.len() - n);
    }
}

tool!(
    GetDriveStats,
    "get_drive_stats",
    "Drive stats",
    ToolKind::Read,
    "Driving statistics for a window: totals (drives, km, minutes, kWh, Wh/km, speeds), per-bucket series (last 24 \
     buckets), and efficiency by outside temperature (5 °C steps) and by average speed (10 km/h steps).",
    stats_schema(),
    drive_stats
);

async fn drive_stats(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: StatsIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let bucket = Bucket::parse(i.bucket.as_deref()).ok_or_else(|| ToolError::Invalid("bucket".into()))?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = DriveFilter {
        car_id: Some(car),
        from: day_or_iso(i.from.as_deref(), "from")?,
        to: day_or_iso(i.to.as_deref(), "to")?,
        ..Default::default()
    };
    let all = drives::all(pool, rk, &f).await?;
    let mut v = serde_json::to_value(drives::compute_stats(&all, bucket)).map_err(|_| ToolError::Failed("serialization".into()))?;
    tail(&mut v, "buckets", 24);
    Ok(json!({"car_id": car, "stats": v}).into())
}

tool!(
    GetChargeStats,
    "get_charge_stats",
    "Charge stats",
    ToolKind::Read,
    "Charging statistics for a window: totals (sessions, kWh added/used, cost, average cost per kWh, charger \
     efficiency, AC/DC/free kWh), per-bucket series (last 24 buckets), top locations by energy and SoC histograms. \
     Money is in the app currency.",
    stats_schema(),
    charge_stats
);

async fn charge_stats(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: StatsIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let bucket = Bucket::parse(i.bucket.as_deref()).ok_or_else(|| ToolError::Invalid("bucket".into()))?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = ChargeFilter {
        car_id: Some(car),
        from: day_or_iso(i.from.as_deref(), "from")?,
        to: day_or_iso(i.to.as_deref(), "to")?,
        ..Default::default()
    };
    let all = charges::all(pool, rk, &f).await?;
    let mut stats = charges::compute_stats(&all, bucket);
    for l in &mut stats.by_location {
        if l.geofence_id.is_none() {
            l.name = ctx.privacy.address(Some(&l.name)).unwrap_or_else(|| "Unknown place".into());
        }
    }
    let mut v = serde_json::to_value(stats).map_err(|_| ToolError::Failed("serialization".into()))?;
    tail(&mut v, "buckets", 24);
    Ok(json!({"car_id": car, "currency": ctx.currency, "stats": v}).into())
}

tool!(
    GetChargingNetworks,
    "get_charging_networks",
    "Charging networks",
    ToolKind::Read,
    "Charging sessions of a window grouped by charging network (Tesla Supercharger, EVgo, Electrify America, …, \
     Home, other AC, other DC): per network sessions, kWh, cost, cost per kWh and per session, free sessions, average \
     and peak power, average SoC start/end and its share of the window's cost and energy, plus a per-bucket series \
     (last 24 buckets). Money is in the app currency.",
    stats_schema(),
    charging_networks
);

async fn charging_networks(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: StatsIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let bucket = Bucket::parse(i.bucket.as_deref()).ok_or_else(|| ToolError::Invalid("bucket".into()))?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let f = ChargeFilter {
        car_id: Some(car),
        from: day_or_iso(i.from.as_deref(), "from")?,
        to: day_or_iso(i.to.as_deref(), "to")?,
        ..Default::default()
    };
    let all = crate::networks::store::classified(pool, ctx.st.app_db.as_ref(), rk, &f).await?;
    let mut v =
        serde_json::to_value(crate::networks::compute_networks(&all, bucket)).map_err(|_| ToolError::Failed("serialization".into()))?;
    // Stations carry addresses and coordinates: left out (privacy).
    if let Some(nets) = v.get_mut("networks").and_then(Value::as_array_mut) {
        for n in nets.iter_mut().filter_map(Value::as_object_mut) {
            n.remove("stations");
        }
    }
    tail(&mut v, "buckets", 24);
    Ok(json!({"car_id": car, "currency": ctx.currency, "networks": v}).into())
}

// ------------------------------------------------------------ heat map

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeatIn {
    car_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    metric: Option<String>,
    top_n: Option<i64>,
}

tool!(
    GetHeatmapSummary,
    "get_heatmap_summary",
    "Heat map",
    ToolKind::Read,
    "Summary of the energy heat map: the top H3 cells by energy consumed (metric `energy`) or by Wh/km (metric \
     `efficiency`, cells with ≥ 0.5 km driven), with cell centres, kWh, regen kWh, km and Wh/km. Cells are at most \
     ~1 km wide unless precise location sharing is on.",
    object(&[
        car_id_prop(),
        from_to_props()[0].clone(),
        from_to_props()[1].clone(),
        ("metric", nullable_enum(&["energy", "efficiency"], "Ranking; null = energy")),
        ("top_n", nullable("integer", "Cells returned, 1..25; null = 10")),
    ]),
    heatmap_summary
);

async fn heatmap_summary(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: HeatIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let metric = i.metric.as_deref().unwrap_or("energy");
    if !matches!(metric, "energy" | "efficiency") {
        return Err(ToolError::Invalid("metric must be energy or efficiency".into()));
    }
    let pool = ctx.pool()?;
    let res = AppSettings::load(&ctx.st.kv).await.heatmap_default_resolution.min(ctx.privacy.max_h3_resolution()).max(6);
    let mut agg = Aggregator::new(res).ok_or_else(|| ToolError::Failed("resolution".into()))?;
    let window = (day_or_iso(i.from.as_deref(), "from")?, day_or_iso(i.to.as_deref(), "to")?);
    heatmap::aggregate_car(pool, &mut agg, car, window, None).await?;
    let hm = agg.finish(metric);
    let mut cells = hm.cells.clone();
    if metric == "energy" {
        cells.sort_by(|a, b| b.kwh.total_cmp(&a.kwh));
    } else {
        cells.retain(|c| c.km >= 0.5 && c.wh_per_km.is_some());
        cells.sort_by(|a, b| b.wh_per_km.unwrap_or(0.0).total_cmp(&a.wh_per_km.unwrap_or(0.0)));
    }
    let top = i.top_n.unwrap_or(10).clamp(1, 25) as usize;
    let total_kwh: f64 = hm.cells.iter().map(|c| c.kwh).sum();
    let total_km: f64 = hm.cells.iter().map(|c| c.km).sum();
    let out: Vec<Value> = cells
        .iter()
        .take(top)
        .map(|c| {
            let centre = CellIndex::from_str(&c.h3).ok().map(LatLng::from);
            json!({
                "h3": c.h3,
                "latitude": centre.map(|l| ctx.privacy.coord(l.lat())),
                "longitude": centre.map(|l| ctx.privacy.coord(l.lng())),
                "kwh": r2(c.kwh), "regen_kwh": r2(c.regen_kwh), "km": r2(c.km), "wh_per_km": c.wh_per_km,
            })
        })
        .collect();
    Ok(json!({
        "car_id": car, "metric": metric, "resolution": hm.resolution, "drives": hm.drives, "cells_total": hm.cells.len(),
        "total_kwh": r2(total_kwh), "total_km": r2(total_km), "top_cells": out,
    })
    .into())
}

// ------------------------------------------------------------ geofences

tool!(
    ListGeofences,
    "list_geofences",
    "Geofences",
    ToolKind::Read,
    "All geofences: id, name, centre (rounded unless precise sharing is on), radius (m), billing type, cost per unit, \
     session fee, whether a time-of-use schedule is enabled (see get_geofence_schedules) and how many charges / \
     drive starts / drive ends are assigned to each.",
    object(&[]),
    list_geofences
);

async fn list_geofences(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let _: Empty = parse(input)?;
    let list = geofences::list(ctx.pool()?, ctx.app_pool()?).await?;
    let p = ctx.privacy;
    Ok(json!({
        "currency": ctx.currency,
        "geofences": list.iter().map(|g| compact(json!({
            "id": g.id, "name": g.name, "latitude": p.coord(g.latitude), "longitude": p.coord(g.longitude),
            "radius_m": g.radius, "billing_type": g.billing_type, "cost_per_unit": g.cost_per_unit,
            "session_fee": g.session_fee, "charges": g.stats.charges, "drives_start": g.stats.drives_start,
            "time_of_use_schedule": g.tariff.as_ref().map(|t| if t.enabled { "enabled" } else { "disabled" }),
            "drives_end": g.stats.drives_end,
        }))).collect::<Vec<_>>(),
    })
    .into())
}

// ------------------------------------------------------------ DCFC

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DcfcIn {
    status: Option<String>,
}

tool!(
    ListDcfcSuggestions,
    "list_dcfc_suggestions",
    "DCFC suggestions",
    ToolKind::Read,
    "DCFC Tracker price suggestions for DC sessions without a cost: charge id, station, network, distance, rate and \
     unit, session fee, suggested cost (USD), price basis/date and status (pending, accepted, rejected, auto, undone).",
    object(&[("status", nullable_enum(&["pending", "all"], "Which suggestions; null = pending"))]),
    dcfc_suggestions
);

async fn dcfc_suggestions(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: DcfcIn = parse(input)?;
    let pool = ctx.app_pool()?;
    if !ctx.st.dcfc.ensure_schema(pool, ctx.st.cfg.no_migrate).await {
        return Ok(json!({"suggestions": [], "note": "the DCFC Tracker integration is not set up"}).into());
    }
    let pending = i.status.as_deref() != Some("all");
    let list = crate::dcfc::store::list(pool, pending, 50).await?;
    Ok(json!({
        "currency": "USD",
        "suggestions": list.iter().map(|s| compact(json!({
            "charge_id": s.charge_id, "station": s.station_name, "network": s.network, "distance_m": s.distance_m,
            "unit": s.unit, "rate": s.rate, "session_fee": s.session_fee, "cost": s.cost, "status": s.status,
            "price_basis": s.price_basis, "price_captured_at": s.price_captured_at,
        }))).collect::<Vec<_>>(),
    })
    .into())
}

// ------------------------------------------------------------ compare

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareIn {
    car_id: Option<i64>,
    a_from: String,
    a_to: String,
    b_from: String,
    b_to: String,
}

tool!(
    ComparePeriods,
    "compare_periods",
    "Compare periods",
    ToolKind::Read,
    "Compares two date windows (A vs B): drives, km, kWh driven, Wh/km, charging sessions, kWh added, cost, average \
     cost per kWh and DC share, with absolute and percent changes (B relative to A).",
    object(&[
        car_id_prop(),
        ("a_from", typed("string", "Period A start (inclusive), YYYY-MM-DD or ISO-8601")),
        ("a_to", typed("string", "Period A end (exclusive)")),
        ("b_from", typed("string", "Period B start (inclusive)")),
        ("b_to", typed("string", "Period B end (exclusive)")),
    ]),
    compare_periods
);

async fn period(ctx: &ToolCtx, car: i64, from: &str, to: &str) -> Result<Value, ToolError> {
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let (f, t) = (day_or_iso(Some(from), "from")?, day_or_iso(Some(to), "to")?);
    let d = drives::all(pool, rk, &DriveFilter { car_id: Some(car), from: f, to: t, ..Default::default() }).await?;
    let c = charges::all(pool, rk, &ChargeFilter { car_id: Some(car), from: f, to: t, ..Default::default() }).await?;
    let ds = drives::compute_stats(&d, Bucket::Year).totals;
    let cs = charges::compute_stats(&c, Bucket::Year).totals;
    let dc_share = (cs.energy_added_kwh > 0.0).then(|| r2(cs.dc_kwh / cs.energy_added_kwh));
    Ok(json!({
        "from": from, "to": to,
        "drives": ds.drives, "distance_km": r2(ds.distance_km), "energy_kwh": r2(ds.energy_kwh), "efficiency_wh_km": ds.efficiency_wh_km,
        "charging_sessions": cs.sessions, "energy_added_kwh": r2(cs.energy_added_kwh), "cost": cs.cost.map(r2),
        "avg_cost_per_kwh": cs.avg_cost_per_kwh, "dc_share": dc_share,
    }))
}

async fn compare_periods(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: CompareIn = parse(input)?;
    let car = ctx.car(i.car_id).await?;
    let a = period(ctx, car, &i.a_from, &i.a_to).await?;
    let b = period(ctx, car, &i.b_from, &i.b_to).await?;
    let mut change = serde_json::Map::new();
    for k in ["drives", "distance_km", "energy_kwh", "efficiency_wh_km", "charging_sessions", "energy_added_kwh", "cost", "avg_cost_per_kwh"] {
        if let (Some(x), Some(y)) = (a[k].as_f64(), b[k].as_f64()) {
            let pct = (x.abs() > 1e-9).then(|| ((y - x) / x * 1000.0).round() / 10.0);
            change.insert(k.into(), json!({"delta": r2(y - x), "pct": pct}));
        }
    }
    Ok(json!({"car_id": car, "currency": ctx.currency, "a": a, "b": b, "change_b_vs_a": change}).into())
}

// ------------------------------------------------------------ explain

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExplainIn {
    drive_id: i64,
}

tool!(
    ExplainDriveEfficiency,
    "explain_drive_efficiency",
    "Efficiency analysis",
    ToolKind::Read,
    "Explains one drive's efficiency: the drive, the car's 90-day baseline Wh/km, the baseline at a similar outside \
     temperature and at a similar average speed, and estimated factors (cold/heat, speed, net climb, short trip, \
     cabin climate) with approximate Wh/km impact. Use the factors as evidence, not certainty.",
    object(&[("drive_id", typed("integer", "Drive id (from search_drives)"))]),
    explain
);

async fn explain(ctx: &ToolCtx, input: Value) -> Result<ToolOutput, ToolError> {
    let i: ExplainIn = parse(input)?;
    let pool = ctx.pool()?;
    let rk = db::range_kind(pool).await?;
    let d = drives::get(pool, rk, i.drive_id).await?.ok_or_else(|| ToolError::NotFound(format!("drive {}", i.drive_id)))?;
    let start = d.start_date.0;
    let base_drives = drives::all(
        pool,
        rk,
        &DriveFilter { car_id: Some(d.car_id), from: Some(start - chrono::Duration::days(90)), to: Some(start), ..Default::default() },
    )
    .await?;
    let stats = drives::compute_stats(&base_drives, Bucket::Year);
    let baseline = stats.totals.efficiency_wh_km;
    let km = d.distance_km.unwrap_or(0.0);
    let avg_speed = match d.duration_min {
        Some(m) if m > 0.0 => Some(km / (m / 60.0)),
        _ => None,
    };
    let temp_bucket = d.outside_temp_avg.map(|t| (t / 5.0).floor() * 5.0);
    let speed_bucket = avg_speed.map(|s| (s / 10.0).floor() * 10.0);
    let same_temp = temp_bucket.and_then(|tb| stats.efficiency_by_temp.iter().find(|e| e.temp_c == tb).map(|e| e.efficiency_wh_km));
    let same_speed = speed_bucket.and_then(|sb| stats.efficiency_by_speed.iter().find(|e| e.speed_kmh == sb).map(|e| e.efficiency_wh_km));

    let mut factors = Vec::<Value>::new();
    if let Some(t) = d.outside_temp_avg {
        if t < 10.0 {
            factors.push(json!({"factor": "cold", "detail": format!("{t:.0} °C outside: battery and cabin heating, denser air"),
                "estimated_wh_km": r1(Some((10.0 - t) * 3.0))}));
        } else if t > 30.0 {
            factors.push(json!({"factor": "heat", "detail": format!("{t:.0} °C outside: air conditioning and battery cooling"),
                "estimated_wh_km": r1(Some((t - 30.0) * 2.0))}));
        }
    }
    if let Some(s) = avg_speed
        && s > 90.0
    {
        factors.push(json!({"factor": "speed", "detail": format!("{s:.0} km/h average: aerodynamic drag grows with the square of speed"),
            "estimated_wh_km": r1(Some((s - 90.0) * 1.5))}));
    }
    if let (Some(up), Some(down)) = (d.ascent, d.descent)
        && km > 0.5
    {
        // ~2,000 kg × g × net climb, spread over the distance (regen recovers part of descents).
        let net = up - down;
        let wh_km = 2000.0 * 9.81 * net / 3600.0 / km;
        if wh_km.abs() > 5.0 {
            factors.push(json!({"factor": if net > 0.0 { "net_climb" } else { "net_descent" },
                "detail": format!("net elevation change {net:+.0} m over {km:.1} km"), "estimated_wh_km": r1(Some(wh_km))}));
        }
    }
    if km > 0.0 && km < 8.0 {
        factors.push(json!({"factor": "short_trip", "detail": format!("{km:.1} km: warm-up of cabin and battery weighs heavily on short trips"),
            "estimated_wh_km": null}));
    }
    if let (Some(inside), Some(outside)) = (d.inside_temp_avg, d.outside_temp_avg)
        && (inside - outside).abs() > 12.0
    {
        factors.push(json!({"factor": "cabin_climate", "detail": format!("cabin {inside:.0} °C vs {outside:.0} °C outside"), "estimated_wh_km": null}));
    }
    let delta_pct = match (d.efficiency_wh_km, baseline) {
        (Some(e), Some(b)) if b > 0.0 => Some(((e - b) / b * 1000.0).round() / 10.0),
        _ => None,
    };
    Ok(json!({
        "drive": drive_json(&ctx.privacy, &d),
        "baseline_90d_wh_km": baseline,
        "baseline_drives": stats.totals.drives,
        "same_temperature_baseline_wh_km": same_temp,
        "same_speed_baseline_wh_km": same_speed,
        "difference_vs_baseline_pct": delta_pct,
        "factors": factors,
    })
    .into())
}
