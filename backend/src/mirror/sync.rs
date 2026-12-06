//! One sync run (docs/API.md "Data source: TeslaMateApi mirror", Sync):
//! `/globalsettings` → `settings`; `/cars` → `cars`; per car `/drives` and `/charges` since
//! `synced_through − 1 day` (paged, finished only); `/updates`; then up to [`DETAILS_PER_RUN`]
//! missing details (positions / charge curves). The first runs backfill all history.

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::PgPool;

use super::{
    client::{Client, MAX_BODY, MAX_DETAIL_BODY, MirrorError},
    convert::{CarsData, ChargeData, ChargesData, DriveData, DrivesData, SettingsData, Units, UpdatesData, utc},
    store,
};

pub const PAGE_SIZE: usize = 500;
/// A safety stop for paging (500 × 400 = 200 000 rows per car and kind).
const MAX_PAGES: usize = 400;
pub const DETAILS_PER_RUN: i64 = 300;
/// Lists are re-read from this long before the newest row already mirrored.
pub const OVERLAP: TimeDelta = TimeDelta::days(1);

#[derive(Debug, Default, Clone, PartialEq)]
pub struct RunSummary {
    pub cars: usize,
    pub drives: usize,
    pub charges: usize,
    pub updates: usize,
    pub details: usize,
    pub detail_errors: usize,
    /// TeslaMate geofences mirrored (0 when the TeslaMateApi has no geofence endpoints).
    pub geofences: usize,
    /// Aperture-only geofences renumbered because TeslaMate uses their id: (old, new).
    pub renumbered_geofences: Vec<(i64, i64)>,
}

fn start_param(through: Option<DateTime<Utc>>) -> Vec<(&'static str, String)> {
    through.map(|t| ("startDate", (t - OVERLAP).format("%Y-%m-%dT%H:%M:%SZ").to_string())).into_iter().collect()
}

fn page_params(page: usize, base: &[(&'static str, String)]) -> Vec<(&'static str, String)> {
    let mut q = vec![("page", page.to_string()), ("show", PAGE_SIZE.to_string())];
    q.extend(base.iter().cloned());
    q
}

fn newest(a: Option<DateTime<Utc>>, s: &str) -> Option<DateTime<Utc>> {
    let t = utc(s).map(|n| n.and_utc());
    match (a, t) {
        (Some(a), Some(t)) => Some(a.max(t)),
        (a, t) => a.or(t),
    }
}

async fn sync_drives(c: &Client<'_>, pool: &PgPool, car: i64) -> Result<usize, MirrorError> {
    let base = start_param(store::synced_through(pool, car, "drives").await?);
    let (mut n, mut through) = (0, None);
    for page in 1..=MAX_PAGES {
        let mut d: DrivesData = c.get(&format!("/cars/{car}/drives"), &page_params(page, &base), MAX_BODY).await?;
        let u = Units::of(&d.units);
        let rows = d.drives.take().unwrap_or_default();
        let len = rows.len();
        for mut dr in rows.into_iter().filter(|d| d.finished()) {
            dr.drive_details = None;
            dr.to_metric(u);
            store::upsert_drive(pool, car, &dr).await?;
            through = newest(through, &dr.start_date);
            n += 1;
        }
        if len < PAGE_SIZE {
            break;
        }
    }
    store::set_synced_through(pool, car, "drives", through).await?;
    Ok(n)
}

async fn sync_charges(c: &Client<'_>, pool: &PgPool, car: i64) -> Result<usize, MirrorError> {
    let base = start_param(store::synced_through(pool, car, "charges").await?);
    let (mut n, mut through) = (0, None);
    for page in 1..=MAX_PAGES {
        let mut d: ChargesData = c.get(&format!("/cars/{car}/charges"), &page_params(page, &base), MAX_BODY).await?;
        let u = Units::of(&d.units);
        let rows = d.charges.take().unwrap_or_default();
        let len = rows.len();
        for mut ch in rows.into_iter().filter(|c| c.finished()) {
            ch.charge_details = None;
            ch.to_metric(u);
            if store::upsert_charge(pool, car, &ch).await? {
                n += 1;
            } else {
                tracing::debug!(charge_id = ch.charge_id, "charging session without coordinates skipped");
            }
            through = newest(through, &ch.start_date);
        }
        if len < PAGE_SIZE {
            break;
        }
    }
    store::set_synced_through(pool, car, "charges", through).await?;
    Ok(n)
}

async fn sync_updates(c: &Client<'_>, pool: &PgPool, car: i64) -> Result<usize, MirrorError> {
    let mut n = 0;
    for page in 1..=MAX_PAGES {
        let d: UpdatesData = c.get(&format!("/cars/{car}/updates"), &page_params(page, &[]), MAX_BODY).await?;
        let rows = d.updates.unwrap_or_default();
        for u in &rows {
            if store::upsert_update(pool, car, u).await? {
                n += 1;
            }
        }
        if rows.len() < PAGE_SIZE {
            break;
        }
    }
    store::set_synced_through(pool, car, "updates", None).await?;
    Ok(n)
}

/// Fetches one pending detail. `Ok(false)` = TeslaMateApi answered with an error for this
/// row (recorded; retried up to `MAX_DETAIL_ATTEMPTS` times).
async fn fetch_detail(c: &Client<'_>, pool: &PgPool, kind: &str, car: i64, id: i64) -> Result<bool, MirrorError> {
    let res = match kind {
        "drive" => match c.get::<DriveData>(&format!("/cars/{car}/drives/{id}"), &[], MAX_DETAIL_BODY).await {
            Ok(d) => match d.drive {
                Some(mut dr) if dr.drive_id == id => {
                    dr.to_metric(Units::of(&d.units));
                    store::save_drive_detail(pool, car, &dr).await?;
                    Ok(())
                }
                _ => Err(MirrorError::Upstream("detail without the drive".into())),
            },
            Err(e) => Err(e),
        },
        _ => match c.get::<ChargeData>(&format!("/cars/{car}/charges/{id}"), &[], MAX_DETAIL_BODY).await {
            Ok(d) => match d.charge {
                Some(mut ch) if ch.charge_id == id => {
                    ch.to_metric(Units::of(&d.units));
                    store::save_charge_detail(pool, car, &ch).await?;
                    Ok(())
                }
                _ => Err(MirrorError::Upstream("detail without the charge".into())),
            },
            Err(e) => Err(e),
        },
    };
    match res {
        Ok(()) => Ok(true),
        // A row-level problem: remember it and move on.
        Err(e @ (MirrorError::Api(_) | MirrorError::Upstream(_))) => {
            store::detail_failed(pool, kind, id, &e.to_string()).await?;
            Ok(false)
        }
        // Auth, network, policy: stop the run.
        Err(e) => Err(e),
    }
}

/// One full run with an already-built client.
pub async fn run(c: &Client<'_>, pool: &PgPool) -> Result<RunSummary, MirrorError> {
    let mut sum = RunSummary::default();
    let s: SettingsData = c.get("/globalsettings", &[], MAX_BODY).await?;
    if let Some(s) = s.settings {
        store::upsert_settings(pool, &s).await?;
    }
    let cars: CarsData = c.get("/cars", &[], MAX_BODY).await?;
    for car in cars.cars.unwrap_or_default() {
        if store::upsert_car(pool, &car).await? {
            sum.cars += 1;
        }
    }
    // Geofences (docs/API.md "Data source: MyTeslaMate" → Geofences): only after /cars worked, so
    // a 404 means "no geofence endpoints", not MyTeslaMate's disabled add-on.
    let geo = super::geofences::sync(c, pool).await?;
    sum.geofences = geo.upstream;
    sum.renumbered_geofences = geo.renumbered;
    for car in store::car_ids(pool).await? {
        sum.drives += sync_drives(c, pool, car).await?;
        sum.charges += sync_charges(c, pool, car).await?;
        sum.updates += sync_updates(c, pool, car).await?;
    }
    for (kind, car, id) in store::pending_details(pool, DETAILS_PER_RUN).await? {
        if fetch_detail(c, pool, &kind, car, id).await? {
            sum.details += 1;
        } else {
            sum.detail_errors += 1;
        }
    }
    // New rows get the geofence containing them, like TeslaMate would assign (docs/API.md).
    crate::db::geofences::assign_all_unassigned(pool).await?;
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_date_overlaps_one_day() {
        let t = DateTime::parse_from_rfc3339("2026-11-12T17:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(start_param(Some(t)), vec![("startDate", "2026-11-11T17:00:00Z".to_string())]);
        assert!(start_param(None).is_empty());
        assert_eq!(newest(Some(t), "2026-11-12T10:00:00-08:00"), Some(t + TimeDelta::hours(1)));
        assert_eq!(newest(None, "garbage"), None);
    }
}
