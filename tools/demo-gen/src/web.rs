//! Web demo dataset (`web/src/mocks/datasets/austin/`). See SCHEMA.md there.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::Result;
use chrono::TimeZone;
use h3o::{LatLng, Resolution};
use serde_json::{Value, json};

use crate::geo::{encode_polyline, haversine_km};
use crate::schedule::TZ;
use crate::sim::{ChargeSite, Sim};
use crate::sources::Sources;
use crate::summary::{Summary, purpose_name};

pub const SCHEMA_VERSION: u32 = 1;
pub const CAR_NAME: &str = "Demo";
pub const VIN: &str = "5YJ3E1EA0XF000000";

pub fn iso(t: i64) -> String {
    chrono::Utc.timestamp_opt(t, 0).unwrap().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
pub fn month_of(t: i64) -> String {
    TZ.timestamp_opt(t, 0).unwrap().format("%Y-%m").to_string()
}

/// Geofences: one per place, numbered in places.json order.
pub struct Geo {
    pub id: usize,
    pub place: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub radius: i32,
    pub cost_per_unit: Option<f64>,
}

pub fn geofences(s: &Sim, src: &Sources) -> Vec<Geo> {
    // centre on where the car actually parks (route end point), falling back to the place
    let mut parked: HashMap<String, (f64, f64)> = HashMap::new();
    for d in &s.drives {
        let p = &s.positions[d.pos.1 - 1];
        parked.entry(d.to.clone()).or_insert((p.lat, p.lon));
    }
    src.places
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (lat, lon) = parked.get(&p.id).copied().unwrap_or((p.lat, p.lon));
            let cost = if p.id == s.plan.home {
                Some(src.rates.home_per_kwh)
            } else if p.kind.contains("supercharger") {
                // time-of-use sites have no flat price: TeslaMate stores the session cost instead
                src.rates.sc_price(&p.id).tou.is_empty().then(|| src.rates.sc_price(&p.id).peak())
            } else if s.charges.iter().any(|c| c.place == p.id && c.site == ChargeSite::Campus) {
                Some(src.rates.ut_per_kwh)
            } else {
                None
            };
            Geo {
                id: i + 1,
                place: p.id.clone(),
                name: p.name.clone(),
                lat: (lat * 1e6).round() / 1e6,
                lon: (lon * 1e6).round() / 1e6,
                radius: if p.kind == "destination" || p.kind == "recreation" { 250 } else if p.kind.contains("campus") { 200 } else if p.kind == "dcfc" { p.radius_m.unwrap_or(50.0).round() as i32 } else { 80 },
                cost_per_unit: cost,
            }
        })
        .collect()
}

pub fn address_label(src: &Sources, place: &str) -> String {
    let p = src.place(place);
    if p.city.is_empty() { p.name.clone() } else { format!("{}, {}", p.name, p.city) }
}

fn place_obj(src: &Sources, geos: &[Geo], place: &str, lat: f64, lon: f64) -> Value {
    let g = geos.iter().find(|g| g.place == place && haversine_km(g.lat, g.lon, lat, lon) * 1000.0 <= g.radius as f64);
    json!({
        "address": address_label(src, place),
        "geofence_id": g.map(|g| g.id),
        "geofence_name": g.map(|g| g.name.clone()),
        "latitude": r6(lat),
        "longitude": r6(lon),
    })
}

/// Known charging networks (docs/API.md "Charging networks"): key, name, case-insensitive patterns.
const NETWORKS: &[(&str, &str, &[&str])] = &[
    ("tesla", "Tesla Supercharger", &["tesla", "supercharger"]),
    ("evgo", "EVgo", &["evgo"]),
    ("electrify_america", "Electrify America", &["electrify america"]),
    ("rivian", "Rivian Adventure Network", &["rivian"]),
    ("chargepoint", "ChargePoint", &["chargepoint"]),
    ("blink", "Blink", &["blink"]),
    ("ionna", "IONNA", &["ionna"]),
    ("mercedes", "Mercedes-Benz HPC", &["mercedes"]),
    ("bp_pulse", "bp pulse", &["bp pulse", "bppulse"]),
    ("shell_recharge", "Shell Recharge", &["shell recharge"]),
    ("evcs", "EVCS", &["evcs"]),
    ("francis", "Francis Energy", &["francis energy"]),
    ("walmart", "Walmart", &["walmart"]),
    ("pilot_flying_j", "Pilot Flying J", &["flying j", "pilot"]),
    ("circle_k", "Circle K", &["circle k"]),
];

fn known_network(text: &str, dc: bool) -> Option<(&'static str, &'static str)> {
    let t = text.to_lowercase();
    NETWORKS
        .iter()
        .filter(|(k, _, _)| dc || *k != "tesla")
        .find(|(_, _, pats)| pats.iter().any(|p| t.contains(p)))
        .map(|(k, n, _)| (*k, *n))
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let t: String = out.trim_matches('_').chars().take(40).collect();
    t.trim_end_matches('_').to_string()
}

/// A session's `NetworkRef`, by the ordered rules in docs/API.md (no Tesla bills in the demo).
pub fn network_ref(kind: &str, brand: Option<&str>, fast_type: Option<&str>, suggestion_network: Option<&str>, geofence: Option<&str>, station: Option<&str>) -> Value {
    let dc = kind == "dc";
    let r = |k: &str, n: &str, src: &str| json!({ "key": k, "name": n, "source": src });
    if dc && (brand.is_some_and(|b| b.eq_ignore_ascii_case("tesla")) || fast_type.is_some_and(|t| t.starts_with("Tesla"))) {
        return r("tesla", "Tesla Supercharger", "teslamate");
    }
    if let Some(n) = suggestion_network {
        return match known_network(n, true) {
            Some((k, name)) => r(k, name, "dcfc"),
            None => r(&slug(n), n, "dcfc"),
        };
    }
    if let Some((k, name)) = geofence.and_then(|g| known_network(g, dc)).or_else(|| station.and_then(|s| known_network(s, dc))) {
        return r(k, name, "name");
    }
    if dc {
        r("other_dc", "Other DC fast charging", "kind")
    } else if geofence.is_some_and(|g| g.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "home")) {
        r("home", "Home", "kind")
    } else {
        r("other_ac", "Other AC (Level 2)", "kind")
    }
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn delta(xs: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let mut prev = 0;
    xs.into_iter()
        .enumerate()
        .map(|(i, x)| {
            let d = if i == 0 { x } else { x - prev };
            prev = x;
            d
        })
        .collect()
}

pub fn write(s: &Sim, src: &Sources, sum: &Summary, out: &Path) -> Result<Vec<(String, u64)>> {
    std::fs::create_dir_all(out)?;
    // clear previous generated files
    for e in std::fs::read_dir(out)? {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == "json") {
            std::fs::remove_file(p)?;
        }
    }
    let geos = geofences(s, src);
    let eff = s.rated_eff;
    let files: std::cell::RefCell<Vec<(String, u64)>> = Default::default();
    let put = |name: &str, v: &Value, pretty: bool| -> Result<()> {
        let txt = if pretty { serde_json::to_string_pretty(v)? } else { serde_json::to_string(v)? };
        std::fs::write(out.join(name), &txt)?;
        files.borrow_mut().push((name.to_string(), txt.len() as u64));
        Ok(())
    };

    // ---- places + geofences
    let places: Vec<Value> = src
        .places
        .iter()
        .map(|p| {
            let g = geos.iter().find(|g| g.place == p.id).unwrap();
            json!({
                "id": p.id, "name": p.name, "kind": p.kind, "address": address_label(src, &p.id), "street": p.address,
                "latitude": r6(p.lat), "longitude": r6(p.lon), "geofence_id": g.id,
            })
        })
        .collect();
    let geofences: Vec<Value> = geos
        .iter()
        .map(|g| {
            json!({
                "id": g.id, "name": g.name, "place_id": g.place, "latitude": g.lat, "longitude": g.lon, "radius": g.radius,
                "billing_type": "per_kwh", "cost_per_unit": g.cost_per_unit, "session_fee": null,
            })
        })
        .collect();
    put("places.json", &json!({ "places": places, "geofences": geofences }), true)?;

    // ---- routes actually driven
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for d in &s.drives {
        *used.entry(d.route_id.clone()).or_default() += 1;
    }
    let routes: Vec<Value> = src
        .routes
        .values()
        .filter(|r| used.contains_key(&r.id))
        .map(|r| {
            let pts: Vec<(f64, f64)> = r.pts.iter().map(|p| (p.lat, p.lon)).collect();
            json!({
                "id": r.id, "from": r.from, "to": r.to, "distance_km": (r.distance_km * 1000.0).round() / 1000.0,
                "duration_s": r.duration_s.round(), "drives": used[&r.id], "polyline": encode_polyline(&pts),
                "elevation_m": delta(r.pts.iter().map(|p| p.elev.round() as i64)),
            })
        })
        .collect::<Vec<_>>();
    let mut routes = routes;
    routes.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    put("routes.json", &json!({ "encoding": "polyline: Google encoded polyline, precision 5; elevation_m: delta-encoded integers", "routes": routes }), false)?;

    // ---- drives
    let drives: Vec<Value> = s
        .drives
        .iter()
        .map(|d| {
            let a = &s.positions[d.pos.0];
            let b = &s.positions[d.pos.1 - 1];
            let energy = (d.start_rated - d.end_rated) * eff;
            json!({
                "id": d.id, "car_id": 1, "start_date": iso(d.start), "end_date": iso(d.end),
                "duration_min": ((d.end - d.start) as f64 / 60.0).round() as i64,
                "start": place_obj(src, &geos, &d.from, a.lat, a.lon),
                "end": place_obj(src, &geos, &d.to, b.lat, b.lon),
                "distance_km": (d.distance_km * 1000.0).round() / 1000.0,
                "speed_max": d.speed_max, "power_max": d.power_max, "power_min": d.power_min,
                "start_battery_level": d.start_level, "end_battery_level": d.end_level,
                "start_range_km": d.start_rated, "end_range_km": d.end_rated,
                "energy_kwh": r2(energy),
                "efficiency_wh_km": if d.distance_km > 0.0 { Some((energy * 1000.0 / d.distance_km * 10.0).round() / 10.0) } else { None },
                "outside_temp_avg": d.outside_avg, "inside_temp_avg": d.inside_avg,
                "ascent": d.ascent, "descent": d.descent,
                // extras (not in DriveSummary)
                "start_km": (d.start_km * 1000.0).round() / 1000.0, "end_km": (d.end_km * 1000.0).round() / 1000.0,
                "start_ideal_range_km": d.start_ideal, "end_ideal_range_km": d.end_ideal,
                "from": d.from, "to": d.to, "route_id": d.route_id, "purpose": purpose_name(d.purpose),
                "preconditioned": d.preconditioned, "samples": d.pos.1 - d.pos.0, "month": month_of(d.start),
                "tpms_end": d.tpms_end,
            })
        })
        .collect();
    put("drives.json", &json!({ "drives": drives }), false)?;

    // ---- charges
    let charges: Vec<Value> = s
        .charges
        .iter()
        .map(|c| {
            let dc = c.site.is_dc();
            let tesla = c.site == ChargeSite::Supercharger;
            let gid = geos.iter().find(|g| g.place == c.place).map(|g| g.id);
            let place = place_obj(src, &geos, &c.place, c.lat, c.lon);
            let brand = if tesla { Some("Tesla") } else { None };
            let fast_type = if tesla { Some("Tesla") } else if dc { Some("CCS") } else { None };
            // non-Tesla DC: the DCFC Tracker suggestion that priced the session (auto-applied)
            let dcfc = if c.site == ChargeSite::Dcfc { src.rates.dcfc.get(&c.place) } else { None };
            let suggestion = dcfc.map(|d| {
                json!({ "cost": c.cost, "rate": c.dcfc_rate, "unit": "kWh", "station_name": d.station_name, "network": d.network, "status": "auto", "converted": null })
            });
            let network = network_ref(
                if dc { "dc" } else { "ac" },
                brand,
                fast_type,
                dcfc.map(|d| d.network.as_str()),
                place["geofence_name"].as_str(),
                dcfc.map(|d| d.station_name.as_str()),
            );
            let cost_source = if dcfc.is_some() {
                "dcfc"
            } else if geos.iter().any(|g| Some(g.id) == gid && g.cost_per_unit.is_some()) {
                "geofence"
            } else {
                "teslamate"
            };
            json!({
                "id": c.id, "car_id": 1, "start_date": iso(c.start), "end_date": iso(c.end),
                "duration_min": ((c.end - c.start) as f64 / 60.0).round() as i64,
                "place": place,
                "kind": if dc { "dc" } else { "ac" },
                "fast_charger_brand": brand,
                "energy_added_kwh": c.added, "energy_used_kwh": c.used,
                "charger_efficiency": (c.added / c.used * 1000.0).round() / 1000.0,
                "start_battery_level": c.start_level, "end_battery_level": c.end_level,
                "start_range_km": c.start_rated, "end_range_km": c.end_rated,
                "power_max_kw": c.power_max, "outside_temp_avg": c.outside_avg,
                "cost": c.cost, "cost_per_kwh": (c.cost / c.added * 1000.0).round() / 1000.0,
                "cost_source": cost_source, "price_suggestion": suggestion, "tesla_bill": null, "network": network,
                // extras
                "place_id": c.place, "geofence_id": gid, "site": match c.site { ChargeSite::Home => "home", ChargeSite::Campus => "campus", ChargeSite::Supercharger => "supercharger", ChargeSite::Dcfc => "dcfc" },
                "rate_per_kwh": c.rate, "charge_limit_soc": c.limit_soc, "complete": c.complete,
                "fast_charger_type": fast_type,
                "start_ideal_range_km": c.start_ideal, "end_ideal_range_km": c.end_ideal,
                "samples": c.samples.1 - c.samples.0, "month": month_of(c.start),
            })
        })
        .collect();
    put("charges.json", &json!({ "charges": charges }), false)?;

    // ---- states + updates
    let rows: Vec<Value> = s.states.iter().map(|x| json!([x.start, x.end, x.state.name()])).collect();
    let updates: Vec<Value> = s.updates.iter().map(|u| json!({ "start_date": iso(u.start), "end_date": iso(u.end), "version": u.version })).collect();
    put(
        "states.json",
        &json!({
            "columns": ["start_unix_s", "end_unix_s", "state"],
            "note": "driving/charging/updating are online in TeslaMate's states table",
            "states": rows, "updates": updates, "initial_version": s.first_version,
        }),
        false,
    )?;

    // ---- per-month positions, charge samples, heatmaps
    let mut months: BTreeMap<String, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for (i, d) in s.drives.iter().enumerate() {
        months.entry(month_of(d.start)).or_default().0.push(i);
    }
    for (i, c) in s.charges.iter().enumerate() {
        months.entry(month_of(c.start)).or_default().1.push(i);
    }
    let mut month_meta = vec![];
    for (m, (ds, cs)) in &months {
        let pd: Vec<Value> = ds
            .iter()
            .map(|&i| {
                let d = &s.drives[i];
                let ps = &s.positions[d.pos.0..d.pos.1];
                json!({
                    "id": d.id, "n": ps.len(),
                    "c": [
                        delta(ps.iter().map(|p| p.t)),
                        delta(ps.iter().map(|p| (p.lat * 1e5).round() as i64)),
                        delta(ps.iter().map(|p| (p.lon * 1e5).round() as i64)),
                        delta(ps.iter().map(|p| p.speed.unwrap_or(0) as i64)),
                        delta(ps.iter().map(|p| p.power as i64)),
                        delta(ps.iter().map(|p| p.elev as i64)),
                        delta(ps.iter().map(|p| p.battery_level as i64)),
                        delta(ps.iter().map(|p| (p.odometer * 100.0).round() as i64)),
                        delta(ps.iter().map(|p| (p.rated * 100.0).round() as i64)),
                        delta(ps.iter().map(|p| (p.outside * 10.0).round() as i64)),
                        delta(ps.iter().map(|p| (p.inside * 10.0).round() as i64)),
                    ]
                })
            })
            .collect();
        put(
            &format!("positions-{m}.json"),
            &json!({
                "month": m,
                "columns": ["t", "lat", "lon", "speed", "power", "elevation", "battery_level", "odometer", "rated_range", "outside_temp", "inside_temp"],
                "scale": [1, 100000, 100000, 1, 1, 1, 1, 100, 100, 10, 10],
                "drives": pd,
            }),
            false,
        )?;
        let cd: Vec<Value> = cs
            .iter()
            .map(|&i| {
                let c = &s.charges[i];
                let ss = &s.csamples[c.samples.0..c.samples.1];
                json!({
                    "id": c.id, "n": ss.len(),
                    "c": [
                        delta(ss.iter().map(|x| x.t)),
                        delta(ss.iter().map(|x| x.level as i64)),
                        delta(ss.iter().map(|x| x.power as i64)),
                        delta(ss.iter().map(|x| x.voltage as i64)),
                        delta(ss.iter().map(|x| x.current as i64)),
                        delta(ss.iter().map(|x| (x.added * 100.0).round() as i64)),
                        delta(ss.iter().map(|x| (x.rated * 100.0).round() as i64)),
                        delta(ss.iter().map(|x| (x.outside * 10.0).round() as i64)),
                        delta(ss.iter().map(|x| (x.ttf_h * 60.0).round() as i64)),
                    ]
                })
            })
            .collect();
        put(
            &format!("charge-samples-{m}.json"),
            &json!({
                "month": m,
                "columns": ["t", "battery_level", "charger_power", "charger_voltage", "charger_actual_current", "charge_energy_added", "rated_range", "outside_temp", "time_to_full_min"],
                "scale": [1, 1, 1, 1, 1, 100, 100, 10, 1],
                "charges": cd,
            }),
            false,
        )?;
        let hm = heatmaps(s, ds);
        put(&format!("heatmap-{m}.json"), &hm, false)?;
        month_meta.push(json!({ "month": m, "drives": ds.len(), "charges": cs.len(),
            "positions": ds.iter().map(|&i| s.drives[i].pos.1 - s.drives[i].pos.0).sum::<usize>() }));
    }

    // ---- meta
    let total: u64 = files.borrow().iter().map(|f| f.1).sum();
    let meta = json!({
        "schema_version": SCHEMA_VERSION,
        "generator": "tools/demo-gen",
        "seed": s.seed,
        "timezone": "America/Chicago",
        "span": { "start": iso(s.start), "end": iso(s.end) },
        "units": "metric (km, km/h, kWh, kW, °C, bar); money USD",
        "car": {
            "id": 1, "name": CAR_NAME, "model": "3", "trim_badging": src.vehicle.trim_badging,
            "marketing_name": src.vehicle.trim, "year": src.vehicle.year,
            "vin": format!("***********{}", &VIN[VIN.len() - 6..]),
            "efficiency": (eff * 1e6).round() / 1e6,
            "exterior_color": "MidnightSilver", "wheel_type": "Pinwheel18", "free_supercharging": false,
            "battery_capacity_kwh": r2(s.capacity_end),
            "usable_capacity_new_kwh": src.vehicle.usable_kwh_new, "rated_range_new_km": src.vehicle.rated_range_km_new,
            "capacity_start_kwh": r2(s.capacity_start), "capacity_end_kwh": r2(s.capacity_end),
        },
        "persona": "Fictional UT Austin student (18–23): part-time Starbucks barista, gym most evenings, slightly heavy foot. All people and the home location are invented.",
        "settings": { "unit_of_length": "mi", "unit_of_temperature": "F", "preferred_range": "rated", "unit_of_pressure": "psi", "currency": "USD" },
        "rates": { "home_per_kwh": src.rates.home_per_kwh, "home_name": src.rates.home_name, "campus_per_kwh": src.rates.ut_per_kwh, "campus_name": src.rates.ut_name, "superchargers": src.rates.superchargers },
        "sources": ["places.json", "routes.json", "weather.json", "rates.json", "vehicle.json", "calendar.json"],
        "attribution": src.attribution,
        "trips": s.plan.trips,
        "months": month_meta,
        "summary": sum,
        "files_total_bytes": total,
    });
    put("meta.json", &meta, true)?;
    Ok(files.into_inner())
}

/// Same algorithm as backend/src/heatmap.rs, on the values TeslaMate stores
/// (6-decimal coordinates, integer kW), for drives starting in the month.
pub fn heatmaps(s: &Sim, drive_idx: &[usize]) -> Value {
    let mut res_map = serde_json::Map::new();
    let mut bounds: Option<[f64; 4]> = None;
    for res in 6u8..=11 {
        let r = Resolution::try_from(res).unwrap();
        let mut cells: HashMap<h3o::CellIndex, (f64, f64, f64, u64)> = HashMap::new();
        for &i in drive_idx {
            let d = &s.drives[i];
            let ps = &s.positions[d.pos.0..d.pos.1];
            for w in ps.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                let dt = (b.t - a.t) as f64;
                let (la, lo, lb, lob) = (r6(a.lat), r6(a.lon), r6(b.lat), r6(b.lon));
                let km = haversine_km(la, lo, lb, lob);
                if dt <= 0.0 || dt > 60.0 || km > 2.0 {
                    continue;
                }
                let kwh = (a.power + b.power) as f64 / 2.0 * dt / 3600.0;
                let (ml, mo) = ((la + lb) / 2.0, (lo + lob) / 2.0);
                let cell = LatLng::new(ml, mo).unwrap().to_cell(r);
                let e = cells.entry(cell).or_default();
                if kwh >= 0.0 { e.0 += kwh } else { e.1 -= kwh }
                e.2 += km;
                e.3 += 1;
                if res == 6 {
                    for (lat, lon) in [(la, lo), (lb, lob)] {
                        let bb = bounds.get_or_insert([lon, lat, lon, lat]);
                        bb[0] = bb[0].min(lon);
                        bb[1] = bb[1].min(lat);
                        bb[2] = bb[2].max(lon);
                        bb[3] = bb[3].max(lat);
                    }
                }
            }
        }
        let mut v: Vec<(String, (f64, f64, f64, u64))> = cells.into_iter().map(|(c, a)| (c.to_string(), a)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        let max_wh = v.iter().map(|x| (x.1.0 * 1000.0).round() as i64).max().unwrap_or(0);
        let rows: Vec<Value> = v
            .into_iter()
            .map(|(h, (k, rg, km, n))| json!([h, (k * 1000.0).round() as i64, (rg * 1000.0).round() as i64, (km * 1000.0).round() as i64, n]))
            .collect();
        res_map.insert(res.to_string(), json!({ "max_wh": max_wh, "cells": rows }));
    }
    json!({
        "drives": drive_idx.len(),
        "bounds": bounds,
        "columns": ["h3", "consumed_wh", "regen_wh", "meters", "samples"],
        "resolutions": res_map,
    })
}

#[cfg(test)]
mod tests {
    use super::network_ref;

    fn k(kind: &str, brand: Option<&str>, ty: Option<&str>, sugg: Option<&str>, geo: Option<&str>) -> (String, String) {
        let v = network_ref(kind, brand, ty, sugg, geo, None);
        (v["key"].as_str().unwrap().to_string(), v["source"].as_str().unwrap().to_string())
    }
    fn s(a: &str, b: &str) -> (String, String) {
        (a.to_string(), b.to_string())
    }

    #[test]
    fn network_rules_in_order() {
        assert_eq!(k("dc", Some("Tesla"), Some("Tesla"), None, Some("Supercharger Waco")), s("tesla", "teslamate"));
        assert_eq!(k("dc", None, Some("CCS"), Some("EVgo"), Some("Tesla lot")), s("evgo", "dcfc"));
        assert_eq!(k("dc", None, Some("CCS"), Some("Mercedes-Benz HPC"), None), s("mercedes", "dcfc"));
        assert_eq!(k("dc", None, Some("CCS"), Some("Some New Net!"), None), s("some_new_net", "dcfc"));
        assert_eq!(k("dc", None, Some("CCS"), None, Some("Electrify America — Hancock")), s("electrify_america", "name"));
        assert_eq!(k("ac", None, None, None, Some("Tesla destination")), s("other_ac", "kind"));
        assert_eq!(k("dc", None, Some("CCS"), None, Some("Somewhere")), s("other_dc", "kind"));
        assert_eq!(k("ac", None, None, None, Some("Home")), s("home", "kind"));
        assert_eq!(k("ac", None, None, None, Some("Homestead Mall")), s("other_ac", "kind"));
        assert_eq!(k("ac", None, None, None, Some("UT Austin Manor Garage (MAG) EV charging")), s("other_ac", "kind"));
    }
}
