//! Aperture-owned tables for the Tesla Fleet connection (schema `aperture`), plus its one
//! TeslaMate write: `charging_processes.cost` of a matched session (with
//! `aperture.cost_sources(source = 'tesla')`), never over a manual cost unless allowed.
//! The `aperture.*` tables live in Aperture's database ([`AppDb`]); TeslaMate's rows are
//! queried separately (no cross-database join).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row, postgres::PgRow};

use super::{
    history::BillSession,
    matcher::{self, Bill, Candidate, Outcome},
};
use crate::{
    appdb::{AppDb, CommitOrder, Tx2},
    db::charges::ChargeSummary,
    time::Ts,
};

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.tesla_charging_sessions (
        id text PRIMARY KEY,
        car_id bigint,
        start_at timestamptz NOT NULL,
        end_at timestamptz,
        site_name text,
        location text,
        total numeric(14,2),
        currency text,
        energy_kwh double precision,
        minutes double precision,
        fees jsonb NOT NULL DEFAULT '[]',
        raw jsonb NOT NULL,
        has_invoice boolean NOT NULL DEFAULT false,
        charge_id bigint,
        score double precision,
        status text NOT NULL DEFAULT 'unmatched'
            CHECK (status IN ('applied', 'matched', 'unmatched', 'ambiguous', 'skipped_manual', 'needs_fx', 'no_car')),
        applied_cost numeric(14,2),
        fx jsonb,
        prev_cost numeric(14,2),
        prev_source text,
        fetched_at timestamptz NOT NULL DEFAULT now(),
        updated_at timestamptz NOT NULL DEFAULT now())",
    "CREATE INDEX IF NOT EXISTS tesla_charging_sessions_charge_idx ON aperture.tesla_charging_sessions (charge_id)",
    "CREATE INDEX IF NOT EXISTS tesla_charging_sessions_start_idx ON aperture.tesla_charging_sessions (start_at DESC)",
    // Shared with the DCFC / tariff code (same definition).
    "CREATE TABLE IF NOT EXISTS aperture.cost_sources (
        charge_id bigint PRIMARY KEY,
        source text NOT NULL,
        cost numeric(14,2))",
    "CREATE TABLE IF NOT EXISTS aperture.fsd_samples (
        car_id bigint NOT NULL,
        ts timestamptz NOT NULL,
        miles double precision,
        total_miles double precision,
        source text NOT NULL DEFAULT 'stream',
        PRIMARY KEY (car_id, ts))",
];

pub async fn ensure_schema(pool: &AppDb) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(pool.pg(), DDL).await?;
    Ok(())
}

/// Whether the sessions table exists (other modules check before joining it).
pub async fn table_exists(conn: &mut sqlx::PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT to_regclass('aperture.tesla_charging_sessions') IS NOT NULL").fetch_one(conn).await
}

fn same_money(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.005
}

// ------------------------------------------------------------------ cars

/// TeslaMate cars with a VIN (backend-only; VINs are never returned or logged).
pub async fn car_vins(pool: &PgPool) -> Result<Vec<(i64, String)>, sqlx::Error> {
    let rows: Vec<(i64, Option<String>)> = sqlx::query_as("SELECT id::int8, vin FROM cars ORDER BY id").fetch_all(pool).await?;
    Ok(rows.into_iter().filter_map(|(id, v)| v.map(|v| (id, v.trim().to_ascii_uppercase()))).filter(|(_, v)| !v.is_empty()).collect())
}

/// The TeslaMate car of a bill: by VIN; without a VIN, the only car (if there is exactly one).
pub fn car_for(vins: &[(i64, String)], all_cars: usize, vin: Option<&str>) -> Option<i64> {
    match vin {
        Some(v) => vins.iter().find(|(_, x)| x == v).map(|(id, _)| *id),
        None if all_cars == 1 => vins.first().map(|(id, _)| *id),
        None => None,
    }
}

// --------------------------------------------------------------- sessions

/// Column name used as associated data for the encrypted raw JSON.
pub const RAW_AAD: &str = "aperture.tesla_charging_sessions.raw";

/// The raw provider JSON as stored: encrypted with the master key (`v1:` envelope), or `{}`
/// (not stored) without one.
pub fn raw_for_storage(raw: &Value, fields: Option<&crate::vault::FieldCipher>) -> Result<Value, sqlx::Error> {
    match fields {
        Some(f) => f.seal_json(RAW_AAD, raw).map_err(|e| sqlx::Error::Encode(Box::new(e))),
        None => Ok(Value::Object(Default::default())),
    }
}

/// Stores (or refreshes) a fetched session. Returns true when it is new. A changed bill
/// (total/currency) goes back to matching. The raw JSON is encrypted (or skipped without a
/// master key, see [`raw_for_storage`]).
pub async fn upsert(pool: &AppDb, car_id: Option<i64>, s: &BillSession, fields: Option<&crate::vault::FieldCipher>) -> Result<bool, sqlx::Error> {
    let fees = serde_json::to_value(&s.fees).unwrap_or(Value::Array(vec![]));
    let raw = raw_for_storage(&s.raw, fields)?;
    let inserted: bool = sqlx::query_scalar(
        "INSERT INTO aperture.tesla_charging_sessions (id, car_id, start_at, end_at, site_name, location, total, currency, \
           energy_kwh, minutes, fees, raw, has_invoice, status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::numeric, $8, $9, $10, $11, $12, $13, CASE WHEN $2::int8 IS NULL THEN 'no_car' ELSE 'unmatched' END) \
         ON CONFLICT (id) DO UPDATE SET car_id = EXCLUDED.car_id, start_at = EXCLUDED.start_at, end_at = EXCLUDED.end_at, \
           site_name = EXCLUDED.site_name, location = EXCLUDED.location, total = EXCLUDED.total, currency = EXCLUDED.currency, \
           energy_kwh = EXCLUDED.energy_kwh, minutes = EXCLUDED.minutes, fees = EXCLUDED.fees, raw = EXCLUDED.raw, \
           has_invoice = EXCLUDED.has_invoice, fetched_at = now(), \
           status = CASE WHEN aperture.tesla_charging_sessions.total IS DISTINCT FROM EXCLUDED.total \
                          OR aperture.tesla_charging_sessions.currency IS DISTINCT FROM EXCLUDED.currency \
                          OR aperture.tesla_charging_sessions.car_id IS DISTINCT FROM EXCLUDED.car_id \
                         THEN (CASE WHEN EXCLUDED.car_id IS NULL THEN 'no_car' ELSE 'unmatched' END) \
                         ELSE aperture.tesla_charging_sessions.status END, \
           updated_at = now() \
         RETURNING (xmax = 0)",
    )
    .bind(&s.id)
    .bind(car_id)
    .bind(s.start)
    .bind(s.end)
    .bind(&s.site_name)
    .bind(&s.location)
    .bind(s.total)
    .bind(&s.currency)
    .bind(s.energy_kwh)
    .bind(s.minutes)
    .bind(fees)
    .bind(&raw)
    .bind(s.has_invoice)
    .fetch_one(pool.pg())
    .await?;
    Ok(inserted)
}

/// A stored session (`TeslaChargingSession` in docs/API.md).
#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
#[schema(as = TeslaChargingSession)]
pub struct SessionView {
    pub id: String,
    pub car_id: Option<i64>,
    pub start: Ts,
    pub end: Option<Ts>,
    pub site_name: Option<String>,
    pub location: Option<String>,
    pub total: Option<f64>,
    pub currency: Option<String>,
    pub energy_kwh: Option<f64>,
    pub minutes: Option<f64>,
    pub fees: Value,
    pub charge_id: Option<i64>,
    pub score: Option<f64>,
    pub status: String,
    pub applied_cost: Option<f64>,
    pub fx: Option<Value>,
    pub has_invoice: bool,
    pub fetched_at: Ts,
}

const SELECT: &str = "SELECT id, car_id, start_at, end_at, site_name, location, total::float8 AS total, currency, energy_kwh, \
     minutes, fees, charge_id, score, status, applied_cost::float8 AS applied_cost, fx, has_invoice, fetched_at \
     FROM aperture.tesla_charging_sessions";

fn read(r: &PgRow) -> Result<SessionView, sqlx::Error> {
    Ok(SessionView {
        id: r.try_get("id")?,
        car_id: r.try_get("car_id")?,
        start: Ts(r.try_get("start_at")?),
        end: r.try_get::<Option<DateTime<Utc>>, _>("end_at")?.map(Ts),
        site_name: r.try_get("site_name")?,
        location: r.try_get("location")?,
        total: r.try_get("total")?,
        currency: r.try_get("currency")?,
        energy_kwh: r.try_get("energy_kwh")?,
        minutes: r.try_get("minutes")?,
        fees: r.try_get("fees")?,
        charge_id: r.try_get("charge_id")?,
        score: r.try_get("score")?,
        status: r.try_get("status")?,
        applied_cost: r.try_get("applied_cost")?,
        fx: r.try_get("fx")?,
        has_invoice: r.try_get("has_invoice")?,
        fetched_at: Ts(r.try_get("fetched_at")?),
    })
}

pub async fn list(pool: &AppDb, status: Option<&str>, limit: i64) -> Result<Vec<SessionView>, sqlx::Error> {
    let sql = crate::sqlf!("{SELECT} WHERE ($1::text IS NULL OR status = $1) ORDER BY start_at DESC, id LIMIT $2");
    sqlx::query(sql).bind(status).bind(limit).fetch_all(pool.pg()).await?.iter().map(read).collect()
}

/// Sessions still to match or apply (everything but `applied`), oldest first.
pub async fn pending(pool: &AppDb, limit: i64) -> Result<Vec<SessionView>, sqlx::Error> {
    let sql = crate::sqlf!("{SELECT} WHERE status <> 'applied' ORDER BY start_at, id LIMIT $1");
    sqlx::query(sql).bind(limit).fetch_all(pool.pg()).await?.iter().map(read).collect()
}

#[derive(Serialize, Debug, Default, Clone, PartialEq, utoipa::ToSchema)]
pub struct Counts {
    pub total: i64,
    pub applied: i64,
    pub matched: i64,
    pub unmatched: i64,
    pub needs_fx: i64,
    pub skipped_manual: i64,
}

pub async fn counts(pool: &AppDb) -> Result<Counts, sqlx::Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, count(*) FROM aperture.tesla_charging_sessions GROUP BY status").fetch_all(pool.pg()).await?;
    let mut c = Counts::default();
    for (s, n) in rows {
        c.total += n;
        match s.as_str() {
            "applied" => c.applied += n,
            "matched" => c.matched += n,
            "needs_fx" => c.needs_fx += n,
            "skipped_manual" => c.skipped_manual += n,
            _ => c.unmatched += n,
        }
    }
    Ok(c)
}

// ---------------------------------------------------------------- matching

/// TeslaMate sessions of the car overlapping the bill's window, minus those already
/// claimed by another bill.
pub async fn candidates(pool: &PgPool, app: &AppDb, car_id: i64, bill: &Bill, self_id: &str) -> Result<Vec<Candidate>, sqlx::Error> {
    let (ws, we) = bill.window();
    // Claimed by another bill (Aperture's database), left out of TeslaMate's query below.
    let claimed: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT charge_id FROM aperture.tesla_charging_sessions \
         WHERE charge_id IS NOT NULL AND id <> $1 AND status IN ('applied', 'matched', 'skipped_manual', 'needs_fx')",
    )
    .bind(self_id)
    .fetch_all(app.pg())
    .await?;
    let rows = sqlx::query(
        "SELECT cp.id::int8 AS id, cp.start_date, cp.end_date, cp.charge_energy_used::float8 AS used, \
           cp.charge_energy_added::float8 AS added, \
           concat_ws(' ', a.display_name, a.name, a.road, a.city, a.state, a.postcode, g.name) AS place, \
           agg.n, agg.fc, agg.phases \
         FROM charging_processes cp \
         LEFT JOIN addresses a ON a.id = cp.address_id \
         LEFT JOIN geofences g ON g.id = cp.geofence_id \
         LEFT JOIN LATERAL ( \
           SELECT count(*) AS n, bool_or(ch.fast_charger_present) AS fc, max(ch.charger_phases)::int4 AS phases \
           FROM charges ch WHERE ch.charging_process_id = cp.id AND ch.charger_power > 0 \
         ) agg ON true \
         WHERE cp.car_id = $1 AND cp.end_date IS NOT NULL AND cp.start_date <= $3 AND cp.end_date >= $2 \
           AND NOT (cp.id::int8 = ANY($4)) \
         ORDER BY cp.start_date",
    )
    .bind(car_id)
    .bind(ws.naive_utc())
    .bind(we.naive_utc())
    .bind(&claimed)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|r| {
            let n: i64 = r.try_get("n")?;
            let fc: Option<bool> = r.try_get("fc")?;
            let phases: Option<i32> = r.try_get("phases")?;
            Ok(Candidate {
                id: r.try_get("id")?,
                start: r.try_get::<NaiveDateTime, _>("start_date")?.and_utc(),
                end: r.try_get::<NaiveDateTime, _>("end_date")?.and_utc(),
                dc: (n > 0).then(|| fc.unwrap_or(false) || phases.unwrap_or(0) == 0),
                energy_used: r.try_get("used")?,
                energy_added: r.try_get("added")?,
                place: r.try_get::<Option<String>, _>("place")?.unwrap_or_default(),
            })
        })
        .collect()
}

pub fn bill_of(s: &SessionView) -> Bill {
    Bill {
        start: s.start.0,
        end: s.end.map(|e| e.0),
        place: [s.site_name.as_deref(), s.location.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" "),
        energy_kwh: s.energy_kwh,
    }
}

/// `TeslaFx` in docs/API.md: 1 `from` in `to`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Fx {
    pub from: String,
    pub to: String,
    pub rate: f64,
    pub date: NaiveDate,
    pub source: &'static str,
}

/// Cross rate through USD with ECB reference rates of `day` (≤ 7 days back).
pub async fn fx_rate(pool: &AppDb, from: &str, to: &str, day: NaiveDate) -> Option<Fx> {
    let a = crate::fuel::usd_rate_series_for(pool, from, day).await;
    let b = crate::fuel::usd_rate_series_for(pool, to, day).await;
    let (da, ra) = crate::fuel::fx::rate_on(&a, day)?;
    let (db, rb) = crate::fuel::fx::rate_on(&b, day)?;
    (ra > 0.0).then(|| Fx { from: from.into(), to: to.into(), rate: rb / ra, date: da.min(db), source: "ecb" })
}

/// How to treat costs when applying.
#[derive(Clone, Debug)]
pub struct ApplyOpts {
    pub import: bool,
    pub overwrite_manual: bool,
    pub currency: String,
    pub ecb_enabled: bool,
}

/// Matches one stored session and (per `opts`) writes its cost. Returns the new status.
pub async fn process(pool: &PgPool, app: &AppDb, s: &SessionView, opts: &ApplyOpts) -> Result<&'static str, sqlx::Error> {
    let Some(car_id) = s.car_id else {
        set_status(app, &s.id, "no_car", None, None).await?;
        return Ok("no_car");
    };
    let bill = bill_of(s);
    let cands = candidates(pool, app, car_id, &bill, &s.id).await?;
    let (charge_id, score) = match matcher::best(&bill, &cands) {
        Outcome::Matched { charge_id, score } => (charge_id, score),
        Outcome::Ambiguous { score, .. } => {
            set_status(app, &s.id, "ambiguous", None, Some(score)).await?;
            return Ok("ambiguous");
        }
        Outcome::Unmatched { score } => {
            set_status(app, &s.id, "unmatched", None, score).await?;
            return Ok("unmatched");
        }
    };
    apply(pool, app, s, charge_id, score, opts).await
}

async fn set_status(pool: &AppDb, id: &str, status: &str, charge_id: Option<i64>, score: Option<f64>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE aperture.tesla_charging_sessions SET status = $2, charge_id = $3, score = $4, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(charge_id)
        .bind(score)
        .execute(pool.pg())
        .await?;
    Ok(())
}

/// Writes the billed amount to the matched session, with the session row locked. Manual costs
/// are kept unless `overwrite_manual`.
///
/// Two databases, three steps, each one retried by the next sync (sessions not yet `applied`
/// are processed again): (1) `cost_sources = tesla` is committed in Aperture's database,
/// (2) the cost in TeslaMate's, (3) the bill's status. After a crash between (1) and (2),
/// the source does not match the cost and is ignored, and the retry writes the cost; after
/// (2), the retry finds the cost already billed and only marks the bill `applied`.
async fn apply(pool: &PgPool, app: &AppDb, s: &SessionView, charge_id: i64, score: f64, opts: &ApplyOpts) -> Result<&'static str, sqlx::Error> {
    // Amount in the app currency.
    let mut fx: Option<Fx> = None;
    let value = match (s.total, s.currency.as_deref()) {
        (Some(t), Some(c)) if c.eq_ignore_ascii_case(&opts.currency) => Some(t),
        (Some(t), None) => Some(t),
        (Some(t), Some(c)) if opts.ecb_enabled => {
            fx = fx_rate(app, &c.to_ascii_uppercase(), &opts.currency.to_ascii_uppercase(), s.start.0.date_naive()).await;
            fx.as_ref().map(|f| (t * f.rate * 100.0).round() / 100.0)
        }
        _ => None,
    };
    let fx_json = fx.as_ref().and_then(|f| serde_json::to_value(f).ok());
    let mut tx = Tx2::begin(pool, app).await?;
    let cur: Option<Option<f64>> = sqlx::query_scalar("SELECT cost::float8 FROM charging_processes WHERE id = $1 FOR UPDATE")
        .bind(charge_id)
        .fetch_optional(tx.tm())
        .await?;
    let Some(cur) = cur else {
        tx.rollback().await?;
        set_status(app, &s.id, "unmatched", None, Some(score)).await?;
        return Ok("unmatched");
    };
    let src: Option<(String, Option<f64>)> =
        sqlx::query_as("SELECT source, cost::float8 FROM aperture.cost_sources WHERE charge_id = $1").bind(charge_id).fetch_optional(tx.app()).await?;
    let manual = matches!((&src, cur), (Some((so, Some(mc))), Some(c)) if so == "manual" && same_money(*mc, c));
    let already = matches!((&src, cur, value), (Some((so, _)), Some(c), Some(v)) if so == "tesla" && same_money(c, v));
    let status = if value.is_none() {
        "needs_fx"
    } else if already {
        "applied"
    } else if manual && !opts.overwrite_manual {
        "skipped_manual"
    } else if !opts.import {
        "matched"
    } else {
        "apply"
    };
    if status == "apply" {
        let v = value.unwrap_or_default();
        let prev_source = match &src {
            Some((so, Some(mc))) if cur.is_some_and(|c| same_money(c, *mc)) => so.clone(),
            _ => "teslamate".to_string(),
        };
        sqlx::query(
            "INSERT INTO aperture.cost_sources (charge_id, source, cost) VALUES ($1, 'tesla', $2::numeric) \
             ON CONFLICT (charge_id) DO UPDATE SET source = 'tesla', cost = EXCLUDED.cost",
        )
        .bind(charge_id)
        .bind(v)
        .execute(tx.app())
        .await?;
        // Step (1) durable before TeslaMate's cost changes (see above).
        tx.checkpoint_app().await?;
        sqlx::query("UPDATE charging_processes SET cost = $1::numeric WHERE id = $2").bind(v).bind(charge_id).execute(tx.tm()).await?;
        sqlx::query(
            "UPDATE aperture.tesla_charging_sessions SET status = 'applied', charge_id = $2, score = $3, applied_cost = $4::numeric, \
               fx = $5, prev_cost = CASE WHEN prev_source IS NULL THEN $6::numeric ELSE prev_cost END, \
               prev_source = COALESCE(prev_source, $7), updated_at = now() WHERE id = $1",
        )
        .bind(&s.id)
        .bind(charge_id)
        .bind(score)
        .bind(v)
        .bind(&fx_json)
        .bind(cur)
        .bind(prev_source)
        .execute(tx.app())
        .await?;
        tx.commit(CommitOrder::TmFirst).await?;
        return Ok("applied");
    }
    tx.commit(CommitOrder::TmFirst).await?;
    sqlx::query(
        "UPDATE aperture.tesla_charging_sessions SET status = $2, charge_id = $3, score = $4, fx = $5, \
           applied_cost = CASE WHEN $2 = 'applied' THEN $6::numeric ELSE NULL END, updated_at = now() WHERE id = $1",
    )
    .bind(&s.id)
    .bind(status)
    .bind(charge_id)
    .bind(score)
    .bind(&fx_json)
    .bind(value)
    .execute(app.pg())
    .await?;
    Ok(status)
}

// --------------------------------------------------------------- annotation

/// `TeslaBillBrief` in docs/API.md.
#[derive(Serialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct BillBrief {
    pub session_id: String,
    pub site_name: Option<String>,
    pub total: Option<f64>,
    pub currency: Option<String>,
    pub energy_kwh: Option<f64>,
    pub fx: Option<Value>,
    pub applied_cost: Option<f64>,
    pub status: String,
}

/// Fills `tesla_bill` and `cost_source = "tesla"` (while the cost still equals the written value).
/// A missing table is not an error.
pub async fn annotate(pool: &AppDb, items: &mut [ChargeSummary]) {
    if items.is_empty() {
        return;
    }
    let ids: Vec<i64> = items.iter().map(|c| c.id).collect();
    let Ok(rows) = sqlx::query(
        "SELECT DISTINCT ON (charge_id) charge_id, id, site_name, total::float8 AS total, currency, energy_kwh, fx, \
           applied_cost::float8 AS applied_cost, status \
         FROM aperture.tesla_charging_sessions WHERE charge_id = ANY($1) \
         ORDER BY charge_id, (status = 'applied') DESC, score DESC NULLS LAST",
    )
    .bind(&ids)
    .fetch_all(pool.pg())
    .await
    else {
        return;
    };
    let tesla_src: HashMap<i64, Option<f64>> =
        sqlx::query_as::<_, (i64, Option<f64>)>("SELECT charge_id, cost::float8 FROM aperture.cost_sources WHERE charge_id = ANY($1) AND source = 'tesla'")
            .bind(&ids)
            .fetch_all(pool.pg())
            .await
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();
    for r in rows {
        let Ok(cid) = r.try_get::<i64, _>("charge_id") else { continue };
        let Some(c) = items.iter_mut().find(|c| c.id == cid) else { continue };
        let brief = BillBrief {
            session_id: r.try_get("id").unwrap_or_default(),
            site_name: r.try_get("site_name").ok().flatten(),
            total: r.try_get("total").ok().flatten(),
            currency: r.try_get("currency").ok().flatten(),
            energy_kwh: r.try_get("energy_kwh").ok().flatten(),
            fx: r.try_get("fx").ok().flatten(),
            applied_cost: r.try_get("applied_cost").ok().flatten(),
            status: r.try_get("status").unwrap_or_default(),
        };
        if let (Some(cur), Some(Some(w))) = (c.cost, tesla_src.get(&cid))
            && same_money(cur, *w)
        {
            c.cost_source = Some("tesla");
        }
        c.tesla_bill = Some(Box::new(brief));
    }
}

// --------------------------------------------------------------- FSD samples

/// One counter reading (miles) at the vehicle's `createdAt`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub ts: DateTime<Utc>,
    pub miles: Option<f64>,
    pub total_miles: Option<f64>,
}

/// Inserts readings; a reading at an existing `(car_id, ts)` fills in the missing column.
pub async fn insert_samples(pool: &AppDb, car_id: i64, rows: &[Reading], source: &str) -> Result<u64, sqlx::Error> {
    if rows.is_empty() {
        return Ok(0);
    }
    // One row per timestamp (both counters often share one): ON CONFLICT can't touch a row twice.
    let mut merged: std::collections::BTreeMap<DateTime<Utc>, (Option<f64>, Option<f64>)> = std::collections::BTreeMap::new();
    for r in rows {
        let e = merged.entry(r.ts).or_default();
        e.0 = r.miles.or(e.0);
        e.1 = r.total_miles.or(e.1);
    }
    let ts: Vec<DateTime<Utc>> = merged.keys().copied().collect();
    let miles: Vec<Option<f64>> = merged.values().map(|v| v.0).collect();
    let total: Vec<Option<f64>> = merged.values().map(|v| v.1).collect();
    let r = sqlx::query(
        "INSERT INTO aperture.fsd_samples (car_id, ts, miles, total_miles, source) \
         SELECT $1, t, m, tm, $5 FROM UNNEST($2::timestamptz[], $3::float8[], $4::float8[]) AS u(t, m, tm) \
         ON CONFLICT (car_id, ts) DO UPDATE SET miles = COALESCE(EXCLUDED.miles, aperture.fsd_samples.miles), \
           total_miles = COALESCE(EXCLUDED.total_miles, aperture.fsd_samples.total_miles)",
    )
    .bind(car_id)
    .bind(&ts)
    .bind(&miles)
    .bind(&total)
    .bind(source)
    .execute(pool.pg())
    .await?;
    Ok(r.rows_affected())
}

/// Readings of a car (time-sorted), optionally from a time on (with one earlier baseline row
/// per counter so the first step in the window is known).
pub async fn samples(pool: &AppDb, car_id: i64, from: Option<DateTime<Utc>>) -> Result<Vec<Reading>, sqlx::Error> {
    let rows: Vec<(DateTime<Utc>, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT ts, miles, total_miles FROM aperture.fsd_samples WHERE car_id = $1 AND ($2::timestamptz IS NULL OR ts >= $2) \
         UNION ALL (SELECT ts, miles, NULL FROM aperture.fsd_samples WHERE car_id = $1 AND $2::timestamptz IS NOT NULL \
                    AND ts < $2 AND miles IS NOT NULL ORDER BY ts DESC LIMIT 1) \
         UNION ALL (SELECT ts, NULL, total_miles FROM aperture.fsd_samples WHERE car_id = $1 AND $2::timestamptz IS NOT NULL \
                    AND ts < $2 AND total_miles IS NOT NULL ORDER BY ts DESC LIMIT 1) \
         ORDER BY 1",
    )
    .bind(car_id)
    .bind(from)
    .fetch_all(pool.pg())
    .await?;
    Ok(rows.into_iter().map(|(ts, miles, total_miles)| Reading { ts, miles, total_miles }).collect())
}

/// (count, first, last) of a car's readings (all cars when `None`).
pub async fn sample_span(pool: &AppDb, car_id: Option<i64>) -> Result<(i64, Option<DateTime<Utc>>, Option<DateTime<Utc>>), sqlx::Error> {
    sqlx::query_as("SELECT count(*), min(ts), max(ts) FROM aperture.fsd_samples WHERE $1::int8 IS NULL OR car_id = $1")
        .bind(car_id)
        .fetch_one(pool.pg())
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_json_encrypted_or_skipped() {
        let raw = serde_json::json!({"siteLocationName": "San Francisco, CA - Sample Avenue"});
        assert_eq!(raw_for_storage(&raw, None).unwrap(), serde_json::json!({}), "not stored without a master key");
        let k = crate::vault::MasterKey::generate();
        let enc = raw_for_storage(&raw, Some(k.fields())).unwrap();
        assert!(crate::vault::is_envelope_json(&enc) && !enc.to_string().contains("Sample Avenue"));
        assert_eq!(k.fields().open_json(RAW_AAD, &enc).unwrap(), raw);
    }

    #[test]
    fn car_lookup() {
        let vins = vec![(1, "5YJ3E1EA0XF000000".to_string()), (2, "5YJ3E1EA0XF000001".to_string())];
        assert_eq!(car_for(&vins, 2, Some("5YJ3E1EA0XF000001")), Some(2));
        assert_eq!(car_for(&vins, 2, Some("5YJ3E1EA0XF00000X")), None);
        assert_eq!(car_for(&vins, 2, None), None);
        assert_eq!(car_for(&vins[..1], 1, None), Some(1));
    }

    #[test]
    fn fee_json_shape() {
        let f = super::super::history::Fee { fee_type: Some("CHARGING".into()), currency: Some("USD".into()), uom: Some("kwh".into()), usage: Some(1.0), rate: Some(0.5), total: Some(0.5) };
        let v = serde_json::to_value(vec![f]).unwrap();
        assert_eq!(v[0]["type"], "CHARGING");
        assert_eq!(v[0]["total"], 0.5);
    }
}
