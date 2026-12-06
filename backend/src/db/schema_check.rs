//! Startup check of TeslaMate's schema: every table, column, enum value, extension and
//! table privilege Aperture's SQL relies on (docs/API.md "TeslaMate schema check").
//!
//! Aperture's queries are runtime-checked, so a TeslaMate migration that renamed or dropped
//! something would otherwise surface as a 500 on one screen. This check runs at startup and
//! then periodically, reports what is missing and which features it affects, and the API maps
//! "undefined column/table/function" errors to `503 schema_mismatch` (see `error.rs`).
//!
//! Keep `REQUIRED` in sync with the SQL in `backend/src` (the `teslamate-compat` CI job runs
//! `aperture schema-check` against a database migrated by the real TeslaMate image).

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::{Notify, RwLock};

/// A part of the UI that depends on TeslaMate's schema.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchemaFeature {
    /// Cars, units and settings: everything depends on it.
    Core,
    /// Live dashboard fallback (latest position / state) and software updates.
    Dashboard,
    Drives,
    Charges,
    /// Charge cost: free Supercharging, geofence prices, time-of-use schedules, Tesla bills.
    Costs,
    Geofences,
    /// Heat maps, drive paths, parking spots.
    Map,
    /// Insights: battery, vampire drain, energy, trips, range.
    Insights,
}

use SchemaFeature::*;

struct Table {
    name: &'static str,
    columns: &'static [&'static str],
    features: &'static [SchemaFeature],
}

/// TeslaMate tables (schema `public`) and the columns Aperture reads or writes.
const REQUIRED: &[Table] = &[
    Table {
        name: "cars",
        columns: &[
            "id", "name", "model", "trim_badging", "marketing_name", "vin", "efficiency", "exterior_color", "wheel_type",
            "display_priority", "settings_id", "inserted_at",
        ],
        features: &[Core],
    },
    Table { name: "car_settings", columns: &["id", "free_supercharging"], features: &[Costs] },
    Table {
        name: "settings",
        columns: &["id", "unit_of_length", "unit_of_temperature", "preferred_range", "language"],
        features: &[Core],
    },
    Table {
        name: "positions",
        columns: &[
            "id", "car_id", "drive_id", "date", "latitude", "longitude", "elevation", "speed", "power", "odometer",
            "battery_level", "usable_battery_level", "est_battery_range_km", "rated_battery_range_km",
            "ideal_battery_range_km", "inside_temp", "outside_temp", "is_climate_on", "tpms_pressure_fl",
            "tpms_pressure_fr", "tpms_pressure_rl", "tpms_pressure_rr",
        ],
        features: &[Dashboard, Drives, Map, Insights],
    },
    Table {
        name: "drives",
        columns: &[
            "id", "car_id", "start_date", "end_date", "duration_min", "distance", "speed_max", "power_max", "power_min",
            "start_ideal_range_km", "end_ideal_range_km", "start_rated_range_km", "end_rated_range_km",
            "outside_temp_avg", "inside_temp_avg", "ascent", "descent", "start_address_id", "end_address_id",
            "start_position_id", "end_position_id", "start_geofence_id", "end_geofence_id",
        ],
        features: &[Drives, Map, Insights],
    },
    Table {
        name: "charging_processes",
        columns: &[
            "id", "car_id", "start_date", "end_date", "duration_min", "charge_energy_added", "charge_energy_used",
            "start_battery_level", "end_battery_level", "start_ideal_range_km", "end_ideal_range_km",
            "start_rated_range_km", "end_rated_range_km", "outside_temp_avg", "address_id", "position_id", "cost",
            "geofence_id",
        ],
        features: &[Charges, Costs, Insights],
    },
    Table {
        name: "charges",
        columns: &[
            "charging_process_id", "date", "battery_level", "usable_battery_level", "rated_battery_range_km",
            "charge_energy_added", "charger_power", "charger_voltage", "charger_actual_current", "charger_phases",
            "fast_charger_present", "fast_charger_brand", "fast_charger_type", "outside_temp",
        ],
        features: &[Charges, Costs, Insights],
    },
    Table {
        name: "geofences",
        columns: &[
            "id", "name", "latitude", "longitude", "radius", "billing_type", "cost_per_unit", "session_fee",
            "inserted_at", "updated_at",
        ],
        features: &[Geofences, Costs],
    },
    Table {
        name: "addresses",
        columns: &["id", "name", "road", "house_number", "city", "display_name", "latitude", "longitude"],
        features: &[Drives, Charges],
    },
    Table { name: "states", columns: &["car_id", "state", "start_date", "end_date"], features: &[Dashboard, Insights] },
    Table { name: "updates", columns: &["car_id", "version", "start_date"], features: &[Dashboard] },
];

/// Enum types (schema `public`) and the labels Aperture casts to or compares with.
const ENUMS: &[(&str, &[&str], &[SchemaFeature])] = &[
    ("billing_type", &["per_kwh", "per_minute"], &[Geofences, Costs]),
    ("preferred_range", &["ideal", "rated"], &[Core]),
    ("unit_of_length", &["km", "mi"], &[Core]),
    ("unit_of_temperature", &["C", "F"], &[Core]),
    ("states_status", &["online", "offline", "asleep"], &[Dashboard, Insights]),
];

/// Extensions whose functions Aperture calls (`ll_to_earth`, `earth_box`, `earth_distance`).
const EXTENSIONS: &[(&str, &[SchemaFeature])] = &[("cube", &[Geofences, Map]), ("earthdistance", &[Geofences, Map])];

/// Writes Aperture makes to TeslaMate's tables (the same fields TeslaMate's own UI edits).
/// Not checked in View-only mode.
const WRITES: &[(&str, &[&str], &[SchemaFeature])] = &[
    ("geofences", &["INSERT", "UPDATE", "DELETE"], &[Geofences]),
    ("drives", &["UPDATE"], &[Geofences]),
    ("charging_processes", &["UPDATE"], &[Geofences, Costs]),
];

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchemaProblemKind {
    Table,
    Column,
    EnumValue,
    Extension,
    Privilege,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq, utoipa::ToSchema)]
pub struct SchemaProblem {
    pub kind: SchemaProblemKind,
    /// `cars`, `positions.elevation`, `billing_type.per_minute`, `earthdistance`, `UPDATE drives`.
    pub object: String,
    pub features: Vec<SchemaFeature>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SchemaStatus {
    Ok,
    Mismatch,
    /// Not checked yet (no database configured, or it has not been reachable).
    Unchecked,
}

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct SchemaReport {
    pub status: SchemaStatus,
    /// RFC 3339; null until the first check.
    pub checked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// TeslaMate's latest migration (`schema_migrations`), e.g. `"20261102130000"`.
    pub teslamate_schema_version: Option<String>,
    pub problems: Vec<SchemaProblem>,
    /// Union of `problems[].features`, sorted.
    pub affected: Vec<SchemaFeature>,
}

impl SchemaReport {
    pub fn unchecked() -> Self {
        Self { status: SchemaStatus::Unchecked, checked_at: None, teslamate_schema_version: None, problems: vec![], affected: vec![] }
    }

    fn from_problems(problems: Vec<SchemaProblem>, version: Option<String>) -> Self {
        let mut affected: Vec<SchemaFeature> = problems.iter().flat_map(|p| p.features.iter().copied()).collect();
        affected.sort();
        affected.dedup();
        Self {
            status: if problems.is_empty() { SchemaStatus::Ok } else { SchemaStatus::Mismatch },
            checked_at: Some(chrono::Utc::now()),
            teslamate_schema_version: version,
            problems,
            affected,
        }
    }
}

/// Runs the check once. `check_writes: false` (View-only mode) skips the write privileges.
pub async fn check(pool: &PgPool, check_writes: bool) -> Result<SchemaReport, sqlx::Error> {
    let tables: Vec<&str> = REQUIRED.iter().map(|t| t.name).collect();
    let cols: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = ANY($1)",
    )
    .bind(&tables)
    .fetch_all(pool)
    .await?;
    let enum_names: Vec<&str> = ENUMS.iter().map(|e| e.0).collect();
    let labels: Vec<(String, String)> = sqlx::query_as(
        "SELECT t.typname::text, e.enumlabel::text FROM pg_type t \
         JOIN pg_namespace n ON n.oid = t.typnamespace AND n.nspname = 'public' \
         JOIN pg_enum e ON e.enumtypid = t.oid WHERE t.typname = ANY($1)",
    )
    .bind(&enum_names)
    .fetch_all(pool)
    .await?;
    let exts: Vec<String> = sqlx::query_scalar("SELECT extname::text FROM pg_extension").fetch_all(pool).await?;

    let mut problems = Vec::new();
    let has_table = |t: &str| cols.iter().any(|(tt, _)| tt == t);
    for t in REQUIRED {
        if !has_table(t.name) {
            problems.push(SchemaProblem { kind: SchemaProblemKind::Table, object: t.name.into(), features: t.features.to_vec() });
            continue;
        }
        for c in t.columns {
            if !cols.iter().any(|(tt, cc)| tt == t.name && cc == c) {
                problems.push(SchemaProblem {
                    kind: SchemaProblemKind::Column,
                    object: format!("{}.{c}", t.name),
                    features: t.features.to_vec(),
                });
            }
        }
    }
    for (ty, want, features) in ENUMS {
        for l in *want {
            if !labels.iter().any(|(t, ll)| t == ty && ll == l) {
                problems.push(SchemaProblem {
                    kind: SchemaProblemKind::EnumValue,
                    object: format!("{ty}.{l}"),
                    features: features.to_vec(),
                });
            }
        }
    }
    for (e, features) in EXTENSIONS {
        if !exts.iter().any(|x| x == e) {
            problems.push(SchemaProblem { kind: SchemaProblemKind::Extension, object: (*e).into(), features: features.to_vec() });
        }
    }

    // Privileges, only for tables that exist (a missing table is already reported).
    let mut privs: Vec<(&str, &str, &[SchemaFeature])> =
        REQUIRED.iter().filter(|t| has_table(t.name)).map(|t| (t.name, "SELECT", t.features)).collect();
    if check_writes {
        for (t, ps, f) in WRITES {
            if has_table(t) {
                privs.extend(ps.iter().map(|p| (*t, *p, *f)));
            }
        }
    }
    for (t, p, features) in privs {
        let ok: bool = sqlx::query_scalar("SELECT has_table_privilege(format('public.%I', $1::text), $2)")
            .bind(t)
            .bind(p)
            .fetch_one(pool)
            .await?;
        if !ok {
            problems.push(SchemaProblem { kind: SchemaProblemKind::Privilege, object: format!("{p} {t}"), features: features.to_vec() });
        }
    }

    let version: Option<String> = sqlx::query_scalar::<_, Option<String>>("SELECT max(version)::text FROM schema_migrations")
        .fetch_one(pool)
        .await
        .ok()
        .flatten();
    Ok(SchemaReport::from_problems(problems, version))
}

/// Asks the background check to run again soon (e.g. after a query hit an undefined column).
static RECHECK: LazyLock<Notify> = LazyLock::new(Notify::new);

pub fn request_recheck() {
    RECHECK.notify_one();
}

/// The latest report, shared through `AppState`.
#[derive(Default)]
pub struct SchemaWatch {
    report: RwLock<Option<SchemaReport>>,
}

impl SchemaWatch {
    pub async fn report(&self) -> SchemaReport {
        self.report.read().await.clone().unwrap_or_else(SchemaReport::unchecked)
    }

    pub async fn set(&self, r: SchemaReport) {
        *self.report.write().await = Some(r);
    }
}

/// Checks at startup, retries every minute until the database answers, then re-checks every
/// 30 minutes (TeslaMate migrates on its own restarts) or soon after [`request_recheck`].
pub async fn run_background(pool: Option<PgPool>, watch: Arc<SchemaWatch>, check_writes: bool) {
    let Some(pool) = pool else { return };
    let mut last: Option<Vec<SchemaProblem>> = None;
    loop {
        let wait = match check(&pool, check_writes).await {
            Ok(r) => {
                if last.as_ref() != Some(&r.problems) {
                    log_report(&r);
                }
                last = Some(r.problems.clone());
                watch.set(r).await;
                Duration::from_secs(30 * 60)
            }
            Err(e) => {
                tracing::warn!(error = %e, "TeslaMate schema check: database not reachable; retrying in 60 s");
                Duration::from_secs(60)
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            // Debounce bursts of failing queries.
            _ = RECHECK.notified() => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}

/// [`run_background`] once the TeslaMate data is configured: at once normally, or after the
/// first-run setup switched the process to mirror mode (checked every 5 s until then).
pub async fn run_when_configured(st: crate::AppState, check_writes: bool) {
    loop {
        if let Some(p) = st.db() {
            return run_background(Some(p.clone()), st.schema.clone(), check_writes).await;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

fn log_report(r: &SchemaReport) {
    let v = r.teslamate_schema_version.as_deref().unwrap_or("unknown");
    if r.problems.is_empty() {
        tracing::info!(teslamate_schema = v, "TeslaMate schema check: ok");
    } else {
        let list: Vec<String> = r.problems.iter().map(|p| p.object.clone()).collect();
        tracing::warn!(
            teslamate_schema = v,
            missing = ?list,
            affected = ?r.affected,
            "TeslaMate schema check: {} problem(s); affected features will show an error until this is fixed",
            r.problems.len()
        );
    }
}

/// Human-readable report for `aperture schema-check`.
pub fn render(r: &SchemaReport) -> String {
    let mut s = format!(
        "TeslaMate schema version: {}\nstatus: {}\n",
        r.teslamate_schema_version.as_deref().unwrap_or("unknown"),
        match r.status {
            SchemaStatus::Ok => "ok",
            SchemaStatus::Mismatch => "MISMATCH",
            SchemaStatus::Unchecked => "unchecked",
        }
    );
    for p in &r.problems {
        s.push_str(&format!("  missing {:?}: {}  (affects {:?})\n", p.kind, p.object, p.features));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affected_is_sorted_union() {
        let r = SchemaReport::from_problems(
            vec![
                SchemaProblem { kind: SchemaProblemKind::Column, object: "positions.elevation".into(), features: vec![Map, Drives] },
                SchemaProblem { kind: SchemaProblemKind::Extension, object: "cube".into(), features: vec![Geofences, Map] },
            ],
            None,
        );
        assert_eq!(r.status, SchemaStatus::Mismatch);
        assert_eq!(r.affected, vec![Drives, Geofences, Map]);
        assert_eq!(SchemaReport::from_problems(vec![], None).status, SchemaStatus::Ok);
    }

    #[test]
    fn required_has_no_duplicates() {
        for t in REQUIRED {
            let mut c = t.columns.to_vec();
            c.sort();
            c.dedup();
            assert_eq!(c.len(), t.columns.len(), "duplicate column in {}", t.name);
        }
    }
}
