//! Vehicle profile (PLAN.md §5f): who the car is, from its VIN.
//!
//! - [`vin`]: offline decoder + check digit (no network).
//! - [`specs`]: reviewed spec table compiled in (`specs.json`, sources per row).
//! - [`nhtsa`]: opt-in NHTSA vPIC decode and recalls, only through the egress guard.
//! - [`analysis`]: charging advice, DC charging-curve check, rated vs real efficiency, warranty.
//!
//! **Service API** for other features (time-of-use pricing, charge scheduling, fuel-cost
//! comparison, Ion): [`profile`] returns a [`VehicleProfile`] for a car, offline (it reads a
//! cached NHTSA decode if one exists, never the network). [`report`] adds the checks used by the
//! Vehicle page.
//!
//! The VIN never leaves this module unmasked: profiles carry [`vin::mask`] only, nothing logs
//! it, and AI tools drop even the masked form.

pub mod analysis;
pub mod nhtsa;
pub mod settings;
pub mod specs;
pub mod vin;

use crate::appdb::AppDb;
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::sync::OnceCell;

use self::{
    analysis::{ChargeAdvice, ChargingCurveCheck, EfficiencyCheck, WarrantyStatus},
    nhtsa::{Nhtsa, Recall, VpicData},
    settings::VehicleSettings,
    specs::{MatchInput, VehicleSpec, WheelSpec},
    vin::VinDecode,
};
use crate::{state::AppState, time::Ts};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Chemistry {
    Lfp,
    Nca,
    Nmc,
    #[default]
    Unknown,
}

impl Chemistry {
    pub fn as_str(self) -> &'static str {
        match self {
            Chemistry::Lfp => "lfp",
            Chemistry::Nca => "nca",
            Chemistry::Nmc => "nmc",
            Chemistry::Unknown => "unknown",
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct NhtsaCheck {
    pub field: &'static str,
    pub offline: Option<String>,
    pub nhtsa: Option<String>,
    pub agree: Option<bool>,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct NhtsaDecode {
    pub fetched_at: Ts,
    #[serde(flatten)]
    pub data: VpicData,
    pub cross_check: Vec<NhtsaCheck>,
    pub filled: Vec<&'static str>,
}

/// `VehicleProfile` in docs/API.md. Never contains the full VIN.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct VehicleProfile {
    pub car_id: i64,
    pub name: Option<String>,
    pub vin_masked: Option<String>,
    pub model_name: Option<String>,
    /// VIN model code (`S` | `3` | `X` | `Y` | `C`).
    #[serde(skip)]
    pub model_code: Option<String>,
    pub model_year: Option<i32>,
    pub factory: Option<String>,
    pub drive_unit: Option<String>,
    pub battery: Option<String>,
    pub chemistry: Chemistry,
    pub chemistry_source: Option<&'static str>,
    pub vehicle_class: Option<&'static str>,
    pub trim_badging: Option<String>,
    pub marketing_name: Option<String>,
    pub wheel_type: Option<String>,
    pub decode: Option<VinDecode>,
    pub spec: Option<VehicleSpec>,
    pub wheels: Option<WheelSpec>,
    pub nhtsa: Option<NhtsaDecode>,
}

impl VehicleProfile {
    /// Nominal usable capacity when new (spec table), for battery health.
    pub fn nominal_capacity_kwh(&self) -> Option<f64> {
        self.spec.as_ref().map(|s| s.usable_kwh)
    }
}

/// The TeslaMate `cars` columns the profile uses. `Debug` hides the VIN.
#[derive(Clone, Default, PartialEq)]
pub struct CarRow {
    pub id: i64,
    pub name: Option<String>,
    pub model: Option<String>,
    pub trim_badging: Option<String>,
    pub marketing_name: Option<String>,
    pub wheel_type: Option<String>,
    pub vin: Option<String>,
}

impl std::fmt::Debug for CarRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CarRow")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("vin", &self.vin.as_deref().map(vin::mask))
            .finish_non_exhaustive()
    }
}

pub async fn load_car(pool: &PgPool, car_id: i64) -> Result<Option<CarRow>, sqlx::Error> {
    type Row = (i64, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);
    // `marketing_name` exists since TeslaMate 1.27; older schemas fall back to NULL.
    let q = |marketing: &str| {
        format!(
            "SELECT id::int8, name, model, trim_badging, {marketing}, wheel_type, vin FROM cars WHERE id = $1"
        )
    };
    let row: Option<Row> = match sqlx::query_as(sqlx::AssertSqlSafe(q("marketing_name"))).bind(car_id).fetch_optional(pool).await {
        Ok(r) => r,
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42703") => {
            sqlx::query_as(sqlx::AssertSqlSafe(q("NULL::text"))).bind(car_id).fetch_optional(pool).await?
        }
        Err(e) => return Err(e),
    };
    Ok(row.map(|(id, name, model, trim_badging, marketing_name, wheel_type, vin)| CarRow {
        id,
        name,
        model,
        trim_badging,
        marketing_name,
        wheel_type,
        vin,
    }))
}

fn vehicle_class(model: &str) -> Option<&'static str> {
    Some(match model {
        "S" | "3" => "sedan",
        "X" | "Y" => "suv",
        "C" => "pickup",
        "R" => "roadster",
        "T" => "truck",
        _ => return None,
    })
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Builds a profile from the car row, the offline decode and an optional cached NHTSA decode.
/// `max_year` bounds VIN model years (next year).
pub fn build_profile(car: &CarRow, cached: Option<(VpicData, DateTime<Utc>)>, max_year: i32) -> VehicleProfile {
    let vin = car.vin.as_deref().map(vin::normalize).filter(|v| !v.is_empty());
    let decode = vin.as_deref().map(|v| vin::decode(v, max_year));
    let tesla = decode.as_ref().is_some_and(|d| d.model.known);
    let model_code: Option<String> = decode
        .as_ref()
        .filter(|_| tesla)
        .map(|d| d.model.code.clone())
        .or_else(|| car.model.as_deref().and_then(specs::model_code).map(String::from));
    let mut filled = Vec::new();
    let nh = cached.as_ref().map(|c| &c.0);

    let mut year = decode.as_ref().and_then(|d| d.model_year);
    if year.is_none()
        && let Some(y) = nh.and_then(|n| n.model_year)
    {
        year = Some(y);
        filled.push("model_year");
    }
    let mut factory = decode.as_ref().filter(|d| d.plant.known).map(|d| d.plant.label.clone());
    if factory.is_none()
        && let Some(c) = nh.and_then(|n| n.plant_city.clone())
    {
        factory = Some(match nh.and_then(|n| n.plant_country.clone()) {
            Some(country) => format!("{c}, {country}"),
            None => c,
        });
        filled.push("factory");
    }
    let mut drive_unit = decode.as_ref().filter(|d| d.drive_unit.known).map(|d| d.drive_unit.label.clone());
    if drive_unit.is_none()
        && let Some(dt) = nh.and_then(|n| n.drive_type.clone())
    {
        drive_unit = Some(dt);
        filled.push("drive_unit");
    }
    let battery = decode.as_ref().filter(|d| d.battery.known).map(|d| d.battery.label.clone());

    let codes = decode.as_ref().filter(|_| tesla);
    let spec = specs::find(&MatchInput {
        model: model_code.as_deref(),
        year,
        battery_code: codes.map(|d| d.battery.code.as_str()),
        drive_code: codes.map(|d| d.drive_unit.code.as_str()),
        plant_code: codes.map(|d| d.plant.code.as_str()),
        trim_badging: car.trim_badging.as_deref().filter(|t| !t.trim().is_empty()),
        marketing_name: car.marketing_name.as_deref().filter(|t| !t.trim().is_empty()),
    });

    let hint = decode.as_ref().map(|d| d.chemistry_hint).unwrap_or_default();
    let nh_lfp = nh
        .and_then(|n| n.battery_type.as_deref())
        .is_some_and(|b| b.to_ascii_lowercase().contains("iron phosphate") || b.contains("LFP"));
    let (chemistry, chemistry_source) = if hint != Chemistry::Unknown {
        (hint, Some("vin"))
    } else if let Some(c) = spec.as_ref().map(|s| s.chemistry).filter(|c| *c != Chemistry::Unknown) {
        (c, Some("spec"))
    } else if nh_lfp {
        filled.push("chemistry");
        (Chemistry::Lfp, Some("nhtsa"))
    } else {
        (Chemistry::Unknown, None)
    };

    let model_name = model_code.as_deref().and_then(vin::model_name).map(String::from);
    let nhtsa = cached.map(|(data, at)| {
        let check = |field: &'static str, offline: Option<String>, theirs: Option<String>, eq: &dyn Fn(&str, &str) -> bool| NhtsaCheck {
            field,
            agree: offline.as_deref().zip(theirs.as_deref()).map(|(a, b)| eq(a, b)),
            offline,
            nhtsa: theirs,
        };
        let offline_year = decode.as_ref().and_then(|d| d.model_year).map(|y| y.to_string());
        let offline_plant = decode.as_ref().filter(|d| d.plant.known).map(|d| d.plant.label.clone());
        let plant_eq = |ours: &str, theirs: &str| ours.to_ascii_lowercase().starts_with(&theirs.to_ascii_lowercase());
        let cross_check = vec![
            check("model", model_name.clone(), data.model.clone(), &same),
            check("model_year", offline_year, data.model_year.map(|y| y.to_string()), &same),
            check("plant", offline_plant, data.plant_city.clone(), &plant_eq),
        ];
        NhtsaDecode { fetched_at: Ts(at), data, cross_check, filled: filled.clone() }
    });

    VehicleProfile {
        car_id: car.id,
        name: car.name.clone(),
        vin_masked: vin.as_deref().map(vin::mask),
        vehicle_class: model_code.as_deref().and_then(vehicle_class),
        wheels: car.wheel_type.as_deref().and_then(|w| specs::wheels(model_code.as_deref(), w)),
        model_name,
        model_code,
        model_year: year,
        factory,
        drive_unit,
        battery,
        chemistry,
        chemistry_source,
        trim_badging: car.trim_badging.clone(),
        marketing_name: car.marketing_name.clone(),
        wheel_type: car.wheel_type.clone(),
        decode,
        spec,
        nhtsa,
    }
}

fn max_year() -> i32 {
    Utc::now().year() + 1
}

/// Cached NHTSA decode for a VIN, if the cache table exists and has one.
async fn cached_decode(app: Option<&AppDb>, vin: &str) -> Option<(VpicData, DateTime<Utc>)> {
    nhtsa::cached_decode(app?, vin).await.ok().flatten()
}

/// **Service API.** The vehicle profile of a car, offline (no network): the VIN decode, the
/// matched spec row, wheels, chemistry and a cached NHTSA decode when one exists.
/// `Ok(None)` when the car does not exist. `app`: Aperture's database (the NHTSA cache).
pub async fn profile(pool: &PgPool, app: Option<&AppDb>, car_id: i64) -> Result<Option<VehicleProfile>, sqlx::Error> {
    let Some(car) = load_car(pool, car_id).await? else {
        return Ok(None);
    };
    let cached = match car.vin.as_deref() {
        Some(v) if vin::valid_format(&vin::normalize(v)) => cached_decode(app, v).await,
        _ => None,
    };
    Ok(Some(build_profile(&car, cached, max_year())))
}

// ------------------------------------------------------------- app state

/// Per-process vehicle state: the NHTSA endpoints and the cache schema flag.
pub struct Vehicle {
    pub nhtsa: Nhtsa,
    schema: OnceCell<bool>,
    profiles: OnceCell<bool>,
}

impl Default for Vehicle {
    fn default() -> Self {
        Self::new(Nhtsa::default())
    }
}

impl Vehicle {
    pub fn new(nhtsa: Nhtsa) -> Self {
        Self { nhtsa, schema: OnceCell::new(), profiles: OnceCell::new() }
    }

    /// Creates `aperture.vehicle_profiles` once (unless `no_migrate`). Returns whether it is usable.
    pub async fn ensure_profiles(&self, app: &AppDb, no_migrate: bool) -> bool {
        *self
            .profiles
            .get_or_init(|| async {
                if no_migrate {
                    return crate::garage::table_exists(app).await;
                }
                match crate::garage::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create aperture.vehicle_profiles; trying an existing table");
                        crate::garage::table_exists(app).await
                    }
                }
            })
            .await
    }

    /// Creates the NHTSA cache tables once (unless `no_migrate`). Returns whether they are usable.
    pub async fn ensure_schema(&self, app: &AppDb, no_migrate: bool) -> bool {
        let pool = app.pg();
        *self
            .schema
            .get_or_init(|| async {
                if no_migrate {
                    return sqlx::query("SELECT 1 FROM aperture.vehicle_recalls LIMIT 1").execute(pool).await.is_ok();
                }
                match nhtsa::ensure_schema(app).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(error = %e, "could not create vehicle cache tables; NHTSA results are not cached");
                        false
                    }
                }
            })
            .await
    }
}

// ---------------------------------------------------------------- report

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct BatteryBrief {
    pub nominal_capacity_kwh: Option<f64>,
    pub current_capacity_kwh: Option<f64>,
    pub health_pct: Option<f64>,
    pub degradation_pct: Option<f64>,
    pub basis: &'static str,
}

/// `VehicleReport` in docs/API.md.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct VehicleReport {
    pub profile: VehicleProfile,
    pub advice: ChargeAdvice,
    pub charging_curve: ChargingCurveCheck,
    pub efficiency: EfficiencyCheck,
    pub warranty: Option<WarrantyStatus>,
    pub battery: BatteryBrief,
    pub delivery_override: Option<String>,
    pub settings: VehicleSettings,
    pub nhtsa_error: Option<String>,
}

/// Fetches and caches the NHTSA decode when enabled and not cached yet. Returns the error text.
async fn ensure_nhtsa_decode(st: &AppState, car: &CarRow, s: &VehicleSettings) -> Option<String> {
    if !s.nhtsa_vin_decode {
        return None;
    }
    let v = vin::normalize(car.vin.as_deref()?);
    if !vin::valid_format(&v) {
        return Some("the VIN is not valid".into());
    }
    let app = match st.app_db.as_ref() {
        Some(a) if st.vehicle.ensure_schema(a, st.cfg.no_migrate).await => Some(a),
        _ => None,
    };
    if cached_decode(app, &v).await.is_some() {
        return None;
    }
    match st.vehicle.nhtsa.decode_vin(&v).await {
        Ok(d) => {
            if let Some(app) = app
                && let Err(e) = nhtsa::store_decode(app, &v, &d).await
            {
                tracing::warn!(error = %e, car_id = car.id, "could not cache the NHTSA decode");
            }
            None
        }
        Err(e) => {
            tracing::info!(car_id = car.id, error = %e, "NHTSA VIN decode failed");
            Some(e.to_string())
        }
    }
}

/// The Vehicle page: profile + advice + checks + warranty. With `allow_fetch`, a missing NHTSA
/// decode is fetched first (only when enabled in settings).
pub async fn report(st: &AppState, pool: &PgPool, car_id: i64, allow_fetch: bool) -> Result<Option<VehicleReport>, sqlx::Error> {
    let Some(car) = load_car(pool, car_id).await? else {
        return Ok(None);
    };
    let settings = VehicleSettings::load_synced(&st.kv).await;
    let nhtsa_error = if allow_fetch { ensure_nhtsa_decode(st, &car, &settings).await } else { None };
    let Some(profile) = profile(pool, st.app_db.as_ref(), car_id).await? else {
        return Ok(None);
    };
    let spec = profile.spec.clone();
    let charging_curve = analysis::load_charging_curve(pool, car_id, spec.as_ref().and_then(|s| s.peak_dc_kw)).await?;
    let efficiency = analysis::load_efficiency(pool, car_id, spec.as_ref().and_then(|s| s.rated_wh_km)).await?;
    let over = settings::delivery_override(&st.kv, car_id).await;
    let warranty = match &spec {
        Some(sp) => {
            let start = match over {
                Some(d) => Some((d, "override")),
                None => analysis::first_seen(pool, car_id).await?.map(|d| (d, "teslamate")),
            };
            match start {
                Some((d, src)) => {
                    let odo = analysis::odometer(pool, car_id).await?;
                    Some(analysis::warranty(&sp.battery_warranty, &sp.drive_unit_warranty, d, src, analysis::today(), odo))
                }
                None => None,
            }
        }
        None => None,
    };
    let b = crate::insights::battery::with_nominal(
        crate::insights::battery::estimate(pool, car_id).await?,
        profile.nominal_capacity_kwh(),
    );
    Ok(Some(VehicleReport {
        advice: analysis::advice(profile.chemistry),
        charging_curve,
        efficiency,
        warranty,
        battery: BatteryBrief {
            nominal_capacity_kwh: b.nominal_capacity_kwh,
            current_capacity_kwh: b.current_capacity_kwh,
            health_pct: b.health_pct,
            degradation_pct: b.degradation_pct,
            basis: b.basis,
        },
        delivery_override: over.map(|d| d.format("%Y-%m-%d").to_string()),
        settings,
        nhtsa_error,
        profile,
    }))
}

// --------------------------------------------------------------- recalls

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct RecallList {
    pub enabled: bool,
    pub make: &'static str,
    pub model: Option<String>,
    pub model_year: Option<i32>,
    pub fetched_at: Option<Ts>,
    pub items: Vec<Recall>,
    pub error: Option<String>,
}

/// Recalls for the car's model + year (no VIN is sent). Off → empty list.
pub async fn recalls(st: &AppState, pool: &PgPool, car_id: i64) -> Result<Option<RecallList>, sqlx::Error> {
    let Some(p) = profile(pool, st.app_db.as_ref(), car_id).await? else {
        return Ok(None);
    };
    let settings = VehicleSettings::load_synced(&st.kv).await;
    let model = p.model_code.as_deref().and_then(nhtsa::recall_model);
    let mut out = RecallList {
        enabled: settings.nhtsa_recalls,
        make: "TESLA",
        model: model.map(String::from),
        model_year: p.model_year,
        fetched_at: None,
        items: Vec::new(),
        error: None,
    };
    if !settings.nhtsa_recalls {
        return Ok(Some(out));
    }
    let (Some(model), Some(year)) = (model, p.model_year) else {
        out.error = Some("the model or model year is unknown".into());
        return Ok(Some(out));
    };
    let app = match st.app_db.as_ref() {
        Some(a) if st.vehicle.ensure_schema(a, st.cfg.no_migrate).await => Some(a),
        _ => None,
    };
    let cached = match app {
        Some(a) => nhtsa::cached_recalls(a, model, year).await.ok().flatten(),
        None => None,
    };
    if let Some((items, at)) = &cached
        && Utc::now() - *at < chrono::Duration::hours(nhtsa::RECALLS_TTL_HOURS)
    {
        out.items = items.clone();
        out.fetched_at = Some(Ts(*at));
        return Ok(Some(out));
    }
    match st.vehicle.nhtsa.recalls(model, year).await {
        Ok(items) => {
            let at = match app {
                Some(a) => nhtsa::store_recalls(a, model, year, &items).await.ok(),
                None => None,
            };
            out.fetched_at = Some(Ts(at.unwrap_or_else(Utc::now)));
            out.items = items;
        }
        Err(e) => {
            tracing::info!(car_id, error = %e, "NHTSA recalls lookup failed");
            out.error = Some(e.to_string());
            if let Some((items, at)) = cached {
                out.items = items;
                out.fetched_at = Some(Ts(at));
            }
        }
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::vin::tests::fake_vin;

    fn car(vin: Option<String>, model: &str, trim: Option<&str>) -> CarRow {
        CarRow {
            id: 7,
            name: Some("Demo".into()),
            model: Some(model.into()),
            trim_badging: trim.map(String::from),
            marketing_name: None,
            wheel_type: Some("Pinwheel18".into()),
            vin,
        }
    }

    #[test]
    fn profile_from_fake_vin() {
        let v = fake_vin("5YJ3E1EB", 'M', 'F');
        let p = build_profile(&car(Some(v.clone()), "3", Some("74D")), None, 2027);
        assert_eq!(p.model_name.as_deref(), Some("Model 3"));
        assert_eq!(p.model_year, Some(2021));
        assert_eq!(p.factory.as_deref(), Some("Fremont, California, USA"));
        assert_eq!(p.spec.as_ref().unwrap().id, "m3-lr-awd-2021");
        assert_eq!(p.chemistry, Chemistry::Nca);
        assert_eq!(p.chemistry_source, Some("spec"));
        assert_eq!(p.vehicle_class, Some("sedan"));
        assert_eq!(p.wheels.as_ref().unwrap().diameter_in, Some(18));
        assert_eq!(p.vin_masked.as_deref(), Some("***********000000"));
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains(&v), "the full VIN never appears");
        assert!(!json.contains("5YJ3E1EB"), "nor its prefix");
        assert!(!format!("{:?}", car(Some(v.clone()), "3", None)).contains("5YJ3"));
    }

    #[test]
    fn lfp_from_vin_and_no_year_no_spec() {
        let p = build_profile(&car(Some(fake_vin("LRW3E7FA", 'N', 'C')), "3", None), None, 2027);
        assert_eq!(p.chemistry, Chemistry::Lfp);
        assert_eq!(p.chemistry_source, Some("vin"));
        assert_eq!(p.spec.as_ref().unwrap().chemistry, Chemistry::Lfp);
        // The repo's demo VIN has no usable model year → no spec, unknown chemistry.
        let demo = build_profile(&car(Some("5YJ3E1EA0XF000000".into()), "3", Some("P74D")), None, 2027);
        assert_eq!(demo.model_year, None);
        assert!(demo.spec.is_none());
        assert_eq!(demo.chemistry, Chemistry::Unknown);
        let novin = build_profile(&car(None, "Y", None), None, 2027);
        assert_eq!(novin.model_name.as_deref(), Some("Model Y"));
        assert!(novin.decode.is_none() && novin.vin_masked.is_none());
    }

    #[test]
    fn nhtsa_fills_gaps_and_cross_checks() {
        let nh = VpicData {
            make: Some("TESLA".into()),
            model: Some("Model 3".into()),
            model_year: Some(2022),
            plant_city: Some("FREMONT".into()),
            plant_country: Some("UNITED STATES (USA)".into()),
            drive_type: Some("AWD/All-Wheel Drive".into()),
            ..Default::default()
        };
        // Demo VIN: year unknown offline → NHTSA fills it, and then a spec matches.
        let p = build_profile(&car(Some("5YJ3E1EA0XF000000".into()), "3", None), Some((nh.clone(), Utc::now())), 2027);
        assert_eq!(p.model_year, Some(2022));
        let n = p.nhtsa.as_ref().unwrap();
        assert!(n.filled.contains(&"model_year"));
        assert_eq!(p.spec.as_ref().unwrap().id, "m3-rwd-2022");
        let model = n.cross_check.iter().find(|c| c.field == "model").unwrap();
        assert_eq!(model.agree, Some(true));
        let year = n.cross_check.iter().find(|c| c.field == "model_year").unwrap();
        assert_eq!(year.agree, None, "no offline year to compare");
        let plant = n.cross_check.iter().find(|c| c.field == "plant").unwrap();
        assert_eq!(plant.agree, Some(true));
        // A disagreement is reported, not hidden.
        let p2 = build_profile(&car(Some(fake_vin("5YJ3E1EB", 'M', 'F')), "3", None), Some((nh, Utc::now())), 2027);
        let y2 = p2.nhtsa.unwrap().cross_check.into_iter().find(|c| c.field == "model_year").unwrap();
        assert_eq!(y2.agree, Some(false));
        assert_eq!(p2.model_year, Some(2021), "the offline decode wins");
    }
}
