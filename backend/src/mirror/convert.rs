//! TeslaMateApi response shapes and their conversion back to TeslaMate's storage units.
//!
//! TeslaMateApi converts to the user's display units (`data.units`): lengths to miles,
//! temperatures to °F, pressures to psi. TeslaMate stores km, km/h, °C and bar, so every
//! response is normalised here before it is written. Timestamps carry the TeslaMateApi
//! container's offset and are stored as naive UTC (TeslaMate's `timestamp` columns).
//!
//! Every struct is lenient (`#[serde(default)]`): missing fields become `None`/zero, and
//! TeslaMateApi's `null` lists become empty. Pure code, no I/O.

use chrono::{DateTime, Datelike, NaiveDateTime};
use serde::Deserialize;

/// TeslaMateApi's km → mi factor (`0.62137119223733`); dividing by it undoes the conversion.
pub const MI_PER_KM: f64 = 0.621_371_192_237_33;
/// bar → psi factor TeslaMateApi uses (`14.503773773`).
pub const PSI_PER_BAR: f64 = 14.503_773_773;

// ------------------------------------------------------------------ units

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiUnits {
    pub unit_of_length: String,
    pub unit_of_temperature: String,
    pub unit_of_pressure: String,
}

/// The units a response is in. Empty strings (lists without rows) mean metric.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Units {
    pub miles: bool,
    pub fahrenheit: bool,
    pub psi: bool,
}

impl Units {
    pub fn of(u: &ApiUnits) -> Self {
        Self {
            miles: u.unit_of_length.eq_ignore_ascii_case("mi"),
            fahrenheit: u.unit_of_temperature.eq_ignore_ascii_case("F"),
            psi: u.unit_of_pressure.eq_ignore_ascii_case("psi"),
        }
    }

    /// A length (or a speed: length per hour) back to km.
    pub fn km(self, v: f64) -> f64 {
        if self.miles { v / MI_PER_KM } else { v }
    }
    pub fn km_opt(self, v: Option<f64>) -> Option<f64> {
        v.map(|x| self.km(x))
    }
    /// A temperature back to °C.
    pub fn celsius(self, v: f64) -> f64 {
        if self.fahrenheit { (v - 32.0) * 5.0 / 9.0 } else { v }
    }
    pub fn celsius_opt(self, v: Option<f64>) -> Option<f64> {
        v.map(|x| self.celsius(x))
    }
    /// A tyre pressure back to bar.
    pub fn bar(self, v: f64) -> f64 {
        if self.psi { v / PSI_PER_BAR } else { v }
    }
}

fn km(u: Units, v: &mut Option<f64>) {
    *v = u.km_opt(*v);
}
fn celsius(u: Units, v: &mut Option<f64>) {
    *v = u.celsius_opt(*v);
}

// ------------------------------------------------------------------ time

/// An RFC 3339 timestamp with offset (TeslaMateApi's format) as naive UTC. Go's zero time
/// (year 1, "never received") and unparsable values are `None`.
pub fn utc(s: &str) -> Option<NaiveDateTime> {
    let d = DateTime::parse_from_rfc3339(s.trim()).ok()?;
    let n = d.naive_utc();
    (n.year() > 1970).then_some(n)
}

pub fn utc_opt(s: Option<&str>) -> Option<NaiveDateTime> {
    s.and_then(utc)
}

/// `""` (TeslaMateApi's NULL for strings) → `None`.
pub fn non_empty(s: &str) -> Option<&str> {
    let t = s.trim();
    (!t.is_empty()).then_some(t)
}

/// TeslaMate's `states_status` for a live state: `online`, `offline` or `asleep`. Driving,
/// charging, updating, suspended and starting cars are online.
pub fn states_status(state: &str) -> Option<&'static str> {
    match state.trim() {
        "" => None,
        "asleep" => Some("asleep"),
        "offline" => Some("offline"),
        _ => Some("online"),
    }
}

// ------------------------------------------------------------------ envelopes

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct CarRef {
    pub car_id: i64,
    pub car_name: String,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct CarsData {
    pub cars: Option<Vec<ApiCar>>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct DrivesData {
    pub car: CarRef,
    pub drives: Option<Vec<ApiDrive>>,
    pub units: ApiUnits,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct DriveData {
    pub car: CarRef,
    pub drive: Option<ApiDrive>,
    pub units: ApiUnits,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct ChargesData {
    pub car: CarRef,
    pub charges: Option<Vec<ApiCharge>>,
    pub units: ApiUnits,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct ChargeData {
    pub car: CarRef,
    pub charge: Option<ApiCharge>,
    pub units: ApiUnits,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct UpdatesData {
    pub updates: Option<Vec<ApiUpdate>>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct SettingsData {
    pub settings: Option<ApiSettings>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct StatusData {
    pub car: CarRef,
    pub status: Option<ApiStatus>,
    pub units: ApiUnits,
}

// ------------------------------------------------------------------ cars, settings

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCar {
    pub car_id: i64,
    pub name: String,
    pub car_details: ApiCarDetails,
    pub car_exterior: ApiCarExterior,
    pub car_settings: Option<ApiCarSettings>,
    pub teslamate_details: ApiTimestamps,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCarDetails {
    pub eid: i64,
    pub vid: i64,
    /// Stored like TeslaMate stores it; never logged or returned unmasked.
    pub vin: String,
    pub model: String,
    pub trim_badging: String,
    /// kWh per km (TeslaMate's `cars.efficiency`; not unit-converted by TeslaMateApi).
    pub efficiency: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCarExterior {
    pub exterior_color: Option<String>,
    pub spoiler_type: Option<String>,
    pub wheel_type: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCarSettings {
    pub suspend_min: Option<i32>,
    pub suspend_after_idle_min: Option<i32>,
    pub req_not_unlocked: Option<bool>,
    pub free_supercharging: Option<bool>,
    pub use_streaming_api: Option<bool>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiTimestamps {
    pub inserted_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiSettings {
    pub setting_id: i64,
    pub account_info: ApiTimestamps,
    pub teslamate_units: ApiUnits,
    pub teslamate_webgui: ApiWebGui,
    // `teslamate_urls` is deliberately not read: it can name the user's hosts.
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiWebGui {
    pub preferred_range: String,
    pub language: String,
}

impl ApiSettings {
    /// `km` / `mi` for the `unit_of_length` enum.
    pub fn length(&self) -> &'static str {
        if self.teslamate_units.unit_of_length.eq_ignore_ascii_case("mi") { "mi" } else { "km" }
    }
    pub fn temperature(&self) -> &'static str {
        if self.teslamate_units.unit_of_temperature.eq_ignore_ascii_case("F") { "F" } else { "C" }
    }
    pub fn preferred_range(&self) -> &'static str {
        if self.teslamate_webgui.preferred_range.eq_ignore_ascii_case("ideal") { "ideal" } else { "rated" }
    }
    pub fn language(&self) -> &str {
        non_empty(&self.teslamate_webgui.language).unwrap_or("en")
    }
}

// ------------------------------------------------------------------ drives

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiDrive {
    pub drive_id: i64,
    pub start_date: String,
    pub end_date: Option<String>,
    pub start_address: String,
    pub end_address: String,
    pub odometer_details: ApiOdometer,
    pub duration_min: Option<f64>,
    pub speed_max: Option<f64>,
    pub power_max: Option<f64>,
    pub power_min: Option<f64>,
    pub battery_details: ApiDriveBattery,
    pub range_ideal: ApiRange,
    pub range_rated: ApiRange,
    pub outside_temp_avg: Option<f64>,
    pub inside_temp_avg: Option<f64>,
    pub drive_details: Option<Vec<ApiPosition>>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiOdometer {
    pub odometer_start: Option<f64>,
    pub odometer_end: Option<f64>,
    pub odometer_distance: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiDriveBattery {
    pub start_usable_battery_level: Option<f64>,
    pub start_battery_level: Option<f64>,
    pub end_usable_battery_level: Option<f64>,
    pub end_battery_level: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiRange {
    pub start_range: Option<f64>,
    pub end_range: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiPosition {
    pub detail_id: i64,
    pub date: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub speed: Option<f64>,
    pub power: Option<f64>,
    pub odometer: Option<f64>,
    pub battery_level: Option<f64>,
    pub usable_battery_level: Option<f64>,
    pub elevation: Option<f64>,
    pub climate_info: ApiClimate,
    pub battery_info: ApiBatteryInfo,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiClimate {
    pub inside_temp: Option<f64>,
    pub outside_temp: Option<f64>,
    pub is_climate_on: Option<bool>,
    pub fan_status: Option<i32>,
    pub driver_temp_setting: Option<f64>,
    pub passenger_temp_setting: Option<f64>,
    pub is_rear_defroster_on: Option<bool>,
    pub is_front_defroster_on: Option<bool>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiBatteryInfo {
    pub est_battery_range: Option<f64>,
    pub ideal_battery_range: Option<f64>,
    pub rated_battery_range: Option<f64>,
    pub battery_heater: Option<bool>,
    pub battery_heater_on: Option<bool>,
    pub battery_heater_no_power: Option<bool>,
}

impl ApiDrive {
    /// Back to km, km/h and °C.
    pub fn to_metric(&mut self, u: Units) {
        km(u, &mut self.odometer_details.odometer_start);
        km(u, &mut self.odometer_details.odometer_end);
        km(u, &mut self.odometer_details.odometer_distance);
        km(u, &mut self.speed_max);
        for r in [&mut self.range_ideal, &mut self.range_rated] {
            km(u, &mut r.start_range);
            km(u, &mut r.end_range);
        }
        celsius(u, &mut self.outside_temp_avg);
        celsius(u, &mut self.inside_temp_avg);
        for p in self.drive_details.iter_mut().flatten() {
            p.to_metric(u);
        }
    }

    /// Finished, with valid dates.
    pub fn finished(&self) -> bool {
        self.drive_id > 0 && utc(&self.start_date).is_some() && utc_opt(self.end_date.as_deref()).is_some()
    }
}

impl ApiPosition {
    pub fn to_metric(&mut self, u: Units) {
        km(u, &mut self.speed);
        km(u, &mut self.odometer);
        celsius(u, &mut self.climate_info.inside_temp);
        celsius(u, &mut self.climate_info.outside_temp);
        celsius(u, &mut self.climate_info.driver_temp_setting);
        celsius(u, &mut self.climate_info.passenger_temp_setting);
        km(u, &mut self.battery_info.est_battery_range);
        km(u, &mut self.battery_info.ideal_battery_range);
        km(u, &mut self.battery_info.rated_battery_range);
    }

    /// Has an id, a date and coordinates (TeslaMate's NOT NULL columns).
    pub fn usable(&self) -> bool {
        self.detail_id > 0 && utc(&self.date).is_some() && self.latitude.is_some() && self.longitude.is_some()
    }
}

/// Total climb and descent (m) along a drive's elevations, like TeslaMate computes them.
pub fn ascent_descent(elevations: impl IntoIterator<Item = Option<f64>>) -> (Option<f64>, Option<f64>) {
    let (mut up, mut down, mut prev, mut any) = (0.0, 0.0, None::<f64>, false);
    for e in elevations.into_iter().flatten() {
        if let Some(p) = prev {
            let d = e - p;
            if d > 0.0 { up += d } else { down -= d }
            any = true;
        }
        prev = Some(e);
    }
    if any { (Some(up.round()), Some(down.round())) } else { (None, None) }
}

// ------------------------------------------------------------------ charges

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCharge {
    pub charge_id: i64,
    pub start_date: String,
    pub end_date: Option<String>,
    pub address: String,
    pub charge_energy_added: Option<f64>,
    pub charge_energy_used: Option<f64>,
    /// `0` when unset (TeslaMateApi's NULL → 0): stored as NULL.
    pub cost: Option<f64>,
    pub duration_min: Option<f64>,
    pub battery_details: ApiChargeBattery,
    pub range_ideal: ApiRange,
    pub range_rated: ApiRange,
    pub outside_temp_avg: Option<f64>,
    pub odometer: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub charge_details: Option<Vec<ApiChargePoint>>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiChargeBattery {
    pub start_battery_level: Option<f64>,
    pub end_battery_level: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiChargePoint {
    pub detail_id: i64,
    pub date: String,
    pub battery_level: Option<f64>,
    pub usable_battery_level: Option<f64>,
    pub charge_energy_added: Option<f64>,
    pub not_enough_power_to_heat: Option<bool>,
    pub charger_details: ApiChargerDetails,
    pub battery_info: ApiBatteryInfo,
    pub conn_charge_cable: Option<String>,
    pub fast_charger_info: ApiFastCharger,
    pub outside_temp: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiChargerDetails {
    pub charger_actual_current: Option<f64>,
    pub charger_phases: Option<f64>,
    pub charger_pilot_current: Option<f64>,
    pub charger_power: Option<f64>,
    pub charger_voltage: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiFastCharger {
    pub fast_charger_present: Option<bool>,
    pub fast_charger_brand: Option<String>,
    pub fast_charger_type: Option<String>,
}

impl ApiCharge {
    pub fn to_metric(&mut self, u: Units) {
        for r in [&mut self.range_ideal, &mut self.range_rated] {
            km(u, &mut r.start_range);
            km(u, &mut r.end_range);
        }
        celsius(u, &mut self.outside_temp_avg);
        km(u, &mut self.odometer);
        for p in self.charge_details.iter_mut().flatten() {
            km(u, &mut p.battery_info.ideal_battery_range);
            km(u, &mut p.battery_info.rated_battery_range);
            km(u, &mut p.battery_info.est_battery_range);
            celsius(u, &mut p.outside_temp);
        }
    }

    pub fn finished(&self) -> bool {
        self.charge_id > 0 && utc(&self.start_date).is_some() && utc_opt(self.end_date.as_deref()).is_some()
    }

    /// The list's cost: `0` means "not set" (TeslaMateApi cannot tell them apart).
    pub fn cost_or_null(&self) -> Option<f64> {
        self.cost.filter(|c| *c != 0.0 && c.is_finite())
    }
}

impl ApiChargePoint {
    pub fn usable(&self) -> bool {
        self.detail_id > 0 && utc(&self.date).is_some()
    }
    /// `charges.charger_phases` must be > 0 (TeslaMate's check constraint).
    pub fn phases(&self) -> Option<f64> {
        self.charger_details.charger_phases.filter(|p| *p > 0.0)
    }
}

// ------------------------------------------------------------------ updates

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiUpdate {
    pub update_id: i64,
    pub start_date: String,
    pub end_date: Option<String>,
    pub version: Option<String>,
}

// ------------------------------------------------------------------ status (live)

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiStatus {
    pub display_name: String,
    pub state: String,
    pub state_since: String,
    pub odometer: Option<f64>,
    pub car_status: ApiCarStatus,
    pub car_geodata: ApiGeodata,
    pub car_versions: ApiVersions,
    pub driving_details: ApiDriving,
    pub climate_details: ApiClimateStatus,
    pub battery_details: ApiBatteryStatus,
    pub charging_details: ApiChargingStatus,
    pub tpms_details: ApiTpms,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiCarStatus {
    pub healthy: Option<bool>,
    pub locked: Option<bool>,
    pub sentry_mode: Option<bool>,
    pub windows_open: Option<bool>,
    pub doors_open: Option<bool>,
    pub trunk_open: Option<bool>,
    pub frunk_open: Option<bool>,
    pub is_user_present: Option<bool>,
    pub center_display_state: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiLatLon {
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiGeodata {
    pub geofence: String,
    pub location: ApiLatLon,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiVersions {
    pub version: String,
    pub update_available: Option<bool>,
    pub update_version: String,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiRoute {
    pub destination: String,
    pub energy_at_arrival: Option<f64>,
    pub distance_to_arrival: Option<f64>,
    pub minutes_to_arrival: Option<f64>,
    pub traffic_minutes_delay: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiDriving {
    pub active_route: ApiRoute,
    pub shift_state: String,
    pub power: Option<f64>,
    pub speed: Option<f64>,
    pub heading: Option<f64>,
    pub elevation: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiClimateStatus {
    pub is_climate_on: Option<bool>,
    pub inside_temp: Option<f64>,
    pub outside_temp: Option<f64>,
    pub is_preconditioning: Option<bool>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiBatteryStatus {
    pub est_battery_range: Option<f64>,
    pub rated_battery_range: Option<f64>,
    pub ideal_battery_range: Option<f64>,
    pub battery_level: Option<f64>,
    pub usable_battery_level: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiChargingStatus {
    pub plugged_in: Option<bool>,
    pub charging_state: String,
    pub charge_energy_added: Option<f64>,
    pub charge_limit_soc: Option<f64>,
    pub charge_port_door_open: Option<bool>,
    pub charger_actual_current: Option<f64>,
    pub charger_phases: Option<f64>,
    pub charger_power: Option<f64>,
    pub charger_voltage: Option<f64>,
    pub charge_current_request: Option<f64>,
    pub charge_current_request_max: Option<f64>,
    pub scheduled_charging_start_time: String,
    pub time_to_full_charge: Option<f64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct ApiTpms {
    pub tpms_pressure_fl: Option<f64>,
    pub tpms_pressure_fr: Option<f64>,
    pub tpms_pressure_rl: Option<f64>,
    pub tpms_pressure_rr: Option<f64>,
}

fn num(v: f64) -> String {
    // Enough precision for every live field; trailing zeros trimmed.
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// A `/status` response as MQTT-style `(topic key, payload)` pairs for [`crate::mqtt::LiveState::apply`],
/// converted to TeslaMate's MQTT units (km, km/h, °C, bar). Empty strings and Go zero times
/// (values TeslaMateApi never received) are left out, so they don't overwrite anything.
pub fn status_topics(s: &ApiStatus, u: Units) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut text = |k: &'static str, v: &str| {
        if let Some(v) = non_empty(v) {
            out.push((k, v.to_string()));
        }
    };
    text("display_name", &s.display_name);
    text("state", &s.state);
    text("version", &s.car_versions.version);
    text("update_version", &s.car_versions.update_version);
    text("shift_state", &s.driving_details.shift_state);
    let mut push = |k: &'static str, v: Option<String>| {
        if let Some(v) = v {
            out.push((k, v));
        }
    };
    let b = |v: Option<bool>| v.map(|x| x.to_string());
    let n = |v: Option<f64>| v.filter(|x| x.is_finite()).map(num);
    let ts = |v: &str| utc(v).map(|t| t.and_utc().to_rfc3339());
    push("since", ts(&s.state_since));
    // TeslaMate publishes an empty geofence when outside every geofence.
    push("geofence", Some(s.car_geodata.geofence.trim().to_string()));
    push("healthy", b(s.car_status.healthy));
    push("update_available", b(s.car_versions.update_available));
    push("odometer", n(u.km_opt(s.odometer)));
    push("locked", b(s.car_status.locked));
    push("sentry_mode", b(s.car_status.sentry_mode));
    push("windows_open", b(s.car_status.windows_open));
    push("doors_open", b(s.car_status.doors_open));
    push("trunk_open", b(s.car_status.trunk_open));
    push("frunk_open", b(s.car_status.frunk_open));
    push("is_user_present", b(s.car_status.is_user_present));
    push("center_display_state", n(s.car_status.center_display_state));
    let d = &s.driving_details;
    push("power", n(d.power));
    push("speed", n(u.km_opt(d.speed)));
    push("heading", n(d.heading));
    push("elevation", n(d.elevation));
    let c = &s.climate_details;
    push("is_climate_on", b(c.is_climate_on));
    push("is_preconditioning", b(c.is_preconditioning));
    push("inside_temp", n(u.celsius_opt(c.inside_temp)));
    push("outside_temp", n(u.celsius_opt(c.outside_temp)));
    let bt = &s.battery_details;
    push("est_battery_range_km", n(u.km_opt(bt.est_battery_range)));
    push("rated_battery_range_km", n(u.km_opt(bt.rated_battery_range)));
    push("ideal_battery_range_km", n(u.km_opt(bt.ideal_battery_range)));
    push("battery_level", n(bt.battery_level));
    push("usable_battery_level", n(bt.usable_battery_level));
    let ch = &s.charging_details;
    push("plugged_in", b(ch.plugged_in));
    push("charge_port_door_open", b(ch.charge_port_door_open));
    push("charge_energy_added", n(ch.charge_energy_added));
    push("charge_limit_soc", n(ch.charge_limit_soc));
    push("charger_power", n(ch.charger_power));
    push("charger_voltage", n(ch.charger_voltage));
    push("charger_actual_current", n(ch.charger_actual_current));
    push("charger_phases", n(ch.charger_phases));
    push("charge_current_request", n(ch.charge_current_request));
    push("charge_current_request_max", n(ch.charge_current_request_max));
    push("time_to_full_charge", n(ch.time_to_full_charge));
    // An empty value clears a schedule that is no longer set.
    push("scheduled_charging_start_time", Some(ts(&ch.scheduled_charging_start_time).unwrap_or_default()));
    let t = &s.tpms_details;
    for (k, v) in [
        ("tpms_pressure_fl", t.tpms_pressure_fl),
        ("tpms_pressure_fr", t.tpms_pressure_fr),
        ("tpms_pressure_rl", t.tpms_pressure_rl),
        ("tpms_pressure_rr", t.tpms_pressure_rr),
    ] {
        // 0 = never received.
        push(k, n(v.filter(|p| *p > 0.0).map(|p| u.bar(p))));
    }
    // Location: 0/0 means TeslaMateApi never received one.
    let g = &s.car_geodata;
    let (lat, lon) = match (g.location.latitude, g.location.longitude) {
        (Some(a), Some(o)) if a != 0.0 || o != 0.0 => (Some(a), Some(o)),
        _ => (g.latitude, g.longitude),
    };
    if let (Some(lat), Some(lon)) = (lat, lon)
        && (lat != 0.0 || lon != 0.0)
    {
        push("location", Some(serde_json::json!({"latitude": lat, "longitude": lon}).to_string()));
    }
    // Active route, as TeslaMate's JSON `active_route` topic (distance in miles).
    let r = &d.active_route;
    let route = match non_empty(&r.destination) {
        Some(dest) => serde_json::json!({
            "destination": dest,
            "energy_at_arrival": r.energy_at_arrival,
            "miles_to_arrival": r.distance_to_arrival.map(|x| u.km(x) * MI_PER_KM),
            "minutes_to_arrival": r.minutes_to_arrival,
            "traffic_minutes_delay": r.traffic_minutes_delay,
        }),
        None => serde_json::json!({"error": "No active route available"}),
    };
    push("active_route", Some(route.to_string()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::LiveState;

    fn close(a: Option<f64>, b: f64) {
        let a = a.expect("value");
        assert!((a - b).abs() < 0.01, "{a} != {b}");
    }

    const IMPERIAL: Units = Units { miles: true, fahrenheit: true, psi: true };

    #[test]
    fn units_from_response() {
        let u = |l: &str, t: &str, p: &str| {
            Units::of(&ApiUnits { unit_of_length: l.into(), unit_of_temperature: t.into(), unit_of_pressure: p.into() })
        };
        assert_eq!(u("mi", "F", "psi"), IMPERIAL);
        assert_eq!(u("km", "C", "bar"), Units::default());
        // Lists without rows carry empty units.
        assert_eq!(u("", "", ""), Units::default());
        assert!((IMPERIAL.km(10.0) - 16.0934).abs() < 0.001);
        assert!((IMPERIAL.celsius(212.0) - 100.0).abs() < 1e-9);
        assert!((IMPERIAL.celsius(32.0)).abs() < 1e-9);
        assert!((IMPERIAL.bar(42.0) - 2.8958).abs() < 0.001);
        assert_eq!(Units::default().km(10.0), 10.0);
        assert_eq!(Units::default().celsius(20.0), 20.0);
    }

    #[test]
    fn timestamps_to_utc() {
        let t = utc("2026-03-01T14:05:09+01:00").unwrap();
        assert_eq!(t.to_string(), "2026-03-01 13:05:09");
        assert_eq!(utc("2026-07-01T06:00:00-07:00").unwrap().to_string(), "2026-07-01 13:00:00");
        assert_eq!(utc("2026-07-01T06:00:00Z").unwrap().to_string(), "2026-07-01 06:00:00");
        // Go zero time rendered in a TZ with LMT offset, empty, garbage.
        assert_eq!(utc("0001-01-01T00:53:28+00:53"), None);
        assert_eq!(utc(""), None);
        assert_eq!(utc("yesterday"), None);
    }

    #[test]
    fn drive_back_to_metric() {
        let mut d: ApiDrive = serde_json::from_value(serde_json::json!({
            "drive_id": 7, "start_date": "2026-11-12T09:00:00-08:00", "end_date": "2026-11-12T09:30:00-08:00",
            "start_address": "Demo Home", "end_address": "",
            "odometer_details": {"odometer_start": 1000.0, "odometer_end": 1010.0, "odometer_distance": 10.0},
            "duration_min": 30, "speed_max": 62, "power_max": 120, "power_min": -40,
            "battery_details": {"start_battery_level": 80, "end_battery_level": 76},
            "range_ideal": {"start_range": 250.0, "end_range": 240.0, "range_diff": 10.0},
            "range_rated": {"start_range": 240.0, "end_range": 230.0, "range_diff": 10.0},
            "outside_temp_avg": 68.0, "inside_temp_avg": null,
            "drive_details": [{"detail_id": 11, "date": "2026-11-12T09:00:00-08:00", "latitude": 37.77, "longitude": -122.42,
                "speed": 31, "power": 12, "odometer": 1000.0, "battery_level": 80, "elevation": 10,
                "climate_info": {"outside_temp": 50.0, "driver_temp_setting": 70.0},
                "battery_info": {"rated_battery_range": 240.0, "ideal_battery_range": null}}]
        }))
        .unwrap();
        assert!(d.finished());
        d.to_metric(IMPERIAL);
        close(d.odometer_details.odometer_distance, 16.09);
        close(d.odometer_details.odometer_start, 1609.34);
        close(d.speed_max, 99.78);
        close(d.range_rated.start_range, 386.24);
        close(d.outside_temp_avg, 20.0);
        assert_eq!(d.inside_temp_avg, None);
        assert_eq!(d.power_min, Some(-40.0));
        let p = &d.drive_details.as_ref().unwrap()[0];
        assert!(p.usable());
        close(p.speed, 49.89);
        close(p.climate_info.outside_temp, 10.0);
        close(p.climate_info.driver_temp_setting, 21.11);
        close(p.battery_info.rated_battery_range, 386.24);
        assert_eq!(p.battery_info.ideal_battery_range, None);
        assert_eq!(p.elevation, Some(10.0), "elevation stays in metres");
        assert_eq!(utc(&d.start_date).unwrap().to_string(), "2026-11-12 17:00:00");
        // An open drive is not "finished".
        let open: ApiDrive = serde_json::from_value(serde_json::json!({"drive_id": 8, "start_date": "2026-11-12T09:00:00Z"})).unwrap();
        assert!(!open.finished());
    }

    #[test]
    fn charge_back_to_metric() {
        let mut c: ApiCharge = serde_json::from_value(serde_json::json!({
            "charge_id": 3, "start_date": "2026-11-12T09:00:00Z", "end_date": "2026-11-12T10:00:00Z",
            "address": "Demo Supercharger", "charge_energy_added": 30.5, "charge_energy_used": 32.0, "cost": 0,
            "duration_min": 60, "battery_details": {"start_battery_level": 20, "end_battery_level": 80},
            "range_ideal": {"start_range": 50.0, "end_range": 200.0}, "range_rated": {"start_range": 45.0, "end_range": 190.0},
            "outside_temp_avg": 41.0, "odometer": 1000.0, "latitude": 37.78, "longitude": -122.40,
            "charge_details": [{"detail_id": 99, "date": "2026-11-12T09:01:00Z", "battery_level": 21, "charge_energy_added": 0.5,
                "charger_details": {"charger_power": 150, "charger_phases": 0, "charger_voltage": 400},
                "battery_info": {"ideal_battery_range": 52.0, "rated_battery_range": 47.0},
                "fast_charger_info": {"fast_charger_present": true, "fast_charger_brand": "Tesla", "fast_charger_type": "Supercharger"},
                "outside_temp": 41.0}]
        }))
        .unwrap();
        c.to_metric(IMPERIAL);
        assert_eq!(c.cost_or_null(), None, "0 = not set");
        close(c.range_rated.end_range, 305.78);
        close(c.outside_temp_avg, 5.0);
        close(c.odometer, 1609.34);
        assert_eq!(c.charge_energy_added, Some(30.5), "energy is never converted");
        let p = &c.charge_details.as_ref().unwrap()[0];
        close(p.battery_info.ideal_battery_range, 83.69);
        assert_eq!(p.phases(), None, "0 phases violates TeslaMate's check constraint");
        c.cost = Some(12.34);
        assert_eq!(c.cost_or_null(), Some(12.34));
    }

    #[test]
    fn null_lists_are_empty() {
        let d: DrivesData = serde_json::from_value(serde_json::json!({"car": {"car_id": 1, "car_name": ""}, "drives": null, "units": {"unit_of_length": "", "unit_of_temperature": ""}})).unwrap();
        assert!(d.drives.unwrap_or_default().is_empty());
        let c: CarsData = serde_json::from_value(serde_json::json!({"cars": null})).unwrap();
        assert!(c.cars.is_none());
    }

    #[test]
    fn elevation_gain() {
        assert_eq!(ascent_descent([Some(10.0), Some(15.0), None, Some(12.0), Some(20.0)]), (Some(13.0), Some(3.0)));
        assert_eq!(ascent_descent([Some(10.0)]), (None, None));
    }

    #[test]
    fn states() {
        assert_eq!(states_status("driving"), Some("online"));
        assert_eq!(states_status("charging"), Some("online"));
        assert_eq!(states_status("suspended"), Some("online"));
        assert_eq!(states_status("asleep"), Some("asleep"));
        assert_eq!(states_status("offline"), Some("offline"));
        assert_eq!(states_status(""), None);
    }

    #[test]
    fn status_to_live_state() {
        let s: ApiStatus = serde_json::from_value(serde_json::json!({
            "display_name": "Demo", "state": "driving", "state_since": "2026-11-12T09:00:00-08:00",
            "odometer": 1000.0,
            "car_status": {"locked": true, "sentry_mode": false},
            "car_geodata": {"geofence": "", "location": {"latitude": 37.7749, "longitude": -122.4194}},
            "car_versions": {"version": "2026.20.3", "update_available": false, "update_version": ""},
            "driving_details": {"active_route": {"destination": "Ferry Building", "distance_to_arrival": 10.0,
                "minutes_to_arrival": 22.5, "energy_at_arrival": 71, "traffic_minutes_delay": 3}, "shift_state": "D", "power": 20, "speed": 50},
            "climate_details": {"inside_temp": 68.0, "outside_temp": 50.0},
            "battery_details": {"rated_battery_range": 200.0, "battery_level": 64},
            "charging_details": {"plugged_in": false, "charging_state": "", "scheduled_charging_start_time": "0001-01-01T00:53:28+00:53"},
            "tpms_details": {"tpms_pressure_fl": 42.0, "tpms_pressure_fr": 0}
        }))
        .unwrap();
        let mut st = LiveState::new(1);
        for (k, v) in status_topics(&s, IMPERIAL) {
            st.apply(k, &v);
        }
        assert_eq!(st.display_name.as_deref(), Some("Demo"));
        assert_eq!(st.state.as_deref(), Some("driving"));
        assert_eq!(st.since.unwrap().0.to_rfc3339(), "2026-11-12T17:00:00+00:00");
        close(st.odometer, 1609.34);
        close(st.speed, 80.47);
        close(st.inside_temp, 20.0);
        close(st.rated_battery_range_km, 321.87);
        close(st.tpms_pressure_fl, 2.9);
        assert_eq!(st.tpms_pressure_fr, None, "0 = never received");
        assert_eq!(st.latitude, Some(37.7749));
        assert_eq!(st.geofence, None);
        assert_eq!(st.locked, Some(true));
        assert_eq!(st.scheduled_charging_start_time, None);
        assert_eq!(st.active_route_destination.as_deref(), Some("Ferry Building"));
        close(st.active_route_km_to_arrival, 16.09);
        assert_eq!(st.update_version, None);
        // A metric response: same values in, same values out; no route clears it.
        let mut s2 = s.clone();
        s2.driving_details.active_route.destination.clear();
        let mut st2 = st.clone();
        for (k, v) in status_topics(&s2, Units::default()) {
            st2.apply(k, &v);
        }
        assert_eq!(st2.odometer, Some(1000.0));
        assert_eq!(st2.active_route_destination, None);
    }
}
