//! Consistency checks over a finished simulation ("every number must add up").

use crate::geo::haversine_km;
use crate::physics::{MAX_ACCEL, MAX_DECEL};
use crate::schedule::{Purpose, TZ};
use crate::sim::Sim;
use crate::sources::Sources;
use crate::summary::Summary;
use chrono::TimeZone;

#[derive(Default, Debug)]
pub struct Report {
    pub checks: Vec<(String, usize, Vec<String>)>,
}

impl Report {
    fn add(&mut self, name: &str, n: usize, fails: Vec<String>) {
        self.checks.push((name.to_string(), n, fails));
    }
    pub fn ok(&self) -> bool {
        self.checks.iter().all(|c| c.2.is_empty())
    }
    pub fn print(&self) {
        for (name, n, f) in &self.checks {
            let mark = if f.is_empty() { "ok  " } else { "FAIL" };
            println!("  [{mark}] {name} ({n} checked{})", if f.is_empty() { String::new() } else { format!(", {} failed", f.len()) });
            for x in f.iter().take(5) {
                println!("         - {x}");
            }
        }
    }
}

fn fmt_t(t: i64) -> String {
    TZ.timestamp_opt(t, 0).unwrap().format("%Y-%m-%d %H:%M %Z").to_string()
}

pub fn run(s: &Sim, src: &Sources, sum: &Summary) -> Report {
    let mut r = Report::default();
    let eff = s.rated_eff;

    // 1. odometer continuity
    let mut f = vec![];
    for w in s.drives.windows(2) {
        if (w[0].end_km - w[1].start_km).abs() > 1e-9 {
            f.push(format!("drive {} ends at {:.3} km, drive {} starts at {:.3} km", w[0].id, w[0].end_km, w[1].id, w[1].start_km));
        }
        if w[1].end_km <= w[1].start_km {
            f.push(format!("drive {} has no distance", w[1].id));
        }
    }
    for d in &s.drives {
        let ps = &s.positions[d.pos.0..d.pos.1];
        if ps.windows(2).any(|w| w[1].odometer < w[0].odometer - 1e-9) {
            f.push(format!("drive {}: odometer decreases within the drive", d.id));
        }
        if (ps[ps.len() - 1].odometer - d.end_km).abs() > 1e-6 || (ps[0].odometer - d.start_km).abs() > 1e-6 {
            f.push(format!("drive {}: positions' odometer does not match the drive", d.id));
        }
        let route = src.routes.values().find(|x| x.id == d.route_id).unwrap();
        if (d.distance_km - route.distance_km).abs() > 0.02 + 0.001 * route.distance_km {
            f.push(format!("drive {}: distance {:.3} vs route {:.3}", d.id, d.distance_km, route.distance_km));
        }
    }
    r.add("odometer continuity, distance = route distance", s.drives.len(), f);

    // 2. SoC / energy continuity through the ledger
    let mut f = vec![];
    for w in s.ledger.windows(2) {
        if (w[0].e_after - w[1].e_before).abs() > 1e-9 {
            f.push(format!("ledger gap at {}: {:.6} → {:.6}", fmt_t(w[1].start), w[0].e_after, w[1].e_before));
        }
        if w[1].start < w[0].end {
            f.push(format!("ledger overlap at {} ({} then {})", fmt_t(w[1].start), w[0].kind, w[1].kind));
        }
    }
    for l in &s.ledger {
        if (l.e_before + l.delta - l.e_after).abs() > 1e-9 {
            f.push(format!("ledger entry at {} does not add up", fmt_t(l.start)));
        }
        if l.kind == "park" && l.end > l.start {
            let pct_day = -l.delta / s.capacity_at(l.start) * 100.0 / ((l.end - l.start) as f64 / 86_400.0);
            if l.end - l.start > 86_400 && !(0.2..=6.0).contains(&pct_day) {
                f.push(format!("parked drain {pct_day:.2} %/day at {} ({}, {:.1} h)", fmt_t(l.start), l.place, (l.end - l.start) as f64 / 3600.0));
            }
        }
        if l.e_after < 0.0 {
            f.push(format!("negative battery energy at {}", fmt_t(l.start)));
        }
    }
    // drive-to-drive: start = previous end + charges − drain (reported %, ±1 for rounding)
    for w in s.drives.windows(2) {
        let between: f64 = s.ledger.iter().filter(|l| l.start >= w[0].end && l.end <= w[1].start).map(|l| l.delta).sum();
        let expect = w[0].end_energy + between;
        if (expect - w[1].start_energy).abs() > 1e-6 {
            f.push(format!("drive {}: start energy {:.4} kWh, expected {:.4}", w[1].id, w[1].start_energy, expect));
        }
        let lvl = s.level(expect, w[1].start);
        if (lvl - w[1].start_level).abs() > 1 {
            f.push(format!("drive {}: start level {} vs modelled {}", w[1].id, w[1].start_level, lvl));
        }
    }
    r.add("SoC continuity (ledger, drives, drain)", s.ledger.len(), f);

    // 3. per-drive energy = Σ segment energy; rated range ↔ SoC
    let mut f = vec![];
    for d in &s.drives {
        let ps = &s.positions[d.pos.0..d.pos.1];
        let seg: f64 = ps.windows(2).map(|w| w[1].power_exact * (w[1].t - w[0].t) as f64 / 3600.0).sum();
        if (seg - d.energy_kwh).abs() > 1e-6 {
            f.push(format!("drive {}: Σ segments {:.5} vs {:.5} kWh", d.id, seg, d.energy_kwh));
        }
        if (d.start_energy - d.end_energy - d.energy_kwh).abs() > 1e-9 {
            f.push(format!("drive {}: battery delta ≠ drive energy", d.id));
        }
        let by_range = (d.start_rated - d.end_rated) * eff;
        if (by_range - d.energy_kwh).abs() > 0.01 {
            f.push(format!("drive {}: (Δ rated range) × efficiency {:.3} vs {:.3} kWh", d.id, by_range, d.energy_kwh));
        }
        // integer power samples (what TeslaMate stores) integrate to within 5 % or 0.15 kWh
        let seg_int: f64 = ps.windows(2).map(|w| (w[0].power + w[1].power) as f64 / 2.0 * (w[1].t - w[0].t) as f64 / 3600.0).sum();
        if (seg_int - d.energy_kwh).abs() > (0.05 * d.energy_kwh).max(0.15) {
            f.push(format!("drive {}: stored power integrates to {:.3} vs {:.3} kWh", d.id, seg_int, d.energy_kwh));
        }
        for p in ps {
            let lvl = s.level(p.energy, p.t);
            if p.battery_level != lvl || (p.rated - p.energy / eff).abs() > 0.006 || p.usable_level > p.battery_level {
                f.push(format!("drive {}: sample at {} has inconsistent level/range", d.id, fmt_t(p.t)));
                break;
            }
        }
    }
    for c in &s.charges {
        if ((c.end_rated - c.start_rated) * eff - c.added).abs() > 0.02 {
            f.push(format!("charge {}: Δ rated × efficiency ≠ energy added", c.id));
        }
    }
    r.add("drive energy = Σ segments, rated range ↔ SoC", s.drives.len(), f);

    // 4. charging: added ≈ ∫ battery power dt, used = ∫ input power dt, used > added, time to full
    let mut f = vec![];
    for c in &s.charges {
        let ss = &s.csamples[c.samples.0..c.samples.1];
        let mut int_b = 0.0;
        for w in ss.windows(2) {
            int_b += w[1].batt_kw * (w[1].t - w[0].t) as f64 / 3600.0;
        }
        if (int_b - c.added).abs() > 0.006 {
            f.push(format!("charge {}: ∫P dt {:.3} vs added {:.3}", c.id, int_b, c.added));
        }
        // TeslaMate integrates the reported (integer kW) charger power for energy_used
        let int_used: f64 = ss.windows(2).map(|w| w[1].power as f64 * (w[1].t - w[0].t) as f64 / 3600.0).sum();
        if (int_used - c.used).abs() > 0.06 * c.used + 0.3 {
            f.push(format!("charge {}: ∫charger_power dt {:.2} vs used {:.2}", c.id, int_used, c.used));
        }
        if c.used <= c.added {
            f.push(format!("charge {}: used {:.2} ≤ added {:.2}", c.id, c.used, c.added));
        }
        let ratio = c.added / c.used;
        let (lo, hi) = if c.site.is_dc() { (0.93, 0.99) } else { (0.83, 0.93) };
        if !(lo..=hi).contains(&ratio) && c.added > 1.0 {
            f.push(format!("charge {}: efficiency {:.3}", c.id, ratio));
        }
        if ss.windows(2).any(|w| w[1].ttf_h > w[0].ttf_h + 1e-9 || w[1].t <= w[0].t || w[1].added < w[0].added) {
            f.push(format!("charge {}: time_to_full/energy not monotonic", c.id));
        }
        if c.complete && ss.last().unwrap().ttf_h > 0.05 {
            f.push(format!("charge {}: completed with time_to_full {:.2} h", c.id, ss.last().unwrap().ttf_h));
        }
        if (s.level(c.end_energy, c.end) - c.end_level).abs() > 0 {
            f.push(format!("charge {}: end level mismatch", c.id));
        }
        if c.complete && (c.end_level - c.limit_soc).abs() > 1 {
            f.push(format!("charge {}: completed at {} % with limit {} %", c.id, c.end_level, c.limit_soc));
        }
    }
    r.add("charging energy, efficiency and time_to_full", s.charges.len(), f);

    // 5. speeds / accelerations
    let mut f = vec![];
    for d in &s.drives {
        if d.max_accel > MAX_ACCEL || d.max_decel > MAX_DECEL {
            f.push(format!("drive {}: accel {:.2} / decel {:.2} m/s²", d.id, d.max_accel, d.max_decel));
        }
        let ps = &s.positions[d.pos.0..d.pos.1];
        for w in ps.windows(2) {
            let dt = (w[1].t - w[0].t) as f64;
            let v0 = w[0].speed.unwrap_or(0) as f64 / 3.6;
            let v1 = w[1].speed.unwrap_or(0) as f64 / 3.6;
            if w[1].speed.unwrap_or(0) > 140 || (v1 - v0).abs() / dt > MAX_ACCEL.max(MAX_DECEL) + 0.3 {
                f.push(format!("drive {}: {} → {} km/h in {dt} s", d.id, w[0].speed.unwrap_or(0), w[1].speed.unwrap_or(0)));
                break;
            }
            let km = haversine_km(w[0].lat, w[0].lon, w[1].lat, w[1].lon);
            if km / (dt / 3600.0) > 150.0 {
                f.push(format!("drive {}: implied speed {:.0} km/h between samples", d.id, km / (dt / 3600.0)));
                break;
            }
        }
    }
    r.add("no impossible speeds or accelerations", s.drives.len(), f);

    // 6. place continuity
    let mut f = vec![];
    for w in s.drives.windows(2) {
        let a = &s.positions[w[0].pos.1 - 1];
        let b = &s.positions[w[1].pos.0];
        if w[0].to != w[1].from {
            f.push(format!("drive {} ends at {}, drive {} starts at {}", w[0].id, w[0].to, w[1].id, w[1].from));
        } else if haversine_km(a.lat, a.lon, b.lat, b.lon) > 0.25 {
            f.push(format!("drive {} → {}: {:.0} m apart at {}", w[0].id, w[1].id, haversine_km(a.lat, a.lon, b.lat, b.lon) * 1000.0, w[0].to));
        }
        if w[1].start < w[0].end {
            f.push(format!("drives {} and {} overlap", w[0].id, w[1].id));
        }
    }
    r.add("place continuity", s.drives.len(), f);

    // 7. schedule sanity
    let mut f = vec![];
    let cal = &src.calendar;
    for b in &s.plan.blocks {
        let d = TZ.timestamp_opt(b.start, 0).unwrap().date_naive();
        match b.purpose {
            Purpose::Class if !cal.is_class_day(d) => f.push(format!("class on {d} (break/weekend/outside a semester)")),
            Purpose::Finals if !cal.is_finals(d) => f.push(format!("final exam on {d} outside finals")),
            _ => {}
        }
        if b.purpose == Purpose::Class && cal.break_name(d).is_some() {
            f.push(format!("class during {} on {d}", cal.break_name(d).unwrap()));
        }
    }
    for w in s.plan.blocks.windows(2) {
        if let Some(e) = w[0].end
            && e > w[1].start && w[1].purpose != Purpose::Home {
                f.push(format!("{:?} at {} overlaps {:?} at {}", w[0].purpose, fmt_t(w[0].start), w[1].purpose, fmt_t(w[1].start)));
            }
    }
    for w in s.charges.windows(2) {
        if w[1].start < w[0].end {
            f.push(format!("charges {} and {} overlap", w[0].id, w[1].id));
        }
    }
    for c in &s.charges {
        if s.drives.iter().any(|d| d.start < c.end && d.end > c.start) {
            f.push(format!("charge {} overlaps a drive", c.id));
        }
    }
    for w in s.states.windows(2) {
        if w[1].start != w[0].end {
            f.push(format!("state timeline gap/overlap at {}", fmt_t(w[1].start)));
            break;
        }
    }
    r.add("schedule sanity (classes, finals, overlaps, states)", s.plan.blocks.len(), f);

    // 8. yearly plausibility vs vehicle.json
    let mut f = vec![];
    if !(250.0..=320.0).contains(&sum.wh_per_mi) {
        f.push(format!("{:.0} Wh/mi outside 250–320", sum.wh_per_mi));
    }
    let rated_wh_mi = src.vehicle.rated_eff() * 1000.0 * 1.609_344;
    if sum.wh_per_mi < rated_wh_mi * 0.95 {
        f.push(format!("{:.0} Wh/mi is better than the EPA-rated {:.0} Wh/mi", sum.wh_per_mi, rated_wh_mi));
    }
    if !(0.3..=2.0).contains(&sum.drain_pct_per_day) {
        f.push(format!("parked drain {:.2} %/day", sum.drain_pct_per_day));
    }
    let span_days = (s.end - s.start) as f64 / 86_400.0;
    let mi_per_year = sum.distance_mi * 365.0 / span_days;
    if span_days > 300.0 && !(6000.0..=16000.0).contains(&mi_per_year) {
        f.push(format!("{mi_per_year:.0} mi/year"));
    }
    let balance = sum.energy_added_kwh - sum.drive_energy_kwh - sum.parked_drain_kwh - sum.precondition_kwh;
    let e_first = s.ledger.first().map_or(0.0, |l| l.e_before);
    let e_last = s.ledger.last().map_or(0.0, |l| l.e_after);
    if (balance - (e_last - e_first)).abs() > 0.5 {
        f.push(format!("energy balance off: added − used − drain = {:.2}, Δ battery = {:.2}", balance, e_last - e_first));
    }
    r.add("yearly plausibility vs vehicle.json", 1, f);
    r
}
