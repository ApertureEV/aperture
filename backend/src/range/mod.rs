//! "Can I make it?": an offline range predictor built only from the user's
//! own TeslaMate data. No routing, geocoding or weather API is ever called.
//!
//! Service API (used by `api/range.rs` and the Ion tool `can_i_make_it`):
//! [`predict`], [`search_places`], [`resolve_query`]. The math lives in the
//! pure modules [`model`] (energy, confidence band, verdict) and [`route`]
//! (route match, chargers near the route).

pub mod model;
pub mod route;

use axum::http::StatusCode;
use serde::Serialize;
use sqlx::{PgPool, Row};

use self::{
    model::{BaseSource, DriveSample, Leg, Model, SocBand, Verdict},
    route::{DcSession, Endpoints, LatLon, PastCharger},
};
use crate::{
    db::{
        self, RangeKind, cars,
        charges::{self, ChargeFilter},
        drives::{self, DriveFilter},
        round,
    },
    error::AppError,
    insights::median,
    mqtt::LiveState,
    state::AppState,
    time::Ts,
};

/// Trips at least this long (both legs) list past DC chargers.
pub const LONG_TRIP_KM: f64 = 150.0;
pub const MAX_CHARGERS: usize = 5;
const ADDRESS_LABEL: &str = "COALESCE(NULLIF(CONCAT_WS(', ', COALESCE(a.name, NULLIF(CONCAT_WS(' ', a.road, a.house_number), '')), a.city), ''), a.display_name)";

/// Where to go: coordinates or a reference to something TeslaMate knows.
#[derive(Clone, Debug, PartialEq)]
pub enum DestRef {
    Point { lat: f64, lon: f64, label: Option<String> },
    Geofence(i64),
    Address(i64),
    /// A past drive's end point.
    Drive(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub dest: DestRef,
    pub origin: Option<LatLon>,
    pub start_soc: Option<f64>,
    pub temp_c: Option<f64>,
    pub round_trip: bool,
    pub reserve_pct: f64,
    pub climate: bool,
    pub detour: f64,
}

impl Request {
    pub fn new(dest: DestRef) -> Self {
        Self {
            dest,
            origin: None,
            start_soc: None,
            temp_c: None,
            round_trip: false,
            reserve_pct: 10.0,
            climate: true,
            detour: route::DEFAULT_DETOUR,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let rng = |name: &str, v: Option<f64>, lo: f64, hi: f64| match v {
            Some(x) if !x.is_finite() || x < lo || x > hi => Err(format!("{name} must be {lo}..{hi}")),
            _ => Ok(()),
        };
        rng("start_soc", self.start_soc, 1.0, 100.0)?;
        rng("temp_c", self.temp_c, -40.0, 55.0)?;
        rng("reserve_pct", Some(self.reserve_pct), 0.0, 50.0)?;
        rng("detour", Some(self.detour), 1.0, 2.0)?;
        if let DestRef::Point { lat, lon, .. } = &self.dest {
            check_point(*lat, *lon, "destination")?;
        }
        if let Some(o) = &self.origin {
            check_point(o.lat, o.lon, "origin")?;
        }
        Ok(())
    }
}

fn check_point(lat: f64, lon: f64, name: &str) -> Result<(), String> {
    if lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
        Ok(())
    } else {
        Err(format!("{name} latitude/longitude out of range"))
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct Point {
    pub latitude: f64,
    pub longitude: f64,
    pub label: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct Origin {
    pub latitude: f64,
    pub longitude: f64,
    pub label: Option<String>,
    pub source: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct RouteInfo {
    pub source: &'static str,
    pub distance_km: f64,
    pub straight_km: f64,
    pub detour_factor: Option<f64>,
    pub drive_id: Option<i64>,
    pub matched_drives: usize,
    pub reversed: bool,
    pub ascent_m: Option<f64>,
    pub descent_m: Option<f64>,
    pub elevation_source: Option<&'static str>,
    pub speed_kmh: f64,
    pub duration_min: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
#[schema(as = RangeModelInfo)]
pub struct ModelInfo {
    pub base_wh_km: f64,
    pub speed_band_kmh: Option<i64>,
    pub temp_band_c: Option<i64>,
    pub base_source: BaseSource,
    pub climate_kw: f64,
    pub climate_kwh: f64,
    pub elevation_kwh: f64,
    pub regen_fraction: f64,
    pub regen_source: &'static str,
    pub mass_kg: f64,
    pub capacity_kwh: f64,
    pub capacity_source: &'static str,
    pub spread: [f64; 2],
    pub samples: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, utoipa::ToSchema)]
pub struct EnergyBand {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct RangePrediction {
    pub car_id: i64,
    pub origin: Origin,
    pub destination: Point,
    pub route: RouteInfo,
    pub round_trip: bool,
    pub start_soc: f64,
    pub start_soc_source: &'static str,
    pub outside_temp_c: Option<f64>,
    pub temp_source: Option<&'static str>,
    pub reserve_pct: f64,
    pub model: ModelInfo,
    pub energy_kwh: EnergyBand,
    pub arrival: SocBand,
    #[serde(rename = "return")]
    pub return_soc: Option<SocBand>,
    pub verdict: Verdict,
    pub headline: String,
    pub min_departure_soc: f64,
    pub chargers: Vec<PastCharger>,
    pub notes: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct PlaceHit {
    pub kind: &'static str,
    pub id: i64,
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
    pub visits: i64,
}

/// The car's live state (MQTT), else the database fallback.
pub async fn live_state(st: &AppState, car_id: i64) -> Result<Option<LiveState>, sqlx::Error> {
    if let Some(s) = st.live.get(car_id).await {
        return Ok(Some(s));
    }
    match st.db() {
        Some(pool) => db::state::fallback(pool, car_id).await,
        None => Ok(None),
    }
}

/// `LIKE` pattern for a user string (escapes `\`, `%`, `_`).
pub fn like_pattern(q: &str) -> String {
    let mut s = String::with_capacity(q.len() + 2);
    s.push('%');
    for c in q.chars() {
        if matches!(c, '\\' | '%' | '_') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('%');
    s
}

/// Geofences and past drive destinations matching `q` (empty = most visited), ≤ 10.
pub async fn search_places(pool: &PgPool, car_id: i64, q: &str) -> Result<Vec<PlaceHit>, sqlx::Error> {
    let q = q.trim();
    let pat = like_pattern(q);
    let g = sqlx::query(
        "SELECT g.id::int8 AS id, g.name AS label, g.latitude::float8 AS lat, g.longitude::float8 AS lon, \
         (SELECT COUNT(*) FROM drives d WHERE d.car_id = $1 AND d.end_geofence_id = g.id)::int8 AS visits \
         FROM geofences g WHERE ($2 = '' OR g.name ILIKE $3) ORDER BY visits DESC, g.name LIMIT 10",
    )
    .bind(car_id)
    .bind(q)
    .bind(&pat)
    .fetch_all(pool)
    .await?;
    let a = sqlx::query(crate::sqlf!(
        "SELECT a.id::int8 AS id, {ADDRESS_LABEL} AS label, a.latitude::float8 AS lat, a.longitude::float8 AS lon, \
         COUNT(d.id)::int8 AS visits \
         FROM drives d JOIN addresses a ON a.id = d.end_address_id \
         WHERE d.car_id = $1 AND d.end_geofence_id IS NULL AND a.latitude IS NOT NULL AND a.longitude IS NOT NULL \
           AND ($2 = '' OR a.display_name ILIKE $3 OR a.name ILIKE $3 OR a.road ILIKE $3 OR a.city ILIKE $3) \
         GROUP BY a.id ORDER BY visits DESC, a.id LIMIT 10"
    ))
    .bind(car_id)
    .bind(q)
    .bind(&pat)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for (kind, rows) in [("geofence", g), ("address", a)] {
        for r in rows {
            let label: Option<String> = r.try_get("label")?;
            let visits: i64 = r.try_get("visits")?;
            // With no query, only places the car actually went to.
            if q.is_empty() && visits == 0 {
                continue;
            }
            out.push(PlaceHit {
                kind,
                id: r.try_get("id")?,
                label: label.unwrap_or_else(|| "Unnamed place".into()),
                latitude: r.try_get("lat")?,
                longitude: r.try_get("lon")?,
                visits,
            });
        }
    }
    if q.is_empty() {
        out.sort_by(|a, b| b.visits.cmp(&a.visits).then(a.label.cmp(&b.label)));
    }
    out.truncate(10);
    Ok(out)
}

/// A free-text destination (Ion): `"lat,lon"`, else the best place match.
pub async fn resolve_query(pool: &PgPool, car_id: i64, q: &str) -> Result<DestRef, AppError> {
    if let Some((a, b)) = q.split_once(',')
        && let (Ok(lat), Ok(lon)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
    {
        return Ok(DestRef::Point { lat, lon, label: None });
    }
    let hits = search_places(pool, car_id, q).await?;
    match hits.first() {
        Some(h) if h.kind == "geofence" => Ok(DestRef::Geofence(h.id)),
        Some(h) => Ok(DestRef::Address(h.id)),
        None => Err(AppError::not_found(format!("no geofence or past destination matches \"{q}\""))),
    }
}

async fn resolve(pool: &PgPool, car_id: i64, d: &DestRef) -> Result<Point, AppError> {
    let row: Option<(Option<f64>, Option<f64>, Option<String>)> = match d {
        DestRef::Point { lat, lon, label } => return Ok(Point { latitude: *lat, longitude: *lon, label: label.clone() }),
        DestRef::Geofence(id) => {
            sqlx::query_as("SELECT latitude::float8, longitude::float8, name FROM geofences WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await?
        }
        DestRef::Address(id) => {
            sqlx::query_as(crate::sqlf!(
                "SELECT a.latitude::float8, a.longitude::float8, {ADDRESS_LABEL} FROM addresses a WHERE a.id = $1"
            ))
            .bind(id)
            .fetch_optional(pool)
            .await?
        }
        DestRef::Drive(id) => {
            let rk = db::range_kind(pool).await?;
            drives::get(pool, rk, *id)
                .await?
                .filter(|dr| dr.car_id == car_id)
                .map(|dr| (dr.end.latitude, dr.end.longitude, dr.end.geofence_name.or(dr.end.address)))
        }
    };
    match row {
        Some((Some(lat), Some(lon), label)) => Ok(Point { latitude: lat, longitude: lon, label }),
        _ => Err(AppError::not_found("destination not found")),
    }
}

async fn endpoints(pool: &PgPool, car_id: i64) -> Result<Vec<Endpoints>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT d.id::int8 AS id, d.start_date, d.distance::float8 AS km, d.duration_min::float8 AS minutes, \
         d.ascent::float8 AS ascent, d.descent::float8 AS descent, \
         sp.latitude::float8 AS slat, sp.longitude::float8 AS slon, sp.elevation::float8 AS sele, \
         ep.latitude::float8 AS elat, ep.longitude::float8 AS elon, ep.elevation::float8 AS eele \
         FROM drives d JOIN positions sp ON sp.id = d.start_position_id JOIN positions ep ON ep.id = d.end_position_id \
         WHERE d.car_id = $1 AND d.end_date IS NOT NULL AND d.distance IS NOT NULL",
    )
    .bind(car_id)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(Endpoints {
            drive_id: r.try_get("id")?,
            start_date: Ts::from_naive(r.try_get("start_date")?),
            start: LatLon { lat: r.try_get("slat")?, lon: r.try_get("slon")? },
            end: LatLon { lat: r.try_get("elat")?, lon: r.try_get("elon")? },
            start_elevation: r.try_get("sele")?,
            end_elevation: r.try_get("eele")?,
            km: r.try_get("km")?,
            minutes: r.try_get("minutes")?,
            ascent_m: r.try_get("ascent")?,
            descent_m: r.try_get("descent")?,
        });
    }
    Ok(out)
}

fn r1(v: f64) -> f64 {
    round(v, 1)
}

/// Predicts the trip. Errors: 404 (car / destination), 400 `no_soc`, 400 `no_origin`.
pub async fn predict(st: &AppState, car_id: i64, req: &Request) -> Result<RangePrediction, AppError> {
    req.validate().map_err(AppError::bad_request)?;
    let pool = st.pool()?;
    let car = cars::list(pool).await?.into_iter().find(|c| c.id == car_id).ok_or_else(|| AppError::not_found("no such car"))?;
    let dest = resolve(pool, car_id, &req.dest).await?;
    let live = live_state(st, car_id).await?;
    let rk: RangeKind = db::range_kind(pool).await?;
    let all_drives = drives::all(pool, rk, &DriveFilter { car_id: Some(car_id), ..Default::default() }).await?;
    let mut notes = Vec::new();

    // Origin: input → live → last drive's end.
    let last_end = all_drives.iter().rev().find_map(|d| {
        Some((d.end.latitude?, d.end.longitude?, d.end.geofence_name.clone().or(d.end.address.clone())))
    });
    let origin = if let Some(o) = req.origin {
        Origin { latitude: o.lat, longitude: o.lon, label: None, source: "input" }
    } else if let Some((lat, lon)) = live.as_ref().and_then(|s| Some((s.latitude?, s.longitude?))) {
        Origin { latitude: lat, longitude: lon, label: live.as_ref().and_then(|s| s.geofence.clone()), source: "live" }
    } else if let Some((lat, lon, label)) = last_end {
        Origin { latitude: lat, longitude: lon, label, source: "last_drive" }
    } else {
        return Err(AppError::new(StatusCode::BAD_REQUEST, "no_origin", "the car's position is unknown; pass origin_lat/origin_lon"));
    };

    let (start_soc, start_soc_source) = match (req.start_soc, live.as_ref().and_then(|s| s.battery_level)) {
        (Some(s), _) => (s, "input"),
        (None, Some(s)) => (s, "live"),
        (None, None) => return Err(AppError::new(StatusCode::BAD_REQUEST, "no_soc", "the battery level is unknown; pass start_soc")),
    };
    let (temp, temp_source) = match (req.temp_c, live.as_ref().and_then(|s| s.outside_temp)) {
        (Some(t), _) => (Some(t), Some("input")),
        (None, Some(t)) => (Some(t), Some("live")),
        (None, None) => {
            let recent: Vec<f64> = all_drives.iter().rev().filter_map(|d| d.outside_temp_avg).take(10).collect();
            match median(&recent) {
                Some(t) => (Some(t), Some("history")),
                None => (None, None),
            }
        }
    };

    // Model. The offline vehicle profile (VIN decode + spec table) fills gaps.
    let profile = crate::vehicle::profile(pool, st.app_db.as_ref(), car_id).await?;
    let spec = profile.as_ref().and_then(|p| p.spec.as_ref());
    let model_code = car.model.clone().or_else(|| profile.as_ref().and_then(|p| p.model_code.clone()));
    let mass = model::mass_kg(model_code.as_deref());
    let samples: Vec<DriveSample> = all_drives.iter().filter_map(DriveSample::from_drive).collect();
    let fallback_wh = car.efficiency.map(|e| e * 1000.0 * 1.1).or_else(|| spec.and_then(|s| s.rated_wh_km).map(|w| w * 1.1));
    let m = Model::learn(&samples, mass, fallback_wh);
    let nominal = spec.map(|s| s.usable_kwh).filter(|c| *c > 10.0);
    let (capacity, capacity_source) = match (car.battery_capacity_kwh.filter(|c| *c > 10.0), nominal) {
        (Some(c), _) => (c, "estimate"),
        (None, Some(c)) => (c, "vehicle_profile"),
        (None, None) => {
            notes.push(format!("Battery capacity unknown; assuming {:.0} kWh.", model::DEFAULT_CAPACITY_KWH));
            (model::DEFAULT_CAPACITY_KWH, "default")
        }
    };

    // Route.
    let o = LatLon { lat: origin.latitude, lon: origin.longitude };
    let d = LatLon { lat: dest.latitude, lon: dest.longitude };
    let straight = o.km_to(&d);
    let eps = endpoints(pool, car_id).await?;
    let matched = route::match_route(o, d, &eps);
    let route_info = match &matched {
        Some(mt) => {
            notes.push(format!(
                "Distance from {} past drive{} between these places.",
                mt.matched,
                if mt.matched == 1 { "" } else { "s" }
            ));
            let speed = mt.speed_kmh.unwrap_or_else(|| route::default_speed_kmh(mt.distance_km));
            RouteInfo {
                source: "past_drive",
                distance_km: mt.distance_km,
                straight_km: straight,
                detour_factor: None,
                drive_id: Some(mt.drive_id),
                matched_drives: mt.matched,
                reversed: mt.reversed,
                ascent_m: mt.ascent_m,
                descent_m: mt.descent_m,
                elevation_source: mt.ascent_m.map(|_| "past_drive"),
                speed_kmh: speed,
                duration_min: 0.0,
            }
        }
        None => {
            let km = straight * req.detour;
            notes.push(format!("No past drive between these places: distance estimated as straight line × {:.2}.", req.detour));
            let (ascent, descent, src) = match (route::endpoint_elevation(o, &eps), route::endpoint_elevation(d, &eps)) {
                (Some(a), Some(b)) => (Some((b - a).max(0.0)), Some((a - b).max(0.0)), Some("endpoints")),
                _ => (None, None, None),
            };
            RouteInfo {
                source: "estimate",
                distance_km: km,
                straight_km: straight,
                detour_factor: Some(req.detour),
                drive_id: None,
                matched_drives: 0,
                reversed: false,
                ascent_m: ascent,
                descent_m: descent,
                elevation_source: src,
                speed_kmh: route::default_speed_kmh(km),
                duration_min: 0.0,
            }
        }
    };
    let leg = Leg {
        km: route_info.distance_km,
        speed_kmh: route_info.speed_kmh,
        temp_c: temp,
        ascent_m: route_info.ascent_m.unwrap_or(0.0),
        descent_m: route_info.descent_m.unwrap_or(0.0),
    };
    let out_e = m.leg(&leg, req.climate);
    let back_e = req.round_trip.then(|| m.leg(&leg.reversed(), req.climate));
    let total_p50 = out_e.total() + back_e.map(|e| e.total()).unwrap_or(0.0);
    let out_band = m.band(out_e.total());
    let total_band = m.band(total_p50);
    let arrival = SocBand::from_energy(start_soc, out_band, capacity);
    let return_soc = req.round_trip.then(|| SocBand::from_energy(start_soc, total_band, capacity));
    let final_soc = return_soc.unwrap_or(arrival);
    let (verdict, headline, min_departure) = model::verdict(final_soc, total_band.2, capacity, req.reserve_pct);

    let (base, speed_band, temp_band) = m.base_wh_km(leg.speed_kmh, temp);
    let climate_kw = if req.climate { model::climate_kw(temp) } else { 0.0 };
    if climate_kw > 0.0 {
        notes.push(format!("Climate at {:.0} °C adds about {:.1} kW while driving.", temp.unwrap_or_default(), climate_kw));
    }
    match m.source {
        BaseSource::History => notes.push(format!("Consumption learned from {} of your drives.", m.samples)),
        BaseSource::CarEfficiency => notes.push("Too few drives yet: using the car's rated efficiency.".into()),
        BaseSource::Default => notes.push("No drive history yet: using a typical consumption.".into()),
    }

    let total_km = leg.km * if req.round_trip { 2.0 } else { 1.0 };
    let chargers = if total_km >= LONG_TRIP_KM || verdict != Verdict::Yes {
        let dc = charges::all(pool, rk, &ChargeFilter { car_id: Some(car_id), kind: Some("dc".into()), ..Default::default() }).await?;
        let sessions: Vec<DcSession> = dc
            .iter()
            .filter_map(|c| {
                Some(DcSession {
                    name: c.place.geofence_name.clone().or(c.place.address.clone()).unwrap_or_else(|| "DC charger".into()),
                    geofence_id: c.place.geofence_id,
                    at: LatLon { lat: c.place.latitude?, lon: c.place.longitude? },
                    start_date: c.start_date,
                    power_kw: c.power_max_kw,
                })
            })
            .collect();
        let list = route::chargers_near(o, d, &sessions, MAX_CHARGERS);
        if !list.is_empty() {
            notes.push(format!(
                "You have used {} DC charger{} along this way before.",
                list.len(),
                if list.len() == 1 { "" } else { "s" }
            ));
        }
        list
    } else {
        Vec::new()
    };

    let route = RouteInfo {
        distance_km: r1(route_info.distance_km),
        straight_km: r1(route_info.straight_km),
        speed_kmh: r1(route_info.speed_kmh),
        duration_min: round(leg.hours() * 60.0, 0),
        ascent_m: route_info.ascent_m.map(|v| round(v, 0)),
        descent_m: route_info.descent_m.map(|v| round(v, 0)),
        ..route_info
    };
    let both = |f: fn(&model::LegEnergy) -> f64| f(&out_e) + back_e.as_ref().map(f).unwrap_or(0.0);
    Ok(RangePrediction {
        car_id,
        origin,
        destination: dest,
        route,
        round_trip: req.round_trip,
        start_soc: r1(start_soc),
        start_soc_source,
        outside_temp_c: temp.map(r1),
        temp_source,
        reserve_pct: req.reserve_pct,
        model: ModelInfo {
            base_wh_km: r1(base),
            speed_band_kmh: speed_band,
            temp_band_c: temp_band,
            base_source: m.source,
            climate_kw: round(climate_kw, 2),
            climate_kwh: round(both(|e| e.climate_kwh), 2),
            elevation_kwh: round(both(|e| e.elevation_kwh), 2),
            regen_fraction: m.regen_fraction,
            regen_source: if m.regen_learned { "learned" } else { "default" },
            mass_kg: mass,
            capacity_kwh: r1(capacity),
            capacity_source,
            spread: [m.spread.0, m.spread.1],
            samples: m.samples,
        },
        energy_kwh: EnergyBand { p10: round(total_band.0, 2), p50: round(total_band.1, 2), p90: round(total_band.2, 2) },
        arrival,
        return_soc,
        verdict,
        headline,
        min_departure_soc: min_departure,
        chargers,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_escaping() {
        assert_eq!(like_pattern("Home"), "%Home%");
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }

    #[test]
    fn request_validation() {
        let mut r = Request::new(DestRef::Point { lat: 37.0, lon: -122.0, label: None });
        assert!(r.validate().is_ok());
        r.start_soc = Some(0.0);
        assert!(r.validate().is_err());
        r.start_soc = Some(80.0);
        r.reserve_pct = 60.0;
        assert!(r.validate().is_err());
        r.reserve_pct = 10.0;
        r.detour = 3.0;
        assert!(r.validate().is_err());
        r.detour = 1.25;
        r.dest = DestRef::Point { lat: 99.0, lon: 0.0, label: None };
        assert!(r.validate().is_err());
    }
}
