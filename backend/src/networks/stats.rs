//! Per-network statistics and charging curves (pure; the sessions come classified).

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::{
    db::{charges::ChargeSummary, drives::Bucket, round},
    time::Ts,
};

/// `StationStats` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct StationStats {
    /// DCFC station name, else the Tesla bill's site name, else geofence name, else address, else "Unknown".
    pub name: String,
    pub geofence_id: Option<i64>,
    /// Of the most recent session.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    /// Over priced sessions only.
    pub cost_per_kwh: Option<f64>,
    pub duration_min: f64,
    /// Σ added / Σ hours.
    pub avg_power_kw: Option<f64>,
    pub power_max_kw: Option<f64>,
    pub last_date: Ts,
}

/// `ac` | `dc`
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum NetworkKind {
    Ac,
    Dc,
}

/// `NetworkStats` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct NetworkStats {
    pub key: String,
    pub name: String,
    /// The kind of most of its sessions; ties → dc.
    pub kind: NetworkKind,
    pub sessions: u64,
    /// Sessions with a known cost.
    pub priced_sessions: u64,
    /// Sessions with cost = 0.
    pub free_sessions: u64,
    pub energy_added_kwh: f64,
    pub energy_used_kwh: f64,
    /// Σ known costs.
    pub cost: Option<f64>,
    /// Σ cost / Σ added over priced sessions.
    pub cost_per_kwh: Option<f64>,
    /// Σ cost / priced_sessions.
    pub cost_per_session: Option<f64>,
    pub duration_min: f64,
    pub avg_duration_min: Option<f64>,
    pub avg_energy_kwh: Option<f64>,
    /// Σ added / Σ hours (sessions with duration > 0).
    pub avg_power_kw: Option<f64>,
    pub power_max_kw: Option<f64>,
    pub avg_soc_start: Option<f64>,
    pub avg_soc_end: Option<f64>,
    /// 0..1 of the window's Σ cost.
    pub share_cost: Option<f64>,
    /// 0..1 of the window's Σ added.
    pub share_energy: f64,
    pub first_date: Ts,
    pub last_date: Ts,
    /// ≤ 20, most sessions first, then energy.
    pub stations: Vec<StationStats>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, utoipa::ToSchema)]
pub struct NetworkTotals {
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub duration_min: f64,
    pub networks: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct NetworkBucketEntry {
    pub key: String,
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct NetworkBucket {
    pub start: Ts,
    /// Only networks with sessions, in the order of `ChargingNetworks.networks`.
    pub networks: Vec<NetworkBucketEntry>,
}

/// `ChargingNetworks` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct ChargingNetworks {
    pub totals: NetworkTotals,
    /// Most cost first (null = 0), then energy, then name.
    pub networks: Vec<NetworkStats>,
    /// Chronological; only buckets with sessions.
    pub buckets: Vec<NetworkBucket>,
}

/// The station a session belongs to (see [`StationStats::name`]); never empty.
pub fn station_name(c: &ChargeSummary) -> String {
    let nonempty = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    nonempty(c.price_suggestion.as_ref().map(|s| s.station_name.as_str()))
        .or_else(|| nonempty(c.tesla_bill.as_ref().and_then(|b| b.site_name.as_deref())))
        .or_else(|| nonempty(c.place.geofence_name.as_deref()))
        .or_else(|| nonempty(c.place.address.as_deref()))
        .unwrap_or_else(|| "Unknown".into())
}

fn add_opt(acc: &mut Option<f64>, v: Option<f64>) {
    if let Some(v) = v {
        *acc = Some(acc.unwrap_or(0.0) + v);
    }
}

fn max_opt(acc: &mut Option<f64>, v: Option<f64>) {
    if let Some(v) = v {
        *acc = Some(acc.map_or(v, |a| a.max(v)));
    }
}

/// Running sums shared by networks, stations and the monthly trend.
#[derive(Default, Clone)]
struct Acc {
    sessions: u64,
    priced: u64,
    free: u64,
    added: f64,
    used: f64,
    cost: Option<f64>,
    priced_added: f64,
    priced_cost: f64,
    duration: f64,
    with_duration: u64,
    with_energy: u64,
    power_added: f64,
    power_hours: f64,
    power_max: Option<f64>,
    soc_start: (f64, u64),
    soc_end: (f64, u64),
    ac: u64,
    dc: u64,
}

impl Acc {
    fn add(&mut self, c: &ChargeSummary) {
        let added = c.energy_added_kwh.unwrap_or(0.0).max(0.0);
        self.sessions += 1;
        self.added += added;
        self.used += c.energy_used_kwh.unwrap_or(0.0).max(0.0);
        if c.energy_added_kwh.is_some() {
            self.with_energy += 1;
        }
        if let Some(d) = c.duration_min {
            self.duration += d;
            self.with_duration += 1;
            if d > 0.0 && c.energy_added_kwh.is_some() {
                self.power_added += added;
                self.power_hours += d / 60.0;
            }
        }
        if let Some(cost) = c.cost {
            self.priced += 1;
            self.priced_cost += cost;
            self.priced_added += added;
            if cost == 0.0 {
                self.free += 1;
            }
        }
        add_opt(&mut self.cost, c.cost);
        max_opt(&mut self.power_max, c.power_max_kw);
        if let Some(s) = c.start_battery_level {
            self.soc_start.0 += s;
            self.soc_start.1 += 1;
        }
        if let Some(s) = c.end_battery_level {
            self.soc_end.0 += s;
            self.soc_end.1 += 1;
        }
        match c.kind {
            Some("ac") => self.ac += 1,
            Some("dc") => self.dc += 1,
            _ => {}
        }
    }

    fn cost_per_kwh(&self) -> Option<f64> {
        (self.priced_added > 0.0).then(|| round(self.priced_cost / self.priced_added, 4))
    }

    fn avg_power_kw(&self) -> Option<f64> {
        (self.power_hours > 0.0).then(|| round(self.power_added / self.power_hours, 1))
    }
}

fn mean(sum: f64, n: u64, digits: i32) -> Option<f64> {
    (n > 0).then(|| round(sum / n as f64, digits))
}

/// Sessions, kWh and known cost of one network in one bucket.
type BucketSums = (u64, f64, Option<f64>);

struct Group<'a> {
    key: String,
    name: String,
    acc: Acc,
    first: DateTime<Utc>,
    last: DateTime<Utc>,
    stations: HashMap<String, (Acc, &'a ChargeSummary)>,
}

/// `cost desc (null = 0), energy desc, name asc`
fn network_order(a: &NetworkStats, b: &NetworkStats) -> std::cmp::Ordering {
    b.cost
        .unwrap_or(0.0)
        .total_cmp(&a.cost.unwrap_or(0.0))
        .then(b.energy_added_kwh.total_cmp(&a.energy_added_kwh))
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.key.cmp(&b.key))
}

/// Groups classified sessions by network. Totals cover every session of the window (also the few
/// with no network: kind null and nothing identifying them), so shares are of the whole window.
pub fn compute_networks(charges: &[ChargeSummary], bucket: Bucket) -> ChargingNetworks {
    let mut total = Acc::default();
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut buckets: BTreeMap<DateTime<Utc>, HashMap<String, BucketSums>> = BTreeMap::new();
    for c in charges {
        total.add(c);
        let Some(n) = &c.network else { continue };
        let t = c.start_date.0;
        let g = groups.entry(n.key.clone()).or_insert_with(|| Group {
            key: n.key.clone(),
            name: n.name.clone(),
            acc: Acc::default(),
            first: t,
            last: t,
            stations: HashMap::new(),
        });
        g.acc.add(c);
        g.first = g.first.min(t);
        g.last = g.last.max(t);
        let s = g.stations.entry(station_name(c)).or_insert_with(|| (Acc::default(), c));
        s.0.add(c);
        if (c.start_date, c.id) >= (s.1.start_date, s.1.id) {
            s.1 = c;
        }
        let b = buckets.entry(bucket.start(t)).or_default().entry(n.key.clone()).or_insert((0, 0.0, None));
        b.0 += 1;
        b.1 += c.energy_added_kwh.unwrap_or(0.0).max(0.0);
        add_opt(&mut b.2, c.cost);
    }

    let total_cost = total.cost.filter(|c| *c > 0.0);
    let mut networks: Vec<NetworkStats> = groups
        .into_values()
        .map(|g| {
            let a = &g.acc;
            let mut stations: Vec<StationStats> = g
                .stations
                .into_iter()
                .map(|(name, (s, latest))| StationStats {
                    name,
                    geofence_id: latest.place.geofence_id,
                    latitude: latest.place.latitude,
                    longitude: latest.place.longitude,
                    sessions: s.sessions,
                    energy_added_kwh: round(s.added, 2),
                    cost: s.cost.map(|c| round(c, 2)),
                    cost_per_kwh: s.cost_per_kwh(),
                    duration_min: round(s.duration, 1),
                    avg_power_kw: s.avg_power_kw(),
                    power_max_kw: s.power_max,
                    last_date: latest.start_date,
                })
                .collect();
            stations.sort_by(|a, b| {
                b.sessions.cmp(&a.sessions).then(b.energy_added_kwh.total_cmp(&a.energy_added_kwh)).then_with(|| a.name.cmp(&b.name))
            });
            stations.truncate(20);
            NetworkStats {
                key: g.key,
                name: g.name,
                kind: if a.ac > a.dc { NetworkKind::Ac } else { NetworkKind::Dc },
                sessions: a.sessions,
                priced_sessions: a.priced,
                free_sessions: a.free,
                energy_added_kwh: round(a.added, 2),
                energy_used_kwh: round(a.used, 2),
                cost: a.cost.map(|c| round(c, 2)),
                cost_per_kwh: a.cost_per_kwh(),
                cost_per_session: mean(a.priced_cost, a.priced, 2),
                duration_min: round(a.duration, 1),
                avg_duration_min: mean(a.duration, a.with_duration, 1),
                avg_energy_kwh: mean(a.added, a.with_energy, 2),
                avg_power_kw: a.avg_power_kw(),
                power_max_kw: a.power_max,
                avg_soc_start: mean(a.soc_start.0, a.soc_start.1, 1),
                avg_soc_end: mean(a.soc_end.0, a.soc_end.1, 1),
                share_cost: total_cost.map(|t| round(a.cost.unwrap_or(0.0) / t, 4)),
                share_energy: if total.added > 0.0 { round(a.added / total.added, 4) } else { 0.0 },
                first_date: Ts(g.first),
                last_date: Ts(g.last),
                stations,
            }
        })
        .collect();
    networks.sort_by(network_order);
    let rank: HashMap<&str, usize> = networks.iter().enumerate().map(|(i, n)| (n.key.as_str(), i)).collect();

    let buckets = buckets
        .into_iter()
        .map(|(start, m)| {
            let mut networks: Vec<NetworkBucketEntry> = m
                .into_iter()
                .map(|(key, (sessions, kwh, cost))| NetworkBucketEntry {
                    key,
                    sessions,
                    energy_added_kwh: round(kwh, 2),
                    cost: cost.map(|c| round(c, 2)),
                })
                .collect();
            networks.sort_by_key(|e| rank.get(e.key.as_str()).copied().unwrap_or(usize::MAX));
            NetworkBucket { start: Ts(start), networks }
        })
        .collect();

    ChargingNetworks {
        totals: NetworkTotals {
            sessions: total.sessions,
            energy_added_kwh: round(total.added, 2),
            cost: total.cost.map(|c| round(c, 2)),
            duration_min: round(total.duration, 1),
            networks: networks.len() as u64,
        },
        networks,
        buckets,
    }
}

// --------------------------------------------------------------------- curve

/// `NetworkCurveSession` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct NetworkCurveSession {
    pub charge_id: i64,
    pub start_date: Ts,
    /// As `StationStats.name`.
    pub station: String,
    pub soc_start: Option<f64>,
    pub soc_end: Option<f64>,
    pub power_max_kw: Option<f64>,
    pub energy_added_kwh: Option<f64>,
    pub outside_temp_avg: Option<f64>,
    /// `[soc bin, kW]`, ascending soc.
    #[schema(value_type = Vec<Vec<f64>>)]
    pub points: Vec<(f64, f64)>,
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct TypicalPoint {
    pub soc: f64,
    /// Median of the sessions' bin values.
    pub power_kw: f64,
    pub sessions: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct TrendPoint {
    /// Month (UTC).
    pub start: Ts,
    pub sessions: u64,
    pub avg_power_kw: Option<f64>,
    pub power_max_kw: Option<f64>,
    pub cost_per_kwh: Option<f64>,
}

/// `NetworkCurve` in docs/API.md.
#[derive(Serialize, Debug, Clone, PartialEq, utoipa::ToSchema)]
pub struct NetworkCurve {
    pub key: String,
    pub name: String,
    /// Bins with ≥ 1 session, ascending soc.
    pub typical: Vec<TypicalPoint>,
    /// Newest first, ≤ 40.
    pub sessions: Vec<NetworkCurveSession>,
    /// Chronological, per month (UTC).
    pub trend: Vec<TrendPoint>,
}

pub const CURVE_SESSIONS: usize = 40;

/// The 2 % SoC bin of a battery level: `floor(level / 2) × 2`.
pub fn soc_bin(level: f64) -> f64 {
    (level / 2.0).floor() * 2.0
}

pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// Builds the curve of one network from its sessions in the window (any order) and each session's
/// binned samples (`charge_id → [(soc bin, mean kW)]`, as from `store::curve_bins`).
pub fn build_curve(key: &str, name: &str, sessions: &[&ChargeSummary], bins: &HashMap<i64, Vec<(f64, f64)>>) -> NetworkCurve {
    let mut by_bin: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    for c in sessions {
        for (soc, kw) in bins.get(&c.id).map(Vec::as_slice).unwrap_or_default() {
            by_bin.entry(*soc as i64).or_default().push(*kw);
        }
    }
    let typical = by_bin
        .into_iter()
        .filter_map(|(soc, mut v)| {
            let n = v.len() as u64;
            median(&mut v).map(|m| TypicalPoint { soc: soc as f64, power_kw: round(m, 1), sessions: n })
        })
        .collect();

    let mut newest: Vec<&ChargeSummary> = sessions.to_vec();
    newest.sort_by_key(|c| std::cmp::Reverse((c.start_date, c.id)));
    let list = newest
        .iter()
        .take(CURVE_SESSIONS)
        .map(|c| {
            let mut points: Vec<(f64, f64)> =
                bins.get(&c.id).map(|v| v.iter().map(|(s, kw)| (*s, round(*kw, 1))).collect()).unwrap_or_default();
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            NetworkCurveSession {
                charge_id: c.id,
                start_date: c.start_date,
                station: station_name(c),
                soc_start: c.start_battery_level,
                soc_end: c.end_battery_level,
                power_max_kw: c.power_max_kw,
                energy_added_kwh: c.energy_added_kwh,
                outside_temp_avg: c.outside_temp_avg,
                points,
            }
        })
        .collect();

    let mut months: BTreeMap<DateTime<Utc>, Acc> = BTreeMap::new();
    for c in sessions {
        months.entry(Bucket::Month.start(c.start_date.0)).or_default().add(c);
    }
    let trend = months
        .into_iter()
        .map(|(start, a)| TrendPoint {
            start: Ts(start),
            sessions: a.sessions,
            avg_power_kw: a.avg_power_kw(),
            power_max_kw: a.power_max,
            cost_per_kwh: a.cost_per_kwh(),
        })
        .collect();

    NetworkCurve { key: key.to_string(), name: name.to_string(), typical, sessions: list, trend }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::networks::{
        NetworkRef, NetworkSource, classify,
        tests::{bill, charge, suggestion},
    };

    fn at(s: &str) -> Ts {
        Ts(s.parse().unwrap())
    }

    fn session(
        id: i64,
        date: &str,
        kind: &'static str,
        geofence: Option<&str>,
        added: f64,
        minutes: f64,
        cost: Option<f64>,
    ) -> ChargeSummary {
        let mut c = charge(id, Some(kind));
        c.start_date = at(date);
        c.energy_added_kwh = Some(added);
        c.energy_used_kwh = Some(added * 1.1);
        c.duration_min = Some(minutes);
        c.cost = cost;
        if let Some(g) = geofence {
            c.place.geofence_id = Some(id);
            c.place.geofence_name = Some(g.into());
        }
        c.network = classify(&c);
        c
    }

    fn sample() -> Vec<ChargeSummary> {
        let mut sc = session(1, "2026-10-03T10:00:00Z", "dc", Some("Supercharger Demo"), 40.0, 30.0, Some(16.0));
        sc.start_battery_level = Some(10.0);
        sc.end_battery_level = Some(70.0);
        sc.power_max_kw = Some(250.0);
        sc.place.latitude = Some(37.78);
        sc.place.longitude = Some(-122.41);
        let mut sc2 = session(2, "2026-11-05T10:00:00Z", "dc", Some("Supercharger Demo"), 20.0, 15.0, Some(0.0));
        sc2.start_battery_level = Some(30.0);
        sc2.end_battery_level = Some(60.0);
        sc2.power_max_kw = Some(190.0);
        sc2.place.latitude = Some(37.79);
        let mut ea = session(3, "2026-11-10T10:00:00Z", "dc", None, 30.0, 30.0, None);
        ea.price_suggestion = Some(suggestion("Demo Mall EA", Some("Electrify America")));
        ea.network = classify(&ea);
        let home1 = session(4, "2026-10-01T22:00:00Z", "ac", Some("Home"), 30.0, 180.0, Some(6.0));
        let home2 = session(5, "2026-11-01T22:00:00Z", "ac", Some("Home"), 10.0, 60.0, Some(2.0));
        let mut nothing = charge(6, None);
        nothing.start_date = at("2026-11-02T00:00:00Z");
        vec![sc, sc2, ea, home1, home2, nothing]
    }

    #[test]
    fn aggregation_math_and_order() {
        let r = compute_networks(&sample(), Bucket::Month);
        assert_eq!(r.totals.sessions, 6, "every session of the window");
        assert_eq!(r.totals.energy_added_kwh, 130.0);
        assert_eq!(r.totals.cost, Some(24.0));
        assert_eq!(r.totals.networks, 3);
        let keys: Vec<&str> = r.networks.iter().map(|n| n.key.as_str()).collect();
        // tesla 16 > home 8 > electrify_america (null = 0)
        assert_eq!(keys, ["tesla", "home", "electrify_america"]);

        let t = &r.networks[0];
        assert_eq!(t.name, "Tesla Supercharger");
        assert_eq!(t.kind, NetworkKind::Dc);
        assert_eq!((t.sessions, t.priced_sessions, t.free_sessions), (2, 2, 1));
        assert_eq!(t.energy_added_kwh, 60.0);
        assert_eq!(t.energy_used_kwh, 66.0);
        assert_eq!(t.cost, Some(16.0));
        assert_eq!(t.cost_per_kwh, Some(round(16.0 / 60.0, 4)));
        assert_eq!(t.cost_per_session, Some(8.0));
        assert_eq!(t.duration_min, 45.0);
        assert_eq!(t.avg_duration_min, Some(22.5));
        assert_eq!(t.avg_energy_kwh, Some(30.0));
        assert_eq!(t.avg_power_kw, Some(80.0), "60 kWh over 0.75 h");
        assert_eq!(t.power_max_kw, Some(250.0));
        assert_eq!(t.avg_soc_start, Some(20.0));
        assert_eq!(t.avg_soc_end, Some(65.0));
        assert_eq!(t.share_cost, Some(round(16.0 / 24.0, 4)));
        assert_eq!(t.share_energy, round(60.0 / 130.0, 4));
        assert_eq!(t.first_date, at("2026-10-03T10:00:00Z"));
        assert_eq!(t.last_date, at("2026-11-05T10:00:00Z"));
        assert_eq!(t.stations.len(), 1);
        let s = &t.stations[0];
        assert_eq!((s.name.as_str(), s.sessions, s.latitude, s.geofence_id), ("Supercharger Demo", 2, Some(37.79), Some(2)));
        assert_eq!(s.last_date, at("2026-11-05T10:00:00Z"));

        let ea = &r.networks[2];
        assert_eq!((ea.priced_sessions, ea.cost, ea.cost_per_kwh, ea.cost_per_session), (0, None, None, None));
        assert_eq!(ea.share_cost, Some(0.0));
        assert_eq!(ea.stations[0].name, "Demo Mall EA");

        let h = &r.networks[1];
        assert_eq!((h.kind, h.cost_per_kwh), (NetworkKind::Ac, Some(0.2)));
        assert_eq!(h.avg_power_kw, Some(10.0));
    }

    #[test]
    fn buckets_chronological_and_ranked() {
        let r = compute_networks(&sample(), Bucket::Month);
        assert_eq!(r.buckets.len(), 2);
        assert_eq!(r.buckets[0].start, at("2026-10-01T00:00:00Z"));
        let oct: Vec<&str> = r.buckets[0].networks.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(oct, ["tesla", "home"]);
        let nov: Vec<(&str, u64, Option<f64>)> = r.buckets[1].networks.iter().map(|e| (e.key.as_str(), e.sessions, e.cost)).collect();
        assert_eq!(nov, [("tesla", 1, Some(0.0)), ("home", 1, Some(2.0)), ("electrify_america", 1, None)]);
    }

    #[test]
    fn shares_without_cost_and_ties() {
        let r = compute_networks(&[], Bucket::Month);
        assert_eq!((r.totals.sessions, r.networks.len(), r.buckets.len(), r.totals.cost), (0, 0, 0, None));

        // No costs anywhere: share_cost null; energy ties → name order; kind tie → dc.
        let mut a = session(1, "2026-11-01T00:00:00Z", "ac", Some("Blink Demo"), 10.0, 60.0, None);
        let mut b = session(2, "2026-11-02T00:00:00Z", "dc", Some("Blink Demo"), 10.0, 10.0, None);
        a.network = Some(NetworkRef { key: "blink".into(), name: "Blink".into(), source: NetworkSource::Name });
        b.network = a.network.clone();
        let c = session(3, "2026-11-03T00:00:00Z", "dc", Some("EVgo Demo"), 20.0, 10.0, None);
        let r = compute_networks(&[a, b, c], Bucket::Month);
        let names: Vec<&str> = r.networks.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Blink", "EVgo"]);
        assert_eq!(r.networks[0].kind, NetworkKind::Dc, "1 AC + 1 DC → dc");
        assert!(r.networks.iter().all(|n| n.share_cost.is_none()));
        assert_eq!(r.networks[0].share_energy, 0.5);
    }

    #[test]
    fn station_names_and_limit() {
        let mut c = charge(1, Some("dc"));
        assert_eq!(station_name(&c), "Unknown");
        c.place.address = Some("1 Demo St".into());
        assert_eq!(station_name(&c), "1 Demo St");
        c.place.geofence_name = Some("Demo Fence".into());
        assert_eq!(station_name(&c), "Demo Fence");
        c.tesla_bill = Some(bill());
        assert_eq!(station_name(&c), "Demo Site");
        c.price_suggestion = Some(suggestion("Demo Station", None));
        assert_eq!(station_name(&c), "Demo Station");

        let many: Vec<ChargeSummary> = (0..25)
            .map(|i| {
                let mut s = session(i, "2026-11-01T00:00:00Z", "dc", None, 10.0 + i as f64, 10.0, None);
                s.place.address = Some(format!("{i} Demo St"));
                s
            })
            .collect();
        let r = compute_networks(&many, Bucket::Month);
        let st = &r.networks[0].stations;
        assert_eq!(st.len(), 20);
        assert_eq!(st[0].name, "24 Demo St", "ties on sessions → most energy first");
    }

    #[test]
    fn median_and_bins() {
        assert_eq!(median(&mut []), None);
        assert_eq!(median(&mut [3.0]), Some(3.0));
        assert_eq!(median(&mut [5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(soc_bin(0.0), 0.0);
        assert_eq!(soc_bin(1.0), 0.0);
        assert_eq!(soc_bin(2.0), 2.0);
        assert_eq!(soc_bin(57.0), 56.0);
        assert_eq!(soc_bin(100.0), 100.0);
    }

    #[test]
    fn curve() {
        let all = sample();
        let tesla: Vec<&ChargeSummary> = all.iter().filter(|c| c.network.as_ref().is_some_and(|n| n.key == "tesla")).collect();
        let bins: HashMap<i64, Vec<(f64, f64)>> =
            [(1, vec![(12.0, 240.04), (10.0, 200.0), (14.0, 230.0)]), (2, vec![(10.0, 100.0), (12.0, 150.0)])].into_iter().collect();
        let c = build_curve("tesla", "Tesla Supercharger", &tesla, &bins);
        assert_eq!((c.key.as_str(), c.name.as_str()), ("tesla", "Tesla Supercharger"));
        let typ: Vec<(f64, f64, u64)> = c.typical.iter().map(|p| (p.soc, p.power_kw, p.sessions)).collect();
        assert_eq!(typ, [(10.0, 150.0, 2), (12.0, 195.0, 2), (14.0, 230.0, 1)]);
        let ids: Vec<i64> = c.sessions.iter().map(|s| s.charge_id).collect();
        assert_eq!(ids, [2, 1], "newest first");
        assert_eq!(c.sessions[1].points, [(10.0, 200.0), (12.0, 240.0), (14.0, 230.0)]);
        assert_eq!(c.sessions[1].station, "Supercharger Demo");
        assert_eq!(c.sessions[1].soc_start, Some(10.0));
        let tr: Vec<(Ts, u64, Option<f64>, Option<f64>)> =
            c.trend.iter().map(|t| (t.start, t.sessions, t.power_max_kw, t.cost_per_kwh)).collect();
        assert_eq!(tr, [(at("2026-10-01T00:00:00Z"), 1, Some(250.0), Some(0.4)), (at("2026-11-01T00:00:00Z"), 1, Some(190.0), Some(0.0))]);
        assert_eq!(c.trend[0].avg_power_kw, Some(80.0));

        // No sessions → empty arrays.
        let e = build_curve("nope", "nope", &[], &HashMap::new());
        assert!(e.typical.is_empty() && e.sessions.is_empty() && e.trend.is_empty());

        // At most 40 sessions listed, but typical/trend use all.
        let many: Vec<ChargeSummary> = (1..=45).map(|i| session(i, "2026-11-01T00:00:00Z", "dc", None, 10.0, 10.0, None)).collect();
        let refs: Vec<&ChargeSummary> = many.iter().collect();
        let bins: HashMap<i64, Vec<(f64, f64)>> = (1..=45).map(|i| (i, vec![(50.0, i as f64)])).collect();
        let c = build_curve("other_dc", "Other DC fast charging", &refs, &bins);
        assert_eq!(c.sessions.len(), 40);
        assert_eq!(c.sessions[0].charge_id, 45, "same date → higher id first");
        assert_eq!(c.typical, [TypicalPoint { soc: 50.0, power_kw: 23.0, sessions: 45 }]);
        assert_eq!(c.trend[0].sessions, 45);
    }
}
