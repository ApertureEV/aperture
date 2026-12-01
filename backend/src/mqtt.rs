//! Live state from TeslaMate's MQTT topics (`teslamate[/{ns}]/cars/{id}/{field}`).
//!
//! TeslaMate publishes plain strings: `"true"`/`"false"`, numbers, ISO dates,
//! an empty payload (retained clear) and the literal `"nil"` for a missing
//! active route. Route details come either from the JSON `active_route` topic
//! (TeslaMate ≥ 1.28) or from flat `active_route_*` topics.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use chrono::Utc;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use serde::Serialize;
use tokio::sync::{Mutex, Notify, RwLock, broadcast};

use crate::{config::MqttConfig, time::Ts};

pub const MILES_TO_KM: f64 = 1.609344;
pub const DEBOUNCE: Duration = Duration::from_millis(250);

macro_rules! live_state {
    ($( $field:ident : $kind:ident => $ty:ty ),* $(,)?) => {
        #[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
        pub struct LiveState {
            pub car_id: i64,
            pub updated_at: Option<Ts>,
            $( pub $field: $ty, )*
        }

        impl LiveState {
            /// Applies one topic value. Returns false for unknown keys.
            pub fn apply_field(&mut self, key: &str, payload: &str) -> bool {
                match key {
                    $( stringify!($field) => { self.$field = live_state!(@parse $kind, payload); true } )*
                    _ => false,
                }
            }
        }
    };
    (@parse str, $p:expr) => { parse_str($p) };
    (@parse num, $p:expr) => { parse_num($p) };
    (@parse bool, $p:expr) => { parse_bool($p) };
    (@parse ts, $p:expr) => { parse_ts($p) };
}

live_state! {
    display_name: str => Option<String>,
    state: str => Option<String>,
    since: ts => Option<Ts>,
    healthy: bool => Option<bool>,
    version: str => Option<String>,
    update_available: bool => Option<bool>,
    update_version: str => Option<String>,
    latitude: num => Option<f64>,
    longitude: num => Option<f64>,
    heading: num => Option<f64>,
    elevation: num => Option<f64>,
    geofence: str => Option<String>,
    shift_state: str => Option<String>,
    speed: num => Option<f64>,
    power: num => Option<f64>,
    odometer: num => Option<f64>,
    battery_level: num => Option<f64>,
    usable_battery_level: num => Option<f64>,
    est_battery_range_km: num => Option<f64>,
    rated_battery_range_km: num => Option<f64>,
    ideal_battery_range_km: num => Option<f64>,
    plugged_in: bool => Option<bool>,
    charge_port_door_open: bool => Option<bool>,
    charge_energy_added: num => Option<f64>,
    charge_limit_soc: num => Option<f64>,
    charger_power: num => Option<f64>,
    charger_voltage: num => Option<f64>,
    charger_actual_current: num => Option<f64>,
    charger_phases: num => Option<f64>,
    charge_current_request: num => Option<f64>,
    charge_current_request_max: num => Option<f64>,
    time_to_full_charge: num => Option<f64>,
    scheduled_charging_start_time: ts => Option<Ts>,
    locked: bool => Option<bool>,
    sentry_mode: bool => Option<bool>,
    windows_open: bool => Option<bool>,
    doors_open: bool => Option<bool>,
    trunk_open: bool => Option<bool>,
    frunk_open: bool => Option<bool>,
    is_user_present: bool => Option<bool>,
    is_climate_on: bool => Option<bool>,
    is_preconditioning: bool => Option<bool>,
    inside_temp: num => Option<f64>,
    outside_temp: num => Option<f64>,
    tpms_pressure_fl: num => Option<f64>,
    tpms_pressure_fr: num => Option<f64>,
    tpms_pressure_rl: num => Option<f64>,
    tpms_pressure_rr: num => Option<f64>,
    active_route_destination: str => Option<String>,
    active_route_minutes_to_arrival: num => Option<f64>,
    active_route_miles_to_arrival: num => Option<f64>,
    active_route_km_to_arrival: num => Option<f64>,
    active_route_energy_at_arrival: num => Option<f64>,
    active_route_traffic_minutes_delay: num => Option<f64>,
    center_display_state: num => Option<f64>,
}

fn is_null(p: &str) -> bool {
    let p = p.trim();
    p.is_empty() || p == "nil" || p == "null"
}

pub fn parse_str(p: &str) -> Option<String> {
    (!is_null(p)).then(|| p.trim().to_string())
}

pub fn parse_num(p: &str) -> Option<f64> {
    if is_null(p) {
        return None;
    }
    p.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn parse_bool(p: &str) -> Option<bool> {
    match p.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

pub fn parse_ts(p: &str) -> Option<Ts> {
    if is_null(p) {
        return None;
    }
    crate::time::parse_iso(p.trim()).map(Ts)
}

fn json_num(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => parse_num(s),
        _ => None,
    }
}

impl LiveState {
    pub fn new(car_id: i64) -> Self {
        Self { car_id, ..Default::default() }
    }

    /// Copies last-known values for fields TeslaMate only publishes while the car is awake
    /// (see [`LiveHub::backfill`]) when MQTT has not provided them.
    pub fn fill_unretained_from(&mut self, db: &LiveState) {
        for (live, last) in [
            (&mut self.tpms_pressure_fl, db.tpms_pressure_fl),
            (&mut self.tpms_pressure_fr, db.tpms_pressure_fr),
            (&mut self.tpms_pressure_rl, db.tpms_pressure_rl),
            (&mut self.tpms_pressure_rr, db.tpms_pressure_rr),
        ] {
            if live.is_none() {
                *live = last;
            }
        }
    }

    fn clear_route(&mut self) {
        self.active_route_destination = None;
        self.active_route_minutes_to_arrival = None;
        self.active_route_miles_to_arrival = None;
        self.active_route_km_to_arrival = None;
        self.active_route_energy_at_arrival = None;
        self.active_route_traffic_minutes_delay = None;
    }

    /// Applies a topic key (the part after `cars/{id}/`). Returns true if the
    /// state may have changed.
    pub fn apply(&mut self, key: &str, payload: &str) -> bool {
        let changed = match key {
            "active_route" => {
                match serde_json::from_str::<serde_json::Value>(payload) {
                    Ok(v) if v.get("destination").is_some_and(|d| !d.is_null()) => {
                        self.active_route_destination =
                            v.get("destination").and_then(|d| d.as_str()).map(String::from);
                        self.active_route_minutes_to_arrival = v.get("minutes_to_arrival").and_then(json_num);
                        self.active_route_miles_to_arrival = v.get("miles_to_arrival").and_then(json_num);
                        self.active_route_energy_at_arrival = v.get("energy_at_arrival").and_then(json_num);
                        self.active_route_traffic_minutes_delay =
                            v.get("traffic_minutes_delay").and_then(json_num);
                    }
                    // `{"error":"No active route available"}`, empty or garbage
                    _ => self.clear_route(),
                }
                true
            }
            "active_route_destination" if is_null(payload) => {
                self.clear_route();
                true
            }
            "location" => match serde_json::from_str::<serde_json::Value>(payload) {
                Ok(v) => {
                    self.latitude = v.get("latitude").and_then(json_num).or(self.latitude);
                    self.longitude = v.get("longitude").and_then(json_num).or(self.longitude);
                    true
                }
                Err(_) => false,
            },
            other => self.apply_field(other, payload),
        };
        if changed && (key == "active_route" || key == "active_route_miles_to_arrival") {
            self.active_route_km_to_arrival =
                self.active_route_miles_to_arrival.map(|mi| (mi * MILES_TO_KM * 100.0).round() / 100.0);
        }
        changed
    }
}

/// Splits `teslamate[/ns]/cars/{id}/{key}` into `(id, key)`.
pub fn parse_topic<'a>(prefix: &str, topic: &'a str) -> Option<(i64, &'a str)> {
    let rest = topic.strip_prefix(prefix)?;
    let (id, key) = rest.split_once('/')?;
    if key.is_empty() || key.contains('/') {
        return None;
    }
    Some((id.parse().ok()?, key))
}

// ---------------------------------------------------------------------- hub

#[derive(Clone, Debug)]
pub struct LiveEvent {
    pub car_id: i64,
    pub state: Arc<LiveState>,
}

pub struct LiveHub {
    cache: RwLock<HashMap<i64, LiveState>>,
    pending: Mutex<HashSet<i64>>,
    pub tx: broadcast::Sender<LiveEvent>,
    connected: AtomicBool,
    enabled: AtomicBool,
    /// Open `/api/v1/stream` connections (the mirror polls faster while there are any).
    stream_clients: AtomicUsize,
    client_joined: Notify,
}

/// Counts one `/api/v1/stream` connection while alive.
pub struct StreamClient(Arc<LiveHub>);

impl Drop for StreamClient {
    fn drop(&mut self) {
        self.0.stream_clients.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Default for LiveHub {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveHub {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self {
            cache: RwLock::new(HashMap::new()),
            pending: Mutex::new(HashSet::new()),
            tx,
            connected: AtomicBool::new(false),
            enabled: AtomicBool::new(false),
            stream_clients: AtomicUsize::new(0),
            client_joined: Notify::new(),
        }
    }

    /// For live sources other than MQTT (the TeslaMateApi mirror's `/status` poller).
    pub fn set_link(&self, enabled: bool, connected: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.connected.store(connected, Ordering::Relaxed);
    }

    /// Registers a stream client until the returned guard is dropped.
    pub fn stream_client(self: &Arc<Self>) -> StreamClient {
        if self.stream_clients.fetch_add(1, Ordering::Relaxed) == 0 {
            self.client_joined.notify_waiters();
        }
        StreamClient(self.clone())
    }

    pub fn stream_clients(&self) -> usize {
        self.stream_clients.load(Ordering::Relaxed)
    }

    /// Resolves when the first stream client connects.
    pub async fn client_joined(&self) {
        self.client_joined.notified().await;
    }

    /// Applies `(topic key, payload)` pairs for one car (same keys as MQTT) and schedules
    /// a debounced broadcast.
    pub async fn ingest_pairs(self: &Arc<Self>, car_id: i64, pairs: &[(&str, String)]) {
        let changed = {
            let mut cache = self.cache.write().await;
            let st = cache.entry(car_id).or_insert_with(|| LiveState::new(car_id));
            let before = st.clone();
            for (k, v) in pairs {
                st.apply(k, v);
            }
            let changed = *st != before;
            if changed {
                st.updated_at = Some(Ts(Utc::now()));
            }
            changed
        };
        if changed {
            self.schedule_broadcast(car_id).await;
        }
    }

    async fn schedule_broadcast(self: &Arc<Self>, car_id: i64) {
        if self.pending.lock().await.insert(car_id) {
            let hub = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(DEBOUNCE).await;
                hub.pending.lock().await.remove(&car_id);
                if let Some(st) = hub.get(car_id).await {
                    let _ = hub.tx.send(LiveEvent { car_id, state: Arc::new(st) });
                }
            });
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub async fn get(&self, car_id: i64) -> Option<LiveState> {
        self.cache.read().await.get(&car_id).cloned()
    }

    pub async fn snapshot(&self) -> Vec<LiveState> {
        let mut v: Vec<_> = self.cache.read().await.values().cloned().collect();
        v.sort_by_key(|s| s.car_id);
        v
    }

    /// Fills fields TeslaMate does not retain on MQTT from the latest database row, without
    /// broadcasting. TeslaMate publishes tyre pressures only while the car is awake, so after a
    /// TeslaMate or broker restart a sleeping car has a live state with no TPMS values even though
    /// `positions` holds the last readings. Values that arrive over MQTT later still win.
    /// Returns the merged state, or None when MQTT has nothing for the car.
    pub async fn backfill(&self, db: &LiveState) -> Option<LiveState> {
        let mut cache = self.cache.write().await;
        let st = cache.get_mut(&db.car_id)?;
        st.fill_unretained_from(db);
        Some(st.clone())
    }

    /// Applies a message and schedules a debounced broadcast for the car.
    pub async fn ingest(self: &Arc<Self>, prefix: &str, topic: &str, payload: &str) {
        let Some((car_id, key)) = parse_topic(prefix, topic) else { return };
        let changed = {
            let mut cache = self.cache.write().await;
            let st = cache.entry(car_id).or_insert_with(|| LiveState::new(car_id));
            let changed = st.apply(key, payload);
            if !changed {
                // Key name only; payloads may contain location data.
                tracing::trace!(key, "ignored MQTT topic");
            }
            if changed {
                st.updated_at = Some(Ts(Utc::now()));
            }
            changed
        };
        if changed {
            self.schedule_broadcast(car_id).await;
        }
    }
}

/// Runs the MQTT client forever, reconnecting with exponential backoff.
pub async fn run(cfg: MqttConfig, hub: Arc<LiveHub>) {
    hub.enabled.store(true, Ordering::Relaxed);
    let prefix = crate::config::Config::mqtt_prefix(cfg.namespace.as_deref());
    let filter = format!("{prefix}+/#");
    let client_id = format!(
        "aperture-{}-{}",
        std::process::id(),
        Utc::now().timestamp_subsec_nanos() % 100_000
    );
    let mut opts = MqttOptions::new(client_id, cfg.host.clone(), cfg.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_clean_session(true);
    opts.set_max_packet_size(256 * 1024, 64 * 1024);
    if let Some(user) = &cfg.username {
        // rumqttc takes an owned String (no secret type): exposed only here.
        let pass = cfg.password.as_ref().map(|p| secrecy::ExposeSecret::expose_secret(p).to_string()).unwrap_or_default();
        opts.set_credentials(user.clone(), pass);
    }
    let (client, mut eventloop) = AsyncClient::new(opts, 64);
    let mut backoff = Duration::from_secs(1);
    tracing::info!(host = %cfg.host, port = cfg.port, topic = %filter, "connecting to MQTT");

    loop {
        match eventloop.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                hub.connected.store(true, Ordering::Relaxed);
                backoff = Duration::from_secs(1);
                tracing::info!("MQTT connected");
                if let Err(e) = client.subscribe(filter.clone(), QoS::AtMostOnce).await {
                    tracing::warn!(error = %e, "MQTT subscribe failed");
                }
            }
            Ok(Event::Incoming(Packet::Publish(p))) => {
                let payload = String::from_utf8_lossy(&p.payload);
                hub.ingest(&prefix, &p.topic, &payload).await;
            }
            Ok(_) => {}
            Err(e) => {
                if hub.connected.swap(false, Ordering::Relaxed) {
                    tracing::warn!(error = %e, "MQTT connection lost");
                } else {
                    tracing::debug!(error = %e, "MQTT connect failed");
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

/// For tests and tooling: parse a whole batch of `(topic, payload)` pairs.
pub fn fold(prefix: &str, msgs: &[(&str, &str)]) -> HashMap<i64, LiveState> {
    let mut m: HashMap<i64, LiveState> = HashMap::new();
    for (t, p) in msgs {
        if let Some((id, key)) = parse_topic(prefix, t) {
            m.entry(id).or_insert_with(|| LiveState::new(id)).apply(key, p);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "teslamate/cars/";

    #[test]
    fn scalar_parsing() {
        assert_eq!(parse_bool("true"), Some(true));
        assert_eq!(parse_bool("false"), Some(false));
        assert_eq!(parse_bool(""), None);
        assert_eq!(parse_num("80"), Some(80.0));
        assert_eq!(parse_num("-12.5"), Some(-12.5));
        assert_eq!(parse_num(""), None);
        assert_eq!(parse_num("nil"), None);
        assert_eq!(parse_num("NaN"), None);
        assert_eq!(parse_str("nil"), None);
        assert_eq!(parse_str("Home"), Some("Home".into()));
        let ts = parse_ts("2026-11-30T14:00:00.123456Z").unwrap();
        assert_eq!(serde_json::to_value(ts).unwrap(), "2026-11-30T14:00:00.123Z");
        assert!(parse_ts("").is_none());
    }

    #[tokio::test]
    async fn backfills_tpms_from_database_without_overriding_mqtt() {
        let hub = Arc::new(LiveHub::new());
        let mut db = LiveState::new(1);
        db.tpms_pressure_fl = Some(2.9);
        db.tpms_pressure_fr = Some(2.8);
        db.battery_level = Some(10.0);
        // Nothing from MQTT yet: nothing to merge into.
        assert!(hub.backfill(&db).await.is_none());

        // Sleeping car after a TeslaMate restart: retained topics only, no TPMS.
        hub.ingest(P, "teslamate/cars/1/battery_level", "80").await;
        hub.ingest(P, "teslamate/cars/1/tpms_pressure_fr", "3.1").await;
        let s = hub.backfill(&db).await.unwrap();
        assert_eq!(s.tpms_pressure_fl, Some(2.9), "filled from the database");
        assert_eq!(s.tpms_pressure_fr, Some(3.1), "MQTT value wins");
        assert_eq!(s.tpms_pressure_rl, None);
        assert_eq!(s.battery_level, Some(80.0), "only TPMS is backfilled");
        // Kept in the hub, so SSE snapshots carry it too.
        assert_eq!(hub.get(1).await.unwrap().tpms_pressure_fl, Some(2.9));
    }

    #[test]
    fn topics() {
        assert_eq!(parse_topic(P, "teslamate/cars/1/battery_level"), Some((1, "battery_level")));
        assert_eq!(parse_topic("teslamate/ns/cars/", "teslamate/ns/cars/12/state"), Some((12, "state")));
        assert_eq!(parse_topic(P, "teslamate/cars/x/state"), None);
        assert_eq!(parse_topic(P, "teslamate/cars/1/a/b"), None);
        assert_eq!(parse_topic(P, "other/cars/1/state"), None);
    }

    #[test]
    fn folds_typical_messages() {
        let m = fold(
            P,
            &[
                ("teslamate/cars/1/display_name", "Demo"),
                ("teslamate/cars/1/state", "charging"),
                ("teslamate/cars/1/since", "2026-11-30T13:00:00Z"),
                ("teslamate/cars/1/battery_level", "64"),
                ("teslamate/cars/1/plugged_in", "true"),
                ("teslamate/cars/1/locked", "false"),
                ("teslamate/cars/1/time_to_full_charge", "1.25"),
                ("teslamate/cars/1/charger_power", "11"),
                ("teslamate/cars/1/tpms_pressure_fl", "2.9"),
                ("teslamate/cars/1/geofence", "Home"),
                ("teslamate/cars/1/scheduled_charging_start_time", ""),
                ("teslamate/cars/1/location", "{\"latitude\":37.7749,\"longitude\":-122.4194}"),
                ("teslamate/cars/1/unknown_field", "x"),
            ],
        );
        let s = &m[&1];
        assert_eq!(s.display_name.as_deref(), Some("Demo"));
        assert_eq!(s.state.as_deref(), Some("charging"));
        assert_eq!(s.battery_level, Some(64.0));
        assert_eq!(s.plugged_in, Some(true));
        assert_eq!(s.locked, Some(false));
        assert_eq!(s.time_to_full_charge, Some(1.25));
        assert_eq!(s.tpms_pressure_fl, Some(2.9));
        assert_eq!(s.scheduled_charging_start_time, None);
        assert_eq!(s.latitude, Some(37.7749));
        assert!(s.since.is_some());
    }

    #[test]
    fn active_route_json_and_flat() {
        let mut s = LiveState::new(1);
        s.apply(
            "active_route",
            r#"{"destination":"Ferry Building","energy_at_arrival":71,"miles_to_arrival":10.0,"minutes_to_arrival":22.5,"traffic_minutes_delay":3,"location":{"latitude":37.79,"longitude":-122.39},"error":null}"#,
        );
        assert_eq!(s.active_route_destination.as_deref(), Some("Ferry Building"));
        assert_eq!(s.active_route_km_to_arrival, Some(16.09));
        assert_eq!(s.active_route_minutes_to_arrival, Some(22.5));
        assert_eq!(s.active_route_energy_at_arrival, Some(71.0));
        assert_eq!(s.active_route_traffic_minutes_delay, Some(3.0));
        s.apply("active_route", r#"{"error":"No active route available"}"#);
        assert_eq!(s.active_route_destination, None);
        assert_eq!(s.active_route_km_to_arrival, None);

        s.apply("active_route_destination", "Home");
        s.apply("active_route_miles_to_arrival", "5");
        assert_eq!(s.active_route_km_to_arrival, Some(8.05));
        s.apply("active_route_destination", "nil");
        assert_eq!(s.active_route_miles_to_arrival, None);
        assert_eq!(s.active_route_km_to_arrival, None);
    }

    #[tokio::test]
    async fn hub_debounces_and_broadcasts() {
        let hub = Arc::new(LiveHub::new());
        let mut rx = hub.tx.subscribe();
        for i in 0..10 {
            hub.ingest(P, "teslamate/cars/3/battery_level", &format!("{}", 50 + i)).await;
        }
        let ev = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await.unwrap().unwrap();
        assert_eq!(ev.car_id, 3);
        assert_eq!(ev.state.battery_level, Some(59.0));
        // only one event for the burst
        assert!(tokio::time::timeout(Duration::from_millis(400), rx.recv()).await.is_err());
        assert!(hub.get(3).await.unwrap().updated_at.is_some());
    }
}
