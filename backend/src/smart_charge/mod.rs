//! Smart charge scheduling (docs/API.md "Smart charge scheduling").
//!
//! * [`planner`]: pure planning over a rate schedule (always compiled; advisory).
//! * [`rates`]: the planner's view of the per-geofence tariff schedules.
//! * `scheduler`: starts/stops charging through the car-commands service. It
//!   exists only in `car-control` builds and only runs when car control is
//!   switched on at run time; otherwise there is no code path that can send a
//!   command, and [`Automation::available`] is false.

pub mod planner;
pub mod rates;
#[cfg(feature = "car-control")]
pub mod scheduler;

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};


use self::planner::{ChargeWindow, PlanInput, RateSpan};
use crate::{
    db,
    error::AppError,
    mqtt::LiveState,
    settings::{DeparturePlan, KvStore},
    state::AppState,
    time::Ts,
};

pub const DEFAULT_POWER_KW: f64 = 7.4;
/// Target when neither the departure plan nor the car has one.
pub const DEFAULT_TARGET: f64 = 80.0;
/// Commands the automation needs (all three must be allowlisted).
pub const AUTOMATION_COMMANDS: [&str; 3] = ["charge_start", "charge_stop", "set_charge_limit"];

// ------------------------------------------------------------ settings

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct SmartChargeSettings {
    pub car_id: i64,
    pub enabled: bool,
    pub default_power_kw: f64,
    pub automation: bool,
    pub paused: bool,
    pub automation_enabled_by: Option<String>,
    pub automation_enabled_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, Debug, Default, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct SmartChargePatch {
    #[garde(skip)]
    pub enabled: Option<bool>,
    #[garde(range(min = 1.0, max = 250.0), custom(crate::api::rules::finite))]
    #[schema(minimum = 1.0, maximum = 250.0)]
    pub default_power_kw: Option<f64>,
    #[garde(skip)]
    pub automation: Option<bool>,
    #[garde(skip)]
    pub paused: Option<bool>,
    #[serde(default)]
    #[garde(skip)]
    pub confirm: Option<bool>,
}

impl SmartChargeSettings {
    pub fn default_for(car_id: i64) -> Self {
        Self {
            car_id,
            enabled: false,
            default_power_kw: DEFAULT_POWER_KW,
            automation: false,
            paused: false,
            automation_enabled_by: None,
            automation_enabled_at: None,
        }
    }

    pub fn key(car_id: i64) -> String {
        format!("smart_charge:{car_id}")
    }

    pub async fn load(kv: &KvStore, car_id: i64) -> Self {
        kv.get(&Self::key(car_id))
            .await
            .and_then(|v| serde_json::from_value::<Self>(v).ok())
            .map(|mut s| {
                s.car_id = car_id;
                s
            })
            .unwrap_or_else(|| Self::default_for(car_id))
    }

    pub async fn save(&self, kv: &KvStore) {
        if let Ok(v) = serde_json::to_value(self) {
            kv.put(&Self::key(self.car_id), v).await;
        }
    }

    /// Validates and applies a patch. `automation_ok` is whether automation can
    /// be enabled at all (car control on, commands allowlisted): `Err` carries
    /// the HTTP error.
    pub fn apply(&mut self, p: SmartChargePatch, automation_ok: Result<(), AppError>, user: Option<String>, now: DateTime<Utc>) -> Result<(), AppError> {
        if let Some(kw) = p.default_power_kw
            && !(kw.is_finite() && (1.0..=250.0).contains(&kw))
        {
            return Err(AppError::bad_request("default_power_kw must be 1..250"));
        }
        if p.automation == Some(true) && !self.automation {
            automation_ok?;
            if p.confirm != Some(true) {
                return Err(AppError::new(
                    axum::http::StatusCode::BAD_REQUEST,
                    "confirmation_required",
                    "turning on automatic charging needs an explicit \"confirm\": true",
                ));
            }
            self.automation = true;
            self.paused = false;
            self.automation_enabled_by = user;
            self.automation_enabled_at = Some(now);
        } else if p.automation == Some(false) {
            self.automation = false;
            self.automation_enabled_by = None;
            self.automation_enabled_at = None;
        }
        if let Some(e) = p.enabled {
            self.enabled = e;
            if !e {
                self.automation = false;
            }
        }
        if let Some(kw) = p.default_power_kw {
            self.default_power_kw = (kw * 10.0).round() / 10.0;
        }
        if let Some(pz) = p.paused {
            self.paused = pz;
        }
        Ok(())
    }
}

// ------------------------------------------------------------ API types

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct GeofenceRef {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CapacitySource {
    Profile,
    Estimate,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PowerSource {
    Live,
    LastSession,
    Default,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct SmartChargePlan {
    pub computed_at: Ts,
    pub departure: Ts,
    pub timezone: String,
    pub geofence: GeofenceRef,
    pub current_soc: f64,
    pub target_soc: f64,
    pub capacity_kwh: f64,
    pub capacity_source: CapacitySource,
    pub power_kw: f64,
    pub power_source: PowerSource,
    pub energy_needed_kwh: f64,
    pub charge_hours: f64,
    pub windows: Vec<ChargeWindow>,
    pub rates: Vec<RateSpan>,
    pub cost: f64,
    pub session_fee: Option<f64>,
    pub charge_now_cost: f64,
    pub savings: f64,
    pub start_at: Option<Ts>,
    pub ready_at: Option<Ts>,
    pub meets_target: bool,
    pub soc_at_departure: f64,
    pub earliest_ready_at: Ts,
    pub advice: String,
}

impl SmartChargePlan {
    pub fn in_window(&self, t: DateTime<Utc>) -> bool {
        self.windows.iter().any(|w| w.start.0 <= t && t < w.end.0)
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SmartChargeStatus)]
pub enum Status {
    Off,
    PlannerOff,
    NotAtScheduledGeofence,
    NoData,
    Ready,
    Planned,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct LastCommand {
    pub command: &'static str,
    pub at: Ts,
    pub ok: bool,
    pub detail: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct Automation {
    pub available: bool,
    pub active: bool,
    pub state: &'static str,
    pub message: Option<String>,
    pub last_command: Option<LastCommand>,
    pub failures: u32,
    pub retry_at: Option<Ts>,
}

impl Automation {
    /// What every read-only build (and runtime-off process) reports.
    pub fn unavailable() -> Self {
        Self { available: false, active: false, state: "inactive", message: None, last_command: None, failures: 0, retry_at: None }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct SmartCharge {
    pub car_id: i64,
    pub settings: SmartChargeSettings,
    pub status: Status,
    pub reason: Option<String>,
    pub plan: Option<SmartChargePlan>,
    pub automation: Automation,
}

// ------------------------------------------------------------ evaluation

/// Everything the plan depends on, gathered once (DB + live state), so the
/// evaluation itself is pure and testable with a fake clock.
#[derive(Clone)]
pub struct Inputs {
    pub settings: SmartChargeSettings,
    pub departure: DeparturePlan,
    pub live: Option<LiveState>,
    pub capacity: Option<(f64, CapacitySource)>,
    /// The geofence the car is in (if any) and its rate schedule (if it has one).
    pub geofence: Option<GeofenceRef>,
    pub rates: Option<Arc<crate::tariff::RateSchedule>>,
    /// Average power of the last finished AC session at that geofence.
    pub last_session_kw: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Evaluation {
    pub status: Status,
    pub reason: Option<String>,
    pub plan: Option<SmartChargePlan>,
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn target_soc(departure: &DeparturePlan, live: Option<&LiveState>) -> f64 {
    departure
        .target_soc
        .map(f64::from)
        .or_else(|| live.and_then(|l| l.charge_limit_soc))
        .unwrap_or(DEFAULT_TARGET)
        .clamp(1.0, 100.0)
}

pub fn evaluate(i: &Inputs, now: DateTime<Utc>) -> Evaluation {
    let no = |status, reason: &str| Evaluation { status, reason: Some(reason.to_string()), plan: None };
    if !i.settings.enabled {
        return no(Status::Off, "Smart charging is off.");
    }
    if !i.departure.enabled {
        return no(Status::PlannerOff, "Turn on the departure planner to plan charging.");
    }
    let Some(live) = &i.live else { return no(Status::NoData, "Waiting for the car's live state.") };
    let Some(geofence) = &i.geofence else {
        return no(Status::NotAtScheduledGeofence, "The car is not at a geofence with a rate schedule, so there is nothing to plan.");
    };
    let Some(rates) = &i.rates else {
        return no(
            Status::NotAtScheduledGeofence,
            &format!("{} has no rate schedule. Add one to its geofence to plan charging there.", geofence.name),
        );
    };
    let Some(soc) = live.battery_level else { return no(Status::NoData, "Battery level unknown.") };
    let Some((capacity, capacity_source)) = i.capacity.filter(|(c, _)| *c > 0.0) else {
        return no(Status::NoData, "Battery capacity unknown: it is estimated from a few charging sessions.");
    };
    let Some(departure) = planner::next_departure(&i.departure.time, &i.departure.days, &i.departure.timezone, now) else {
        return no(Status::NoData, "No upcoming departure.");
    };
    let target = target_soc(&i.departure, Some(live));
    let (power_kw, power_source) = match (live.charger_power.filter(|p| *p > 0.5), i.last_session_kw.filter(|p| *p > 0.5)) {
        (Some(p), _) => (p, PowerSource::Live),
        (None, Some(p)) => (p, PowerSource::LastSession),
        _ => (i.settings.default_power_kw, PowerSource::Default),
    };
    let inp = PlanInput { now, departure, current_soc: soc, target_soc: target, capacity_kwh: capacity, power_kw };
    let Some(p) = planner::plan(&inp, rates.as_ref()) else {
        return no(Status::NotAtScheduledGeofence, &format!("The rate schedule of {} has no prices for this period.", geofence.name));
    };
    let advice = planner::advice(&p, target, departure, now, &i.departure.timezone);
    let ready = soc >= target;
    let plan = SmartChargePlan {
        computed_at: Ts(now),
        departure: Ts(departure),
        timezone: i.departure.timezone.clone(),
        geofence: geofence.clone(),
        current_soc: r1(soc),
        target_soc: target,
        capacity_kwh: r1(capacity),
        capacity_source,
        power_kw: r1(power_kw),
        power_source,
        energy_needed_kwh: p.energy_needed_kwh,
        charge_hours: p.charge_hours,
        windows: p.windows,
        rates: p.rates,
        cost: p.cost,
        session_fee: p.session_fee,
        charge_now_cost: p.charge_now_cost,
        savings: p.savings,
        start_at: p.start_at.map(Ts),
        ready_at: p.ready_at.map(Ts),
        meets_target: p.meets_target,
        soc_at_departure: p.soc_at_departure,
        earliest_ready_at: Ts(p.earliest_ready_at),
        advice,
    };
    if ready {
        return Evaluation { status: Status::Ready, reason: Some(format!("Already at {target:.0}%.")), plan: Some(plan) };
    }
    Evaluation { status: Status::Planned, reason: None, plan: Some(plan) }
}

// ------------------------------------------------------------ gathering

/// The geofence containing `(lat, lon)` (smallest radius wins).
pub fn containing_geofence(fences: &[db::geofences::Geofence], lat: f64, lon: f64) -> Option<GeofenceRef> {
    fences
        .iter()
        .filter(|g| crate::geo::haversine_km(lat, lon, g.latitude, g.longitude) * 1000.0 <= g.radius)
        .min_by(|a, b| a.radius.total_cmp(&b.radius))
        .map(|g| GeofenceRef { id: g.id, name: g.name.clone() })
}

/// Average battery-side power of the last finished AC session (≥ 15 min) at a geofence.
async fn last_session_kw(pool: &sqlx::PgPool, car_id: i64, geofence_id: i64) -> Result<Option<f64>, sqlx::Error> {
    let row: Option<(Option<f64>,)> = sqlx::query_as(
        "SELECT (charge_energy_added / NULLIF(duration_min, 0) * 60)::float8 \
         FROM charging_processes cp \
         WHERE cp.car_id = $1 AND cp.geofence_id = $2 AND cp.end_date IS NOT NULL AND cp.duration_min >= 15 \
           AND cp.charge_energy_added > 0 \
           AND NOT EXISTS (SELECT 1 FROM charges c WHERE c.charging_process_id = cp.id AND c.fast_charger_present) \
         ORDER BY cp.end_date DESC LIMIT 1",
    )
    .bind(car_id)
    .bind(geofence_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|r| r.0).filter(|p| p.is_finite() && *p > 0.0 && *p < 400.0))
}

/// Gathers [`Inputs`] for a car. DB failures degrade to "unknown" values.
pub async fn gather(st: &AppState, car_id: i64) -> Inputs {
    let settings = SmartChargeSettings::load(&st.kv, car_id).await;
    let departure = DeparturePlan::load(&st.kv, car_id).await;
    let mut live = st.live.get(car_id).await;
    let mut capacity = None;
    let mut geofence = None;
    let mut last_kw = None;
    if let Some(pool) = st.db() {
        if live.is_none() {
            live = db::state::fallback(pool, car_id).await.ok().flatten();
        }
        // The VIN profile's nominal capacity (offline spec table), else the estimate from past charges.
        capacity = match crate::vehicle::profile(pool, st.app_db.as_ref(), car_id).await.ok().flatten().and_then(|p| p.nominal_capacity_kwh()).filter(|c| *c > 0.0) {
            Some(c) => Some((c, CapacitySource::Profile)),
            None => db::charges::battery_capacity_kwh(pool, car_id).await.ok().flatten().map(|c| (c, CapacitySource::Estimate)),
        };
        if settings.enabled
            && let Some(l) = &live
        {
            if let (Some(lat), Some(lon)) = (l.latitude, l.longitude)
                && let Some(app) = st.app_db.as_ref()
                && let Ok(fences) = db::geofences::list(pool, app).await
            {
                geofence = containing_geofence(&fences, lat, lon)
                    .or_else(|| l.geofence.as_ref().and_then(|n| fences.iter().find(|g| &g.name == n)).map(|g| GeofenceRef { id: g.id, name: g.name.clone() }));
            }
            if let Some(g) = &geofence {
                last_kw = last_session_kw(pool, car_id, g.id).await.unwrap_or(None);
            }
        }
    }
    let rates = match &geofence {
        Some(g) => rates::for_geofence(st, g.id).await,
        None => None,
    };
    Inputs { settings, departure, live, capacity, geofence, rates, last_session_kw: last_kw }
}

/// Automation availability: configured (see [`automation_configured`]) and vehicle controls
/// not blocked at run time (Ultra Secure Mode / the Vehicle Controls switch).
pub fn automation_available(st: &AppState) -> Result<(), AppError> {
    automation_configured(st)?;
    crate::control::check_runtime()
        .map_err(|b| AppError::new(axum::http::StatusCode::CONFLICT, "vehicle_controls_blocked", b.message()))
}

/// Automation is configured: car control compiled in, on, and the three commands allowlisted.
pub fn automation_configured(st: &AppState) -> Result<(), AppError> {
    #[cfg(feature = "car-control")]
    if let Some(cc) = &st.control {
        let missing: Vec<&str> =
            AUTOMATION_COMMANDS.iter().copied().filter(|c| !crate::control::CommandName::parse(c).is_some_and(|n| cc.allows(n))).collect();
        if missing.is_empty() {
            return Ok(());
        }
        return Err(AppError::new(
            axum::http::StatusCode::CONFLICT,
            "commands_not_allowed",
            format!("automatic charging needs {} in APERTURE_CAR_COMMANDS", missing.join(", ")),
        ));
    }
    let _ = st;
    Err(AppError::new(axum::http::StatusCode::CONFLICT, "car_control_disabled", "car control is not enabled, so charging can only be advised"))
}

/// The full view for one car (plan computed now).
pub async fn view(st: &AppState, car_id: i64, now: DateTime<Utc>) -> SmartCharge {
    let inputs = gather(st, car_id).await;
    let ev = evaluate(&inputs, now);
    let automation = automation_view(st, &inputs.settings, car_id);
    SmartCharge { car_id, settings: inputs.settings, status: ev.status, reason: ev.reason, plan: ev.plan, automation }
}

fn automation_view(st: &AppState, settings: &SmartChargeSettings, car_id: i64) -> Automation {
    #[cfg(feature = "car-control")]
    if automation_available(st).is_ok()
        && let Some(s) = &st.smart_charge
    {
        return s.view(settings, car_id);
    }
    let _ = (st, settings, car_id);
    Automation::unavailable()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{smart_charge::planner::tests::daily, tariff::Rate};

    fn utc(s: &str) -> DateTime<Utc> {
        crate::time::parse_iso(s).unwrap()
    }

    fn inputs() -> Inputs {
        let mut live = LiveState::new(1);
        live.battery_level = Some(40.0);
        live.charge_limit_soc = Some(90.0);
        live.plugged_in = Some(true);
        let mut dep = DeparturePlan::default_for(1);
        dep.enabled = true;
        dep.time = "07:00".into();
        dep.days = vec![];
        dep.target_soc = Some(80);
        let mut settings = SmartChargeSettings::default_for(1);
        settings.enabled = true;
        Inputs {
            settings,
            departure: dep,
            live: Some(live),
            capacity: Some((75.0, CapacitySource::Estimate)),
            geofence: Some(GeofenceRef { id: 3, name: "Home".into() }),
            rates: Some(Arc::new(daily("UTC", 0.40, &[(0, 0, 5, 0, Rate::PerKwh(0.10))]))),
            last_session_kw: Some(7.5),
        }
    }

    #[test]
    fn statuses() {
        let now = utc("2026-12-01T20:00:00Z");
        let ev = evaluate(&inputs(), now);
        assert_eq!(ev.status, Status::Planned);
        let p = ev.plan.unwrap();
        assert_eq!((p.target_soc, p.power_kw, p.power_source), (80.0, 7.5, PowerSource::LastSession));
        assert_eq!(p.departure.0, utc("2026-12-02T07:00:00Z"));
        assert_eq!(p.geofence.name, "Home");
        assert_eq!(p.advice, "Start charging at 00:00 Wednesday");

        let mut i = inputs();
        i.settings.enabled = false;
        assert_eq!(evaluate(&i, now).status, Status::Off);
        let mut i = inputs();
        i.departure.enabled = false;
        assert_eq!(evaluate(&i, now).status, Status::PlannerOff);
        let mut i = inputs();
        i.geofence = None;
        let ev = evaluate(&i, now);
        assert_eq!((ev.status, ev.plan.is_none()), (Status::NotAtScheduledGeofence, true));
        let mut i = inputs();
        i.rates = None;
        let ev = evaluate(&i, now);
        assert_eq!(ev.status, Status::NotAtScheduledGeofence);
        assert!(ev.reason.unwrap().starts_with("Home has no rate schedule"));
        let mut i = inputs();
        i.capacity = None;
        assert_eq!(evaluate(&i, now).status, Status::NoData);
        let mut i = inputs();
        i.live.as_mut().unwrap().battery_level = Some(85.0);
        let ev = evaluate(&i, now);
        assert_eq!(ev.status, Status::Ready);
        assert!(ev.plan.unwrap().windows.is_empty());
        // Live power beats the last session; the default is the last resort.
        let mut i = inputs();
        i.live.as_mut().unwrap().charger_power = Some(11.0);
        assert_eq!(evaluate(&i, now).plan.unwrap().power_source, PowerSource::Live);
        let mut i = inputs();
        i.last_session_kw = None;
        let p = evaluate(&i, now).plan.unwrap();
        assert_eq!((p.power_kw, p.power_source), (DEFAULT_POWER_KW, PowerSource::Default));
        // No departure target → the car's limit.
        let mut i = inputs();
        i.departure.target_soc = None;
        assert_eq!(evaluate(&i, now).plan.unwrap().target_soc, 90.0);
    }

    #[test]
    fn settings_patch_rules() {
        let now = Utc::now();
        let off = || Err(AppError::new(axum::http::StatusCode::CONFLICT, "car_control_disabled", "x"));
        let mut s = SmartChargeSettings::default_for(1);
        s.apply(SmartChargePatch { enabled: Some(true), default_power_kw: Some(11.04), ..Default::default() }, off(), None, now).unwrap();
        assert!(s.enabled);
        assert_eq!(s.default_power_kw, 11.0);
        assert!(s.apply(SmartChargePatch { default_power_kw: Some(0.5), ..Default::default() }, off(), None, now).is_err());
        // Car control off: automation can never be turned on.
        let e = s.apply(SmartChargePatch { automation: Some(true), confirm: Some(true), ..Default::default() }, off(), None, now).unwrap_err();
        assert_eq!(e.code, "car_control_disabled");
        assert!(!s.automation);
        s.apply(SmartChargePatch { automation: Some(false), ..Default::default() }, off(), None, now).unwrap();
        // Car control on: needs an explicit confirmation.
        let e = s.apply(SmartChargePatch { automation: Some(true), ..Default::default() }, Ok(()), None, now).unwrap_err();
        assert_eq!(e.code, "confirmation_required");
        s.apply(SmartChargePatch { automation: Some(true), confirm: Some(true), ..Default::default() }, Ok(()), Some("demo@example.com".into()), now).unwrap();
        assert!(s.automation && !s.paused);
        assert_eq!(s.automation_enabled_by.as_deref(), Some("demo@example.com"));
        s.apply(SmartChargePatch { paused: Some(true), ..Default::default() }, Ok(()), None, now).unwrap();
        assert!(s.paused && s.automation);
        // Turning smart charging off also turns automation off.
        s.apply(SmartChargePatch { enabled: Some(false), ..Default::default() }, Ok(()), None, now).unwrap();
        assert!(!s.automation);
    }
}
