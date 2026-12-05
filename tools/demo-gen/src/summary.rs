//! Yearly summary and plausibility against vehicle.json.

use serde::Serialize;

use crate::schedule::Purpose;
use crate::sim::{ChargeSite, Sim};

const KM_PER_MI: f64 = 1.609_344;

#[derive(Serialize, Debug, Clone)]
pub struct Summary {
    pub drives: usize,
    pub distance_km: f64,
    pub distance_mi: f64,
    pub drive_energy_kwh: f64,
    pub wh_per_mi: f64,
    pub wh_per_km: f64,
    pub charges: usize,
    pub energy_added_kwh: f64,
    pub energy_used_kwh: f64,
    pub cost: f64,
    pub cost_per_mi: f64,
    pub wall_wh_per_mi: f64,
    pub mix_kwh: MixKwh,
    pub mix_pct: MixKwh,
    pub parked_drain_kwh: f64,
    pub sentry_kwh: f64,
    pub precondition_kwh: f64,
    pub drain_pct_per_day: f64,
    pub trips: usize,
    pub supercharger_sessions: usize,
    /// Non-Tesla DC fast-charging sessions (CCS adapter).
    pub dcfc_sessions: usize,
    pub dcfc_cost: f64,
    pub capacity_start_kwh: f64,
    pub capacity_end_kwh: f64,
    pub odometer_start_km: f64,
    pub odometer_end_km: f64,
    pub purposes: Vec<(String, usize)>,
}

#[derive(Serialize, Debug, Clone, Default)]
pub struct MixKwh {
    pub home: f64,
    pub campus: f64,
    pub supercharger: f64,
    /// Non-Tesla DC fast charging.
    pub dcfc: f64,
}

fn r(v: f64, d: i32) -> f64 {
    let m = 10f64.powi(d);
    (v * m).round() / m
}

pub fn summarize(s: &Sim) -> Summary {
    let dist: f64 = s.drives.iter().map(|d| d.distance_km).sum();
    let e: f64 = s.drives.iter().map(|d| d.energy_kwh).sum();
    let added: f64 = s.charges.iter().map(|c| c.added).sum();
    let used: f64 = s.charges.iter().map(|c| c.used).sum();
    let cost: f64 = s.charges.iter().map(|c| c.cost).sum();
    let mut mix = MixKwh::default();
    for c in &s.charges {
        match c.site {
            ChargeSite::Home => mix.home += c.added,
            ChargeSite::Campus => mix.campus += c.added,
            ChargeSite::Supercharger => mix.supercharger += c.added,
            ChargeSite::Dcfc => mix.dcfc += c.added,
        }
    }
    let mi = dist / KM_PER_MI;
    let days = (s.end - s.start) as f64 / 86_400.0;
    let cap_mid = (s.capacity_start + s.capacity_end) / 2.0;
    let mut purposes: std::collections::BTreeMap<String, usize> = Default::default();
    for d in &s.drives {
        let k = serde_json::to_value(d.purpose).unwrap().as_str().unwrap_or("").to_string();
        *purposes.entry(k).or_default() += 1;
    }
    Summary {
        drives: s.drives.len(),
        distance_km: r(dist, 1),
        distance_mi: r(mi, 1),
        drive_energy_kwh: r(e, 1),
        wh_per_mi: r(e * 1000.0 / mi, 1),
        wh_per_km: r(e * 1000.0 / dist, 1),
        charges: s.charges.len(),
        energy_added_kwh: r(added, 1),
        energy_used_kwh: r(used, 1),
        cost: r(cost, 2),
        cost_per_mi: r(cost / mi, 3),
        wall_wh_per_mi: r(used * 1000.0 / mi, 1),
        mix_pct: MixKwh {
            home: r(mix.home / added * 100.0, 1),
            campus: r(mix.campus / added * 100.0, 1),
            supercharger: r(mix.supercharger / added * 100.0, 1),
            dcfc: r(mix.dcfc / added * 100.0, 1),
        },
        mix_kwh: MixKwh { home: r(mix.home, 1), campus: r(mix.campus, 1), supercharger: r(mix.supercharger, 1), dcfc: r(mix.dcfc, 1) },
        parked_drain_kwh: r(s.park_kwh, 1),
        sentry_kwh: r(s.sentry_kwh, 1),
        precondition_kwh: r(s.precond_kwh, 1),
        drain_pct_per_day: r((s.park_kwh) / days / cap_mid * 100.0, 2),
        trips: s.plan.trips.len(),
        supercharger_sessions: s.charges.iter().filter(|c| c.site == ChargeSite::Supercharger).count(),
        dcfc_sessions: s.charges.iter().filter(|c| c.site == ChargeSite::Dcfc).count(),
        dcfc_cost: r(s.charges.iter().filter(|c| c.site == ChargeSite::Dcfc).map(|c| c.cost).sum(), 2),
        capacity_start_kwh: r(s.capacity_start, 2),
        capacity_end_kwh: r(s.capacity_end, 2),
        odometer_start_km: r(s.drives.first().map_or(0.0, |d| d.start_km), 1),
        odometer_end_km: r(s.drives.last().map_or(0.0, |d| d.end_km), 1),
        purposes: purposes.into_iter().collect(),
    }
}

impl Summary {
    pub fn print(&self) {
        println!("Yearly summary");
        println!("  drives            {:>8}   distance {:.0} mi ({:.0} km)", self.drives, self.distance_mi, self.distance_km);
        println!("  drive energy      {:>8.0} kWh   {:.0} Wh/mi ({:.0} Wh/km)", self.drive_energy_kwh, self.wh_per_mi, self.wh_per_km);
        println!("  charging          {:>8} sessions   {:.0} kWh added, {:.0} kWh used (wall {:.0} Wh/mi)", self.charges, self.energy_added_kwh, self.energy_used_kwh, self.wall_wh_per_mi);
        println!("  cost              {:>8.2} USD   {:.3} USD/mi", self.cost, self.cost_per_mi);
        println!(
            "  charge mix (kWh)  home {:.0} ({:.1}%)  campus {:.0} ({:.1}%)  Supercharger {:.0} ({:.1}%)  other DC {:.0} ({:.1}%)",
            self.mix_kwh.home,
            self.mix_pct.home,
            self.mix_kwh.campus,
            self.mix_pct.campus,
            self.mix_kwh.supercharger,
            self.mix_pct.supercharger,
            self.mix_kwh.dcfc,
            self.mix_pct.dcfc
        );
        println!("  other DC (CCS)    {:>8} sessions   {:.2} USD", self.dcfc_sessions, self.dcfc_cost);
        println!(
            "  parked drain      {:>8.0} kWh ({:.2} %/day; Sentry {:.0} kWh)   preconditioning {:.0} kWh",
            self.parked_drain_kwh, self.drain_pct_per_day, self.sentry_kwh, self.precondition_kwh
        );
        println!("  trips {}  Supercharger sessions {}  capacity {:.1} → {:.1} kWh  odometer {:.0} → {:.0} km", self.trips, self.supercharger_sessions, self.capacity_start_kwh, self.capacity_end_kwh, self.odometer_start_km, self.odometer_end_km);
        let p: Vec<String> = self.purposes.iter().map(|(k, v)| format!("{k} {v}")).collect();
        println!("  drives by purpose {}", p.join(", "));
    }
}

pub fn purpose_name(p: Purpose) -> String {
    serde_json::to_value(p).unwrap().as_str().unwrap_or("").to_string()
}
