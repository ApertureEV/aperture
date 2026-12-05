//! TeslaMate database access. Runtime-checked queries only (no DB at build time).
//! Every numeric column is cast to `float8`/`int8` in SQL so decoding does not
//! depend on TeslaMate's exact `numeric`/`smallint` choices. The `tokens` table
//! is never read.

pub mod cars;
pub mod charges;
pub mod drives;
pub mod geofences;
pub mod schema_check;
pub mod state;

use serde::Serialize;
use sqlx::{PgPool, Row, postgres::PgRow};

#[derive(Serialize, Clone, Debug, utoipa::ToSchema)]
pub struct TeslaMateSettings {
    pub unit_of_length: String,
    pub unit_of_temperature: String,
    pub preferred_range: String,
    pub language: String,
}

impl Default for TeslaMateSettings {
    fn default() -> Self {
        Self {
            unit_of_length: "km".into(),
            unit_of_temperature: "C".into(),
            preferred_range: "rated".into(),
            language: "en".into(),
        }
    }
}

/// Which range columns to use (`ideal` or `rated`); never user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeKind {
    Ideal,
    Rated,
}

impl RangeKind {
    pub fn col(self) -> &'static str {
        match self {
            RangeKind::Ideal => "ideal",
            RangeKind::Rated => "rated",
        }
    }
}

/// Runs Aperture's own DDL, creating the `aperture` schema first only when it is missing.
///
/// `CREATE SCHEMA IF NOT EXISTS` still needs CREATE on the database (Postgres checks the privilege
/// before existence), and the least-privilege role from `deploy/sql/aperture-role.sql` only owns
/// the pre-created schema. Skipping the statement when the schema exists keeps that setup working.
pub async fn run_ddl(pool: &PgPool, ddl: &[&'static str]) -> Result<(), sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'aperture')")
        .fetch_one(pool)
        .await?;
    if !exists {
        sqlx::query("CREATE SCHEMA IF NOT EXISTS aperture").execute(pool).await?;
    }
    for q in ddl.iter().filter(|q| !is_create_aperture_schema(q)) {
        sqlx::query(*q).execute(pool).await?;
    }
    Ok(())
}

/// DDL lists still start with `CREATE SCHEMA IF NOT EXISTS aperture` (readable on their own);
/// [`run_ddl`] handles the schema itself.
fn is_create_aperture_schema(q: &str) -> bool {
    q.split_whitespace().collect::<Vec<_>>().join(" ").eq_ignore_ascii_case("CREATE SCHEMA IF NOT EXISTS aperture")
}

pub async fn teslamate_settings(pool: &PgPool) -> Result<TeslaMateSettings, sqlx::Error> {
    let row = sqlx::query(
        "SELECT unit_of_length::text AS l, unit_of_temperature::text AS t, \
         preferred_range::text AS r, language FROM public.settings ORDER BY id LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some(r) => TeslaMateSettings {
            unit_of_length: r.try_get("l")?,
            unit_of_temperature: r.try_get("t")?,
            preferred_range: r.try_get("r")?,
            language: r.try_get("language")?,
        },
        None => TeslaMateSettings::default(),
    })
}

pub async fn range_kind(pool: &PgPool) -> Result<RangeKind, sqlx::Error> {
    let r: Option<String> = sqlx::query_scalar("SELECT preferred_range::text FROM public.settings ORDER BY id LIMIT 1")
        .fetch_optional(pool)
        .await?;
    Ok(if r.as_deref() == Some("ideal") { RangeKind::Ideal } else { RangeKind::Rated })
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, utoipa::ToSchema)]
pub struct Place {
    pub address: Option<String>,
    pub geofence_id: Option<i64>,
    pub geofence_name: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// SQL selecting the `Place` columns for address alias `a`, geofence alias `g`
/// and position alias `p`, with column names prefixed by `pfx`.
pub fn place_cols(a: &str, g: &str, p: &str, pfx: &str) -> String {
    format!(
        "COALESCE(NULLIF(CONCAT_WS(', ', COALESCE({a}.name, NULLIF(CONCAT_WS(' ', {a}.road, {a}.house_number), '')), {a}.city), ''), {a}.display_name) AS {pfx}address, \
         {g}.id::int8 AS {pfx}geofence_id, {g}.name AS {pfx}geofence_name, \
         {p}.latitude::float8 AS {pfx}latitude, {p}.longitude::float8 AS {pfx}longitude"
    )
}

pub fn read_place(row: &PgRow, pfx: &str) -> Result<Place, sqlx::Error> {
    Ok(Place {
        address: row.try_get(format!("{pfx}address").as_str())?,
        geofence_id: row.try_get(format!("{pfx}geofence_id").as_str())?,
        geofence_name: row.try_get(format!("{pfx}geofence_name").as_str())?,
        latitude: row.try_get(format!("{pfx}latitude").as_str())?,
        longitude: row.try_get(format!("{pfx}longitude").as_str())?,
    })
}

/// SQL condition: position alias `p` lies inside the circle given by the
/// lat/lng/radius expressions (TeslaMate's earthdistance test).
pub fn inside(lat: &str, lng: &str, radius: &str, p: &str) -> String {
    format!(
        "(earth_box(ll_to_earth({lat}, {lng}), {radius}) @> ll_to_earth({p}.latitude, {p}.longitude) \
         AND earth_distance(ll_to_earth({lat}, {lng}), ll_to_earth({p}.latitude, {p}.longitude)) < {radius})"
    )
}

pub fn round(v: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (v * f).round() / f
}

/// Keyset cursor `"{unix_micros}_{id}"`.
pub fn encode_cursor(ts: chrono::NaiveDateTime, id: i64) -> String {
    format!("{}_{}", ts.and_utc().timestamp_micros(), id)
}

pub fn decode_cursor(s: &str) -> Option<(chrono::NaiveDateTime, i64)> {
    let (t, id) = s.split_once('_')?;
    let ts = chrono::DateTime::from_timestamp_micros(t.parse().ok()?)?.naive_utc();
    Some((ts, id.parse().ok()?))
}

#[derive(Serialize, Debug, utoipa::ToSchema)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_roundtrip() {
        let ts = chrono::DateTime::from_timestamp_micros(1_764_511_200_123_456).unwrap().naive_utc();
        let c = encode_cursor(ts, 42);
        assert_eq!(decode_cursor(&c), Some((ts, 42)));
        assert_eq!(decode_cursor("x_1"), None);
        assert_eq!(decode_cursor("12"), None);
    }
}
