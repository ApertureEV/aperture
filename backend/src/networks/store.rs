//! Database side of charging networks: classified sessions of a window and binned charge samples.

use std::collections::HashMap;

use sqlx::PgPool;

use crate::db::{
    RangeKind,
    charges::{self, ChargeFilter, ChargeSummary},
};

/// Every session matching `f` (oldest first), annotated from Aperture's database (Tesla bill, DCFC
/// suggestion) when there is one, and classified.
pub async fn classified(
    pool: &PgPool,
    app: Option<&crate::appdb::AppDb>,
    rk: RangeKind,
    f: &ChargeFilter,
) -> Result<Vec<ChargeSummary>, sqlx::Error> {
    let mut all = charges::all(pool, rk, f).await?;
    match app {
        Some(app) => crate::dcfc::store::annotate(app, &mut all).await,
        None => all.iter_mut().for_each(|c| c.network = crate::networks::classify(c)),
    }
    Ok(all)
}

/// Mean `charger_power` per session and 2 % SoC bin (samples with `charger_power > 0` and a
/// battery level), ascending SoC: `charge_id → [(soc bin, kW)]`.
pub async fn curve_bins(pool: &PgPool, ids: &[i64]) -> Result<HashMap<i64, Vec<(f64, f64)>>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(i64, f64, f64)> = sqlx::query_as(
        "SELECT charging_process_id::int8, (floor(battery_level / 2.0) * 2)::float8 AS soc, avg(charger_power)::float8 \
         FROM charges \
         WHERE charging_process_id = ANY($1) AND charger_power > 0 AND battery_level IS NOT NULL \
         GROUP BY 1, 2 ORDER BY 1, 2",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<(f64, f64)>> = HashMap::new();
    for (id, soc, kw) in rows {
        out.entry(id).or_default().push((soc, kw));
    }
    Ok(out)
}
