//! RivianMate adapter (docs/API.md "Vehicle connectivity").
//!
//! RivianMate (github.com/blike/rivianmate, GPL-3.0; no code of it is used here) logs Rivian
//! vehicles into its own Postgres. It has no public API and no MQTT, so Aperture reads that
//! database with a **read-only role**, on the **internal network only**, and mirrors it into
//! the AVD tables ([`crate::connectivity::avd`]) every [`SYNC_EVERY`]:
//!
//! * the host must resolve to a private, loopback or (with `APERTURE_EGRESS_ALLOW_TAILNET=1`)
//!   tailnet address; the connection is made to that checked address (`hostaddr`, no second
//!   lookup) while the host name is kept for TLS, so `sslmode=verify-full` still verifies it;
//! * the columns read are checked first ([`source::REQUIRED`]); a mismatch stops the sync with
//!   the missing names instead of a SQL error;
//! * incremental: new ids/points since the last sync, plus the last [`REVISIT`] again (RivianMate
//!   fills addresses, weather and end values after a drive or charge finishes).

pub mod convert;
pub mod source;

use std::{net::IpAddr, sync::Mutex, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool};
use tokio::sync::Notify;

use self::convert as cv;
use super::avd;
use crate::{
    config::RivianMateConfig,
    egress::{self, IpClass},
};

/// `veh_vehicles.source` / `veh_sync.source` of this provider.
pub const SOURCE: &str = "rivianmate";
pub const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// Drives and charges started this recently are read again on every sync.
pub const REVISIT: chrono::Duration = chrono::Duration::days(3);
/// GPS points and state changes this close to the last mirrored one are read again.
const OVERLAP: chrono::Duration = chrono::Duration::hours(1);
const PAGE: i64 = 5_000;
const POINT_PAGE: i64 = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("{0}")]
    Blocked(String),
    #[error("RivianMate's database is missing columns Aperture reads: {}", .0.join(", "))]
    Schema(Vec<String>),
    #[error("RivianMate's database: {0}")]
    Source(String),
    #[error("Aperture's database: {0}")]
    Target(String),
}

/// Result of the last run, kept in memory (the persistent copy is `aperture.veh_sync`).
#[derive(Clone, Debug, Default)]
pub struct RunState {
    pub running: bool,
    pub reachable: Option<bool>,
    pub schema_missing: Vec<String>,
}

#[derive(Debug)]
pub struct RivianMate {
    pub cfg: RivianMateConfig,
    state: Mutex<RunState>,
    run_lock: tokio::sync::Mutex<()>,
    wake: Notify,
}

impl RivianMate {
    pub fn new(cfg: RivianMateConfig) -> Self {
        Self { cfg, state: Mutex::new(RunState::default()), run_lock: tokio::sync::Mutex::new(()), wake: Notify::new() }
    }

    pub fn run_state(&self) -> RunState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Resolves the host and connects to the checked address (read-only session).
    async fn connect(&self) -> Result<PgConnection, SyncError> {
        let port = self.cfg.opts.get_port();
        let addrs: Vec<IpAddr> = match self.cfg.host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => tokio::net::lookup_host((self.cfg.host.as_str(), port))
                .await
                .map_err(|e| SyncError::Source(format!("cannot resolve the RivianMate host ({:?})", e.kind())))?
                .map(|a| a.ip())
                .collect(),
        };
        let ip = pick_internal(&addrs, egress::tailnet_allowed()).map_err(SyncError::Blocked)?;
        let opts = connect_options(&self.cfg, ip);
        tokio::time::timeout(Duration::from_secs(10), PgConnection::connect_with(&opts))
            .await
            .map_err(|_| SyncError::Source("connection timed out".into()))?
            .map_err(|e| SyncError::Source(short(&e)))
    }

    /// One full sync. Returns the number of drives + charges + points written.
    pub async fn sync_once(&self, app: &PgPool) -> Result<u64, SyncError> {
        let _guard = self.run_lock.lock().await;
        self.set(|s| s.running = true);
        let started = Utc::now();
        let r = self.sync_inner(app).await;
        let err = r.as_ref().err().map(ToString::to_string);
        self.set(|s| {
            s.running = false;
            s.reachable = Some(!matches!(r, Err(SyncError::Source(_) | SyncError::Blocked(_))));
            s.schema_missing = match &r {
                Err(SyncError::Schema(m)) => m.clone(),
                _ => Vec::new(),
            };
        });
        if let Err(e) = avd::record_sync(app, SOURCE, started, err.as_deref()).await {
            tracing::warn!(error = %e, "rivianmate: could not record the sync result");
        }
        match &r {
            Ok(n) => tracing::info!(rows = n, host = %self.cfg.display, "rivianmate: sync done"),
            Err(e) => tracing::warn!(error = %e, host = %self.cfg.display, "rivianmate: sync failed"),
        }
        r
    }

    fn set(&self, f: impl FnOnce(&mut RunState)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
    }

    async fn sync_inner(&self, app: &PgPool) -> Result<u64, SyncError> {
        let tgt = |e: sqlx::Error| SyncError::Target(short(&e));
        let src = |e: sqlx::Error| SyncError::Source(short(&e));
        let mut rm = self.connect().await?;
        let missing = source::missing_columns(&mut rm).await.map_err(src)?;
        if !missing.is_empty() {
            return Err(SyncError::Schema(missing));
        }
        let revisit_from = Utc::now() - REVISIT;
        let mut written = 0u64;
        for v in source::vehicles(&mut rm).await.map_err(src)? {
            let mut tx = app.begin().await.map_err(tgt)?;
            let vid = avd::upsert_vehicle(&mut tx, SOURCE, &cv::vehicle(&v)).await.map_err(tgt)?;
            tx.commit().await.map_err(tgt)?;
            let wm = avd::watermarks(app, vid).await.map_err(tgt)?;

            // Drives.
            let mut w = source::Window { cursor: 0, mirrored: wm.drive_id.unwrap_or(0), since: revisit_from, limit: PAGE };
            loop {
                let rows = source::drives(&mut rm, &v.id, w).await.map_err(src)?;
                let Some(last) = rows.last().map(|d| d.id) else { break };
                let out: Vec<avd::Drive> = rows.iter().map(cv::drive).collect();
                let mut tx = app.begin().await.map_err(tgt)?;
                avd::upsert_drives(&mut tx, vid, &out).await.map_err(tgt)?;
                tx.commit().await.map_err(tgt)?;
                written += out.len() as u64;
                if (rows.len() as i64) < PAGE {
                    break;
                }
                w.cursor = last;
            }

            // Charges + their curves.
            let mut w = source::Window { cursor: 0, mirrored: wm.charge_id.unwrap_or(0), since: revisit_from, limit: PAGE };
            loop {
                let rows = source::charges(&mut rm, &v.id, w).await.map_err(src)?;
                let Some(last) = rows.last().map(|c| c.id) else { break };
                let out: Vec<avd::Charge> = rows.iter().map(cv::charge).collect();
                let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
                let curve = cv::charge_points(&source::curve_points(&mut rm, &ids).await.map_err(src)?);
                let mut tx = app.begin().await.map_err(tgt)?;
                avd::upsert_charges(&mut tx, vid, &out).await.map_err(tgt)?;
                avd::replace_charge_points(&mut tx, vid, &ids, &curve).await.map_err(tgt)?;
                tx.commit().await.map_err(tgt)?;
                written += out.len() as u64;
                if (rows.len() as i64) < PAGE {
                    break;
                }
                w.cursor = last;
            }

            // GPS points.
            let mut from = wm.position_at.map(|t| t - OVERLAP).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            loop {
                let rows = source::points(&mut rm, &v.id, from, POINT_PAGE).await.map_err(src)?;
                let Some(last) = rows.last().map(|p| p.ts) else { break };
                let out: Vec<avd::Position> = rows.iter().map(cv::position).collect();
                let mut tx = app.begin().await.map_err(tgt)?;
                avd::upsert_positions(&mut tx, vid, &out).await.map_err(tgt)?;
                tx.commit().await.map_err(tgt)?;
                written += out.len() as u64;
                if (rows.len() as i64) < POINT_PAGE || last <= from {
                    break;
                }
                from = last;
            }

            // Sleep/awake spans: from the start of the last mirrored span, so it is rebuilt whole.
            let from = wm.state_at.unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            let changes = source::state_changes(&mut rm, v.seq, &["powerState"], from).await.map_err(src)?;
            let spans = cv::state_spans(&changes);
            // Battery: SoC, range, reported capacity, odometer.
            let from = wm.battery_at.map(|t| t - OVERLAP).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            let initial = source::state_before(&mut rm, v.seq, cv::BATTERY_FIELDS, from).await.map_err(src)?;
            let changes = source::state_changes(&mut rm, v.seq, cv::BATTERY_FIELDS, from).await.map_err(src)?;
            let battery = cv::battery_samples(&initial, &changes);
            let mut tx = app.begin().await.map_err(tgt)?;
            avd::upsert_states(&mut tx, vid, &spans).await.map_err(tgt)?;
            avd::upsert_battery(&mut tx, vid, &battery).await.map_err(tgt)?;
            tx.commit().await.map_err(tgt)?;
            written += (spans.len() + battery.len()) as u64;
        }
        let _ = rm.close().await;
        Ok(written)
    }
}

/// Session options: connect to the checked address `ip` (no second DNS lookup), keep the
/// configured host name for TLS (SNI and `sslmode=verify-full` verify against it), read-only.
pub fn connect_options(cfg: &RivianMateConfig, ip: IpAddr) -> sqlx::postgres::PgConnectOptions {
    cfg.opts
        .clone()
        .hostaddr(ip)
        .application_name("aperture")
        .options([("default_transaction_read_only", "on"), ("statement_timeout", "60s")])
        .disable_statement_logging()
}

/// The first address Aperture may use for RivianMate: private or loopback, or tailnet when
/// allowed. Any public (or otherwise blocked) address in the answer refuses the host outright,
/// so a name that resolves both ways is never used.
pub fn pick_internal(addrs: &[IpAddr], allow_tailnet: bool) -> Result<IpAddr, String> {
    let ok = |c: IpClass| matches!(c, IpClass::Private | IpClass::Loopback) || (allow_tailnet && c == IpClass::Tailnet);
    if addrs.is_empty() {
        return Err("the RivianMate host did not resolve".into());
    }
    if let Some(bad) = addrs.iter().find(|a| !ok(egress::classify(**a))) {
        let why = match egress::classify(*bad) {
            IpClass::Tailnet => "a tailnet address (set APERTURE_EGRESS_ALLOW_TAILNET=1 to allow it)",
            IpClass::Public => "a public internet address",
            _ => "an address Aperture never connects to",
        };
        return Err(format!(
            "RivianMate is only read on the internal network, but its host resolves to {why}. \
             Share RivianMate's Docker network or use its LAN address."
        ));
    }
    Ok(addrs[0])
}

/// A short error without connection details (sqlx errors can include the host).
fn short(e: &sqlx::Error) -> String {
    match e {
        sqlx::Error::Database(d) => match d.code().as_deref() {
            Some("28P01") | Some("28000") => "sign-in refused (check the user and password)".into(),
            Some("3D000") => "no such database".into(),
            Some("42501") => "permission denied (grant SELECT on the tables in docs/RIVIANMATE.md)".into(),
            Some(code) => format!("database error {code}"),
            None => "database error".into(),
        },
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) => "cannot connect".into(),
        sqlx::Error::PoolTimedOut => "timed out".into(),
        sqlx::Error::ColumnDecode { index, .. } => format!("unexpected value in column {index}"),
        _ => "query failed".into(),
    }
}

/// Background loop: every [`SYNC_EVERY`], or right away when woken (Sync now).
pub async fn run_background(rm: std::sync::Arc<RivianMate>, app: Option<PgPool>, no_migrate: bool) {
    let Some(app) = app else {
        tracing::warn!("rivianmate: configured, but Aperture has no database to mirror into; not syncing");
        return;
    };
    // The AVD tables are created on the first round that can (a database briefly down at startup
    // is retried every round, never given up on).
    let mut schema_ready = false;
    loop {
        if !schema_ready {
            schema_ready = super::ensure_schema(&app, no_migrate).await;
        }
        if schema_ready {
            let _ = rm.sync_once(&app).await;
        }
        tokio::select! {
            _ = tokio::time::sleep(SYNC_EVERY) => {}
            _ = rm.wake.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn tls_keeps_the_host_name_while_connecting_to_the_checked_address() {
        let cfg = RivianMateConfig::parse("postgres://ro:x@rivianmate-db:5432/rivianmate?sslmode=verify-full").unwrap();
        let o = connect_options(&cfg, ip("172.18.0.5"));
        assert_eq!(o.get_host(), "rivianmate-db", "verify-full checks the certificate against the host name");
        assert!(matches!(o.get_ssl_mode(), sqlx::postgres::PgSslMode::VerifyFull));
        assert_eq!(o.get_port(), 5432);
    }

    #[test]
    fn internal_addresses_only() {
        assert_eq!(pick_internal(&[ip("172.18.0.5")], false), Ok(ip("172.18.0.5")));
        assert_eq!(pick_internal(&[ip("192.168.1.20")], false), Ok(ip("192.168.1.20")));
        assert_eq!(pick_internal(&[ip("127.0.0.1")], false), Ok(ip("127.0.0.1")));
        assert_eq!(pick_internal(&[ip("fd00::5")], false), Ok(ip("fd00::5")));
        assert!(pick_internal(&[ip("8.8.8.8")], false).unwrap_err().contains("public"));
        assert!(pick_internal(&[ip("10.0.0.2"), ip("8.8.8.8")], false).is_err(), "mixed answers are refused");
        assert!(pick_internal(&[ip("169.254.169.254")], false).is_err());
        assert!(pick_internal(&[ip("100.64.0.0")], false).unwrap_err().contains("TAILNET"));
        assert_eq!(pick_internal(&[ip("100.64.0.0")], true), Ok(ip("100.64.0.0")));
        assert!(pick_internal(&[], false).is_err());
    }
}
