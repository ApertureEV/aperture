//! Charging sessions: list, detail (samples), cost edit and statistics.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Postgres, QueryBuilder, Row, postgres::PgRow};

use super::{Page, Place, RangeKind, decode_cursor, drives::Bucket, encode_cursor, place_cols, read_place, round};
use crate::{geo::downsample, time::Ts};

pub const MAX_SAMPLES: usize = 2000;

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct ChargeSummary {
    pub id: i64,
    pub car_id: i64,
    pub start_date: Ts,
    pub end_date: Option<Ts>,
    pub duration_min: Option<f64>,
    pub place: Place,
    pub kind: Option<&'static str>,
    pub fast_charger_brand: Option<String>,
    pub energy_added_kwh: Option<f64>,
    pub energy_used_kwh: Option<f64>,
    pub charger_efficiency: Option<f64>,
    pub start_battery_level: Option<f64>,
    pub end_battery_level: Option<f64>,
    pub start_range_km: Option<f64>,
    pub end_range_km: Option<f64>,
    pub power_max_kw: Option<f64>,
    pub outside_temp_avg: Option<f64>,
    pub cost: Option<f64>,
    pub cost_per_kwh: Option<f64>,
    /// Where `cost` came from: `teslamate` | `geofence` | `manual` | `dcfc` | `schedule`; null when no cost.
    pub cost_source: Option<&'static str>,
    /// DCFC Tracker price suggestion, if one exists for this session.
    pub price_suggestion: Option<crate::dcfc::store::SuggestionBrief>,
    /// The Tesla-billed session matched to this charge (Tesla Fleet connection), if any.
    pub tesla_bill: Option<Box<crate::fleet::store::BillBrief>>,
    /// TeslaMate's `fast_charger_type` (most common of the session's samples); used for classification only.
    #[serde(skip)]
    pub fast_charger_type: Option<String>,
    /// The charging network (see `crate::networks`); null only when `kind` is null and nothing identifies it.
    pub network: Option<crate::networks::NetworkRef>,
}

/// `[unix_ms, battery_level, charger_power_kw, charger_voltage, charger_actual_current, outside_temp]`
pub type ChargePoint = (i64, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>);

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct ChargeDetail {
    #[serde(flatten)]
    pub summary: ChargeSummary,
    /// `[unix_ms, battery_level, charger_power_kw, charger_voltage, charger_actual_current, outside_temp]`
    #[schema(value_type = Vec<Vec<Option<f64>>>)]
    pub samples: Vec<ChargePoint>,
    /// Per-segment cost when the session's geofence has an enabled schedule.
    pub cost_breakdown: Option<crate::tariff::SessionCost>,
}

#[derive(Default, Debug, Clone)]
pub struct ChargeFilter {
    pub car_id: Option<i64>,
    /// Several cars at once (garage); combines with `car_id`.
    pub car_ids: Option<Vec<i64>>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub geofence_id: Option<i64>,
    pub kind: Option<String>,
    pub charge_id: Option<i64>,
    /// Only these sessions.
    pub ids: Option<Vec<i64>>,
}

const KIND_SQL: &str = "CASE WHEN agg.n = 0 THEN NULL \
     WHEN agg.fc_present OR COALESCE(agg.phases, 0) = 0 THEN 'dc' ELSE 'ac' END";

fn select_sql(rk: RangeKind) -> String {
    let r = rk.col();
    format!(
        "SELECT cp.id::int8 AS id, cp.car_id::int8 AS car_id, cp.start_date, cp.end_date, \
         cp.duration_min::float8 AS duration_min, {place}, \
         {KIND_SQL} AS kind, agg.brand AS fast_charger_brand, agg.ftype AS fast_charger_type, \
         cp.charge_energy_added::float8 AS energy_added, cp.charge_energy_used::float8 AS energy_used, \
         cp.start_battery_level::float8 AS start_battery_level, cp.end_battery_level::float8 AS end_battery_level, \
         cp.start_{r}_range_km::float8 AS start_range_km, cp.end_{r}_range_km::float8 AS end_range_km, \
         agg.power_max AS power_max, cp.outside_temp_avg::float8 AS outside_temp_avg, cp.cost::float8 AS cost, \
         COALESCE(cs.free_supercharging, false) AS free_supercharging, \
         (g.cost_per_unit IS NOT NULL OR g.session_fee IS NOT NULL) AS geofence_priced \
         FROM charging_processes cp \
         JOIN cars c ON c.id = cp.car_id \
         LEFT JOIN car_settings cs ON cs.id = c.settings_id \
         LEFT JOIN addresses a ON a.id = cp.address_id \
         LEFT JOIN geofences g ON g.id = cp.geofence_id \
         LEFT JOIN positions p ON p.id = cp.position_id \
         LEFT JOIN LATERAL ( \
           SELECT count(*) AS n, bool_or(ch.fast_charger_present) AS fc_present, \
                  max(ch.charger_phases) AS phases, \
                  mode() WITHIN GROUP (ORDER BY NULLIF(ch.fast_charger_brand, '<invalid>')) AS brand, \
                  mode() WITHIN GROUP (ORDER BY NULLIF(ch.fast_charger_type, '<invalid>')) AS ftype, \
                  max(ch.charger_power)::float8 AS power_max \
           FROM charges ch WHERE ch.charging_process_id = cp.id AND ch.charger_power > 0 \
         ) agg ON true \
         WHERE true",
        place = place_cols("a", "g", "p", "p_"),
    )
}

fn push_filter(qb: &mut QueryBuilder<Postgres>, f: &ChargeFilter) {
    if let Some(id) = f.car_id {
        qb.push(" AND cp.car_id = ").push_bind(id);
    }
    if let Some(ids) = &f.car_ids {
        qb.push(" AND cp.car_id = ANY(").push_bind(ids.clone()).push(")");
    }
    if let Some(id) = f.charge_id {
        qb.push(" AND cp.id = ").push_bind(id);
    }
    if let Some(ids) = &f.ids {
        qb.push(" AND cp.id = ANY(").push_bind(ids.clone()).push(")");
    }
    if let Some(t) = f.from {
        qb.push(" AND cp.start_date >= ").push_bind(t.naive_utc());
    }
    if let Some(t) = f.to {
        qb.push(" AND cp.start_date < ").push_bind(t.naive_utc());
    }
    if let Some(g) = f.geofence_id {
        qb.push(" AND cp.geofence_id = ").push_bind(g);
    }
    if let Some(k) = &f.kind {
        qb.push(format!(" AND ({KIND_SQL}) = ")).push_bind(k.clone());
    }
}

/// Extra data needed for cost recalculation.
#[derive(Clone, Debug)]
pub struct ChargeCostInfo {
    pub fast_charger_type: Option<String>,
    pub free_supercharging: bool,
}

fn read(row: &PgRow) -> Result<(ChargeSummary, NaiveDateTime, ChargeCostInfo), sqlx::Error> {
    let start: NaiveDateTime = row.try_get("start_date")?;
    let added: Option<f64> = row.try_get("energy_added")?;
    let used: Option<f64> = row.try_get("energy_used")?;
    let cost: Option<f64> = row.try_get("cost")?;
    let kind: Option<String> = row.try_get("kind")?;
    let geofence_priced: Option<bool> = row.try_get("geofence_priced")?;
    let ftype: Option<String> = row.try_get("fast_charger_type")?;
    let free: bool = row.try_get("free_supercharging")?;
    // Free Supercharging is TeslaMate's own rule; a priced geofence is the tariff; otherwise TeslaMate/import.
    // Refined to `manual`/`dcfc` by `dcfc::store::annotate`.
    let cost_source = cost.map(|_| {
        if free && crate::cost::is_tesla_fast_charger_type(ftype.as_deref()) {
            "teslamate"
        } else if geofence_priced == Some(true) {
            "geofence"
        } else {
            "teslamate"
        }
    });
    Ok((
        ChargeSummary {
            id: row.try_get("id")?,
            car_id: row.try_get("car_id")?,
            start_date: Ts::from_naive(start),
            end_date: crate::time::opt(row.try_get("end_date")?),
            duration_min: row.try_get("duration_min")?,
            place: read_place(row, "p_")?,
            kind: match kind.as_deref() {
                Some("dc") => Some("dc"),
                Some("ac") => Some("ac"),
                _ => None,
            },
            fast_charger_brand: row.try_get("fast_charger_brand")?,
            energy_added_kwh: added,
            energy_used_kwh: used,
            charger_efficiency: match (added, used) {
                (Some(a), Some(u)) if u > 0.0 => Some(round((a / u).min(1.0), 4)),
                _ => None,
            },
            start_battery_level: row.try_get("start_battery_level")?,
            end_battery_level: row.try_get("end_battery_level")?,
            start_range_km: row.try_get("start_range_km")?,
            end_range_km: row.try_get("end_range_km")?,
            power_max_kw: row.try_get("power_max")?,
            outside_temp_avg: row.try_get("outside_temp_avg")?,
            cost,
            cost_per_kwh: match (cost, added) {
                (Some(c), Some(a)) if a > 0.0 => Some(round(c / a, 4)),
                _ => None,
            },
            cost_source,
            price_suggestion: None,
            tesla_bill: None,
            fast_charger_type: ftype.clone(),
            network: None,
        },
        start,
        ChargeCostInfo { fast_charger_type: ftype, free_supercharging: free },
    ))
    .map(|(mut c, start, info)| {
        // Best effort before annotation (rules 2/4/5); `dcfc::store::annotate` classifies again.
        c.network = crate::networks::classify(&c);
        (c, start, info)
    })
}

/// `app`: Aperture's database, for the cost source / price suggestion / Tesla bill annotations
/// (read separately and merged by charge id; none without it).
pub async fn list(
    pool: &PgPool,
    app: Option<&crate::appdb::AppDb>,
    rk: RangeKind,
    f: &ChargeFilter,
    limit: i64,
    cursor: Option<&str>,
) -> Result<Page<ChargeSummary>, sqlx::Error> {
    let mut qb = QueryBuilder::new(select_sql(rk));
    push_filter(&mut qb, f);
    if let Some((ts, id)) = cursor.and_then(decode_cursor) {
        qb.push(" AND (cp.start_date, cp.id) < (").push_bind(ts).push(", ").push_bind(id).push(")");
    }
    qb.push(" ORDER BY cp.start_date DESC, cp.id DESC LIMIT ").push_bind(limit + 1);
    let rows = qb.build().fetch_all(pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    let mut last = None;
    for row in rows.iter().take(limit as usize) {
        let (c, start, _) = read(row)?;
        last = Some(encode_cursor(start, c.id));
        items.push(c);
    }
    let next_cursor = if rows.len() as i64 > limit { last } else { None };
    if let Some(app) = app {
        crate::dcfc::store::annotate(app, &mut items).await;
    }
    Ok(Page { items, next_cursor })
}

pub async fn all_with_cost_info(
    pool: &PgPool,
    rk: RangeKind,
    f: &ChargeFilter,
) -> Result<Vec<(ChargeSummary, ChargeCostInfo)>, sqlx::Error> {
    let mut qb = QueryBuilder::new(select_sql(rk));
    push_filter(&mut qb, f);
    qb.push(" ORDER BY cp.start_date");
    let rows = qb.build().fetch_all(pool).await?;
    rows.iter().map(|r| read(r).map(|(c, _, i)| (c, i))).collect()
}

pub async fn all(pool: &PgPool, rk: RangeKind, f: &ChargeFilter) -> Result<Vec<ChargeSummary>, sqlx::Error> {
    Ok(all_with_cost_info(pool, rk, f).await?.into_iter().map(|x| x.0).collect())
}

/// One session, annotated like [`list`] when `app` is given.
pub async fn get(pool: &PgPool, app: Option<&crate::appdb::AppDb>, rk: RangeKind, id: i64) -> Result<Option<ChargeSummary>, sqlx::Error> {
    let f = ChargeFilter { charge_id: Some(id), ..Default::default() };
    let mut one: Vec<ChargeSummary> = all(pool, rk, &f).await?.into_iter().take(1).collect();
    if let Some(app) = app {
        crate::dcfc::store::annotate(app, &mut one).await;
    }
    Ok(one.into_iter().next())
}

pub async fn last(pool: &PgPool, app: Option<&crate::appdb::AppDb>, rk: RangeKind, car_id: i64) -> Result<Option<ChargeSummary>, sqlx::Error> {
    let page = list(pool, app, rk, &ChargeFilter { car_id: Some(car_id), ..Default::default() }, 1, None).await?;
    Ok(page.items.into_iter().next())
}

pub async fn samples(pool: &PgPool, charge_id: i64) -> Result<Vec<ChargePoint>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT date, battery_level::float8 AS battery_level, charger_power::float8 AS charger_power, \
         charger_voltage::float8 AS charger_voltage, charger_actual_current::float8 AS charger_actual_current, \
         outside_temp::float8 AS outside_temp \
         FROM charges WHERE charging_process_id = $1 ORDER BY date",
    )
    .bind(charge_id)
    .fetch_all(pool)
    .await?;
    let mut pts = Vec::with_capacity(rows.len());
    for r in &rows {
        let date: NaiveDateTime = r.try_get("date")?;
        pts.push((
            date.and_utc().timestamp_millis(),
            r.try_get("battery_level")?,
            r.try_get("charger_power")?,
            r.try_get("charger_voltage")?,
            r.try_get("charger_actual_current")?,
            r.try_get("outside_temp")?,
        ));
    }
    Ok(downsample(&pts, MAX_SAMPLES))
}

/// Whether the session exists.
pub async fn exists(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM charging_processes WHERE id = $1)").bind(id).fetch_one(pool).await
}

/// Sets the cost of one session. Returns false if it does not exist.
pub async fn set_cost(pool: &PgPool, id: i64, cost: Option<f64>) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2")
        .bind(cost.map(|c| round(c, 2)))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

/// Median of `energy_added / ΔSoC × 100` over the last 20 sessions with ΔSoC ≥ 20 %.
pub async fn battery_capacity_kwh(pool: &PgPool, car_id: i64) -> Result<Option<f64>, sqlx::Error> {
    let rows: Vec<(f64, f64)> = sqlx::query_as(
        "SELECT charge_energy_added::float8, (end_battery_level - start_battery_level)::float8 \
         FROM charging_processes \
         WHERE car_id = $1 AND end_date IS NOT NULL AND charge_energy_added > 0 \
           AND end_battery_level - start_battery_level >= 20 \
         ORDER BY end_date DESC LIMIT 20",
    )
    .bind(car_id)
    .fetch_all(pool)
    .await?;
    Ok(capacity_estimate(&rows))
}

pub fn capacity_estimate(rows: &[(f64, f64)]) -> Option<f64> {
    let mut v: Vec<f64> = rows
        .iter()
        .filter(|(_, d)| *d >= 20.0)
        .map(|(kwh, d)| kwh / d * 100.0)
        .filter(|c| c.is_finite() && *c > 0.0)
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    let m = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
    Some(round(m, 1))
}

// --------------------------------------------------------------------- stats

#[derive(Serialize, Debug, Default, utoipa::ToSchema)]
pub struct ChargeTotals {
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub energy_used_kwh: f64,
    pub cost: Option<f64>,
    pub avg_cost_per_kwh: Option<f64>,
    pub charger_efficiency: Option<f64>,
    pub duration_min: f64,
    pub ac_kwh: f64,
    pub dc_kwh: f64,
    pub free_kwh: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct ChargeBucket {
    pub start: Ts,
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub ac_kwh: f64,
    pub dc_kwh: f64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct ByLocation {
    pub geofence_id: Option<i64>,
    pub name: String,
    pub sessions: u64,
    pub energy_added_kwh: f64,
    pub cost: Option<f64>,
    pub cost_per_kwh: Option<f64>,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct SocCount {
    pub soc: f64,
    pub count: u64,
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct ChargeStats {
    pub totals: ChargeTotals,
    pub buckets: Vec<ChargeBucket>,
    pub by_location: Vec<ByLocation>,
    pub soc_start_histogram: Vec<SocCount>,
    pub soc_end_histogram: Vec<SocCount>,
}

fn add_opt(acc: &mut Option<f64>, v: Option<f64>) {
    if let Some(v) = v {
        *acc = Some(acc.unwrap_or(0.0) + v);
    }
}

fn soc_hist(values: impl Iterator<Item = f64>) -> Vec<SocCount> {
    let mut m: BTreeMap<i64, u64> = BTreeMap::new();
    for v in values {
        let b = ((v / 10.0).floor() as i64 * 10).clamp(0, 100);
        *m.entry(b).or_default() += 1;
    }
    m.into_iter().map(|(soc, count)| SocCount { soc: soc as f64, count }).collect()
}

pub fn compute_stats(charges: &[ChargeSummary], bucket: Bucket) -> ChargeStats {
    let mut t = ChargeTotals::default();
    // energy/cost of sessions with a known cost, for avg cost per kWh
    let (mut priced_kwh, mut priced_cost) = (0.0, 0.0);
    let (mut eff_added, mut eff_used) = (0.0, 0.0);
    let mut buckets: BTreeMap<DateTime<Utc>, ChargeBucket> = BTreeMap::new();
    let mut locs: HashMap<(Option<i64>, String), (ByLocation, f64, f64)> = HashMap::new();

    for c in charges {
        let added = c.energy_added_kwh.unwrap_or(0.0).max(0.0);
        t.sessions += 1;
        t.energy_added_kwh += added;
        t.energy_used_kwh += c.energy_used_kwh.unwrap_or(0.0).max(0.0);
        t.duration_min += c.duration_min.unwrap_or(0.0);
        add_opt(&mut t.cost, c.cost);
        if let Some(cost) = c.cost
            && added > 0.0
        {
            priced_kwh += added;
            priced_cost += cost;
        }
        if let (Some(a), Some(u)) = (c.energy_added_kwh, c.energy_used_kwh)
            && a > 0.0
            && u > 0.0
        {
            eff_added += a;
            eff_used += u;
        }
        match c.kind {
            Some("ac") => t.ac_kwh += added,
            Some("dc") => t.dc_kwh += added,
            _ => {}
        }
        if c.cost == Some(0.0) {
            t.free_kwh += added;
        }

        let key = bucket.start(c.start_date.0);
        let b = buckets.entry(key).or_insert_with(|| ChargeBucket {
            start: Ts(key),
            sessions: 0,
            energy_added_kwh: 0.0,
            cost: None,
            ac_kwh: 0.0,
            dc_kwh: 0.0,
        });
        b.sessions += 1;
        b.energy_added_kwh += added;
        add_opt(&mut b.cost, c.cost);
        match c.kind {
            Some("ac") => b.ac_kwh += added,
            Some("dc") => b.dc_kwh += added,
            _ => {}
        }

        let name = c
            .place
            .geofence_name
            .clone()
            .or_else(|| c.place.address.clone())
            .unwrap_or_else(|| "Unknown".into());
        let key = (c.place.geofence_id, if c.place.geofence_id.is_some() { String::new() } else { name.clone() });
        let (l, lkwh, lcost) = locs.entry(key).or_insert_with(|| {
            (
                ByLocation { geofence_id: c.place.geofence_id, name, sessions: 0, energy_added_kwh: 0.0, cost: None, cost_per_kwh: None },
                0.0,
                0.0,
            )
        });
        l.sessions += 1;
        l.energy_added_kwh += added;
        add_opt(&mut l.cost, c.cost);
        if let Some(cost) = c.cost
            && added > 0.0
        {
            *lkwh += added;
            *lcost += cost;
        }
    }

    t.avg_cost_per_kwh = (priced_kwh > 0.0).then(|| round(priced_cost / priced_kwh, 4));
    t.charger_efficiency = (eff_used > 0.0).then(|| round((eff_added / eff_used).min(1.0), 4));
    t.energy_added_kwh = round(t.energy_added_kwh, 2);
    t.energy_used_kwh = round(t.energy_used_kwh, 2);
    t.cost = t.cost.map(|c| round(c, 2));
    t.ac_kwh = round(t.ac_kwh, 2);
    t.dc_kwh = round(t.dc_kwh, 2);
    t.free_kwh = round(t.free_kwh, 2);

    let mut by_location: Vec<ByLocation> = locs
        .into_values()
        .map(|(mut l, kwh, cost)| {
            l.cost_per_kwh = (kwh > 0.0).then(|| round(cost / kwh, 4));
            l.energy_added_kwh = round(l.energy_added_kwh, 2);
            l.cost = l.cost.map(|c| round(c, 2));
            l
        })
        .collect();
    by_location.sort_by(|a, b| b.energy_added_kwh.total_cmp(&a.energy_added_kwh).then(a.name.cmp(&b.name)));
    by_location.truncate(15);

    ChargeStats {
        totals: t,
        buckets: buckets
            .into_values()
            .map(|mut b| {
                b.energy_added_kwh = round(b.energy_added_kwh, 2);
                b.ac_kwh = round(b.ac_kwh, 2);
                b.dc_kwh = round(b.dc_kwh, 2);
                b.cost = b.cost.map(|c| round(c, 2));
                b
            })
            .collect(),
        by_location,
        soc_start_histogram: soc_hist(charges.iter().filter_map(|c| c.start_battery_level)),
        soc_end_histogram: soc_hist(charges.iter().filter_map(|c| c.end_battery_level)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity() {
        assert_eq!(capacity_estimate(&[]), None);
        assert_eq!(capacity_estimate(&[(30.0, 10.0)]), None, "ΔSoC < 20 ignored");
        assert_eq!(capacity_estimate(&[(37.5, 50.0)]), Some(75.0));
        assert_eq!(capacity_estimate(&[(37.5, 50.0), (15.0, 20.0), (40.0, 50.0)]), Some(75.0));
        assert_eq!(capacity_estimate(&[(37.5, 50.0), (40.0, 50.0)]), Some(77.5));
    }

    #[test]
    fn histogram() {
        let h = soc_hist([5.0, 15.0, 19.0, 100.0].into_iter());
        let v: Vec<(f64, u64)> = h.iter().map(|s| (s.soc, s.count)).collect();
        assert_eq!(v, vec![(0.0, 1), (10.0, 2), (100.0, 1)]);
    }
}
