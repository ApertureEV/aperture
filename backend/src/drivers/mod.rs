//! Drivers: groundwork for a future clock-in / clock-out system.
//!
//! Drivers are profiles (data the owner manages), not login accounts: nothing here touches
//! authentication. Assignments say which driver had which car for which time span. Stored in
//! Aperture's own schema (`aperture.drivers`, `aperture.driver_assignments`), never in TeslaMate.

pub mod store;

use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Mutex;

use self::store::{AssignmentRow, DriverRow};

/// Which data provider records the car (stored as text; see `ProviderId`).
pub const SOURCE_TESLAMATE: &str = "teslamate";

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct Driver {
    pub id: i64,
    pub name: String,
    pub note: Option<String>,
    /// Reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today.
    pub login: Option<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// The open assignment (clocked in), if any.
    pub current: Option<DriverAssignment>,
}

#[derive(Serialize, Debug, Clone, utoipa::ToSchema)]
pub struct DriverAssignment {
    pub id: i64,
    pub driver_id: i64,
    pub car_id: i64,
    /// Which data provider records the car.
    pub source: crate::garage::ProviderId,
    pub start: DateTime<Utc>,
    /// `null` = still clocked in.
    pub end: Option<DateTime<Utc>>,
    pub note: Option<String>,
    /// The authenticated user who recorded it.
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct CarDriver {
    pub car_id: i64,
    pub at: DateTime<Utc>,
    pub driver: Option<Driver>,
    pub assignment: Option<DriverAssignment>,
}

impl From<AssignmentRow> for DriverAssignment {
    fn from(r: AssignmentRow) -> Self {
        Self {
            id: r.id,
            driver_id: r.driver_id,
            car_id: r.car_id,
            // Only TeslaMate cars can be assigned today (rows are written with SOURCE_TESLAMATE).
            source: crate::garage::ProviderId::Teslamate,
            start: r.start_at,
            end: r.end_at,
            note: r.note,
            created_by: r.created_by,
            created_at: r.created_at,
        }
    }
}

impl Driver {
    pub fn new(r: DriverRow, current: Option<DriverAssignment>) -> Self {
        Self {
            id: r.id,
            name: r.name,
            note: r.note,
            login: r.login,
            active: r.active,
            created_at: r.created_at,
            updated_at: r.updated_at,
            current,
        }
    }
}

static READY: AtomicBool = AtomicBool::new(false);
static INIT: Mutex<()> = Mutex::const_new(());

/// Creates the tables once per process (with `APERTURE_NO_MIGRATE` only checks that they exist).
pub async fn ensure_schema(pool: &PgPool, no_migrate: bool) -> bool {
    if READY.load(Ordering::Acquire) {
        return true;
    }
    let _g = INIT.lock().await;
    if READY.load(Ordering::Acquire) {
        return true;
    }
    let ok = if no_migrate {
        sqlx::query("SELECT 1 FROM aperture.drivers LIMIT 1").execute(pool).await.is_ok()
            && sqlx::query("SELECT 1 FROM aperture.driver_assignments LIMIT 1").execute(pool).await.is_ok()
    } else {
        match store::ensure_schema(pool).await {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "could not create the driver tables; drivers are unavailable");
                false
            }
        }
    };
    READY.store(ok, Ordering::Release);
    ok
}

/// `rows` with their open assignments attached.
pub async fn with_current(pool: &PgPool, rows: Vec<DriverRow>) -> Result<Vec<Driver>, sqlx::Error> {
    let mut open = store::open_assignments(pool).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let cur = open.iter().position(|a| a.driver_id == r.id).map(|i| open.swap_remove(i).into());
            Driver::new(r, cur)
        })
        .collect())
}

pub async fn driver_view(pool: &PgPool, row: DriverRow) -> Result<Driver, sqlx::Error> {
    let cur = store::open_assignment_of(pool, row.id).await?.map(Into::into);
    Ok(Driver::new(row, cur))
}
