//! Loads the input JSON (`tools/demo-gen/sources/*.json`, or the test fixtures)
//! into the simulator's internal model. Parsing is lenient about key names so the
//! simulator does not break on small shape changes in the sources.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::geo::haversine_km;

#[derive(Clone, Debug)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub address: String,
    pub city: String,
    pub radius_m: Option<f64>,
    /// Site power cap (Superchargers) or the car's peak there (`car_max_kw`, non-Tesla DC).
    pub max_kw: Option<f64>,
    /// Charging network (non-Tesla DC fast chargers, the campus charger).
    pub network: Option<String>,
    /// Non-Tesla DC site: the existing place it sits next to (the car drives there and plugs in here).
    pub at: Option<String>,
    /// First day the site was open.
    pub opened: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug)]
pub struct RoutePt {
    pub lat: f64,
    pub lon: f64,
    pub elev: f64,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub id: String,
    pub from: String,
    pub to: String,
    pub pts: Vec<RoutePt>,
    /// Free-flow speed per edge (pts.len() - 1), km/h.
    pub speed_kmh: Vec<f64>,
    pub distance_km: f64,
    pub duration_s: f64,
    /// True when this route is the reverse of a source route.
    pub reversed: bool,
}

#[derive(Clone, Debug)]
pub struct Weather {
    /// Unix hour (secs / 3600) → °C.
    pub hourly: HashMap<i64, f64>,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct OffPeak {
    pub start_hour: u32,
    pub end_hour: u32,
    pub per_kwh: f64,
}

/// A Supercharger site's per-kWh price: flat, or time-of-use by local wall-clock time.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ScPrice {
    pub flat: Option<f64>,
    /// (from minute, to minute, USD/kWh); `to` <= `from` wraps midnight.
    pub tou: Vec<(u32, u32, f64)>,
}

impl ScPrice {
    pub fn at_minute(&self, m: u32) -> f64 {
        for &(a, b, r) in &self.tou {
            let inside = if a < b { m >= a && m < b } else { m >= a || m < b };
            if inside {
                return r;
            }
        }
        self.flat.or_else(|| self.tou.iter().map(|x| x.2).reduce(f64::max)).unwrap_or(0.45)
    }
    /// The highest price (what a flat TeslaMate geofence would use).
    pub fn peak(&self) -> f64 {
        self.flat.unwrap_or_else(|| self.tou.iter().map(|x| x.2).fold(0.0, f64::max))
    }
}

/// A non-Tesla DC fast-charging site's price (DCFC Tracker / network page), per kWh.
#[derive(Clone, Debug)]
pub struct DcfcPrice {
    pub network: String,
    /// The station's name as DCFC Tracker lists it.
    pub station_name: String,
    /// (valid from, local date; price), sorted.
    pub prices: Vec<(NaiveDate, ScPrice)>,
}

impl DcfcPrice {
    /// The price in force on a local date (the first entry before the first `from`).
    pub fn on(&self, d: NaiveDate) -> &ScPrice {
        let mut cur = &self.prices[0].1;
        for (from, p) in &self.prices {
            if *from <= d {
                cur = p;
            }
        }
        cur
    }
}

#[derive(Clone, Debug)]
pub struct Rates {
    pub home_name: String,
    pub home_per_kwh: f64,
    pub home_off_peak: Option<OffPeak>,
    pub ut_name: String,
    pub ut_per_kwh: f64,
    pub ut_power_kw: f64,
    pub ut_place: Option<String>,
    pub ut_time_limit_h: Option<f64>,
    /// Supercharger place id → price.
    pub superchargers: HashMap<String, ScPrice>,
    pub sc_default_per_kwh: f64,
    /// Non-Tesla DC place id → price.
    pub dcfc: HashMap<String, DcfcPrice>,
    pub source_notes: Vec<String>,
}

impl Rates {
    pub fn sc_price(&self, place: &str) -> ScPrice {
        self.superchargers.get(place).cloned().unwrap_or(ScPrice { flat: Some(self.sc_default_per_kwh), tou: vec![] })
    }
}

#[derive(Clone, Debug)]
pub struct Vehicle {
    pub year: i32,
    pub model: String,
    pub trim: String,
    pub trim_badging: String,
    pub usable_kwh_new: f64,
    pub rated_range_km_new: f64,
    pub curb_mass_kg: f64,
    pub cd: f64,
    pub frontal_area_m2: f64,
    pub crr: f64,
    pub drivetrain_eff: f64,
    pub regen_eff: f64,
    pub max_regen_kw: f64,
    pub ac_max_kw: f64,
    /// TeslaMate's rated consumption constant (Wh per rated km), when given.
    pub rated_wh_per_km: Option<f64>,
    pub campus_kw: Option<f64>,
    /// (SoC %, kW) sorted by SoC.
    pub sc_curve: Vec<(f64, f64)>,
}

impl Vehicle {
    /// kWh per rated km (TeslaMate's `cars.efficiency`).
    pub fn rated_eff(&self) -> f64 {
        self.rated_wh_per_km.map_or(self.usable_kwh_new / self.rated_range_km_new, |w| w / 1000.0)
    }
    pub fn sc_power(&self, soc: f64) -> f64 {
        let c = &self.sc_curve;
        if soc <= c[0].0 {
            return c[0].1;
        }
        for w in c.windows(2) {
            if soc <= w[1].0 {
                let t = (soc - w[0].0) / (w[1].0 - w[0].0);
                return w[0].1 + t * (w[1].1 - w[0].1);
            }
        }
        c[c.len() - 1].1
    }
}

#[derive(Clone, Debug)]
pub struct Semester {
    pub name: String,
    pub classes_start: NaiveDate,
    pub classes_end: NaiveDate,
    pub finals_start: NaiveDate,
    pub finals_end: NaiveDate,
    /// Exam days, when the calendar lists them (else every weekday in the finals window).
    pub finals_days: Vec<NaiveDate>,
    /// Inclusive no-class ranges (holidays, breaks).
    pub no_class: Vec<(String, NaiveDate, NaiveDate)>,
}

#[derive(Clone, Debug)]
pub struct Calendar {
    pub semesters: Vec<Semester>,
}

impl Calendar {
    pub fn semester_on(&self, d: NaiveDate) -> Option<&Semester> {
        self.semesters.iter().find(|s| d >= s.classes_start && d <= s.finals_end)
    }
    /// A regular class day: inside a semester's class period, not a holiday/break, Mon–Fri.
    pub fn is_class_day(&self, d: NaiveDate) -> bool {
        use chrono::Datelike;
        let Some(s) = self.semester_on(d) else { return false };
        d >= s.classes_start
            && d <= s.classes_end
            && d.weekday().num_days_from_monday() < 5
            && !s.no_class.iter().any(|(_, a, b)| d >= *a && d <= *b)
    }
    pub fn is_finals(&self, d: NaiveDate) -> bool {
        self.semester_on(d)
            .is_some_and(|s| if s.finals_days.is_empty() { d >= s.finals_start && d <= s.finals_end } else { s.finals_days.contains(&d) })
    }
    pub fn break_name(&self, d: NaiveDate) -> Option<String> {
        for s in &self.semesters {
            for (n, a, b) in &s.no_class {
                if d >= *a && d <= *b {
                    return Some(n.clone());
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug)]
pub struct Sources {
    pub places: Vec<Place>,
    pub routes: HashMap<(String, String), Route>,
    pub weather: Weather,
    pub rates: Rates,
    pub vehicle: Vehicle,
    pub calendar: Calendar,
    pub attribution: Vec<String>,
    pub dir: String,
}

impl Sources {
    pub fn place(&self, id: &str) -> &Place {
        self.places.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("unknown place {id}"))
    }
    pub fn has_place(&self, id: &str) -> bool {
        self.places.iter().any(|p| p.id == id)
    }
    pub fn route(&self, from: &str, to: &str) -> Option<&Route> {
        self.routes.get(&(from.to_string(), to.to_string()))
    }
    pub fn places_of(&self, kinds: &[&str]) -> Vec<&Place> {
        self.places.iter().filter(|p| kinds.contains(&p.kind.as_str())).collect()
    }
}

// ------------------------------------------------------------------ helpers

fn read_json(dir: &Path, name: &str) -> Result<Value> {
    let p = dir.join(name);
    let s = std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
    serde_json::from_str(&s).with_context(|| format!("parsing {}", p.display()))
}

fn get<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(*k).filter(|x| !x.is_null()))
}
fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    get(v, keys).and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
}
fn s(v: &Value, keys: &[&str]) -> Option<String> {
    get(v, keys).and_then(|x| x.as_str().map(str::to_string))
}
/// Accepts `[..]` or `{ "<key>": [..] }`.
fn list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    if let Some(a) = v.as_array() {
        return a.iter().collect();
    }
    if let Some(a) = v.get(key).and_then(Value::as_array) {
        return a.iter().collect();
    }
    if let Some(o) = v.get(key).and_then(Value::as_object) {
        return o.values().collect();
    }
    vec![]
}
fn date(v: &Value, keys: &[&str]) -> Option<NaiveDate> {
    s(v, keys).and_then(|x| NaiveDate::parse_from_str(&x[..10.min(x.len())], "%Y-%m-%d").ok())
}

/// (lat, lon) of a coordinate: `[lon, lat]` (GeoJSON/OSRM), `{lat, lon}` or `[lat, lon]` when
/// `latlon_order`.
fn coord(v: &Value, latlon_order: bool) -> Option<(f64, f64)> {
    if let Some(a) = v.as_array() {
        let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
        return Some(if latlon_order { (x, y) } else { (y, x) });
    }
    Some((num(v, &["lat", "latitude"])?, num(v, &["lon", "lng", "longitude"])?))
}

// ------------------------------------------------------------------ loaders

pub fn load(dir: &Path) -> Result<Sources> {
    let places = load_places(&read_json(dir, "places.json")?)?;
    let routes = load_routes(&read_json(dir, "routes.json")?, &places)?;
    let weather = load_weather(&read_json(dir, "weather.json")?)?;
    let rates = load_rates(&read_json(dir, "rates.json")?, &places)?;
    let vehicle = load_vehicle(&read_json(dir, "vehicle.json")?)?;
    let calendar = load_calendar(&read_json(dir, "calendar.json")?)?;
    let mut attribution = vec![];
    for f in ["places.json", "routes.json", "weather.json", "rates.json", "vehicle.json", "calendar.json"] {
        if let Ok(v) = read_json(dir, f) {
            for k in ["attribution", "source", "sources", "license"] {
                if let Some(x) = v.get(k) {
                    let t = match x {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    attribution.push(format!("{f}: {t}"));
                }
            }
        }
    }
    Ok(Sources { places, routes, weather, rates, vehicle, calendar, attribution, dir: dir.display().to_string() })
}

fn load_places(v: &Value) -> Result<Vec<Place>> {
    let mut out = vec![];
    for p in list(v, "places") {
        let id = s(p, &["id", "key", "slug"]).ok_or_else(|| anyhow!("place without id: {p}"))?;
        let (lat, lon) = coord(p, false)
            .or_else(|| get(p, &["location", "coordinates", "coord"]).and_then(|c| coord(c, false)))
            .ok_or_else(|| anyhow!("place {id} has no coordinates"))?;
        out.push(Place {
            name: s(p, &["name", "label", "title"]).unwrap_or_else(|| id.clone()),
            kind: s(p, &["kind", "type", "category", "role"]).unwrap_or_else(|| "other".into()),
            address: s(p, &["address", "display_name", "street"]).unwrap_or_default(),
            city: s(p, &["city"]).unwrap_or_else(|| guess_city(lat, lon).into()),
            radius_m: num(p, &["radius_m", "radius"]),
            max_kw: num(p, &["car_max_kw"]).or_else(|| num(p, &["max_kw"])),
            network: s(p, &["network"]),
            at: s(p, &["at", "next_to"]),
            opened: date(p, &["opened"]),
            id,
            lat,
            lon,
        });
    }
    if out.is_empty() {
        bail!("places.json has no places");
    }
    Ok(out)
}

fn load_routes(v: &Value, places: &[Place]) -> Result<HashMap<(String, String), Route>> {
    let mut routes_in: Vec<Value> = vec![];
    let mut map = HashMap::new();
    let mut pending: Vec<Value> = list(v, "routes").into_iter().cloned().collect();
    for _ in 0..2 {
        let batch = std::mem::take(&mut pending);
        for r in &batch {
            route_one(r, places, &mut map, &mut routes_in)?;
        }
        pending = std::mem::take(&mut routes_in);
    }
    reverse_missing(&mut map);
    Ok(map)
}

fn route_one(r: &Value, places: &[Place], map: &mut HashMap<(String, String), Route>, routes_in: &mut Vec<Value>) -> Result<()> {
    {
        let from = s(r, &["from", "origin", "start"]).ok_or_else(|| anyhow!("route without from"))?;
        let to = s(r, &["to", "destination", "end"]).ok_or_else(|| anyhow!("route without to"))?;
        let id = s(r, &["id", "key"]).unwrap_or_else(|| format!("{from}__{to}"));
        // geometry: coordinates [[lon,lat],..] | geometry.coordinates | points [{lat,lon,elev}]
        // `points: [[lon, lat, cum_dist_m, speed_kmh, elevation_m], ...]` (tools/demo-gen-fetch)
        if let Some(pa) = r.get("points").and_then(Value::as_array).filter(|a| a.first().and_then(Value::as_array).is_some_and(|x| x.len() >= 5)) {
            let mut coords = vec![];
            let mut sp = vec![];
            let mut el = vec![];
            for p in pa {
                let a = p.as_array().ok_or_else(|| anyhow!("route {id}: bad point"))?;
                let f = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
                coords.push(json!([f(0), f(1)]));
                sp.push(f(3));
                el.push(f(4));
            }
            sp.pop();
            let mut rr = r.clone();
            let o = rr.as_object_mut().unwrap();
            o.remove("points");
            o.insert("coordinates".into(), Value::Array(coords));
            o.insert("speed_kmh".into(), json!(sp));
            o.insert("elevation_m".into(), json!(el));
            o.insert("id".into(), json!(id));
            o.insert("from".into(), json!(from));
            o.insert("to".into(), json!(to));
            routes_in.push(rr);
            return Ok(());
        }
        let geom = get(r, &["coordinates", "geometry", "points", "path"]).ok_or_else(|| anyhow!("route {id} has no geometry"))?;
        let geom = geom.get("coordinates").unwrap_or(geom);
        let latlon = r.get("coordinate_order").and_then(Value::as_str) == Some("latlon");
        let arr = geom.as_array().ok_or_else(|| anyhow!("route {id}: geometry is not an array"))?;
        let mut pts = vec![];
        for c in arr {
            let (lat, lon) = coord(c, latlon).ok_or_else(|| anyhow!("route {id}: bad coordinate"))?;
            let elev = c
                .as_array()
                .and_then(|a| a.get(2))
                .and_then(Value::as_f64)
                .or_else(|| num(c, &["elev", "elevation", "ele", "alt"]));
            pts.push((lat, lon, elev));
        }
        let elevs: Option<Vec<f64>> = get(r, &["elevation_m", "elevation", "elevations"])
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect());
        let ann = r.get("annotation").or_else(|| r.get("annotations"));
        let speeds: Option<Vec<f64>> = get(r, &["speed_kmh", "speeds_kmh", "segment_speeds_kmh"])
            .or_else(|| ann.and_then(|a| get(a, &["speed_kmh"])))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .or_else(|| {
                // OSRM annotation.speed is m/s
                get(r, &["speed_ms", "speed"])
                    .or_else(|| ann.and_then(|a| a.get("speed")))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_f64).map(|x| x * 3.6).collect())
            });
        let mut rp: Vec<RoutePt> = pts
            .iter()
            .enumerate()
            .map(|(i, &(lat, lon, e))| RoutePt {
                lat,
                lon,
                elev: e.or_else(|| elevs.as_ref().and_then(|v| v.get(i).copied())).unwrap_or(f64::NAN),
            })
            .collect();
        // Fill missing elevation by interpolation (or a flat 150 m).
        fill_nan(&mut rp);
        // Drop zero-length edges, keeping speeds aligned.
        let mut sp = speeds.unwrap_or_default();
        let n_edges = rp.len().saturating_sub(1);
        if sp.len() != n_edges {
            // Segment speeds given per coarser segment or missing: stretch to edges.
            let base = if sp.is_empty() { vec![45.0] } else { sp.clone() };
            sp = (0..n_edges).map(|i| base[(i * base.len()) / n_edges.max(1)]).collect();
        }
        let mut pts2 = vec![rp[0]];
        let mut sp2 = vec![];
        for i in 1..rp.len() {
            let a = pts2[pts2.len() - 1];
            if haversine_km(a.lat, a.lon, rp[i].lat, rp[i].lon) < 0.0005 {
                continue;
            }
            pts2.push(rp[i]);
            sp2.push(sp[i - 1].clamp(5.0, 130.0));
        }
        if pts2.len() < 2 {
            return Ok(());
        }
        let distance_km: f64 = pts2.windows(2).map(|w| haversine_km(w[0].lat, w[0].lon, w[1].lat, w[1].lon)).sum();
        let duration_s = num(r, &["duration_s", "duration"]).unwrap_or_else(|| {
            pts2.windows(2)
                .zip(&sp2)
                .map(|(w, v)| haversine_km(w[0].lat, w[0].lon, w[1].lat, w[1].lon) / v * 3600.0)
                .sum()
        });
        let route = Route { id, from: from.clone(), to: to.clone(), pts: pts2, speed_kmh: sp2, distance_km, duration_s, reversed: false };
        if !places.iter().any(|p| p.id == from) || !places.iter().any(|p| p.id == to) {
            eprintln!("warning: route {} references an unknown place; skipped", route.id);
            return Ok(());
        }
        map.insert((from, to), route);
    }
    Ok(())
}

/// Adds the reverse of routes where only one direction exists.
fn reverse_missing(map: &mut HashMap<(String, String), Route>) {
    let keys: Vec<_> = map.keys().cloned().collect();
    for (a, b) in keys {
        if !map.contains_key(&(b.clone(), a.clone())) {
            let r = &map[&(a.clone(), b.clone())];
            let mut pts = r.pts.clone();
            pts.reverse();
            let mut sp = r.speed_kmh.clone();
            sp.reverse();
            let rev = Route {
                id: format!("{}__rev", r.id),
                from: b.clone(),
                to: a.clone(),
                pts,
                speed_kmh: sp,
                distance_km: r.distance_km,
                duration_s: r.duration_s,
                reversed: true,
            };
            map.insert((b, a), rev);
        }
    }
}

fn fill_nan(p: &mut [RoutePt]) {
    let known: Vec<usize> = (0..p.len()).filter(|&i| p[i].elev.is_finite()).collect();
    if known.is_empty() {
        p.iter_mut().for_each(|x| x.elev = 150.0);
        return;
    }
    for i in 0..p.len() {
        if p[i].elev.is_finite() {
            continue;
        }
        let prev = known.iter().rev().find(|&&k| k < i).copied();
        let next = known.iter().find(|&&k| k > i).copied();
        p[i].elev = match (prev, next) {
            (Some(a), Some(b)) => p[a].elev + (p[b].elev - p[a].elev) * (i - a) as f64 / (b - a) as f64,
            (Some(a), None) => p[a].elev,
            (None, Some(b)) => p[b].elev,
            _ => 150.0,
        };
    }
}

fn load_weather(v: &Value) -> Result<Weather> {
    let tz: Tz = s(v, &["timezone"]).and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::UTC);
    let mut hourly = HashMap::new();
    let parse_t = |t: &str| -> Option<i64> {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
            return Some(dt.timestamp());
        }
        let n = NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M")
            .or_else(|_| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S"))
            .ok()?;
        tz.from_local_datetime(&n).earliest().map(|d| d.timestamp())
    };
    let h = v.get("hourly").unwrap_or(v);
    if let (Some(ts), Some(vals)) = (
        get(h, &["time", "times"]).and_then(Value::as_array),
        get(h, &["temperature_2m", "temp_c", "temperature_c", "temperature"]).and_then(Value::as_array),
    ) {
        for (t, x) in ts.iter().zip(vals) {
            if let (Some(t), Some(x)) = (t.as_str().and_then(parse_t), x.as_f64()) {
                hourly.insert(t.div_euclid(3600), x);
            }
        }
    } else if let Some(start) = s(v, &["start_utc"])
        .and_then(|t| NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M").ok().map(|n| n.and_utc().timestamp()))
        .or_else(|| s(v, &["start"]).and_then(|t| parse_t(&t)))
    {
        if let Some(vals) = get(v, &["temp_c", "temps_c", "values"]).and_then(Value::as_array) {
            for (i, x) in vals.iter().enumerate() {
                if let Some(x) = x.as_f64() {
                    hourly.insert(start.div_euclid(3600) + i as i64, x);
                }
            }
        }
    } else {
        for rec in list(v, "hours") {
            if let (Some(t), Some(x)) = (s(rec, &["time", "t"]).and_then(|t| parse_t(&t)), num(rec, &["temp_c", "c", "temperature_2m"])) {
                hourly.insert(t.div_euclid(3600), x);
            }
        }
    }
    Ok(Weather { hourly, source: s(v, &["source", "attribution"]).unwrap_or_else(|| "weather.json".into()) })
}

impl Weather {
    /// Outside temperature at a unix time: hourly data (linear), else Austin climatology.
    pub fn temp_at(&self, unix: i64, tz: Tz) -> f64 {
        let h = unix.div_euclid(3600);
        let f = (unix.rem_euclid(3600)) as f64 / 3600.0;
        match (self.hourly.get(&h), self.hourly.get(&(h + 1))) {
            (Some(a), Some(b)) => a + (b - a) * f,
            (Some(a), None) | (None, Some(a)) => *a,
            _ => climatology(unix, tz),
        }
    }
    pub fn coverage(&self) -> Option<(i64, i64)> {
        let min = self.hourly.keys().min()?;
        let max = self.hourly.keys().max()?;
        Some((min * 3600, max * 3600))
    }
}

/// Austin (Camp Mabry) monthly normal highs/lows, °C, with a min at 06:00 and max at 15:00.
pub fn climatology(unix: i64, tz: Tz) -> f64 {
    use chrono::{Datelike, Timelike};
    const HI: [f64; 12] = [16.7, 18.9, 22.8, 26.7, 30.6, 33.9, 35.6, 36.1, 32.8, 27.8, 21.7, 17.2];
    const LO: [f64; 12] = [5.6, 7.2, 11.1, 15.0, 19.4, 22.8, 23.9, 23.9, 21.1, 16.1, 10.6, 6.1];
    let dt = tz.timestamp_opt(unix, 0).unwrap();
    let m = dt.month0() as usize;
    let h = dt.hour() as f64 + dt.minute() as f64 / 60.0;
    // piecewise cosine between 06:00 (min) and 15:00 (max)
    let x = if (6.0..15.0).contains(&h) {
        0.5 - 0.5 * (std::f64::consts::PI * (h - 6.0) / 9.0).cos()
    } else {
        let hh = if h >= 15.0 { h - 15.0 } else { h + 9.0 };
        0.5 + 0.5 * (std::f64::consts::PI * hh / 15.0).cos()
    };
    LO[m] + (HI[m] - LO[m]) * x
}

fn rate_value(v: &Value) -> Option<f64> {
    if let Some(x) = v.as_f64() {
        return Some(x);
    }
    num(
        v,
        &[
            "demo_simplified_per_kwh",
            "avg_all_in_per_kwh",
            "average_all_in_usd_per_kwh",
            "all_in_per_kwh",
            "usd_per_kwh",
            "per_kwh",
            "price_per_kwh",
            "flat",
            "rate",
            "price",
        ],
    )
}

fn hhmm(x: &str) -> Option<u32> {
    let (h, m) = x.split_once(':')?;
    Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
}

fn sc_price(site: &Value) -> Option<ScPrice> {
    let mut tou = vec![];
    for t in v_list(site, "tou") {
        if let (Some(a), Some(b), Some(r)) =
            (s(t, &["from", "start"]).and_then(|x| hhmm(&x)), s(t, &["to", "end"]).and_then(|x| hhmm(&x)), num(t, &["rate", "price", "per_kwh"]))
        {
            tou.push((a, b % 1440, r));
        }
    }
    let flat = num(site, &["flat", "per_kwh", "price_per_kwh", "rate"]);
    (flat.is_some() || !tou.is_empty()).then_some(ScPrice { flat, tou })
}

fn load_rates(v: &Value, places: &[Place]) -> Result<Rates> {
    let home = get(v, &["home", "austin_energy", "residential"]).ok_or_else(|| anyhow!("rates.json: no home rate"))?;
    let home_per_kwh = rate_value(home).ok_or_else(|| anyhow!("rates.json: home rate has no per-kWh price"))?;
    let home_off_peak = get(home, &["off_peak", "offpeak"]).and_then(|o| {
        Some(OffPeak {
            start_hour: num(o, &["start_hour"]).or_else(|| s(o, &["start"]).and_then(|x| x[..2].parse().ok()))? as u32,
            end_hour: num(o, &["end_hour"]).or_else(|| s(o, &["end"]).and_then(|x| x[..2].parse().ok()))? as u32,
            per_kwh: rate_value(o)?,
        })
    });
    let ut = get(v, &["campus", "ut", "ut_austin"]);
    let mut superchargers = HashMap::new();
    let mut sc_default = 0.45;
    if let Some(sc) = get(v, &["supercharger", "superchargers", "dcfc"]) {
        if let Some(d) = sc.get("national_context").and_then(|n| num(n, &["tesla_owner_avg_per_kwh_q3_2026", "avg_per_kwh"])) {
            sc_default = d;
        }
        let sites = sc.get("sites").unwrap_or(sc);
        if let Some(obj) = sites.as_object() {
            for (k, site) in obj {
                let id = s(site, &["place_id", "place"]).unwrap_or_else(|| k.clone());
                if let (true, Some(p)) = (places.iter().any(|p| p.id == id), sc_price(site)) {
                    superchargers.insert(id, p);
                }
            }
        } else {
            for site in list(sites, "sites") {
                let pid = s(site, &["place_id", "place", "id"]);
                if let (Some(id), Some(p)) = (pid.filter(|id| places.iter().any(|p| &p.id == id)), sc_price(site)) {
                    superchargers.insert(id, p);
                }
            }
        }
    }
    let mut dcfc = HashMap::new();
    if let Some(sites) = v.get("dcfc").and_then(|d| d.get("sites")).and_then(Value::as_object) {
        for (k, site) in sites {
            let Some(place) = places.iter().find(|p| &p.id == k) else { continue };
            let mut prices: Vec<(NaiveDate, ScPrice)> =
                v_list(site, "prices").iter().filter_map(|x| Some((date(x, &["from"])?, sc_price(x)?))).collect();
            prices.sort_by_key(|x| x.0);
            if prices.is_empty() {
                continue;
            }
            dcfc.insert(
                k.clone(),
                DcfcPrice {
                    network: s(site, &["network"]).or_else(|| place.network.clone()).unwrap_or_default(),
                    station_name: s(site, &["station_name"]).unwrap_or_else(|| place.name.clone()),
                    prices,
                },
            );
        }
    }
    let notes = list(v, "notes").iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
    Ok(Rates {
        home_name: s(home, &["utility", "name", "label"]).unwrap_or_else(|| "Austin Energy".into()),
        home_per_kwh,
        home_off_peak,
        ut_name: ut.and_then(|u| s(u, &["operator", "name", "label"])).unwrap_or_else(|| "UT Austin EV charging".into()),
        ut_per_kwh: ut.and_then(rate_value).unwrap_or(0.20),
        ut_power_kw: ut.and_then(|u| num(u, &["power_kw", "kw", "max_kw"])).unwrap_or(6.6),
        ut_place: ut.and_then(|u| s(u, &["site", "place_id", "place"])),
        ut_time_limit_h: ut.and_then(|u| num(u, &["time_limit_h"])),
        superchargers,
        sc_default_per_kwh: sc_default,
        dcfc,
        source_notes: notes,
    })
}

/// Looks a number up at the top level or one level down (`battery.usable_kwh`).
fn deep(v: &Value, keys: &[&str]) -> Option<f64> {
    num(v, keys).or_else(|| v.as_object()?.values().filter(|x| x.is_object()).find_map(|x| num(x, keys)))
}

fn load_vehicle(v: &Value) -> Result<Vehicle> {
    let v = v.get("vehicle").unwrap_or(v);
    let mut curve: Vec<(f64, f64)> = vec![];
    let curve_v = get(v, &["supercharger_curve", "dc_curve", "v3_curve", "charge_curve"])
        .or_else(|| v.get("dc_charging").and_then(|d| get(d, &["v3_curve_kw_vs_soc", "curve"])));
    if let Some(c) = curve_v {
        let c = c.get("points").unwrap_or(c);
        for p in c.as_array().into_iter().flatten() {
            if let Some(a) = p.as_array() {
                if let (Some(x), Some(y)) = (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64)) {
                    curve.push((x, y));
                }
            } else if let (Some(x), Some(y)) = (num(p, &["soc", "soc_pct", "soc_percent"]), num(p, &["kw", "power_kw", "power"])) {
                curve.push((x, y));
            }
        }
    }
    if curve.len() < 2 {
        curve = vec![(0.0, 170.0), (5.0, 250.0), (20.0, 250.0), (30.0, 200.0), (50.0, 130.0), (70.0, 80.0), (80.0, 55.0), (90.0, 35.0), (100.0, 10.0)];
    }
    if curve.iter().all(|c| c.0 <= 1.0) {
        curve.iter_mut().for_each(|c| c.0 *= 100.0);
    }
    curve.sort_by(|a, b| a.0.total_cmp(&b.0));
    let rated_range_km_new = deep(v, &["rated_range_km", "epa_range_km", "range_km_18in"])
        .or_else(|| deep(v, &["rated_range_mi", "epa_range_mi", "range_mi_18in"]).map(|m| m * 1.609344))
        .unwrap_or(576.0);
    let usable = deep(v, &["usable_capacity_kwh", "usable_kwh", "battery_usable_kwh"]).unwrap_or(75.0);
    let model_s = s(v, &["model"]).unwrap_or_else(|| "Model 3".into());
    let year = deep(v, &["year", "model_year"])
        .map(|y| y as i32)
        .or_else(|| model_s.split_whitespace().find_map(|w| w.parse::<i32>().ok().filter(|y| (2012..2100).contains(y))))
        .unwrap_or(2022);
    Ok(Vehicle {
        year,
        model: if model_s.contains("Model 3") { "Model 3".into() } else { model_s.clone() },
        trim: s(v, &["trim", "variant", "marketing_name"]).unwrap_or_else(|| "Long Range AWD".into()),
        trim_badging: s(v, &["trim_badging"]).unwrap_or_else(|| "74D".into()),
        usable_kwh_new: usable,
        rated_range_km_new,
        rated_wh_per_km: v.get("teslamate").and_then(|t| num(t, &["rated_wh_per_km"])).or_else(|| num(v, &["rated_wh_per_km"])),
        curb_mass_kg: deep(v, &["curb_mass_kg", "mass_kg", "curb_weight_kg"]).unwrap_or(1844.0),
        cd: deep(v, &["cd", "drag_coefficient"]).unwrap_or(0.23),
        frontal_area_m2: deep(v, &["frontal_area_m2", "frontal_area"]).unwrap_or(2.22),
        crr: deep(v, &["crr", "rolling_resistance", "rolling_resistance_coefficient"]).unwrap_or(0.0095),
        drivetrain_eff: deep(v, &["drivetrain_efficiency", "drivetrain_eff"]).unwrap_or(0.90),
        regen_eff: deep(v, &["regen_efficiency", "regen_eff"]).unwrap_or(0.72),
        max_regen_kw: v.get("regen").and_then(|r| num(r, &["max_kw"])).or_else(|| num(v, &["max_regen_kw", "regen_limit_kw"])).unwrap_or(70.0),
        ac_max_kw: deep(v, &["ac_max_kw", "onboard_charger_max_kw", "ac_charge_kw"]).unwrap_or(11.5),
        campus_kw: deep(v, &["campus_level2_kw"]),
        sc_curve: curve,
    })
}

fn load_calendar(v: &Value) -> Result<Calendar> {
    let mut semesters = vec![];
    let terms: Vec<&Value> = {
        let t = list(v, "semesters");
        if t.is_empty() { v.get("ut_austin").map(|u| list(u, "terms")).unwrap_or_default() } else { t }
    };
    for s0 in terms {
        let name = s(s0, &["name", "term"]).unwrap_or_default();
        let note = format!("{} {}", s(s0, &["demo_note"]).unwrap_or_default(), name).to_lowercase();
        // terms without classes (winter break) or that the demo student skips (summer)
        if note.contains("not enrolled") || note.contains("winter break") {
            continue;
        }
        let Some(classes_start) = date(s0, &["classes_start", "first_class", "first_class_day", "first_day"]) else { continue };
        let classes_end = date(s0, &["classes_end", "last_class", "last_class_day", "last_day"]).ok_or_else(|| anyhow!("{name}: no last class day"))?;
        let finals_days: Vec<NaiveDate> =
            v_list(s0, "finals").iter().filter_map(|d| d.as_str().and_then(|x| NaiveDate::parse_from_str(x, "%Y-%m-%d").ok())).collect();
        let finals_start = date(s0, &["finals_start"]).or_else(|| finals_days.iter().min().copied()).unwrap_or(classes_end + chrono::Duration::days(3));
        let finals_end = date(s0, &["finals_end"]).or_else(|| finals_days.iter().max().copied()).unwrap_or(finals_start + chrono::Duration::days(6));
        let mut no_class = vec![];
        for key in ["holidays", "breaks", "no_class", "closures"] {
            for h in v_list(s0, key) {
                if let Some(d) = h.as_str().and_then(|x| NaiveDate::parse_from_str(x, "%Y-%m-%d").ok()) {
                    no_class.push((key.to_string(), d, d));
                } else if let Some(a) = date(h, &["start", "date", "from"]) {
                    let b = date(h, &["end", "to"]).unwrap_or(a);
                    no_class.push((s(h, &["name", "label"]).unwrap_or_else(|| key.into()), a, b));
                }
            }
        }
        semesters.push(Semester { name, classes_start, classes_end, finals_start, finals_end, finals_days, no_class });
    }
    semesters.sort_by_key(|s| s.classes_start);
    Ok(Calendar { semesters })
}

fn v_list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get(key).and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default()
}

fn guess_city(lat: f64, lon: f64) -> &'static str {
    const C: [(&str, f64, f64); 8] = [
        ("Austin", 30.2672, -97.7431),
        ("San Antonio", 29.4241, -98.4936),
        ("Houston", 29.7604, -95.3698),
        ("Dallas", 32.7767, -96.7970),
        ("Waco", 31.5493, -97.1467),
        ("New Braunfels", 29.7030, -98.1245),
        ("San Marcos", 29.8833, -97.9414),
        ("Columbus", 29.7066, -96.5397),
    ];
    let mut best = ("Texas", 35.0);
    for (n, a, o) in C {
        let d = haversine_km(lat, lon, a, o);
        if d < best.1 {
            best = (n, d);
        }
    }
    best.0
}
