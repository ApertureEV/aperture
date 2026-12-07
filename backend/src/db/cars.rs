//! Cars and per-car summaries.

use serde::Serialize;

use crate::garage::{self, ProviderId};
use sqlx::{PgPool, Row};

use super::{
    RangeKind,
    charges::{self, ChargeSummary},
    drives::{self, DriveSummary},
    round,
};

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct Car {
    pub id: i64,
    pub name: Option<String>,
    pub model: Option<String>,
    pub trim_badging: Option<String>,
    /// Masked: `vehicle::vin::mask` (the full VIN is never returned).
    pub vin: Option<String>,
    pub efficiency: Option<f64>,
    pub exterior_color: Option<String>,
    pub wheel_type: Option<String>,
    pub free_supercharging: bool,
    pub battery_capacity_kwh: Option<f64>,
    /// Which data provider records this car.
    pub source: ProviderId,
    /// Aperture-owned nickname (`aperture.vehicle_profiles`; never written to TeslaMate).
    pub nickname: Option<String>,
    /// Aperture-owned free-text note.
    pub note: Option<String>,
    /// What the UI shows: nickname, else name, else `Car {id}`.
    pub label: String,
}

pub async fn list(pool: &PgPool) -> Result<Vec<Car>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT c.id::int8 AS id, c.name, c.model, c.trim_badging, c.vin, \
         c.exterior_color, c.wheel_type, COALESCE(s.free_supercharging, false) AS free_supercharging \
         FROM cars c LEFT JOIN car_settings s ON s.id = c.settings_id \
         ORDER BY c.display_priority, c.id",
    )
    .fetch_all(pool)
    .await?;
    let source = ProviderId::Teslamate;
    let mut cars = Vec::with_capacity(rows.len());
    for r in rows {
        let id: i64 = r.try_get("id")?;
        let name: Option<String> = r.try_get("name")?;
        cars.push(Car {
            id,
            // Aperture-owned fields: `garage::apply_profiles` fills them from Aperture's database.
            label: garage::label(None, name.as_deref(), id),
            name,
            model: r.try_get("model")?,
            trim_badging: r.try_get("trim_badging")?,
            // Never return the full VIN (docs/API.md).
            vin: r.try_get::<Option<String>, _>("vin")?.map(|v| crate::vehicle::vin::mask(&v)),
            efficiency: efficiency(pool, id).await?,
            exterior_color: r.try_get("exterior_color")?,
            wheel_type: r.try_get("wheel_type")?,
            free_supercharging: r.try_get("free_supercharging")?,
            battery_capacity_kwh: charges::battery_capacity_kwh(pool, id).await?,
            source,
            nickname: None,
            note: None,
        });
    }
    Ok(cars)
}

/// Smallest rated-range gain (km) a charge needs before its kWh/km ratio counts.
const MIN_EFFICIENCY_RANGE_KM: f64 = 20.0;
/// Plausible kWh per rated km for any Tesla; ratios outside are data glitches.
const EFFICIENCY_BOUNDS: (f64, f64) = (0.08, 0.40);

/// The car's energy per rated km (kWh/km), used to turn range lost into energy.
///
/// 1. TeslaMate's `cars.efficiency`. TeslaMate sets it only once two charges that ended at
///    ≤ 95 % agree, so it stays NULL for new installs and for cars always charged to 100 %
///    (common on LFP packs).
/// 2. Until then: the median `charge_energy_added / rated range gained` over this car's
///    charges (the same ratio TeslaMate uses, without the 95 % cap).
/// 3. Else the vehicle spec's rated Wh/km (usable kWh / EPA range).
pub async fn efficiency(pool: &PgPool, car_id: i64) -> Result<Option<f64>, sqlx::Error> {
    let row: Option<(Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT c.efficiency::float8, \
           (SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY x.r) FROM ( \
              SELECT cp.charge_energy_added::float8 / (cp.end_rated_range_km - cp.start_rated_range_km)::float8 AS r \
              FROM charging_processes cp \
              WHERE cp.car_id = c.id AND cp.charge_energy_added > 0 \
                AND cp.end_rated_range_km - cp.start_rated_range_km >= $2 \
            ) x WHERE x.r BETWEEN $3 AND $4) \
         FROM cars c WHERE c.id = $1",
    )
    .bind(car_id)
    .bind(MIN_EFFICIENCY_RANGE_KM)
    .bind(EFFICIENCY_BOUNDS.0)
    .bind(EFFICIENCY_BOUNDS.1)
    .fetch_optional(pool)
    .await?;
    let Some((teslamate, derived)) = row else {
        return Ok(None);
    };
    let valid = |e: &f64| e.is_finite() && *e > 0.0;
    if let Some(e) = teslamate.filter(valid).or(derived.filter(valid)) {
        return Ok(Some(e));
    }
    // Offline VIN → spec match; the NHTSA cache (Aperture's database) is not needed for it.
    let spec = crate::vehicle::profile(pool, None, car_id).await?.and_then(|p| p.spec).and_then(|s| s.rated_wh_km);
    Ok(spec.map(|w| w / 1000.0).filter(valid))
}

pub async fn exists(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, i32>("SELECT 1 FROM cars WHERE id = $1").bind(id).fetch_optional(pool).await?.is_some())
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Lifetime {
    pub distance_km: f64,
    pub drives: i64,
    pub energy_used_kwh: f64,
    pub charges: i64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub efficiency_wh_km: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Last30d {
    pub distance_km: f64,
    pub drives: i64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub efficiency_wh_km: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct CarSummary {
    pub car_id: i64,
    pub odometer_km: Option<f64>,
    pub lifetime: Lifetime,
    pub last_30d: Last30d,
    pub last_drive: Option<DriveSummary>,
    pub last_charge: Option<ChargeSummary>,
}

#[derive(Default)]
struct Agg {
    distance: f64,
    drives: i64,
    energy: f64,
    eff_km: f64,
    eff_kwh: f64,
    charges: i64,
    added: f64,
    cost: Option<f64>,
}

async fn aggregate(pool: &PgPool, rk: RangeKind, car_ids: &[i64], since_days: Option<i64>) -> Result<Agg, sqlx::Error> {
    let r = rk.col();
    let since = since_days.map(|d| (chrono::Utc::now() - chrono::Duration::days(d)).naive_utc());
    // Each car's own efficiency (`efficiency`: TeslaMate's, else derived, else the spec's).
    let mut effs: Vec<Option<f64>> = Vec::with_capacity(car_ids.len());
    for &id in car_ids {
        effs.push(efficiency(pool, id).await?);
    }
    let drive_row = sqlx::query(sqlf!(
        "WITH d AS ( \
           SELECT d.distance::float8 AS km, \
                  (d.start_{r}_range_km - d.end_{r}_range_km)::float8 * e.eff AS kwh \
           FROM drives d JOIN unnest($1::int8[], $3::float8[]) AS e(car_id, eff) ON e.car_id = d.car_id \
           WHERE ($2::timestamp IS NULL OR d.start_date >= $2) \
         ) SELECT COALESCE(sum(km), 0)::float8 AS distance, count(*)::int8 AS drives, \
           COALESCE(sum(kwh), 0)::float8 AS energy, \
           COALESCE(sum(km) FILTER (WHERE kwh IS NOT NULL AND km > 0), 0)::float8 AS eff_km, \
           COALESCE(sum(kwh) FILTER (WHERE kwh IS NOT NULL AND km > 0), 0)::float8 AS eff_kwh FROM d"
    ))
    .bind(car_ids)
    .bind(since)
    .bind(&effs)
    .fetch_one(pool)
    .await?;
    let charge_row = sqlx::query(
        "SELECT count(*)::int8 AS n, COALESCE(sum(GREATEST(charge_energy_added, 0)), 0)::float8 AS added, \
         sum(cost)::float8 AS cost \
         FROM charging_processes WHERE car_id = ANY($1) AND ($2::timestamp IS NULL OR start_date >= $2)",
    )
    .bind(car_ids)
    .bind(since)
    .fetch_one(pool)
    .await?;
    Ok(Agg {
        distance: drive_row.try_get("distance")?,
        drives: drive_row.try_get("drives")?,
        energy: drive_row.try_get("energy")?,
        eff_km: drive_row.try_get("eff_km")?,
        eff_kwh: drive_row.try_get("eff_kwh")?,
        charges: charge_row.try_get("n")?,
        added: charge_row.try_get("added")?,
        cost: charge_row.try_get("cost")?,
    })
}

impl Agg {
    fn add(&mut self, o: &Agg) {
        self.distance += o.distance;
        self.drives += o.drives;
        self.energy += o.energy;
        self.eff_km += o.eff_km;
        self.eff_kwh += o.eff_kwh;
        self.charges += o.charges;
        self.added += o.added;
        self.cost = match (self.cost, o.cost) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };
    }
}

fn lifetime(a: &Agg) -> Lifetime {
    Lifetime {
        distance_km: round(a.distance, 2),
        drives: a.drives,
        energy_used_kwh: round(a.energy, 2),
        charges: a.charges,
        energy_added_kwh: round(a.added, 2),
        cost: a.cost.map(|c| round(c, 2)),
        efficiency_wh_km: eff(a),
    }
}

fn last30(a: &Agg) -> Last30d {
    Last30d {
        distance_km: round(a.distance, 2),
        drives: a.drives,
        energy_added_kwh: round(a.added, 2),
        cost: a.cost.map(|c| round(c, 2)),
        efficiency_wh_km: eff(a),
    }
}

async fn odometer(pool: &PgPool, car_id: i64) -> Result<Option<f64>, sqlx::Error> {
    let o: Option<f64> = sqlx::query_scalar("SELECT odometer::float8 FROM positions WHERE car_id = $1 ORDER BY date DESC LIMIT 1")
        .bind(car_id)
        .fetch_optional(pool)
        .await?
        .flatten();
    Ok(o.map(|o| round(o, 1)))
}

fn eff(a: &Agg) -> Option<f64> {
    (a.eff_km > 0.5).then(|| round(a.eff_kwh * 1000.0 / a.eff_km, 1))
}

pub async fn summary(pool: &PgPool, app: Option<&crate::appdb::AppDb>, rk: RangeKind, car_id: i64) -> Result<CarSummary, sqlx::Error> {
    let odometer_km = odometer(pool, car_id).await?;
    let life = aggregate(pool, rk, &[car_id], None).await?;
    let month = aggregate(pool, rk, &[car_id], Some(30)).await?;
    Ok(CarSummary {
        car_id,
        odometer_km,
        lifetime: lifetime(&life),
        last_30d: last30(&month),
        last_drive: drives::last(pool, rk, car_id).await?,
        last_charge: charges::last(pool, app, rk, car_id).await?,
    })
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageCarSummary {
    pub car_id: i64,
    pub odometer_km: Option<f64>,
    pub lifetime: Lifetime,
    pub last_30d: Last30d,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct GarageSummary {
    /// The cars included, in `Car[]` order.
    pub car_ids: Vec<i64>,
    /// Sums over the cars; efficiency is distance-weighted; cost is null only when every car's is.
    pub lifetime: Lifetime,
    pub last_30d: Last30d,
    /// One per included car, same order as `car_ids`.
    pub cars: Vec<GarageCarSummary>,
}

/// Lifetime and last-30-days totals over `car_ids` (already validated), combined and per car.
pub async fn garage_summary(pool: &PgPool, rk: RangeKind, car_ids: &[i64]) -> Result<GarageSummary, sqlx::Error> {
    let (mut life, mut month) = (Agg::default(), Agg::default());
    let mut cars = Vec::with_capacity(car_ids.len());
    for &id in car_ids {
        let l = aggregate(pool, rk, &[id], None).await?;
        let m = aggregate(pool, rk, &[id], Some(30)).await?;
        cars.push(GarageCarSummary { car_id: id, odometer_km: odometer(pool, id).await?, lifetime: lifetime(&l), last_30d: last30(&m) });
        life.add(&l);
        month.add(&m);
    }
    Ok(GarageSummary { car_ids: car_ids.to_vec(), lifetime: lifetime(&life), last_30d: last30(&month), cars })
}
