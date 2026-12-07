//! Vehicle connectivity: where vehicle data comes from (docs/API.md "Vehicle connectivity").
//!
//! * **TeslaMate**: Aperture reads TeslaMate's own database (the original data source).
//! * **RivianMate**: mirrored read-only from its Postgres into the source-neutral AVD tables
//!   ([`avd`]) in Aperture's database ([`rivianmate`]).
//! * LucidMate, BYDMate, XiaomiMate …: listed as planned; no code yet.
//!
//! Every provider is reached on the internal network only; none adds an internet host.

pub mod avd;
pub mod rivianmate;

use std::sync::Arc;

use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::OnceCell;

use crate::{state::AppState, time::Ts};

/// `ProviderId` in docs/API.md.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Teslamate,
    Rivianmate,
    Lucidmate,
    Bydmate,
    Xiaomimate,
}

/// `ProviderStatus` in docs/API.md.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    /// Configured and the last read worked.
    Connected,
    /// Configured; the first sync has not finished yet.
    Pending,
    /// Configured, but the last read failed (`last_error` says why).
    Error,
    /// Supported, not configured.
    NotConfigured,
    /// Not supported yet.
    Planned,
}

/// `ConnectedVehicle` in docs/API.md (never a VIN).
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ConnectedVehicle {
    pub name: Option<String>,
    pub model: Option<String>,
    pub model_year: Option<i32>,
}

/// `ConnectivityProvider` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct ConnectivityProvider {
    pub id: ProviderId,
    /// Display name of the logger, e.g. `RivianMate`.
    pub name: &'static str,
    /// The vehicle make it logs, e.g. `Rivian`.
    pub make: &'static str,
    pub status: ProviderStatus,
    /// `host:port/database` (never the user or password); `null` when not configured.
    pub host: Option<String>,
    /// `env` or `file` (`<VAR>_FILE`); `null` when not configured.
    #[schema(value_type = Option<String>)]
    pub config_source: Option<&'static str>,
    /// `direct` (Aperture reads the logger's own tables) or `mirror` (copied into AVD tables).
    pub mode: &'static str,
    pub vehicles: Vec<ConnectedVehicle>,
    /// Mirror providers only.
    pub counts: Option<avd::Counts>,
    pub last_sync_at: Option<Ts>,
    pub last_success_at: Option<Ts>,
    pub last_error: Option<String>,
    /// Columns the logger's database lacks (schema mismatch); empty when fine.
    pub schema_missing: Vec<String>,
    pub syncing: bool,
    /// Environment variable that configures it; `null` for planned providers.
    pub setup_env: Option<&'static str>,
}

/// `Connectivity` in docs/API.md.
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct Connectivity {
    pub providers: Vec<ConnectivityProvider>,
}

/// Runtime of the mirror providers.
#[derive(Debug, Default)]
pub struct Providers {
    pub rivianmate: Option<Arc<rivianmate::RivianMate>>,
    /// Set once the AVD tables exist; a failure is not cached (retried on the next call).
    schema: OnceCell<()>,
}

impl Providers {
    pub fn new(cfg: &crate::config::Config) -> Self {
        Self { rivianmate: cfg.rivianmate.clone().map(|c| Arc::new(rivianmate::RivianMate::new(c))), schema: OnceCell::new() }
    }
}

/// Creates the AVD tables once (or checks them with `APERTURE_NO_MIGRATE`).
pub async fn ensure_schema(pool: &PgPool, no_migrate: bool) -> bool {
    if no_migrate {
        return avd::schema_exists(pool).await;
    }
    match avd::ensure_schema(pool).await {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "could not create the vehicle data (AVD) tables; mirrored providers are unavailable");
            false
        }
    }
}

impl Providers {
    async fn schema_ready(&self, pool: &PgPool, no_migrate: bool) -> bool {
        self.schema.get_or_try_init(|| async { if ensure_schema(pool, no_migrate).await { Ok(()) } else { Err(()) } }).await.is_ok()
    }
}

fn planned(id: ProviderId, name: &'static str, make: &'static str) -> ConnectivityProvider {
    ConnectivityProvider {
        id,
        name,
        make,
        status: ProviderStatus::Planned,
        host: None,
        config_source: None,
        mode: "mirror",
        vehicles: Vec::new(),
        counts: None,
        last_sync_at: None,
        last_success_at: None,
        last_error: None,
        schema_missing: Vec::new(),
        syncing: false,
        setup_env: None,
    }
}

async fn teslamate(st: &AppState) -> ConnectivityProvider {
    let mut p = planned(ProviderId::Teslamate, "TeslaMate", "Tesla");
    p.mode = "direct";
    p.setup_env = Some("DATABASE_URL");
    let Some(pool) = st.db() else {
        p.status = ProviderStatus::NotConfigured;
        return p;
    };
    match &st.cfg.source {
        // MyTeslaMate / TeslaMateApi: TeslaMate's data is mirrored into Aperture's database (Settings → MyTeslaMate).
        crate::config::Source::TeslaMateApi(t) => {
            p.mode = "mirror";
            p.host = Some(t.host.clone());
            p.setup_env = Some("APERTURE_TMAPI_URL");
            p.config_source = Some("env");
        }
        crate::config::Source::TeslaMate => {
            p.host = Some(st.cfg.db_display.clone());
            p.config_source = Some(if st.cfg.from_file("DATABASE_URL") || st.cfg.from_file("DATABASE_PASS") { "file" } else { "env" });
        }
    }
    let cars: Result<Vec<(Option<String>, Option<String>)>, _> =
        sqlx::query_as("SELECT name, COALESCE(marketing_name, model) FROM cars ORDER BY display_priority, id").fetch_all(pool).await;
    match cars {
        Ok(cars) => {
            p.status = ProviderStatus::Connected;
            p.vehicles = cars.into_iter().map(|(name, model)| ConnectedVehicle { name, model, model_year: None }).collect();
        }
        Err(e) => {
            tracing::debug!(error = %e, "connectivity: TeslaMate cars not readable");
            p.status = ProviderStatus::Error;
            p.last_error = Some("TeslaMate's database is not reachable".into());
        }
    }
    p
}

async fn rivianmate(st: &AppState) -> ConnectivityProvider {
    let mut p = planned(ProviderId::Rivianmate, "RivianMate", "Rivian");
    p.setup_env = Some("APERTURE_RIVIANMATE_DATABASE_URL");
    let Some(rm) = &st.providers.rivianmate else {
        p.status = ProviderStatus::NotConfigured;
        return p;
    };
    p.host = Some(rm.cfg.display.clone());
    p.config_source = Some(if st.cfg.from_file("APERTURE_RIVIANMATE_DATABASE_URL") { "file" } else { "env" });
    let run = rm.run_state();
    p.syncing = run.running;
    p.schema_missing = run.schema_missing;
    p.status = ProviderStatus::Pending;
    let Some(pool) = st.app_db.as_ref().map(|a| a.pg()) else {
        p.status = ProviderStatus::Error;
        p.last_error = Some("Aperture has no database to mirror RivianMate into".into());
        return p;
    };
    if !st.providers.schema_ready(pool, st.cfg.no_migrate).await {
        p.status = ProviderStatus::Error;
        p.last_error = Some("the vehicle data tables are not available".into());
        return p;
    }
    if let Ok(Some((last, ok, err))) = avd::sync_row(pool, rivianmate::SOURCE).await {
        p.last_sync_at = last.map(Ts);
        p.last_success_at = ok.map(Ts);
        p.status = if err.is_some() { ProviderStatus::Error } else if ok.is_some() { ProviderStatus::Connected } else { ProviderStatus::Pending };
        p.last_error = err;
    }
    p.counts = avd::counts(pool, rivianmate::SOURCE).await.ok();
    p.vehicles = avd::vehicles(pool, rivianmate::SOURCE)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(_, name, model, model_year)| ConnectedVehicle { name, model, model_year })
        .collect();
    p
}

/// `GET /api/v1/connectivity`.
pub async fn report(st: &AppState) -> Connectivity {
    Connectivity {
        providers: vec![
            teslamate(st).await,
            rivianmate(st).await,
            planned(ProviderId::Lucidmate, "LucidMate", "Lucid"),
            planned(ProviderId::Bydmate, "BYDMate", "BYD"),
            planned(ProviderId::Xiaomimate, "XiaomiMate", "Xiaomi"),
        ],
    }
}

/// Starts the background mirror tasks of the configured providers.
pub fn spawn_background(st: &AppState) -> Vec<tokio::task::JoinHandle<()>> {
    let mut out = Vec::new();
    if let Some(rm) = st.providers.rivianmate.clone() {
        tracing::info!(host = %rm.cfg.display, "rivianmate: mirroring read-only from the internal network every 5 min");
        out.push(tokio::spawn(rivianmate::run_background(rm, st.app_db.as_ref().map(|a| a.pg().clone()), st.cfg.no_migrate)));
    }
    out
}
