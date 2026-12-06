//! RivianMate rows → AVD records. Pure functions (unit-tested here).
//!
//! RivianMate stores SI units already (km, m, kWh, kW, °C, percent), so most of this is renaming;
//! the rest is documented per field in docs/API.md "RivianMate → AVD".

use chrono::{DateTime, Utc};

use crate::connectivity::avd::{BatterySample, Charge, ChargeKind, ChargePoint, Drive, Position, State, StateSpan, Vehicle};

/// A charge whose peak power is above this is DC fast charging (AC tops out at 19.2 kW in the US,
/// 22 kW in Europe).
const DC_ABOVE_KW: f64 = 22.5;

// ------------------------------------------------------------------ source rows

#[derive(Clone, Debug, Default)]
pub struct RmVehicle {
    pub id: String,
    pub seq: i32,
    pub vin: String,
    pub name: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub model_year: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct RmDrive {
    pub id: i64,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub start_lat: Option<f64>,
    pub start_lon: Option<f64>,
    pub end_lat: Option<f64>,
    pub end_lon: Option<f64>,
    pub distance_km: Option<f64>,
    pub start_mileage_m: Option<f64>,
    pub end_mileage_m: Option<f64>,
    pub start_battery: Option<f64>,
    pub end_battery: Option<f64>,
    pub battery_capacity_kwh: Option<f64>,
    pub elevation_gain_m: Option<f64>,
    pub start_range_km: Option<f64>,
    pub end_range_km: Option<f64>,
    pub start_place: Option<String>,
    pub start_address: Option<String>,
    pub end_place: Option<String>,
    pub end_address: Option<String>,
    pub avg_outside_temp_c: Option<f64>,
    /// `max(location_points.speed_kmh)` of the drive.
    pub max_speed_kmh: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct RmPoint {
    pub ts: DateTime<Utc>,
    pub lat: f64,
    pub lon: f64,
    pub speed_kmh: Option<f64>,
    pub bearing: Option<f64>,
    pub altitude: Option<f64>,
    pub drive_id: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct RmCharge {
    pub id: i64,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub charger_type: Option<String>,
    pub start_soc: Option<f64>,
    pub end_soc: Option<f64>,
    pub energy_kwh: Option<f64>,
    pub pack_kwh: Option<f64>,
    pub range_added_km: Option<f64>,
    pub avg_power_kw: Option<f64>,
    pub max_power_kw: Option<f64>,
    pub cost: Option<f64>,
    pub currency: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub vendor: Option<String>,
    pub city: Option<String>,
    pub is_home_charger: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct RmCurvePoint {
    pub session_id: i64,
    pub source: String,
    pub ts: DateTime<Utc>,
    pub power_kw: Option<f64>,
    pub soc: Option<f64>,
}

/// One row of `state_changes` joined with `state_fields.name`.
#[derive(Clone, Debug)]
pub struct RmStateChange {
    pub field: String,
    pub at: DateTime<Utc>,
    pub num: Option<f64>,
    pub value: Option<String>,
}

// ------------------------------------------------------------------ conversions

pub fn vehicle(v: &RmVehicle) -> Vehicle {
    Vehicle {
        source_id: v.id.clone(),
        vin: Some(v.vin.clone()),
        name: v.name.clone(),
        make: Some(v.make.clone().unwrap_or_else(|| "Rivian".into())),
        model: v.model.clone(),
        model_year: v.model_year,
    }
}

fn pair(a: Option<f64>, b: Option<f64>) -> Option<(f64, f64)> {
    Some((a?, b?))
}

/// "Place, address" when both are known and differ, else whichever is known.
fn place(name: &Option<String>, address: &Option<String>) -> Option<String> {
    match (name.as_deref().filter(|s| !s.is_empty()), address.as_deref().filter(|s| !s.is_empty())) {
        (Some(n), Some(a)) if !a.starts_with(n) => Some(format!("{n}, {a}")),
        (_, Some(a)) => Some(a.to_string()),
        (Some(n), None) => Some(n.to_string()),
        (None, None) => None,
    }
}

/// Energy used on a drive: the SoC drop times the pack capacity Rivian reported at the start.
/// `None` when either is unknown or the SoC went up (regen downhill, a reading glitch).
pub fn drive_energy_kwh(start_soc: Option<f64>, end_soc: Option<f64>, capacity_kwh: Option<f64>) -> Option<f64> {
    let drop = start_soc? - end_soc?;
    let cap = capacity_kwh.filter(|c| *c > 0.0)?;
    (drop >= 0.0).then(|| drop / 100.0 * cap)
}

pub fn drive(d: &RmDrive) -> Drive {
    Drive {
        source_id: d.id,
        started_at: d.started_at,
        ended_at: d.ended_at,
        distance_km: d.distance_km,
        start_odometer_km: d.start_mileage_m.map(|m| m / 1000.0),
        end_odometer_km: d.end_mileage_m.map(|m| m / 1000.0),
        start_soc: d.start_battery,
        end_soc: d.end_battery,
        start_range_km: d.start_range_km,
        end_range_km: d.end_range_km,
        energy_kwh: drive_energy_kwh(d.start_battery, d.end_battery, d.battery_capacity_kwh),
        max_speed_kmh: d.max_speed_kmh,
        outside_temp_avg_c: d.avg_outside_temp_c,
        elevation_gain_m: d.elevation_gain_m,
        start: pair(d.start_lat, d.start_lon),
        end: pair(d.end_lat, d.end_lon),
        start_address: place(&d.start_place, &d.start_address),
        end_address: place(&d.end_place, &d.end_address),
    }
}

pub fn position(p: &RmPoint) -> Position {
    Position {
        at: p.ts,
        lat: p.lat,
        lon: p.lon,
        speed_kmh: p.speed_kmh,
        heading_deg: p.bearing,
        elevation_m: p.altitude,
        drive_source_id: p.drive_id,
    }
}

/// AC or DC from the session's peak (else average) power; `None` when no power is known.
pub fn charge_kind(max_kw: Option<f64>, avg_kw: Option<f64>) -> Option<ChargeKind> {
    let kw = max_kw.or(avg_kw)?;
    Some(if kw > DC_ABOVE_KW { ChargeKind::Dc } else { ChargeKind::Ac })
}

pub fn charge(s: &RmCharge) -> Charge {
    // RivianMate: energy_kwh = what the vehicle took in (pack + battery heating/cooling),
    // pack_kwh = what went into the pack. AVD: used = drawn, added = stored.
    let added = s.pack_kwh.or(s.energy_kwh);
    let network = s.vendor.clone().or_else(|| (s.charger_type.as_deref() == Some("rivian_charger")).then(|| "Rivian".to_string()));
    Charge {
        source_id: s.id,
        started_at: s.started_at,
        ended_at: s.ended_at,
        energy_added_kwh: added,
        energy_used_kwh: s.energy_kwh,
        start_soc: s.start_soc,
        end_soc: s.end_soc,
        range_added_km: s.range_added_km,
        avg_power_kw: s.avg_power_kw,
        max_power_kw: s.max_power_kw,
        kind: charge_kind(s.max_power_kw, s.avg_power_kw),
        location: pair(s.lat, s.lon),
        address: s.city.clone(),
        network,
        is_home: s.is_home_charger,
        cost: s.cost,
        currency: s.currency.clone(),
    }
}

/// RivianMate keeps several curve series per session; the best measured one wins.
/// `forecast` is a projection, never a reading, and is never used.
const CURVE_PREFERENCE: &[&str] = &["observed", "push_live", "graph", "push_chart", "roamer", "electrafi", "legacy"];

fn curve_rank(source: &str) -> Option<usize> {
    CURVE_PREFERENCE.iter().position(|s| *s == source)
}

/// One curve per session: the points of its best-ranked source, in time order.
pub fn charge_points(points: &[RmCurvePoint]) -> Vec<ChargePoint> {
    use std::collections::BTreeMap;
    let mut best: BTreeMap<i64, usize> = BTreeMap::new();
    for p in points {
        if let Some(r) = curve_rank(&p.source) {
            best.entry(p.session_id).and_modify(|b| *b = (*b).min(r)).or_insert(r);
        }
    }
    let mut out: Vec<ChargePoint> = points
        .iter()
        .filter(|p| curve_rank(&p.source).is_some() && best.get(&p.session_id) == curve_rank(&p.source).as_ref())
        .map(|p| ChargePoint { charge_source_id: p.session_id, at: p.ts, power_kw: p.power_kw, soc: p.soc })
        .collect();
    out.sort_by_key(|p| (p.charge_source_id, p.at));
    out.dedup_by_key(|p| (p.charge_source_id, p.at));
    out
}

/// RivianMate `powerState` → AVD state. `sleep` is asleep; `standby`, `ready`, `go` and
/// `vehicle_reset` are online (awake and reporting). Unknown values are ignored.
pub fn power_state(v: &str) -> Option<State> {
    match v {
        "sleep" => Some(State::Asleep),
        "standby" | "ready" | "go" | "vehicle_reset" => Some(State::Online),
        _ => None,
    }
}

/// `powerState` changes (time order) → spans. Consecutive changes that map to the same state
/// merge; each span ends where the next starts; the last one stays open.
pub fn state_spans(changes: &[RmStateChange]) -> Vec<StateSpan> {
    let mut out: Vec<StateSpan> = Vec::new();
    for c in changes.iter().filter(|c| c.field == "powerState") {
        let Some(s) = c.value.as_deref().and_then(power_state) else { continue };
        if let Some(last) = out.last_mut() {
            if last.state == s {
                continue;
            }
            last.ended_at = Some(c.at);
        }
        out.push(StateSpan { started_at: c.at, ended_at: None, state: s });
    }
    out
}

/// Battery fields read from `state_changes`.
pub const BATTERY_FIELDS: &[&str] = &["batteryLevel", "distanceToEmpty", "batteryCapacity", "vehicleMileage"];

/// Battery change log (time order) → one sample per timestamp with every field carried forward.
/// `initial` holds each field's last value before the window (same row type).
pub fn battery_samples(initial: &[RmStateChange], changes: &[RmStateChange]) -> Vec<BatterySample> {
    let mut cur = BatterySample::default();
    let apply = |s: &mut BatterySample, c: &RmStateChange| match c.field.as_str() {
        "batteryLevel" => s.soc = c.num,
        "distanceToEmpty" => s.range_km = c.num,
        "batteryCapacity" => s.capacity_kwh = c.num,
        "vehicleMileage" => s.odometer_km = c.num.map(|m| m / 1000.0),
        _ => {}
    };
    for c in initial {
        apply(&mut cur, c);
    }
    let mut out: Vec<BatterySample> = Vec::new();
    for c in changes {
        if !BATTERY_FIELDS.contains(&c.field.as_str()) {
            continue;
        }
        apply(&mut cur, c);
        cur.at = c.at;
        match out.last_mut() {
            Some(last) if last.at == c.at => *last = cur.clone(),
            _ => out.push(cur.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 2, 8, 0, 0).unwrap() + chrono::Duration::minutes(min)
    }

    fn sc(field: &str, min: i64, num: Option<f64>, value: Option<&str>) -> RmStateChange {
        RmStateChange { field: field.into(), at: t(min), num, value: value.map(String::from) }
    }

    #[test]
    fn drive_units_and_energy() {
        let d = drive(&RmDrive {
            id: 7,
            started_at: t(0),
            ended_at: Some(t(30)),
            start_mileage_m: Some(12_345_000.0),
            end_mileage_m: Some(12_385_500.0),
            start_battery: Some(80.0),
            end_battery: Some(70.0),
            battery_capacity_kwh: Some(130.0),
            start_lat: Some(37.77),
            start_lon: Some(-122.42),
            end_lat: None,
            end_lon: Some(-122.4),
            start_place: Some("Home".into()),
            start_address: Some("1 Demo St, San Francisco, CA".into()),
            end_address: Some("Demo Market, San Francisco, CA".into()),
            end_place: Some("Demo Market".into()),
            ..Default::default()
        });
        assert_eq!(d.start_odometer_km, Some(12_345.0));
        assert_eq!(d.end_odometer_km, Some(12_385.5));
        assert!((d.energy_kwh.unwrap() - 13.0).abs() < 1e-9);
        assert_eq!(d.start, Some((37.77, -122.42)));
        assert_eq!(d.end, None, "half a coordinate is no coordinate");
        assert_eq!(d.start_address.as_deref(), Some("Home, 1 Demo St, San Francisco, CA"));
        assert_eq!(d.end_address.as_deref(), Some("Demo Market, San Francisco, CA"), "no repeated place name");
    }

    #[test]
    fn drive_energy_needs_a_drop_and_a_capacity() {
        assert_eq!(drive_energy_kwh(Some(50.0), Some(51.0), Some(100.0)), None);
        assert_eq!(drive_energy_kwh(Some(50.0), Some(40.0), None), None);
        assert_eq!(drive_energy_kwh(Some(50.0), Some(40.0), Some(0.0)), None);
        assert_eq!(drive_energy_kwh(None, Some(40.0), Some(100.0)), None);
        assert_eq!(drive_energy_kwh(Some(50.0), Some(50.0), Some(100.0)), Some(0.0));
    }

    #[test]
    fn charge_kind_and_energy() {
        assert_eq!(charge_kind(Some(11.5), None), Some(ChargeKind::Ac));
        assert_eq!(charge_kind(Some(19.2), Some(18.0)), Some(ChargeKind::Ac));
        assert_eq!(charge_kind(Some(210.0), Some(120.0)), Some(ChargeKind::Dc));
        assert_eq!(charge_kind(None, Some(60.0)), Some(ChargeKind::Dc));
        assert_eq!(charge_kind(None, None), None);
        let c = charge(&RmCharge {
            id: 3,
            started_at: t(0),
            charger_type: Some("rivian_charger".into()),
            energy_kwh: Some(52.0),
            pack_kwh: Some(50.0),
            max_power_kw: Some(200.0),
            ..Default::default()
        });
        assert_eq!(c.energy_added_kwh, Some(50.0));
        assert_eq!(c.energy_used_kwh, Some(52.0));
        assert_eq!(c.kind, Some(ChargeKind::Dc));
        assert_eq!(c.network.as_deref(), Some("Rivian"));
        // Without the pack figure, added falls back to the total.
        let c = charge(&RmCharge { id: 4, started_at: t(0), energy_kwh: Some(9.0), vendor: Some("EVgo".into()), ..Default::default() });
        assert_eq!(c.energy_added_kwh, Some(9.0));
        assert_eq!(c.network.as_deref(), Some("EVgo"));
    }

    #[test]
    fn curve_uses_best_source_per_session_and_never_forecast() {
        let p = |s: i64, src: &str, m: i64, kw: f64| RmCurvePoint { session_id: s, source: src.into(), ts: t(m), power_kw: Some(kw), soc: None };
        let pts = vec![
            p(1, "graph", 0, 1.0),
            p(1, "observed", 1, 2.0),
            p(1, "observed", 0, 3.0),
            p(1, "forecast", 5, 99.0),
            p(2, "legacy", 0, 4.0),
            p(2, "forecast", 1, 99.0),
            p(3, "forecast", 0, 99.0),
            p(3, "something_new", 0, 99.0),
        ];
        let out = charge_points(&pts);
        let got: Vec<(i64, f64)> = out.iter().map(|c| (c.charge_source_id, c.power_kw.unwrap())).collect();
        assert_eq!(got, vec![(1, 3.0), (1, 2.0), (2, 4.0)]);
    }

    #[test]
    fn power_states_merge_into_spans() {
        let ch = vec![
            sc("powerState", 0, None, Some("sleep")),
            sc("batteryLevel", 1, Some(80.0), None),
            sc("powerState", 10, None, Some("standby")),
            sc("powerState", 12, None, Some("go")),
            sc("powerState", 15, None, Some("mystery")),
            sc("powerState", 40, None, Some("ready")),
            sc("powerState", 50, None, Some("sleep")),
        ];
        let s = state_spans(&ch);
        assert_eq!(
            s,
            vec![
                StateSpan { started_at: t(0), ended_at: Some(t(10)), state: State::Asleep },
                StateSpan { started_at: t(10), ended_at: Some(t(50)), state: State::Online },
                StateSpan { started_at: t(50), ended_at: None, state: State::Asleep },
            ]
        );
    }

    #[test]
    fn battery_samples_carry_fields_forward() {
        let init = vec![sc("batteryCapacity", -100, Some(128.5), None), sc("vehicleMileage", -50, Some(1_000_000.0), None)];
        let ch = vec![
            sc("batteryLevel", 0, Some(80.0), None),
            sc("distanceToEmpty", 0, Some(400.0), None),
            sc("powerState", 1, None, Some("go")),
            sc("batteryLevel", 5, Some(79.0), None),
            sc("vehicleMileage", 5, Some(1_002_500.0), None),
        ];
        let s = battery_samples(&init, &ch);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0], BatterySample { at: t(0), soc: Some(80.0), range_km: Some(400.0), capacity_kwh: Some(128.5), odometer_km: Some(1000.0) });
        assert_eq!(s[1], BatterySample { at: t(5), soc: Some(79.0), range_km: Some(400.0), capacity_kwh: Some(128.5), odometer_km: Some(1002.5) });
    }

    #[test]
    fn vehicle_defaults_make() {
        let v = vehicle(&RmVehicle { id: "01-demo".into(), seq: 1, vin: "7FCTGAAA0PN000000".into(), model: Some("R1S".into()), ..Default::default() });
        assert_eq!(v.make.as_deref(), Some("Rivian"));
        assert_eq!(v.source_id, "01-demo");
    }
}
