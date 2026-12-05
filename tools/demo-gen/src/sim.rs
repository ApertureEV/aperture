//! The year simulation: walks the planned visits, driving between them,
//! parking (vampire drain, sleep, Sentry, preconditioning, software updates)
//! and charging. Every energy movement goes through one battery ledger, so
//! SoC, rated range, odometer and costs stay consistent across the year.

use chrono::{Datelike, NaiveDate, TimeZone, Timelike};

use crate::charging::{self, ChargeParams, Charger};
use crate::physics::{self, DriveParams};
use crate::rng::Rng;
use crate::schedule::{Plan, Planner, Purpose, TZ, Visit};
use crate::sources::Sources;

#[derive(Clone, Debug)]
pub struct Pos {
    pub t: i64,
    pub lat: f64,
    pub lon: f64,
    pub speed: Option<i32>,
    pub power: i32,
    pub elev: i32,
    pub odometer: f64,
    pub battery_level: i32,
    pub usable_level: i32,
    pub rated: f64,
    pub ideal: f64,
    pub est: f64,
    pub outside: f64,
    pub inside: f64,
    pub tpms: [f64; 4],
    pub climate_on: bool,
    /// Index into `drives` (id = index + 1); None for parked positions.
    pub drive: Option<usize>,
    pub energy: f64,
    pub power_exact: f64,
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub id: usize,
    pub from: String,
    pub to: String,
    pub route_id: String,
    pub purpose: Purpose,
    pub start: i64,
    pub end: i64,
    pub start_km: f64,
    pub end_km: f64,
    pub distance_km: f64,
    pub start_energy: f64,
    pub end_energy: f64,
    pub energy_kwh: f64,
    pub start_level: i32,
    pub end_level: i32,
    pub start_rated: f64,
    pub end_rated: f64,
    pub start_ideal: f64,
    pub end_ideal: f64,
    pub speed_max: i32,
    pub power_max: i32,
    pub power_min: i32,
    pub outside_avg: f64,
    pub inside_avg: f64,
    pub ascent: i32,
    pub descent: i32,
    pub pos: (usize, usize),
    pub max_accel: f64,
    pub max_decel: f64,
    pub preconditioned: bool,
    pub speed_factor: f64,
    pub tpms_end: [f64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeSite {
    Home,
    Campus,
    Supercharger,
    /// Non-Tesla DC fast charging (CCS adapter), priced from DCFC Tracker.
    Dcfc,
}

impl ChargeSite {
    pub fn is_dc(self) -> bool {
        matches!(self, ChargeSite::Supercharger | ChargeSite::Dcfc)
    }
}

#[derive(Clone, Debug)]
pub struct CSample {
    pub t: i64,
    pub level: i32,
    pub usable: i32,
    pub power: i32,
    pub voltage: i32,
    pub current: i32,
    pub pilot: Option<i32>,
    pub phases: Option<i32>,
    pub added: f64,
    pub rated: f64,
    pub ideal: f64,
    pub outside: f64,
    pub ttf_h: f64,
    pub batt_kw: f64,
    pub in_kw: f64,
    pub used: f64,
    pub energy: f64,
}

#[derive(Clone, Debug)]
pub struct Charge {
    pub id: usize,
    pub place: String,
    pub site: ChargeSite,
    pub start: i64,
    pub end: i64,
    pub start_energy: f64,
    pub end_energy: f64,
    pub added: f64,
    pub used: f64,
    pub rate: f64,
    pub cost: f64,
    pub start_level: i32,
    pub end_level: i32,
    pub start_rated: f64,
    pub end_rated: f64,
    pub start_ideal: f64,
    pub end_ideal: f64,
    pub power_max: i32,
    pub outside_avg: f64,
    pub samples: (usize, usize),
    pub position: usize,
    pub limit_soc: i32,
    pub complete: bool,
    pub lat: f64,
    pub lon: f64,
    /// Non-Tesla DC: the time-weighted USD/kWh over the session (DCFC Tracker's rate).
    pub dcfc_rate: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Online,
    Asleep,
    Offline,
    Driving,
    Charging,
    Updating,
}
impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Online => "online",
            State::Asleep => "asleep",
            State::Offline => "offline",
            State::Driving => "driving",
            State::Charging => "charging",
            State::Updating => "updating",
        }
    }
    /// TeslaMate's `states_status` value.
    pub fn teslamate(self) -> &'static str {
        match self {
            State::Asleep => "asleep",
            State::Offline => "offline",
            _ => "online",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub state: State,
}

#[derive(Clone, Debug)]
pub struct Update {
    pub start: i64,
    pub end: i64,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct Ledger {
    pub start: i64,
    pub end: i64,
    pub kind: &'static str, // park | precondition | drive | charge
    pub place: String,
    pub id: usize,
    pub e_before: f64,
    pub delta: f64,
    pub e_after: f64,
}

pub struct Sim {
    pub start: i64,
    pub end: i64,
    pub seed: u64,
    pub drives: Vec<Drive>,
    pub positions: Vec<Pos>,
    pub charges: Vec<Charge>,
    pub csamples: Vec<CSample>,
    pub states: Vec<Span>,
    pub updates: Vec<Update>,
    pub ledger: Vec<Ledger>,
    pub plan: Plan,
    pub rated_eff: f64,
    pub ideal_factor: f64,
    pub capacity_start: f64,
    pub capacity_end: f64,
    pub drift_per_month: f64,
    pub first_version: String,
    pub sentry_kwh: f64,
    pub park_kwh: f64,
    pub precond_kwh: f64,
    /// Stretches (unix s) when the car is not plugged in at home unless nearly empty (parked on
    /// the street, forgot): the battery runs lower and a DC top-up near the gym/Costco follows.
    pub unplugged_spells: Vec<(i64, i64)>,
}

struct Car {
    t: i64,
    place: String,
    lat: f64,
    lon: f64,
    e: f64,
    odo: f64,
    cabin: f64,
    tire_cold: f64,
    recent_eff: f64,
    plugged: bool,
}

pub struct Config {
    pub seed: u64,
    pub start: NaiveDate,
    pub end: NaiveDate, // exclusive
}

pub fn run(src: &Sources, cfg: &Config) -> anyhow::Result<Sim> {
    let planner = Planner::new(src, cfg.seed)?;
    let ut_place = planner.p.ut.clone();
    let plan = planner.plan(cfg.start, cfg.end);
    let mut s = Sim::new(src, cfg, plan);
    s.simulate(src, &ut_place)?;
    Ok(s)
}

const MONTH_S: f64 = 30.44 * 86_400.0;

impl Sim {
    fn new(src: &Sources, cfg: &Config, plan: Plan) -> Self {
        let mut r = Rng::fork(cfg.seed, "battery");
        let drift = r.range(0.0010, 0.0020);
        let start = crate::schedule::local(cfg.start, 0, 0);
        let end = crate::schedule::local(cfg.end, 0, 0);
        let v = &src.vehicle;
        let cap0 = v.usable_kwh_new * 0.95;
        let months = (end - start) as f64 / MONTH_S;
        Sim {
            start,
            end,
            seed: cfg.seed,
            drives: vec![],
            positions: vec![],
            charges: vec![],
            csamples: vec![],
            states: vec![],
            updates: vec![],
            ledger: vec![],
            plan,
            rated_eff: v.rated_eff(),
            ideal_factor: 1.0,
            capacity_start: cap0,
            capacity_end: v.usable_kwh_new * (0.95 - drift * months),
            drift_per_month: drift,
            first_version: "2025.38.9.7 0be4c2b1a3".into(),
            sentry_kwh: 0.0,
            park_kwh: 0.0,
            precond_kwh: 0.0,
            unplugged_spells: vec![],
        }
    }

    pub fn capacity_at(&self, t: i64) -> f64 {
        let f = ((t - self.start) as f64 / (self.end - self.start) as f64).clamp(0.0, 1.0);
        self.capacity_start + (self.capacity_end - self.capacity_start) * f
    }
    pub fn level(&self, e: f64, t: i64) -> i32 {
        (100.0 * e / self.capacity_at(t)).round().clamp(0.0, 100.0) as i32
    }
    pub fn rated(&self, e: f64) -> f64 {
        r2(e / self.rated_eff)
    }
    fn state(&mut self, a: i64, b: i64, st: State) {
        if b <= a {
            return;
        }
        if let Some(l) = self.states.last_mut()
            && l.state == st && l.end == a {
                l.end = b;
                return;
            }
        self.states.push(Span { start: a, end: b, state: st });
    }
    fn ledger(&mut self, kind: &'static str, place: &str, id: usize, a: i64, b: i64, e_before: f64, delta: f64) -> f64 {
        let e_after = e_before + delta;
        self.ledger.push(Ledger { start: a, end: b, kind, place: place.to_string(), id, e_before, delta, e_after });
        e_after
    }

    fn simulate(&mut self, src: &Sources, ut_place: &str) -> anyhow::Result<()> {
        let mut rng = Rng::fork(self.seed, "sim");
        // non-Tesla DC decisions and sessions draw from their own stream
        let mut drng = Rng::fork(self.seed, "dcfc");
        {
            // about every other month, 4–7 days without plugging in at home
            let mut t = self.start;
            while t < self.end {
                if drng.chance(SPELL_CHANCE) {
                    let a = t + drng.int(0, 22) * 86_400;
                    self.unplugged_spells.push((a, a + drng.int(4, 7) * 86_400));
                }
                t += (30.44 * 86_400.0) as i64;
            }
        }
        let temp = |t: i64| src.weather.temp_at(t, TZ);
        let visits: Vec<Visit> = self.plan.visits.clone();
        let home = self.plan.home.clone();
        let hp = src.place(&home);
        let mut car = Car {
            t: self.start,
            place: home.clone(),
            lat: hp.lat,
            lon: hp.lon,
            e: self.capacity_start * 0.72,
            odo: 18_000.0 + rng.range(0.0, 4000.0),
            cabin: temp(self.start),
            tire_cold: 2.90,
            recent_eff: self.rated_eff * 1.2,
            plugged: true,
        };
        // the route's start point is the canonical parking spot
        if let Some(r) = src.routes.values().find(|r| r.from == home) {
            car.lat = r.pts[0].lat;
            car.lon = r.pts[0].lon;
        }
        // software updates: ~ every 4 months, overnight at home
        let mut update_days: Vec<(i64, String)> = vec![];
        {
            let mut ur = Rng::fork(self.seed, "updates");
            let versions = ["2025.45.8 5c9d1e0f7a", "2026.8.6 e3a17b20c4", "2026.26.4.1 9f2c8d5b6e"];
            let span = self.end - self.start;
            for (k, v) in versions.iter().enumerate() {
                let t = self.start + span * (2 * k as i64 + 1) / 6 + ur.int(-10, 10) * 86_400;
                update_days.push((t, v.to_string()));
            }
        }
        let mut dyn_leave: Option<i64> = None;
        for i in 1..visits.len() {
            let prev = visits[i - 1].clone();
            let v = visits[i].clone();
            if v.place == car.place {
                continue;
            }
            let planned = prev.end.or(dyn_leave).unwrap_or(car.t + 300);
            dyn_leave = None;
            let mut dep = planned.max(car.t + rng.int(120, 300));
            if dep >= self.end {
                break;
            }
            // trip tomorrow? raise the charge limit tonight
            let trip_soon = self.plan.trips.iter().any(|t| t.depart > car.t && t.depart - car.t < 20 * 3600);
            let route = src
                .route(&car.place, &v.place)
                .ok_or_else(|| anyhow::anyhow!("no route {} → {}", car.place, v.place))?;
            // ---- park until departure (drain, charging, preconditioning)
            let precond = self.park(src, &mut car, dep, &mut rng, &mut drng, trip_soon, &update_days, ut_place, &prev);
            dep = dep.max(car.t);
            // ---- drive
            let lt = TZ.timestamp_opt(dep, 0).unwrap();
            let cap = self.capacity_at(dep);
            let setpoint = if temp(dep) > 24.0 { 20.5 } else { 21.5 };
            let cabin_start = if precond { setpoint + rng.range(-0.5, 1.0) } else { car.cabin };
            let tp = DriveParams {
                veh: &src.vehicle,
                start_unix: dep,
                local_hour: lt.hour() as f64 + lt.minute() as f64 / 60.0,
                weekday: lt.weekday().num_days_from_monday() < 5,
                temp_at: &temp,
                cabin_start,
                setpoint,
                soc_start: car.e / cap,
                capacity_kwh: cap,
                extra_mass_kg: if v.purpose == Purpose::Trip || v.purpose == Purpose::Supercharge { 140.0 } else { 80.0 },
                tire_cold_bar: car.tire_cold,
            };
            let tr = physics::simulate(route, &tp, &mut rng);
            let id = self.drives.len() + 1;
            let p0 = self.positions.len();
            let e0 = car.e;
            let odo0 = car.odo;
            for smp in &tr.samples {
                let e = e0 - smp.energy_kwh;
                let t = smp.t as i64;
                let lvl = self.level(e, t);
                let cold = ((10.0 - smp.outside) / 6.0).round().clamp(0.0, 3.0) as i32;
                let rated = self.rated(e);
                self.positions.push(Pos {
                    t,
                    lat: smp.lat,
                    lon: smp.lon,
                    speed: Some(smp.v_kmh.round() as i32),
                    power: smp.p_kw.round() as i32,
                    elev: smp.elev.round() as i32,
                    odometer: odo0 + smp.dist_km,
                    battery_level: lvl,
                    usable_level: (lvl - cold).max(0),
                    rated,
                    ideal: r2(rated * self.ideal_factor),
                    est: r2(e / car.recent_eff),
                    outside: r1(smp.outside),
                    inside: r1(smp.inside),
                    tpms: smp.tire_bar.map(r1),
                    climate_on: smp.climate_on,
                    drive: Some(id - 1),
                    energy: e,
                    power_exact: smp.p_kw,
                });
            }
            let p1 = self.positions.len();
            let ps = &self.positions[p0..p1];
            let end_t = ps[ps.len() - 1].t;
            let e1 = e0 - tr.energy_kwh;
            let (mut asc, mut desc) = (0, 0);
            for w in ps.windows(2) {
                let d = w[1].elev - w[0].elev;
                if d > 0 { asc += d } else { desc -= d }
            }
            let n = ps.len() as f64;
            let d = Drive {
                id,
                from: car.place.clone(),
                to: v.place.clone(),
                route_id: route.id.clone(),
                purpose: v.purpose,
                start: dep,
                end: end_t,
                start_km: odo0,
                end_km: odo0 + tr.distance_km,
                distance_km: tr.distance_km,
                start_energy: e0,
                end_energy: e1,
                energy_kwh: tr.energy_kwh,
                start_level: ps[0].battery_level,
                end_level: ps[ps.len() - 1].battery_level,
                start_rated: ps[0].rated,
                end_rated: ps[ps.len() - 1].rated,
                start_ideal: ps[0].ideal,
                end_ideal: ps[ps.len() - 1].ideal,
                speed_max: ps.iter().filter_map(|p| p.speed).max().unwrap_or(0),
                power_max: ps.iter().map(|p| p.power).max().unwrap_or(0),
                power_min: ps.iter().map(|p| p.power).min().unwrap_or(0),
                outside_avg: r1(ps.iter().map(|p| p.outside).sum::<f64>() / n),
                inside_avg: r1(ps.iter().map(|p| p.inside).sum::<f64>() / n),
                ascent: asc,
                descent: desc,
                pos: (p0, p1),
                max_accel: tr.max_accel,
                max_decel: tr.max_decel,
                preconditioned: precond,
                speed_factor: tr.speed_factor,
                tpms_end: ps[ps.len() - 1].tpms,
            };
            car.e = self.ledger("drive", &route.id, id, dep, end_t, e0, -tr.energy_kwh);
            debug_assert!((car.e - e1).abs() < 1e-9);
            self.state(dep, end_t, State::Driving);
            if tr.distance_km > 2.0 {
                car.recent_eff = 0.85 * car.recent_eff + 0.15 * (tr.energy_kwh / tr.distance_km);
            }
            car.odo = d.end_km;
            car.t = end_t;
            car.place = v.place.clone();
            let lp = &self.positions[p1 - 1];
            car.lat = lp.lat;
            car.lon = lp.lon;
            car.cabin = tr.end_cabin;
            car.plugged = false;
            self.drives.push(d);
            if car.e < 0.03 * cap {
                anyhow::bail!("battery nearly empty after drive {id} ({} → {})", route.from, route.to);
            }
            // tyre top-up at Costco / errands when low
            if matches!(v.purpose, Purpose::Costco | Purpose::Errand) && car.tire_cold < 2.74 {
                car.tire_cold = rng.range(2.88, 2.95);
            }
            if let Some(stay) = v.stay {
                dyn_leave = Some(car.t + stay);
            }
            // ---- Supercharger stop: charge enough to reach the next charging opportunity
            if v.purpose == Purpose::Supercharge {
                let mut km = 0.0;
                let mut j = i;
                while j + 1 < visits.len() {
                    km += src.route(&visits[j].place, &visits[j + 1].place).map_or(0.0, |r| r.distance_km);
                    j += 1;
                    if visits[j].purpose == Purpose::Supercharge || visits[j].place == home {
                        break;
                    }
                }
                let cap = self.capacity_at(car.t);
                // highway driving at a heavy foot plus HVAC, and a 12–18 % arrival buffer
                let need = km * 0.205 + rng.range(0.12, 0.18) * cap;
                let target = (need / cap).max(car.e / cap + 0.10).min(rng.range(0.85, 0.92));
                let start = car.t + rng.int(60, 150);
                if target > car.e / cap + 0.03 {
                    self.state(car.t, start, State::Online);
                    car.t = start;
                    // a non-Tesla DC site in the same lot: used on the way home when the
                    // Superchargers are queued (holiday travel), topping up properly while there
                    let alt = dcfc_next_to(src, &car.place, start).filter(|_| car.e / cap < 0.75 && drng.chance(0.7));
                    match alt {
                        Some(site) => {
                            let t = target.max(drng.range(0.84, 0.9));
                            self.charge(src, &mut car, Charger::Ccs, Some(&site), start, None, t * cap, (t * 100.0).round() as i32, &mut drng)
                        }
                        None => self.charge(src, &mut car, Charger::Supercharger, None, start, None, target * cap, (target * 100.0).round() as i32, &mut rng),
                    }
                    dyn_leave = Some(car.t + rng.int(60, 300));
                } else {
                    dyn_leave = Some(car.t + rng.int(300, 900));
                }
            }
        }
        // park until the end of the span
        let last = visits.last().cloned().unwrap();
        let end = self.end;
        self.park(src, &mut car, end, &mut rng, &mut drng, false, &update_days, ut_place, &last);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn charge(&mut self, src: &Sources, car: &mut Car, kind: Charger, at: Option<&str>, start: i64, stop_by: Option<i64>, e_target: f64, limit: i32, rng: &mut Rng) {
        let temp = |t: i64| src.weather.temp_at(t, TZ);
        let cap = self.capacity_at(start);
        // `at`: a charging site next to where the car is (non-Tesla DC); the session is there
        let place_id = at.unwrap_or(&car.place).to_string();
        let (lat, lon) = match at {
            Some(id) => (src.place(id).lat, src.place(id).lon),
            None => (car.lat, car.lon),
        };
        let tr = charging::simulate(
            &ChargeParams {
                veh: &src.vehicle,
                kind,
                start,
                stop_by,
                site_max_kw: src.place(&place_id).max_kw,
                e_start: car.e,
                e_target,
                capacity: cap,
                temp_at: &temp,
            },
            rng,
        );
        if tr.added < 0.05 {
            // unplugged before anything went in: TeslaMate keeps no session
            self.state(car.t, tr.end_t.max(car.t), State::Online);
            car.t = car.t.max(tr.end_t);
            return;
        }
        let id = self.charges.len() + 1;
        let mut dcfc_rate = None;
        let (site, cost) = match kind {
            Charger::HomeL2 => (ChargeSite::Home, r2(src.rates.home_per_kwh * tr.used.max(tr.added))),
            Charger::Campus { .. } => (ChargeSite::Campus, r2(src.rates.ut_per_kwh * tr.used.max(tr.added))),
            Charger::Supercharger => {
                // time-of-use: each interval's energy at the price in force (local time)
                let price = src.rates.sc_price(&car.place);
                let mut c = 0.0;
                for w in tr.samples.windows(2) {
                    let lt = TZ.timestamp_opt(w[0].t, 0).unwrap();
                    c += (w[1].used - w[0].used) * price.at_minute(lt.hour() * 60 + lt.minute());
                }
                (ChargeSite::Supercharger, r2(c))
            }
            Charger::Ccs => {
                // DCFC Tracker: time-weighted rate over every minute of the session (local time),
                // × max(used, added), rounded to cents (backend/src/dcfc/pricing.rs)
                let day = TZ.timestamp_opt(start, 0).unwrap().date_naive();
                let price = src.rates.dcfc.get(&place_id).map(|p| p.on(day).clone()).unwrap_or(crate::sources::ScPrice { flat: Some(src.rates.sc_default_per_kwh), tou: vec![] });
                let (mut sum, mut n) = (0.0, 0);
                let mut m = start;
                while m < tr.end_t.max(start + 60) {
                    let lt = TZ.timestamp_opt(m, 0).unwrap();
                    sum += price.at_minute(lt.hour() * 60 + lt.minute());
                    n += 1;
                    m += 60;
                }
                let rate = ((sum / n as f64) * 1e6).round() / 1e6;
                dcfc_rate = Some(rate);
                // on the stored (rounded) energies, so the backend recomputes the same cents
                (ChargeSite::Dcfc, r2(rate * r2(tr.used).max(r2(tr.added))))
            }
        };
        let rate = if tr.used > 0.0 { cost / tr.used.max(tr.added) } else { 0.0 };
        let s0 = self.csamples.len();
        let dc = kind.is_dc();
        for x in &tr.samples {
            let lvl = self.level(x.energy, x.t);
            let cold = ((10.0 - x.outside) / 6.0).round().clamp(0.0, 3.0) as i32;
            let rated = self.rated(x.energy);
            self.csamples.push(CSample {
                t: x.t,
                level: lvl,
                usable: (lvl - cold).max(0),
                power: x.in_kw.round() as i32,
                voltage: x.voltage.round() as i32,
                current: x.current.round() as i32,
                pilot: if dc { None } else { Some(x.pilot.round() as i32) },
                phases: if dc { None } else { Some(1) },
                added: r2(x.added),
                rated,
                ideal: r2(rated * self.ideal_factor),
                outside: r1(x.outside),
                ttf_h: r2(x.ttf_h),
                batt_kw: x.batt_kw,
                in_kw: x.in_kw,
                used: x.used,
                energy: x.energy,
            });
        }
        let s1 = self.csamples.len();
        // samples carry the mean battery/input power over the preceding interval
        for k in (s0 + 1..s1).rev() {
            let (a, b) = (&self.csamples[k - 1], &self.csamples[k]);
            let dt = (b.t - a.t) as f64 / 3600.0;
            let (mb, mi) = if dt > 0.0 { ((b.energy - a.energy) / dt, (b.used - a.used) / dt) } else { (0.0, 0.0) };
            self.csamples[k].batt_kw = mb;
            self.csamples[k].in_kw = mi;
        }
        // the parked position TeslaMate links the session to
        let pos_idx = self.positions.len();
        let lvl0 = self.level(car.e, start);
        self.positions.push(Pos {
            t: start,
            lat,
            lon,
            speed: None,
            power: 0,
            elev: self.positions.last().map_or(150, |p| p.elev),
            odometer: car.odo,
            battery_level: lvl0,
            usable_level: lvl0,
            rated: self.rated(car.e),
            ideal: r2(self.rated(car.e) * self.ideal_factor),
            est: r2(car.e / car.recent_eff),
            outside: r1(temp(start)),
            inside: r1(car.cabin),
            tpms: [car.tire_cold; 4].map(r1),
            climate_on: false,
            drive: None,
            energy: car.e,
            power_exact: 0.0,
        });
        let ss = &self.csamples[s0..s1];
        let e0 = car.e;
        let c = Charge {
            id,
            place: place_id.clone(),
            site,
            start,
            end: tr.end_t,
            start_energy: e0,
            end_energy: e0 + tr.added,
            added: r2(tr.added),
            used: r2(tr.used),
            rate,
            cost,
            start_level: ss[0].level,
            end_level: ss[ss.len() - 1].level,
            start_rated: ss[0].rated,
            end_rated: ss[ss.len() - 1].rated,
            start_ideal: ss[0].ideal,
            end_ideal: ss[ss.len() - 1].ideal,
            power_max: ss.iter().map(|x| x.power).max().unwrap_or(0),
            outside_avg: r1(ss.iter().map(|x| x.outside).sum::<f64>() / ss.len() as f64),
            samples: (s0, s1),
            position: pos_idx,
            limit_soc: limit,
            complete: tr.complete,
            lat,
            lon,
            dcfc_rate,
        };
        self.state(car.t, start, State::Online);
        self.state(start, tr.end_t, State::Charging);
        car.e = self.ledger("charge", &place_id, id, start, tr.end_t, e0, tr.added);
        car.t = tr.end_t;
        self.charges.push(c);
    }

    /// Parked at `car.place` until `until`: drain, sleep, Sentry, charging,
    /// updates and preconditioning. Returns whether the cabin was preconditioned.
    #[allow(clippy::too_many_arguments)]
    fn park(&mut self, src: &Sources, car: &mut Car, until: i64, rng: &mut Rng, drng: &mut Rng, trip_soon: bool, updates: &[(i64, String)], ut_place: &str, visit: &Visit) -> bool {
        let temp = |t: i64| src.weather.temp_at(t, TZ);
        let home = self.plan.home.clone();
        let at_home = car.place == home;
        let arrive = car.t;
        let cap = self.capacity_at(arrive);
        let soc = car.e / cap;
        let lt = TZ.timestamp_opt(arrive, 0).unwrap();
        let hour = lt.hour();
        // ---- charging decision
        let mut charged = false;
        let home_out = home_charger_out(arrive);
        let unplugged = self.unplugged_spells.iter().any(|(a, b)| arrive >= *a && arrive < *b);
        if at_home && until - arrive > 1800 && !home_out && !(unplugged && soc > 0.35) {
            let evening = !(4..16).contains(&hour);
            let plug = trip_soon || soc < 0.5 || (evening && rng.chance(0.7)) || (!evening && rng.chance(0.08));
            let limit = if trip_soon { *rng.pick(&[90, 95, 100]) } else { 80 };
            if plug && soc < limit as f64 / 100.0 - 0.02 {
                car.plugged = true;
                let mut start = arrive + rng.int(60, 180);
                if let Some(op) = &src.rates.home_off_peak
                    && !trip_soon {
                        start = next_local_hour(start, op.start_hour);
                    }
                if start < until - 600 {
                    self.idle(src, car, start, rng, false);
                    self.charge(src, car, Charger::HomeL2, None, start, Some(until - 60), limit as f64 / 100.0 * cap, limit, rng);
                    charged = true;
                }
            }
        } else if car.place == ut_place || src.rates.ut_place.as_deref() == Some(car.place.as_str()) {
            // cheap campus power: used when the battery is getting low, now and then otherwise
            let p = if soc < 0.6 { 0.6 } else if soc < 0.72 { 0.3 } else { 0.0 };
            if until - arrive > 90 * 60 && rng.chance(p) {
                let start = arrive + rng.int(180, 600);
                self.idle(src, car, start, rng, true);
                let kw = src.vehicle.campus_kw.unwrap_or(src.rates.ut_power_kw);
                let mut stop = until - rng.int(300, 900);
                if let Some(h) = src.rates.ut_time_limit_h {
                    // move the car before the time limit
                    stop = stop.min(start + (h * 3600.0) as i64 - rng.int(300, 1200));
                }
                self.charge(src, car, Charger::Campus { kw }, None, start, Some(stop), 0.8 * cap, 80, rng);
                charged = true;
            }
        }
        // ---- non-Tesla DC fast charger next to this place (EA at the gym's shopping centre, EVgo
        // by Costco): a quick top-up when the battery is low and home charging is not enough
        // (or a trip is coming up)
        if !charged
            && !at_home
            && until - arrive > 25 * 60
            && let Some(site) = dcfc_next_to(src, &car.place, arrive)
        {
            // Costco runs are long enough for a real top-up next door; the gym stop is not
            let shop = src.place(&car.place).kind == "wholesale";
            let p = if trip_soon {
                0.8
            } else if (home_out || unplugged) && soc < 0.5 {
                0.9
            } else if soc < 0.35 {
                0.8
            } else if soc < 0.5 {
                0.4
            } else if shop && soc < 0.8 {
                0.5
            } else {
                0.0
            };
            if drng.chance(p) {
                let start = arrive + drng.int(120, 360);
                self.idle(src, car, start, rng, false);
                let target = drng.range(0.72, 0.86);
                // 20–45 min plugged in, then move the car (idle fees)
                let stop = (start + drng.int(20, 45) * 60).min(until - drng.int(300, 600));
                if stop > start + 600 && target > soc + 0.08 {
                    let limit = (target * 100.0).round() as i32;
                    self.charge(src, car, Charger::Ccs, Some(&site), start, Some(stop), target * cap, limit, drng);
                    charged = true;
                }
            }
        }
        let _ = charged;
        // ---- software update overnight at home
        if at_home {
            for (t, ver) in updates {
                let lt0 = TZ.timestamp_opt(*t, 0).unwrap().date_naive();
                let at = crate::schedule::local(lt0, 1, 30);
                let dur = rng.int(22 * 60, 38 * 60);
                if at >= car.t + 1800 && at + dur < until - 1800 && !self.updates.iter().any(|u| &u.version == ver) {
                    self.idle(src, car, at, rng, false);
                    self.state(at, at + dur, State::Updating);
                    let dr = 0.35 * dur as f64 / 3600.0;
                    car.e = self.ledger("park", &car.place.clone(), 0, at, at + dur, car.e, -dr);
                    self.park_kwh += dr;
                    self.updates.push(Update { start: at, end: at + dur, version: ver.clone() });
                    car.t = at + dur;
                }
            }
        }
        // ---- preconditioning before departure
        let t_dep = temp(until);
        let p_pre = if t_dep > 32.0 { 0.45 } else if t_dep > 29.0 { 0.25 } else if t_dep < 5.0 { 0.4 } else if t_dep < 9.0 { 0.15 } else { 0.0 };
        let precond = until < self.end && visit.purpose != Purpose::Supercharge && rng.chance(p_pre);
        let pre_len = rng.int(8 * 60, 16 * 60);
        let pre_start = (until - pre_len).max(car.t);
        let long = until - car.t > 30 * 60;
        let sentry = !at_home && long && rng.chance(if car.place == ut_place { 0.45 } else { 0.2 });
        self.idle(src, car, if precond { pre_start } else { until }, rng, sentry);
        if precond && until > car.t {
            let kw = if t_dep > 25.0 { rng.range(3.5, 5.5) } else { rng.range(2.5, 4.0) };
            let dur = until - car.t;
            let kwh = kw * dur as f64 / 3600.0;
            self.state(car.t, until, State::Online);
            if !(at_home && car.plugged) {
                car.e = self.ledger("precondition", &car.place.clone(), 0, car.t, until, car.e, -kwh);
                self.precond_kwh += kwh;
            }
            car.t = until;
        }
        // cabin soak while parked handled in idle(); preconditioned cabin is set by the caller
        precond
    }

    /// Parked, not charging, from car.t to `until`: online after arrival, then
    /// asleep with periodic wake-ups; with Sentry the car stays online.
    fn idle(&mut self, src: &Sources, car: &mut Car, until: i64, rng: &mut Rng, sentry: bool) {
        if until <= car.t {
            return;
        }
        let temp = |t: i64| src.weather.temp_at(t, TZ);
        let a = car.t;
        let place = car.place.clone();
        let mut drain = 0.0;
        let mut t = a;
        let offline = rng.chance(if sentry { 0.08 } else { 0.03 });
        if sentry {
            let kw = rng.range(0.13, 0.19);
            let st = if offline { State::Offline } else { State::Online };
            self.state(t, until, st);
            drain += kw * (until - t) as f64 / 3600.0;
            self.sentry_kwh += kw * (until - t) as f64 / 3600.0;
            t = until;
        }
        while t < until {
            // online idle after activity, then sleep
            let awake = rng.int(10 * 60, 20 * 60).min(until - t);
            self.state(t, t + awake, State::Online);
            drain += 0.2 * awake as f64 / 3600.0;
            t += awake;
            if t >= until {
                break;
            }
            let sleep = rng.int(4 * 3600, 9 * 3600).min(until - t);
            let st = if offline && sleep > 3 * 3600 { State::Offline } else { State::Asleep };
            self.state(t, t + sleep, st);
            drain += 0.012 * sleep as f64 / 3600.0;
            t += sleep;
            if t >= until {
                break;
            }
            // short wake-up (app check, cell keep-alive)
            let w = rng.int(3 * 60, 8 * 60).min(until - t);
            self.state(t, t + w, State::Online);
            drain += 0.2 * w as f64 / 3600.0;
            t += w;
            // fall asleep again (counted as the next loop's awake phase)
        }
        // cabin soaks towards outside + solar gain
        let lt = TZ.timestamp_opt(until, 0).unwrap();
        let h = lt.hour() as f64 + lt.minute() as f64 / 60.0;
        let sun = if (7.0..19.5).contains(&h) { ((h - 7.0) / 12.5 * std::f64::consts::PI).sin().max(0.0) } else { 0.0 };
        let covered = place.contains("ut") || place.contains("garage");
        let gain = if covered { 2.0 } else { 18.0 * sun * if (4..=9).contains(&lt.month()) { 1.0 } else { 0.6 } };
        let eq = temp(until) + gain;
        let k = (-((until - a) as f64) / 2700.0).exp();
        car.cabin = eq + (car.cabin - eq) * k;
        car.e = self.ledger("park", &place, 0, a, until, car.e, -drain);
        self.park_kwh += drain;
        car.t = until;
        // slow tyre leak ~0.03 bar/month
        car.tire_cold -= 0.03 * (until - a) as f64 / MONTH_S;
    }
}

/// Days the home Wall Connector is out of service (local dates, inclusive; fictional): a failed
/// unit waiting for its warranty replacement in February, and panel work in August. The car then
/// lives on campus Level 2 and DC fast charging near the gym and Costco.
const HOME_CHARGER_OUT: [(&str, &str); 2] = [("2026-02-17", "2026-02-27"), ("2026-07-28", "2026-08-07")];

/// Chance per month of a few days without plugging in at home.
const SPELL_CHANCE: f64 = 0.5;

fn home_charger_out(t: i64) -> bool {
    let d = TZ.timestamp_opt(t, 0).unwrap().date_naive();
    HOME_CHARGER_OUT.iter().any(|(a, b)| {
        let p = |x: &str| NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
        d >= p(a) && d <= p(b)
    })
}

/// The non-Tesla DC site next to `place` that is open at `t`, if any.
fn dcfc_next_to(src: &Sources, place: &str, t: i64) -> Option<String> {
    let day = TZ.timestamp_opt(t, 0).unwrap().date_naive();
    src.places
        .iter()
        .find(|p| p.at.as_deref() == Some(place) && src.rates.dcfc.contains_key(&p.id) && p.opened.is_none_or(|o| o <= day))
        .map(|p| p.id.clone())
}

fn next_local_hour(t: i64, hour: u32) -> i64 {
    let lt = TZ.timestamp_opt(t, 0).unwrap();
    let d = lt.date_naive();
    let today = crate::schedule::local(d, hour, 0);
    if today >= t { today } else { crate::schedule::local(d + chrono::Duration::days(1), hour, 0) }
}

pub fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
pub fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
