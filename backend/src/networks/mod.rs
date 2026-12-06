//! Charging networks: which network (Tesla Supercharger, EVgo, …) a session charged on, per-network
//! statistics and charging curves. See "Charging networks" in docs/API.md.
//!
//! Classification of one session, first match wins:
//!   1. a matched Tesla bill                                  → `tesla`, source `tesla_bill`
//!   2. DC and TeslaMate says Tesla (brand or charger type)   → `tesla`, source `teslamate`
//!   3. a DCFC Tracker suggestion with a network              → known key, else a slug, source `dcfc`
//!   4. a known pattern in the geofence name, else the DCFC station name (never the street address;
//!      `tesla`/`supercharger` only for DC sessions)          → known key, source `name`
//!   5. by kind: `other_dc`, `home` (AC, geofence name has the word "home"), `other_ac`, source `kind`

mod stats;
pub mod store;

pub use stats::{
    ChargingNetworks, NetworkBucket, NetworkBucketEntry, NetworkCurve, NetworkCurveSession, NetworkStats, NetworkTotals, StationStats,
    TrendPoint, TypicalPoint, build_curve, compute_networks, median, soc_bin, station_name,
};

use serde::Serialize;

use crate::db::charges::ChargeSummary;

/// Where a session's network came from.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NetworkSource {
    TeslaBill,
    Teslamate,
    Dcfc,
    Name,
    Kind,
}

/// `NetworkRef` in docs/API.md.
#[derive(Serialize, Clone, Debug, PartialEq, Eq, utoipa::ToSchema)]
pub struct NetworkRef {
    /// A known key or a slug: `^[a-z0-9_]{1,40}$`.
    pub key: String,
    pub name: String,
    pub source: NetworkSource,
}

/// One known network: key, display name and lowercase substring patterns.
pub struct Known {
    pub key: &'static str,
    pub name: &'static str,
    pub patterns: &'static [&'static str],
}

pub const TESLA: &str = "tesla";
pub const OTHER_DC: &str = "other_dc";
pub const HOME: &str = "home";
pub const OTHER_AC: &str = "other_ac";

/// Matched in this order (operators before the host sites such as Walmart, Pilot or Circle K).
pub const KNOWN: &[Known] = &[
    Known { key: TESLA, name: "Tesla Supercharger", patterns: &["tesla", "supercharger"] },
    Known { key: "evgo", name: "EVgo", patterns: &["evgo"] },
    Known { key: "electrify_america", name: "Electrify America", patterns: &["electrify america"] },
    Known { key: "rivian", name: "Rivian Adventure Network", patterns: &["rivian"] },
    Known { key: "chargepoint", name: "ChargePoint", patterns: &["chargepoint"] },
    Known { key: "blink", name: "Blink", patterns: &["blink"] },
    Known { key: "ionna", name: "IONNA", patterns: &["ionna"] },
    Known { key: "mercedes", name: "Mercedes-Benz HPC", patterns: &["mercedes"] },
    Known { key: "bp_pulse", name: "bp pulse", patterns: &["bp pulse", "bppulse"] },
    Known { key: "shell_recharge", name: "Shell Recharge", patterns: &["shell recharge"] },
    Known { key: "evcs", name: "EVCS", patterns: &["evcs"] },
    Known { key: "francis", name: "Francis Energy", patterns: &["francis energy"] },
    Known { key: "walmart", name: "Walmart", patterns: &["walmart"] },
    Known { key: "pilot_flying_j", name: "Pilot Flying J", patterns: &["flying j", "pilot"] },
    Known { key: "circle_k", name: "Circle K", patterns: &["circle k"] },
];

/// Kind-derived networks (rule 5); never matched by pattern.
pub const KIND_NETWORKS: &[(&str, &str)] = &[(OTHER_DC, "Other DC fast charging"), (HOME, "Home"), (OTHER_AC, "Other AC (Level 2)")];

/// Display name of a known key (pattern or kind network).
pub fn known_name(key: &str) -> Option<&'static str> {
    KNOWN.iter().find(|k| k.key == key).map(|k| k.name).or_else(|| KIND_NETWORKS.iter().find(|(k, _)| *k == key).map(|(_, n)| *n))
}

/// `^[a-z0-9_]{1,40}$`
pub fn valid_key(s: &str) -> bool {
    (1..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Lowercase ASCII letters and digits; every run of anything else becomes one `_`; no leading or
/// trailing `_`; at most 40 characters. `None` when nothing is left.
pub fn slug(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len().min(40));
    let mut gap = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    out.truncate(40);
    let out = out.trim_end_matches('_').to_string();
    (!out.is_empty()).then_some(out)
}

/// The first known network whose pattern occurs in `text` (case-insensitive). `dc` gates the
/// Tesla patterns: an AC charger at a "Tesla" place is a destination charger, not a Supercharger.
pub fn match_known(text: &str, dc: bool) -> Option<&'static Known> {
    let t = text.to_lowercase();
    KNOWN.iter().filter(|k| dc || k.key != TESLA).find(|k| k.patterns.iter().any(|p| t.contains(p)))
}

/// Whether `text` contains the word "home" (case-insensitive; "Mom's Home" yes, "Homestead" no).
pub fn has_word_home(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("home"))
}

fn known_ref(k: &Known, source: NetworkSource) -> NetworkRef {
    NetworkRef { key: k.key.to_string(), name: k.name.to_string(), source }
}

fn kind_ref(key: &str) -> NetworkRef {
    NetworkRef { key: key.to_string(), name: known_name(key).unwrap_or(key).to_string(), source: NetworkSource::Kind }
}

/// The network of one session (rules above); `None` only when `kind` is null and nothing identifies it.
pub fn classify(c: &ChargeSummary) -> Option<NetworkRef> {
    let dc = c.kind == Some("dc");
    // 1. Tesla billed it.
    if c.tesla_bill.is_some() {
        return Some(NetworkRef { key: TESLA.into(), name: known_name(TESLA)?.into(), source: NetworkSource::TeslaBill });
    }
    // 2. TeslaMate saw a Tesla fast charger.
    let tesla_brand = c.fast_charger_brand.as_deref().is_some_and(|b| b.trim().eq_ignore_ascii_case("tesla"));
    let tesla_type = c.fast_charger_type.as_deref().is_some_and(|t| t.trim().to_ascii_lowercase().starts_with("tesla"));
    if dc && (tesla_brand || tesla_type) {
        return Some(NetworkRef { key: TESLA.into(), name: known_name(TESLA)?.into(), source: NetworkSource::Teslamate });
    }
    // 3. The DCFC Tracker station's network.
    if let Some(net) = c.price_suggestion.as_ref().and_then(|s| s.network.as_deref()).map(str::trim).filter(|n| !n.is_empty()) {
        if let Some(k) = match_known(net, true) {
            return Some(known_ref(k, NetworkSource::Dcfc));
        }
        if let Some(key) = slug(net) {
            let name = known_name(&key).map(str::to_string).unwrap_or_else(|| net.chars().take(80).collect());
            return Some(NetworkRef { key, name, source: NetworkSource::Dcfc });
        }
    }
    // 4. A known name in the geofence name, else the DCFC station name, else TeslaMate's charger brand (never the address).
    let names = [
        c.place.geofence_name.as_deref(),
        c.price_suggestion.as_ref().map(|s| s.station_name.as_str()),
        c.fast_charger_brand.as_deref().filter(|_| dc),
    ];
    if let Some(k) = names.into_iter().flatten().find_map(|n| match_known(n, dc)) {
        return Some(known_ref(k, NetworkSource::Name));
    }
    // 5. By kind.
    match c.kind {
        Some("dc") => Some(kind_ref(OTHER_DC)),
        Some("ac") if c.place.geofence_name.as_deref().is_some_and(has_word_home) => Some(kind_ref(HOME)),
        Some("ac") => Some(kind_ref(OTHER_AC)),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        db::Place,
        dcfc::store::{Status, SuggestionBrief},
        fleet::store::BillBrief,
        time::Ts,
    };

    pub fn charge(id: i64, kind: Option<&'static str>) -> ChargeSummary {
        ChargeSummary {
            id,
            car_id: 1,
            start_date: Ts("2026-11-01T10:00:00Z".parse().unwrap()),
            end_date: None,
            duration_min: None,
            place: Place { address: None, geofence_id: None, geofence_name: None, latitude: None, longitude: None },
            kind,
            fast_charger_brand: None,
            energy_added_kwh: None,
            energy_used_kwh: None,
            charger_efficiency: None,
            start_battery_level: None,
            end_battery_level: None,
            start_range_km: None,
            end_range_km: None,
            power_max_kw: None,
            outside_temp_avg: None,
            cost: None,
            cost_per_kwh: None,
            cost_source: None,
            price_suggestion: None,
            tesla_bill: None,
            fast_charger_type: None,
            network: None,
        }
    }

    pub fn suggestion(station: &str, network: Option<&str>) -> SuggestionBrief {
        SuggestionBrief {
            cost: 10.0,
            rate: 0.5,
            unit: "kWh".into(),
            station_name: station.into(),
            network: network.map(str::to_string),
            status: Status::Pending,
            converted: None,
        }
    }

    pub fn bill() -> Box<BillBrief> {
        Box::new(BillBrief {
            session_id: "s1".into(),
            site_name: Some("Demo Site".into()),
            total: Some(12.0),
            currency: Some("USD".into()),
            energy_kwh: Some(30.0),
            fx: None,
            applied_cost: None,
            status: "matched".into(),
        })
    }

    fn with_geofence(mut c: ChargeSummary, name: &str) -> ChargeSummary {
        c.place.geofence_id = Some(1);
        c.place.geofence_name = Some(name.into());
        c
    }

    fn key(c: &ChargeSummary) -> Option<(String, NetworkSource)> {
        classify(c).map(|n| (n.key, n.source))
    }

    fn k(s: &str, src: NetworkSource) -> Option<(String, NetworkSource)> {
        Some((s.to_string(), src))
    }

    #[test]
    fn rule1_tesla_bill_wins_over_everything() {
        let mut c = charge(1, None);
        c.tesla_bill = Some(bill());
        c.price_suggestion = Some(suggestion("EVgo Demo", Some("EVgo")));
        let n = classify(&c).unwrap();
        assert_eq!((n.key.as_str(), n.name.as_str(), n.source), ("tesla", "Tesla Supercharger", NetworkSource::TeslaBill));
    }

    #[test]
    fn rule2_teslamate_brand_or_type_only_for_dc() {
        let mut c = charge(1, Some("dc"));
        c.fast_charger_brand = Some("TESLA".into());
        assert_eq!(key(&c), k("tesla", NetworkSource::Teslamate));
        let mut c = charge(1, Some("dc"));
        c.fast_charger_type = Some("Tesla".into());
        assert_eq!(key(&c), k("tesla", NetworkSource::Teslamate));
        let mut c = charge(1, Some("dc"));
        c.fast_charger_type = Some("Combo".into());
        assert_eq!(key(&c), k("other_dc", NetworkSource::Kind));
        // AC with a Tesla brand (wall connector / destination) is not a Supercharger.
        let mut c = charge(1, Some("ac"));
        c.fast_charger_brand = Some("Tesla".into());
        c.fast_charger_type = Some("Tesla".into());
        assert_eq!(key(&c), k("other_ac", NetworkSource::Kind));
        // Rule 2 beats a DCFC suggestion.
        let mut c = charge(1, Some("dc"));
        c.fast_charger_brand = Some("Tesla".into());
        c.price_suggestion = Some(suggestion("EVgo Demo", Some("EVgo")));
        assert_eq!(key(&c), k("tesla", NetworkSource::Teslamate));
    }

    #[test]
    fn rule3_dcfc_network_known_or_slug() {
        let mut c = charge(1, Some("dc"));
        c.price_suggestion = Some(suggestion("Demo Station", Some("Electrify America")));
        assert_eq!(key(&c), k("electrify_america", NetworkSource::Dcfc));
        c.price_suggestion = Some(suggestion("Demo Station", Some("EVgo Fast")));
        assert_eq!(key(&c), k("evgo", NetworkSource::Dcfc));
        c.price_suggestion = Some(suggestion("Demo Station", Some("Zap & Go Charging!")));
        let n = classify(&c).unwrap();
        assert_eq!((n.key.as_str(), n.name.as_str(), n.source), ("zap_go_charging", "Zap & Go Charging!", NetworkSource::Dcfc));
        // Any status counts; kind null still classified.
        let mut c = charge(1, None);
        let mut s = suggestion("Demo", Some("Blink"));
        s.status = Status::Rejected;
        c.price_suggestion = Some(s);
        assert_eq!(key(&c), k("blink", NetworkSource::Dcfc));
        // No network (or nothing sluggable): falls through to the station name.
        let mut c = charge(1, Some("dc"));
        c.price_suggestion = Some(suggestion("Walmart Demo DCFC", None));
        assert_eq!(key(&c), k("walmart", NetworkSource::Name));
        c.price_suggestion = Some(suggestion("Walmart Demo DCFC", Some(" — ")));
        assert_eq!(key(&c), k("walmart", NetworkSource::Name));
    }

    #[test]
    fn rule4_names_never_address() {
        // Geofence name.
        let c = with_geofence(charge(1, Some("dc")), "Supercharger Demo Town");
        assert_eq!(key(&c), k("tesla", NetworkSource::Name));
        let c = with_geofence(charge(1, Some("dc")), "electrify america - demo mall");
        assert_eq!(key(&c), k("electrify_america", NetworkSource::Name));
        // Geofence name beats the station name.
        let mut c = with_geofence(charge(1, Some("dc")), "ChargePoint Demo Lot");
        c.price_suggestion = Some(suggestion("EVgo Demo", None));
        assert_eq!(key(&c), k("chargepoint", NetworkSource::Name));
        // Geofence without a pattern → station name.
        let mut c = with_geofence(charge(1, Some("dc")), "Demo Mall");
        c.price_suggestion = Some(suggestion("IONNA Rechargery Demo", None));
        assert_eq!(key(&c), k("ionna", NetworkSource::Name));
        // The street address is never used ("Tesla Rd", "Walmart Way").
        let mut c = charge(1, Some("dc"));
        c.place.address = Some("1 Tesla Rd, Demo City".into());
        assert_eq!(key(&c), k("other_dc", NetworkSource::Kind));
        let mut c = charge(1, Some("ac"));
        c.place.address = Some("2 Walmart Way, Demo City".into());
        assert_eq!(key(&c), k("other_ac", NetworkSource::Kind));
        // "Tesla"/"supercharger" in an AC session's geofence is not a Supercharger.
        let c = with_geofence(charge(1, Some("ac")), "Tesla Destination Demo Hotel");
        assert_eq!(key(&c), k("other_ac", NetworkSource::Kind));
        // ... but other patterns apply to AC (Level 2 networks).
        let c = with_geofence(charge(1, Some("ac")), "Blink Demo Garage");
        assert_eq!(key(&c), k("blink", NetworkSource::Name));
        // Operator before host site.
        let c = with_geofence(charge(1, Some("dc")), "Electrify America @ Walmart");
        assert_eq!(key(&c), k("electrify_america", NetworkSource::Name));
        let c = with_geofence(charge(1, Some("dc")), "Pilot Travel Center");
        assert_eq!(key(&c), k("pilot_flying_j", NetworkSource::Name));
        let c = with_geofence(charge(1, Some("dc")), "BPpulse Demo");
        assert_eq!(key(&c), k("bp_pulse", NetworkSource::Name));
        // TeslaMate's charger brand, last and DC only.
        let mut c = charge(1, Some("dc"));
        c.fast_charger_brand = Some("Electrify America".into());
        assert_eq!(key(&c), k("electrify_america", NetworkSource::Name));
        let mut c = with_geofence(charge(1, Some("dc")), "EVgo Demo Lot");
        c.fast_charger_brand = Some("Electrify America".into());
        assert_eq!(key(&c), k("evgo", NetworkSource::Name));
        let mut c = charge(1, Some("dc"));
        c.fast_charger_brand = Some("<invalid>".into());
        assert_eq!(key(&c), k("other_dc", NetworkSource::Kind));
    }

    #[test]
    fn rule5_kind_and_home_word() {
        assert_eq!(key(&with_geofence(charge(1, Some("ac")), "Home")), k("home", NetworkSource::Kind));
        assert_eq!(key(&with_geofence(charge(1, Some("ac")), "Mom's Home")), k("home", NetworkSource::Kind));
        assert_eq!(key(&with_geofence(charge(1, Some("ac")), "HOME (garage)")), k("home", NetworkSource::Kind));
        assert_eq!(key(&with_geofence(charge(1, Some("ac")), "Homestead Demo")), k("other_ac", NetworkSource::Kind));
        assert_eq!(key(&with_geofence(charge(1, Some("ac")), "Work")), k("other_ac", NetworkSource::Kind));
        // Home only for AC.
        assert_eq!(key(&with_geofence(charge(1, Some("dc")), "Home")), k("other_dc", NetworkSource::Kind));
        // The address never makes "home".
        let mut c = charge(1, Some("ac"));
        c.place.address = Some("1 Home St, Demo City".into());
        assert_eq!(key(&c), k("other_ac", NetworkSource::Kind));
        assert_eq!(classify(&charge(1, Some("ac"))).unwrap().name, "Other AC (Level 2)");
        assert_eq!(classify(&charge(1, Some("dc"))).unwrap().name, "Other DC fast charging");
        assert_eq!(classify(&charge(1, None)), None);
        // kind null with a pattern in the geofence (non-Tesla) still identifies it.
        assert_eq!(key(&with_geofence(charge(1, None), "EVgo Demo")), k("evgo", NetworkSource::Name));
        assert_eq!(key(&with_geofence(charge(1, None), "Supercharger Demo")), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("EVgo").as_deref(), Some("evgo"));
        assert_eq!(slug("  Zap & Go -- Charging  ").as_deref(), Some("zap_go_charging"));
        assert_eq!(slug("Électricité Demo").as_deref(), Some("lectricit_demo"));
        assert_eq!(slug("—"), None);
        assert_eq!(slug(""), None);
        let long = slug(&"abc def ".repeat(20)).unwrap();
        assert!(long.len() <= 40 && valid_key(&long) && !long.ends_with('_'), "{long}");
        assert!(valid_key("other_dc") && valid_key("a") && !valid_key("") && !valid_key("A") && !valid_key("a-b"));
        assert!(!valid_key(&"a".repeat(41)));
        for k in KNOWN {
            assert!(valid_key(k.key), "{}", k.key);
        }
    }

    #[test]
    fn known_names() {
        assert_eq!(known_name("tesla"), Some("Tesla Supercharger"));
        assert_eq!(known_name("home"), Some("Home"));
        assert_eq!(known_name("nope"), None);
    }
}
