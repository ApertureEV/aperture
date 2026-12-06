//! Cache tables for weekly fuel prices (EIA) and exchange rates (ECB), schema `aperture`.

use chrono::NaiveDate;
use sqlx::PgPool;

use super::{classes::FuelGrade, eia::EiaArea, fx::EcbRate};

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.fuel_prices (
        area text NOT NULL,
        grade text NOT NULL,
        week date NOT NULL,
        usd_per_gal double precision NOT NULL,
        fetched_at timestamptz NOT NULL DEFAULT now(),
        PRIMARY KEY (area, grade, week))",
    "CREATE TABLE IF NOT EXISTS aperture.fx_rates (
        day date NOT NULL,
        currency text NOT NULL,
        per_eur double precision NOT NULL,
        PRIMARY KEY (day, currency))",
];

pub async fn ensure_schema(pool: &crate::appdb::AppDb) -> Result<(), sqlx::Error> {
    crate::db::run_ddl(pool.pg(), DDL).await?;
    Ok(())
}

pub async fn upsert_prices(pool: &crate::appdb::AppDb, area: EiaArea, grade: FuelGrade, rows: &[(NaiveDate, f64)]) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let weeks: Vec<NaiveDate> = rows.iter().map(|r| r.0).collect();
    let values: Vec<f64> = rows.iter().map(|r| r.1).collect();
    sqlx::query(
        "INSERT INTO aperture.fuel_prices (area, grade, week, usd_per_gal) \
         SELECT $1, $2, w, v FROM UNNEST($3::date[], $4::float8[]) AS t(w, v) \
         ON CONFLICT (area, grade, week) DO UPDATE SET usd_per_gal = EXCLUDED.usd_per_gal, fetched_at = now()",
    )
    .bind(area.code())
    .bind(grade.as_str())
    .bind(&weeks)
    .bind(&values)
    .execute(pool.pg())
    .await?;
    Ok(())
}

/// Weekly prices (USD/gal) with `week >= from` (all when `None`), oldest first.
pub async fn prices(pool: &crate::appdb::AppDb, area: EiaArea, grade: FuelGrade, from: Option<NaiveDate>) -> Result<Vec<(NaiveDate, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT week, usd_per_gal FROM aperture.fuel_prices \
         WHERE area = $1 AND grade = $2 AND ($3::date IS NULL OR week >= $3) ORDER BY week",
    )
    .bind(area.code())
    .bind(grade.as_str())
    .bind(from)
    .fetch_all(pool.pg())
    .await
}

/// Cached weeks: (count, oldest, newest (week, price)).
pub async fn price_stats(pool: &crate::appdb::AppDb, area: EiaArea, grade: FuelGrade) -> Result<(i64, Option<NaiveDate>, Option<(NaiveDate, f64)>), sqlx::Error> {
    let (n, first): (i64, Option<NaiveDate>) =
        sqlx::query_as("SELECT count(*), min(week) FROM aperture.fuel_prices WHERE area = $1 AND grade = $2")
            .bind(area.code())
            .bind(grade.as_str())
            .fetch_one(pool.pg())
            .await?;
    let latest: Option<(NaiveDate, f64)> = sqlx::query_as(
        "SELECT week, usd_per_gal FROM aperture.fuel_prices WHERE area = $1 AND grade = $2 ORDER BY week DESC LIMIT 1",
    )
    .bind(area.code())
    .bind(grade.as_str())
    .fetch_optional(pool.pg())
    .await?;
    Ok((n, first, latest))
}

pub async fn upsert_fx(pool: &crate::appdb::AppDb, rates: &[EcbRate]) -> Result<(), sqlx::Error> {
    for chunk in rates.chunks(5000) {
        let days: Vec<NaiveDate> = chunk.iter().map(|r| r.day).collect();
        let cur: Vec<String> = chunk.iter().map(|r| r.currency.clone()).collect();
        let val: Vec<f64> = chunk.iter().map(|r| r.per_eur).collect();
        sqlx::query(
            "INSERT INTO aperture.fx_rates (day, currency, per_eur) \
             SELECT d, c, v FROM UNNEST($1::date[], $2::text[], $3::float8[]) AS t(d, c, v) \
             ON CONFLICT (day, currency) DO UPDATE SET per_eur = EXCLUDED.per_eur",
        )
        .bind(&days)
        .bind(&cur)
        .bind(&val)
        .execute(pool.pg())
        .await?;
    }
    Ok(())
}

/// 1 USD in `currency` per ECB day with `day >= from` (all when `None`), oldest first.
pub async fn usd_series(pool: &crate::appdb::AppDb, currency: &str, from: Option<NaiveDate>) -> Result<Vec<(NaiveDate, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT u.day, (CASE WHEN $1 = 'EUR' THEN 1.0::float8 ELSE c.per_eur END) / u.per_eur \
         FROM aperture.fx_rates u LEFT JOIN aperture.fx_rates c ON c.day = u.day AND c.currency = $1 \
         WHERE u.currency = 'USD' AND ($1 = 'EUR' OR c.per_eur IS NOT NULL) AND ($2::date IS NULL OR u.day >= $2) \
         ORDER BY u.day",
    )
    .bind(currency)
    .bind(from)
    .fetch_all(pool.pg())
    .await
}

/// Cached ECB days (USD rows): (oldest, newest).
pub async fn fx_span(pool: &crate::appdb::AppDb) -> Result<(Option<NaiveDate>, Option<NaiveDate>), sqlx::Error> {
    sqlx::query_as("SELECT min(day), max(day) FROM aperture.fx_rates WHERE currency = 'USD'").fetch_one(pool.pg()).await
}

/// Day of the first drive in TeslaMate (any car), for history backfill.
pub async fn first_drive_day(pool: &PgPool) -> Result<Option<NaiveDate>, sqlx::Error> {
    let d: Option<chrono::NaiveDateTime> = sqlx::query_scalar("SELECT min(start_date) FROM drives").fetch_one(pool).await?;
    Ok(d.map(|d| d.date()))
}
