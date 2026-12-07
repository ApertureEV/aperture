//! Aperture: a modern, self-hosted UI backend for TeslaMate.

// Outbound HTTP clients are built only in `egress` (see clippy.toml).
#![deny(clippy::disallowed_methods)]

/// `format!` for SQL built only from trusted fragments (never user input).
#[macro_export]
macro_rules! sqlf {
    ($($t:tt)*) => { ::sqlx::AssertSqlSafe(format!($($t)*)) };
}

pub mod ai;
pub mod api;
pub mod appdb;
pub mod auth;
pub mod cf_access;
pub mod config;
pub mod connectivity;
pub mod control;
pub mod cost;
pub mod db;
pub mod dcfc;
pub mod drivers;
pub mod egress;
pub mod encrypted_fields;
pub mod error;
pub mod fleet;
pub mod fuel;
pub mod garage;
pub mod geo;
pub mod geofence_backend;
pub mod hardening;
pub mod heatmap;
pub mod insights;
pub mod mirror;
pub mod mqtt;
pub mod networks;
pub mod notify;
pub mod parking;
pub mod proxy_auth;
pub mod range;
pub mod secrets_file;
pub mod security;
pub mod settings;
pub mod smart_charge;
pub mod state;
pub mod static_files;
pub mod tariff;
pub mod tiles;
pub mod time;
pub mod ultra_secure;
pub mod vault;
pub mod vehicle;

pub use api::build_router;
pub use state::AppState;
