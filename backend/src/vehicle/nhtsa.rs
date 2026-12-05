//! Opt-in NHTSA clients (owner-approved public data):
//! - vPIC `DecodeVinValues` (sends the VIN; `Purpose::NhtsaVpic`),
//! - recalls by make/model/year (sends no VIN; `Purpose::NhtsaRecalls`).
//!
//! Only [`egress::external`] clients are used, so a lookup is blocked unless its toggle is on
//! ([`super::settings::VehicleSettings::sync_egress`]). The VIN is part of the vPIC URL path, so no
//! URL, request or transport error text is ever logged or returned (errors are short fixed
//! strings), and the response's echo of the VIN is never stored.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};


use crate::egress::{self, EgressError, Purpose};

pub const VPIC_BASE_URL: &str = "https://vpic.nhtsa.dot.gov/api";
pub const RECALLS_BASE_URL: &str = "https://api.nhtsa.gov";
/// Recall lists are refreshed after this long.
pub const RECALLS_TTL_HOURS: i64 = 24;
const MAX_BODY: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NhtsaError {
    /// The toggle is off (the egress guard refused).
    Blocked,
    Network(&'static str),
    Upstream(String),
}

impl std::fmt::Display for NhtsaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NhtsaError::Blocked => f.write_str("blocked by the egress policy (enable it in Settings)"),
            NhtsaError::Network(m) => write!(f, "could not reach NHTSA: {m}"),
            NhtsaError::Upstream(m) => write!(f, "NHTSA error: {m}"),
        }
    }
}

fn from_egress(e: EgressError) -> NhtsaError {
    match e {
        EgressError::Blocked { .. } => NhtsaError::Blocked,
        EgressError::Http(e) => from_reqwest(&e),
        EgressError::TooLarge(_) => NhtsaError::Upstream("response too large".into()),
        _ => NhtsaError::Upstream("unexpected response".into()),
    }
}

/// A short reason without the URL (which may contain the VIN).
fn from_reqwest(e: &reqwest::Error) -> NhtsaError {
    if egress::is_blocked(e) {
        NhtsaError::Blocked
    } else if e.is_timeout() {
        NhtsaError::Network("timeout")
    } else if e.is_connect() {
        NhtsaError::Network("connection failed")
    } else {
        NhtsaError::Network("request failed")
    }
}

/// The fields Aperture keeps from a vPIC decode (never the VIN).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
pub struct VpicData {
    pub make: Option<String>,
    pub model: Option<String>,
    pub model_year: Option<i32>,
    pub series: Option<String>,
    pub trim: Option<String>,
    pub body_class: Option<String>,
    pub drive_type: Option<String>,
    pub plant_city: Option<String>,
    pub plant_country: Option<String>,
    pub electrification_level: Option<String>,
    pub battery_type: Option<String>,
    pub battery_kwh: Option<f64>,
    pub error_code: Option<String>,
}

fn s(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty() && *v != "Not Applicable").map(String::from)
}

/// Parses a `DecodeVinValues` body (`{"Results":[{...}]}`).
pub fn parse_vpic(v: &Value) -> Option<VpicData> {
    let o = v.get("Results")?.as_array()?.first()?.as_object()?;
    Some(VpicData {
        make: s(o, "Make"),
        model: s(o, "Model"),
        model_year: s(o, "ModelYear").and_then(|y| y.parse().ok()),
        series: s(o, "Series"),
        trim: s(o, "Trim"),
        body_class: s(o, "BodyClass"),
        drive_type: s(o, "DriveType"),
        plant_city: s(o, "PlantCity"),
        plant_country: s(o, "PlantCountry"),
        electrification_level: s(o, "ElectrificationLevel"),
        battery_type: s(o, "BatteryType"),
        battery_kwh: s(o, "BatteryKWh").and_then(|k| k.parse().ok()),
        error_code: s(o, "ErrorCode"),
    })
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct Recall {
    pub campaign: String,
    pub report_date: Option<String>,
    pub component: Option<String>,
    pub summary: Option<String>,
    pub consequence: Option<String>,
    pub remedy: Option<String>,
    pub park_it: bool,
    pub park_outside: bool,
    pub ota: Option<bool>,
}

/// NHTSA dates come as `DD/MM/YYYY` (sometimes ISO); → `YYYY-MM-DD`.
fn parse_date(raw: &str) -> Option<String> {
    let t = raw.trim();
    let d = NaiveDate::parse_from_str(t, "%d/%m/%Y")
        .or_else(|_| NaiveDate::parse_from_str(t.get(..10).unwrap_or(t), "%Y-%m-%d"))
        .ok()?;
    Some(d.format("%Y-%m-%d").to_string())
}

/// Parses a `recallsByVehicle` body (`{"Count":n,"results":[...]}`), newest first.
pub fn parse_recalls(v: &Value) -> Vec<Recall> {
    let Some(arr) = v.get("results").or_else(|| v.get("Results")).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<Recall> = arr
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|o| {
            Some(Recall {
                campaign: s(o, "NHTSACampaignNumber")?,
                report_date: s(o, "ReportReceivedDate").and_then(|d| parse_date(&d)),
                component: s(o, "Component"),
                summary: s(o, "Summary"),
                consequence: s(o, "Consequence"),
                remedy: s(o, "Remedy"),
                park_it: o.get("parkIt").and_then(Value::as_bool).unwrap_or(false),
                park_outside: o.get("parkOutSide").and_then(Value::as_bool).unwrap_or(false),
                ota: o.get("overTheAirUpdate").and_then(Value::as_bool),
            })
        })
        .collect();
    out.sort_by(|a, b| b.report_date.cmp(&a.report_date).then_with(|| b.campaign.cmp(&a.campaign)));
    out.dedup_by(|a, b| a.campaign == b.campaign);
    out
}

/// NHTSA's model name for a VIN model code.
pub fn recall_model(model_code: &str) -> Option<&'static str> {
    Some(match model_code {
        "S" => "Model S",
        "3" => "Model 3",
        "X" => "Model X",
        "Y" => "Model Y",
        "C" => "Cybertruck",
        _ => return None,
    })
}

/// The two NHTSA endpoints (base URLs are fixed in production; tests point them at a loopback mock).
#[derive(Debug, Clone)]
pub struct Nhtsa {
    vpic_base: String,
    recalls_base: String,
}

impl Default for Nhtsa {
    fn default() -> Self {
        Self::new(VPIC_BASE_URL, RECALLS_BASE_URL)
    }
}

impl Nhtsa {
    pub fn new(vpic_base: &str, recalls_base: &str) -> Self {
        Self { vpic_base: vpic_base.trim_end_matches('/').into(), recalls_base: recalls_base.trim_end_matches('/').into() }
    }

    async fn get_json(&self, purpose: Purpose, url: &str, query: &[(&str, &str)]) -> Result<Value, NhtsaError> {
        let client = egress::external(purpose).map_err(from_egress)?;
        let resp = client
            .get(url)
            .map_err(from_egress)?
            .query(query)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| from_reqwest(&e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NhtsaError::Upstream(format!("HTTP {}", status.as_u16())));
        }
        egress::read_json(resp, MAX_BODY).await.map_err(from_egress)
    }

    /// vPIC decode. Sends the VIN (only valid-format VINs; the caller checks the toggle via the guard).
    pub async fn decode_vin(&self, vin: &str) -> Result<VpicData, NhtsaError> {
        if !super::vin::valid_format(vin) {
            return Err(NhtsaError::Upstream("invalid VIN".into()));
        }
        let url = format!("{}/vehicles/DecodeVinValues/{vin}", self.vpic_base);
        let v = self.get_json(Purpose::NhtsaVpic, &url, &[("format", "json")]).await?;
        parse_vpic(&v).ok_or_else(|| NhtsaError::Upstream("unexpected response".into()))
    }

    /// Recalls for `TESLA` + model + year (no VIN).
    pub async fn recalls(&self, model: &str, year: i32) -> Result<Vec<Recall>, NhtsaError> {
        let url = format!("{}/recalls/recallsByVehicle", self.recalls_base);
        let y = year.to_string();
        let v = self.get_json(Purpose::NhtsaRecalls, &url, &[("make", "TESLA"), ("model", model), ("modelYear", &y)]).await?;
        if v.get("results").or_else(|| v.get("Results")).is_none() {
            return Err(NhtsaError::Upstream("unexpected response".into()));
        }
        Ok(parse_recalls(&v))
    }
}

// ------------------------------------------------------------------ cache

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    // Keyed by sha256(VIN); the VIN itself is not stored here.
    "CREATE TABLE IF NOT EXISTS aperture.vehicle_vin_decodes (
        vin_sha256 text PRIMARY KEY,
        data jsonb NOT NULL,
        fetched_at timestamptz NOT NULL)",
    "CREATE TABLE IF NOT EXISTS aperture.vehicle_recalls (
        model text NOT NULL,
        model_year int NOT NULL,
        items jsonb NOT NULL,
        fetched_at timestamptz NOT NULL,
        PRIMARY KEY (model, model_year))",
];

pub async fn ensure_schema(pool: &crate::appdb::AppDb) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(pool.pg(), DDL).await?;
    Ok(())
}

pub fn vin_key(vin: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(super::vin::normalize(vin).as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn cached_decode(pool: &crate::appdb::AppDb, vin: &str) -> Result<Option<(VpicData, DateTime<Utc>)>, sqlx::Error> {
    let row: Option<(Value, DateTime<Utc>)> =
        sqlx::query_as("SELECT data, fetched_at FROM aperture.vehicle_vin_decodes WHERE vin_sha256 = $1")
            .bind(vin_key(vin))
            .fetch_optional(pool.pg())
            .await?;
    Ok(row.and_then(|(v, at)| serde_json::from_value(v).ok().map(|d| (d, at))))
}

pub async fn store_decode(pool: &crate::appdb::AppDb, vin: &str, d: &VpicData) -> Result<DateTime<Utc>, sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO aperture.vehicle_vin_decodes (vin_sha256, data, fetched_at) VALUES ($1, $2, $3) \
         ON CONFLICT (vin_sha256) DO UPDATE SET data = EXCLUDED.data, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(vin_key(vin))
    .bind(serde_json::to_value(d).unwrap_or(Value::Null))
    .bind(now)
    .execute(pool.pg())
    .await?;
    Ok(now)
}

pub async fn cached_recalls(pool: &crate::appdb::AppDb, model: &str, year: i32) -> Result<Option<(Vec<Recall>, DateTime<Utc>)>, sqlx::Error> {
    let row: Option<(Value, DateTime<Utc>)> =
        sqlx::query_as("SELECT items, fetched_at FROM aperture.vehicle_recalls WHERE model = $1 AND model_year = $2")
            .bind(model)
            .bind(year)
            .fetch_optional(pool.pg())
            .await?;
    Ok(row.and_then(|(v, at)| serde_json::from_value(v).ok().map(|d| (d, at))))
}

pub async fn store_recalls(pool: &crate::appdb::AppDb, model: &str, year: i32, items: &[Recall]) -> Result<DateTime<Utc>, sqlx::Error> {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO aperture.vehicle_recalls (model, model_year, items, fetched_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (model, model_year) DO UPDATE SET items = EXCLUDED.items, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(model)
    .bind(year)
    .bind(serde_json::to_value(items).unwrap_or(Value::Null))
    .bind(now)
    .execute(pool.pg())
    .await?;
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_vpic_without_keeping_the_vin() {
        let body = json!({"Count": 1, "SearchCriteria": "VIN:5YJ3E1EB1MF000000", "Results": [{
            "VIN": "5YJ3E1EB1MF000000", "Make": "TESLA", "Model": "Model 3", "ModelYear": "2021", "Series": "",
            "Trim": "Long Range AWD", "BodyClass": "Sedan/Saloon", "DriveType": "AWD/All-Wheel Drive",
            "PlantCity": "FREMONT", "PlantCountry": "UNITED STATES (USA)", "ElectrificationLevel": "BEV (Battery Electric Vehicle)",
            "BatteryType": "Lithium-Ion/Li-Ion", "BatteryKWh": "", "ErrorCode": "0", "BatteryCells": "Not Applicable"
        }]});
        let d = parse_vpic(&body).unwrap();
        assert_eq!(d.model_year, Some(2021));
        assert_eq!(d.series, None);
        assert_eq!(d.battery_kwh, None);
        assert_eq!(d.plant_city.as_deref(), Some("FREMONT"));
        assert!(!serde_json::to_string(&d).unwrap().contains("000000"), "the VIN is not kept");
        assert!(parse_vpic(&json!({"Results": []})).is_none());
    }

    #[test]
    fn parses_recalls_newest_first() {
        let body = json!({"Count": 3, "Message": "Results returned successfully", "results": [
            {"NHTSACampaignNumber": "23V000000", "ReportReceivedDate": "05/01/2023", "Component": "SEAT BELTS",
             "Summary": "Demo summary A", "Consequence": "c", "Remedy": "r", "parkIt": false, "parkOutSide": false, "overTheAirUpdate": true},
            {"NHTSACampaignNumber": "24V000001", "ReportReceivedDate": "18/12/2024", "Component": "STEERING",
             "Summary": "Demo summary B", "parkIt": true, "parkOutSide": false},
            {"NHTSACampaignNumber": "24V000001", "ReportReceivedDate": "18/12/2024"},
            {"ReportReceivedDate": "01/01/2020"}
        ]});
        let r = parse_recalls(&body);
        assert_eq!(r.len(), 2, "deduplicated, rows without a campaign dropped");
        assert_eq!(r[0].campaign, "24V000001");
        assert_eq!(r[0].report_date.as_deref(), Some("2024-12-18"));
        assert!(r[0].park_it);
        assert_eq!(r[0].ota, None);
        assert_eq!(r[1].report_date.as_deref(), Some("2023-01-05"));
        assert_eq!(r[1].ota, Some(true));
        assert_eq!(parse_date("2024-02-03T00:00:00"), Some("2024-02-03".into()));
        assert!(parse_recalls(&json!({})).is_empty());
    }

    #[test]
    fn errors_never_carry_urls() {
        assert!(!NhtsaError::Network("timeout").to_string().contains("http"));
        assert_eq!(vin_key("5yj3e1eb1mf000000"), vin_key("5YJ3E1EB1MF000000"));
        assert_eq!(vin_key("x").len(), 64);
        assert_eq!(recall_model("C"), Some("Cybertruck"));
    }
}
