//! Geofence sync with a TeslaMateApi that serves `/api/v1/geofences` (docs/API.md "Data source:
//! MyTeslaMate" → Geofences). The endpoints come from a **proposed, unreleased** TeslaMateApi
//! change; without them (every released TeslaMateApi, MyTeslaMate today) the mirror keeps its
//! Aperture-only geofences exactly as before.
//!
//! * capability: detected on every sync run ([`sync`]), stored in `aperture.mirror_geofences`;
//! * origin: `aperture.geofence_origin` (no row = Aperture-only);
//! * read sync: [`apply_list`] (renumber colliding Aperture-only ids, upsert, delete, reassign);
//! * the local half of synced writes: [`adopt`], [`apply_row`], [`renumber`] (the write path itself
//!   is `crate::geofence_backend`).
//!
//! Everything here runs on the mirror's single database (TeslaMate's layout and schema
//! `aperture` share it), so each step is one transaction holding [`LOCK_KEY`].

use std::collections::{HashMap, HashSet};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use super::{
    client::{Client, MirrorError, error_text},
    convert::utc,
};
use crate::db::geofences::{self as gdb, GeofenceInput, GeofenceOrigin};

/// `pg_advisory_xact_lock` key held by the read sync and every synced write.
pub const LOCK_KEY: i64 = 74_612_027;
/// The write probe's id: no TeslaMate geofence has it, so a write-enabled TeslaMateApi answers 404.
pub const PROBE_ID: i64 = 2_147_483_647;
/// Start of TeslaMateApi's 403 body while `ENABLE_GEOFENCE_WRITES` is off.
pub const WRITES_OFF: &str = "geofence writes are disabled";
/// TeslaMate's geofence radius limit (exclusive), checked before a write goes upstream.
pub const MAX_RADIUS: f64 = 5000.0;

const DDL: &[&str] = &[
    "CREATE SCHEMA IF NOT EXISTS aperture",
    "CREATE TABLE IF NOT EXISTS aperture.mirror_geofences (
        id smallint PRIMARY KEY CHECK (id = 1),
        supported boolean NOT NULL DEFAULT false,
        writes text NOT NULL DEFAULT 'unknown' CHECK (writes IN ('unknown', 'allowed', 'denied')),
        checked_at timestamptz)",
    "CREATE TABLE IF NOT EXISTS aperture.geofence_origin (
        geofence_id bigint PRIMARY KEY,
        origin text NOT NULL CHECK (origin IN ('aperture', 'teslamate')))",
];

/// Creates the geofence-sync tables (idempotent; mirror databases only).
pub async fn ensure_schema(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    for q in DDL {
        sqlx::query(*q).execute(&mut *conn).await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ capability

/// `GeofenceSync` in docs/API.md.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeofenceSync {
    /// The TeslaMateApi has no geofence endpoints: geofences live in Aperture only.
    ApertureOnly,
    /// TeslaMate's geofences are mirrored and edits go to TeslaMate first.
    Synced,
    /// Mirrored, but the TeslaMateApi refuses writes (`ENABLE_GEOFENCE_WRITES` off).
    SyncedReadOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writes {
    #[default]
    Unknown,
    Allowed,
    Denied,
}

impl Writes {
    fn as_str(self) -> &'static str {
        match self {
            Writes::Unknown => "unknown",
            Writes::Allowed => "allowed",
            Writes::Denied => "denied",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "allowed" => Writes::Allowed,
            "denied" => Writes::Denied,
            _ => Writes::Unknown,
        }
    }
}

/// What the last sync learned about the TeslaMateApi's geofence endpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capability {
    pub supported: bool,
    pub writes: Writes,
}

impl Capability {
    pub fn mode(self) -> GeofenceSync {
        match (self.supported, self.writes) {
            (false, _) => GeofenceSync::ApertureOnly,
            (true, Writes::Denied) => GeofenceSync::SyncedReadOnly,
            // Unknown counts as allowed: the first refused write switches to read-only.
            (true, _) => GeofenceSync::Synced,
        }
    }
}

/// The stored capability (Aperture-only when nothing was stored or the table is missing).
pub async fn capability(pool: &PgPool) -> Capability {
    let row: Result<Option<(bool, String)>, _> =
        sqlx::query_as("SELECT supported, writes FROM aperture.mirror_geofences WHERE id = 1").fetch_optional(pool).await;
    match row {
        Ok(Some((supported, writes))) => Capability { supported, writes: Writes::parse(&writes) },
        _ => Capability::default(),
    }
}

async fn save_capability(pool: &PgPool, c: Capability) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO aperture.mirror_geofences (id, supported, writes, checked_at) VALUES (1, $1, $2, now()) \
         ON CONFLICT (id) DO UPDATE SET supported = EXCLUDED.supported, writes = EXCLUDED.writes, checked_at = now()",
    )
    .bind(c.supported)
    .bind(c.writes.as_str())
    .execute(pool)
    .await?;
    Ok(())
}

/// Records what a real write learned (outside the write's transaction, so a refusal sticks).
pub async fn note_writes(pool: &PgPool, w: Writes) {
    let r = sqlx::query("UPDATE aperture.mirror_geofences SET writes = $1, checked_at = now() WHERE id = 1 AND supported")
        .bind(w.as_str())
        .execute(pool)
        .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "could not record the TeslaMateApi geofence write capability");
    }
}

/// A switch to another TeslaMateApi instance (`reset: true`): forget the capability; every
/// geofence becomes Aperture-only (ids are renumbered on the next sync if they collide).
pub async fn forget_instance(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    ensure_schema(conn).await?;
    sqlx::query("DELETE FROM aperture.mirror_geofences").execute(&mut *conn).await?;
    sqlx::query("DELETE FROM aperture.geofence_origin").execute(&mut *conn).await?;
    Ok(())
}

// ------------------------------------------------------------------ origin

/// Ids of TeslaMate-origin geofences (empty when the table is missing).
pub async fn teslamate_ids(conn: &mut PgConnection) -> Result<HashSet<i64>, sqlx::Error> {
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('aperture.geofence_origin') IS NOT NULL").fetch_one(&mut *conn).await? {
        return Ok(HashSet::new());
    }
    let ids: Vec<i64> = sqlx::query_scalar("SELECT geofence_id FROM aperture.geofence_origin WHERE origin = 'teslamate'")
        .fetch_all(&mut *conn)
        .await?;
    Ok(ids.into_iter().collect())
}

pub async fn origin_of(conn: &mut PgConnection, id: i64) -> Result<GeofenceOrigin, sqlx::Error> {
    let o: Option<String> = sqlx::query_scalar("SELECT origin FROM aperture.geofence_origin WHERE geofence_id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(if o.as_deref() == Some("teslamate") { GeofenceOrigin::Teslamate } else { GeofenceOrigin::Aperture })
}

pub async fn set_origin(conn: &mut PgConnection, id: i64, origin: GeofenceOrigin) -> Result<(), sqlx::Error> {
    let o = match origin {
        GeofenceOrigin::Teslamate => "teslamate",
        GeofenceOrigin::Aperture => "aperture",
    };
    sqlx::query(
        "INSERT INTO aperture.geofence_origin (geofence_id, origin) VALUES ($1, $2) \
         ON CONFLICT (geofence_id) DO UPDATE SET origin = EXCLUDED.origin",
    )
    .bind(id)
    .bind(o)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn forget_origin(conn: &mut PgConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM aperture.geofence_origin WHERE geofence_id = $1").bind(id).execute(conn).await?;
    Ok(())
}

// ------------------------------------------------------------------ upstream rows

/// A geofence as the TeslaMateApi serves it.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct UpGeofence {
    pub geofence_id: i64,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub radius: f64,
    #[serde(default = "per_kwh")]
    pub billing_type: String,
    #[serde(default)]
    pub cost_per_unit: Option<f64>,
    #[serde(default)]
    pub session_fee: Option<f64>,
    #[serde(default)]
    pub inserted_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

fn per_kwh() -> String {
    "per_kwh".into()
}

impl UpGeofence {
    /// Fits TeslaMate's columns (a row that doesn't is skipped, never half-written).
    fn usable(&self) -> bool {
        self.geofence_id > 0
            && self.geofence_id <= i64::from(i32::MAX)
            && !self.name.trim().is_empty()
            && (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
            && self.radius.is_finite()
            && (1.0..=32767.0).contains(&self.radius.round())
            && matches!(self.billing_type.as_str(), "per_kwh" | "per_minute")
            && self.cost_per_unit.is_none_or(|c| (0.0..100_000.0).contains(&c))
            && self.session_fee.is_none_or(|f| (0.0..1e12).contains(&f))
    }

    fn circle(&self) -> Circle {
        Circle { lat: self.latitude, lon: self.longitude, radius: self.radius.round() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub lat: f64,
    pub lon: f64,
    pub radius: f64,
}

impl Circle {
    pub fn of(i: &GeofenceInput) -> Self {
        Circle { lat: i.latitude, lon: i.longitude, radius: i.radius.round() }
    }

    /// Same circle at TeslaMate's precision (6 decimals, whole meters).
    pub fn same(&self, o: &Circle) -> bool {
        (self.lat - o.lat).abs() < 5e-7 && (self.lon - o.lon).abs() < 5e-7 && (self.radius - o.radius).abs() < 0.5
    }
}

/// The JSON body for POST / PUT: every field, `null` clearing a price.
pub fn body_of(i: &GeofenceInput) -> Value {
    json!({
        "name": i.name.trim(),
        "latitude": (i.latitude * 1e6).round() / 1e6,
        "longitude": (i.longitude * 1e6).round() / 1e6,
        "radius": i.radius.round() as i64,
        "billing_type": i.billing_type,
        "cost_per_unit": i.cost_per_unit,
        "session_fee": i.session_fee,
    })
}

// ------------------------------------------------------------------ upstream writes

/// Why an upstream geofence write failed.
#[derive(Debug, Clone, PartialEq)]
pub enum UpError {
    /// 403 with [`WRITES_OFF`]: the TeslaMateApi runs without `ENABLE_GEOFENCE_WRITES`.
    ReadOnly,
    /// 404 `geofence not found`.
    NotFound,
    /// Anything else, as a short message (no URL, no secret).
    Failed(String),
}

impl From<MirrorError> for UpError {
    fn from(e: MirrorError) -> Self {
        UpError::Failed(e.to_string())
    }
}

/// One write; 2xx → its `data` (create answers 201). Records the write capability it reveals.
async fn write(c: &Client<'_>, pool: &PgPool, method: Method, path: &str, body: Option<&Value>) -> Result<Value, UpError> {
    let (status, v) = c.raw(method, path, body).await?;
    let msg = error_text(&v);
    match status {
        200..=299 => {
            note_writes(pool, Writes::Allowed).await;
            Ok(v.get("data").cloned().unwrap_or(Value::Null))
        }
        403 if msg.as_deref().is_some_and(|m| m.starts_with(WRITES_OFF)) => {
            note_writes(pool, Writes::Denied).await;
            Err(UpError::ReadOnly)
        }
        404 => Err(UpError::NotFound),
        s => Err(UpError::Failed(match msg {
            Some(m) => format!("TeslaMateApi answered HTTP {s}: {m}"),
            None => format!("TeslaMateApi answered HTTP {s}"),
        })),
    }
}

fn one(data: Value) -> Result<UpGeofence, UpError> {
    let g: UpGeofence = serde_json::from_value(data.get("geofence").cloned().unwrap_or(Value::Null))
        .map_err(|_| UpError::Failed("TeslaMateApi sent an unexpected geofence".into()))?;
    if g.usable() { Ok(g) } else { Err(UpError::Failed("TeslaMateApi sent a geofence Aperture can't store".into())) }
}

pub async fn up_create(c: &Client<'_>, pool: &PgPool, i: &GeofenceInput) -> Result<UpGeofence, UpError> {
    one(write(c, pool, Method::POST, "/geofences", Some(&body_of(i))).await?)
}

pub async fn up_update(c: &Client<'_>, pool: &PgPool, id: i64, i: &GeofenceInput) -> Result<UpGeofence, UpError> {
    one(write(c, pool, Method::PUT, &format!("/geofences/{id}"), Some(&body_of(i))).await?)
}

/// Deletes upstream; a geofence already gone counts as deleted.
pub async fn up_delete(c: &Client<'_>, pool: &PgPool, id: i64) -> Result<(), UpError> {
    match write(c, pool, Method::DELETE, &format!("/geofences/{id}"), None).await {
        Ok(_) | Err(UpError::NotFound) => Ok(()),
        Err(e) => Err(e),
    }
}

// ------------------------------------------------------------------ local rows

/// Takes the geofence sync lock for the rest of `conn`'s transaction.
pub async fn lock(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(LOCK_KEY).execute(conn).await?;
    Ok(())
}

async fn local_circles(conn: &mut PgConnection) -> Result<HashMap<i64, Circle>, sqlx::Error> {
    let rows: Vec<(i64, f64, f64, f64)> =
        sqlx::query_as("SELECT id::int8, latitude::float8, longitude::float8, radius::float8 FROM geofences").fetch_all(&mut *conn).await?;
    Ok(rows.into_iter().map(|(id, lat, lon, radius)| (id, Circle { lat, lon, radius })).collect())
}

/// Writes `g` under its own id. Returns the previous circle (`None`: new row).
pub async fn upsert_row(conn: &mut PgConnection, g: &UpGeofence) -> Result<Option<Circle>, sqlx::Error> {
    let old: Option<(f64, f64, f64)> =
        sqlx::query_as("SELECT latitude::float8, longitude::float8, radius::float8 FROM geofences WHERE id = $1 FOR UPDATE")
            .bind(g.geofence_id)
            .fetch_optional(&mut *conn)
            .await?;
    let now = chrono::Utc::now().naive_utc();
    let name: String = g.name.trim().chars().take(255).collect();
    sqlx::query(
        "INSERT INTO geofences (id, name, latitude, longitude, radius, billing_type, cost_per_unit, session_fee, inserted_at, updated_at) \
         VALUES ($1, $2, $3::numeric, $4::numeric, $5::float8, $6::text::billing_type, $7::numeric, $8::numeric, $9, $10) \
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude, \
           radius = EXCLUDED.radius, billing_type = EXCLUDED.billing_type, cost_per_unit = EXCLUDED.cost_per_unit, \
           session_fee = EXCLUDED.session_fee, inserted_at = EXCLUDED.inserted_at, updated_at = EXCLUDED.updated_at",
    )
    .bind(g.geofence_id)
    .bind(name)
    .bind(g.latitude)
    .bind(g.longitude)
    .bind(g.radius.round())
    .bind(&g.billing_type)
    .bind(g.cost_per_unit)
    .bind(g.session_fee)
    .bind(g.inserted_at.as_deref().and_then(utc).unwrap_or(now))
    .bind(g.updated_at.as_deref().and_then(utc).unwrap_or(now))
    .execute(&mut *conn)
    .await?;
    Ok(old.map(|(lat, lon, radius)| Circle { lat, lon, radius }))
}

/// The local half of a synced write: stores TeslaMate's row (origin `teslamate`) and reassigns
/// drives/charges in the old and new circle when it appeared, moved or was resized.
pub async fn apply_row(conn: &mut PgConnection, g: &UpGeofence) -> Result<(), sqlx::Error> {
    let old = upsert_row(conn, g).await?;
    set_origin(conn, g.geofence_id, GeofenceOrigin::Teslamate).await?;
    let new = g.circle();
    match old {
        Some(o) if o.same(&new) => {}
        Some(o) => {
            gdb::recompute_circle(conn, o.lat, o.lon, o.radius).await?;
            gdb::recompute_circle(conn, new.lat, new.lon, new.radius).await?;
        }
        None => gdb::recompute_circle(conn, new.lat, new.lon, new.radius).await?,
    }
    Ok(())
}

/// A free id above every local id and `at_least`.
pub async fn next_free_id(conn: &mut PgConnection, at_least: i64) -> Result<i64, sqlx::Error> {
    let max: i64 = sqlx::query_scalar("SELECT COALESCE(max(id), 0)::int8 FROM geofences").fetch_one(conn).await?;
    Ok(max.max(at_least) + 1)
}

/// Moves `geofences_id_seq` past `max(id)` (never backwards).
pub async fn bump_sequence(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT setval(pg_get_serial_sequence('geofences', 'id'), \
           GREATEST((SELECT COALESCE(max(id), 1) FROM geofences), \
                    (SELECT last_value FROM geofences_id_seq)))",
    )
    .execute(conn)
    .await?;
    Ok(())
}

async fn table_exists(conn: &mut PgConnection, t: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL").bind(t).fetch_one(conn).await
}

/// Renumbers geofence `old` to the free id `new`, moving every reference (docs/API.md "Read sync",
/// step 1): the row is copied under `new`, drives/charges, its schedule, origin, the parking
/// setting's `hidden_geofence_ids` and Ion proposals follow, then `old` is deleted. The caller
/// refreshes the settings cache after committing (`geofence_backend::refresh_parking_cache`).
pub async fn renumber(conn: &mut PgConnection, old: i64, new: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at, cost_per_unit, session_fee, billing_type) \
         SELECT $2, name, latitude, longitude, radius, inserted_at, updated_at, cost_per_unit, session_fee, billing_type \
         FROM geofences WHERE id = $1",
    )
    .bind(old)
    .bind(new)
    .execute(&mut *conn)
    .await?;
    for (table, col) in [("drives", "start_geofence_id"), ("drives", "end_geofence_id"), ("charging_processes", "geofence_id")] {
        sqlx::query(sqlf!("UPDATE {table} SET {col} = $2 WHERE {col} = $1")).bind(old).bind(new).execute(&mut *conn).await?;
    }
    let mut stmts: Vec<&str> = vec!["UPDATE aperture.geofence_origin SET geofence_id = $2 WHERE geofence_id = $1"];
    if table_exists(conn, "aperture.geofence_tariffs").await? {
        stmts.push("UPDATE aperture.geofence_tariffs SET geofence_id = $2 WHERE geofence_id = $1");
    }
    if table_exists(conn, "aperture.settings").await? {
        stmts.push(
            "UPDATE aperture.settings SET value = jsonb_set(value, '{hidden_geofence_ids}', \
               (SELECT COALESCE(jsonb_agg(CASE WHEN e = to_jsonb($1::int8) THEN to_jsonb($2::int8) ELSE e END), '[]'::jsonb) \
                FROM jsonb_array_elements(value->'hidden_geofence_ids') e)) \
             WHERE key = 'parking' AND jsonb_typeof(value->'hidden_geofence_ids') = 'array' \
               AND value->'hidden_geofence_ids' @> to_jsonb($1::int8)",
        );
    }
    if table_exists(conn, "aperture.ai_proposals").await? {
        stmts.extend([
            "UPDATE aperture.ai_proposals SET target_id = $2 WHERE target_type = 'geofence' AND target_id = $1",
            "UPDATE aperture.ai_proposals SET payload = jsonb_set(payload, '{id}', to_jsonb($2::int8)) \
             WHERE status = 'pending' AND kind IN ('geofence_update', 'geofence_delete') AND payload->'id' = to_jsonb($1::int8)",
            "UPDATE aperture.ai_proposals SET payload = jsonb_set(payload, '{geofence_id}', to_jsonb($2::int8)) \
             WHERE status = 'pending' AND kind = 'geofence_schedule' AND payload->'geofence_id' = to_jsonb($1::int8)",
            "UPDATE aperture.ai_proposals SET undo = jsonb_set(undo, '{id}', to_jsonb($2::int8)) \
             WHERE status = 'applied' AND kind IN ('geofence_create', 'geofence_update') AND undo->'id' = to_jsonb($1::int8)",
        ]);
    }
    for q in stmts {
        sqlx::query(q).bind(old).bind(new).execute(&mut *conn).await?;
    }
    sqlx::query("DELETE FROM geofences WHERE id = $1").bind(old).execute(&mut *conn).await?;
    Ok(())
}

/// Deletes a geofence that disappeared upstream like a local delete: its rows go to the nearest
/// other containing geofence (else NULL), its schedule and origin rows are dropped.
async fn delete_local(conn: &mut PgConnection, id: i64) -> Result<(), sqlx::Error> {
    gdb::release(conn, id, None).await?;
    if table_exists(conn, "aperture.geofence_tariffs").await? {
        sqlx::query("DELETE FROM aperture.geofence_tariffs WHERE geofence_id = $1").bind(id).execute(&mut *conn).await?;
    }
    forget_origin(conn, id).await?;
    sqlx::query("DELETE FROM geofences WHERE id = $1").bind(id).execute(&mut *conn).await?;
    Ok(())
}

/// Stores TeslaMate's geofence `g` as the local row `g.geofence_id`, first moving an Aperture-only
/// geofence out of the way if it holds that id. Returns the renumbering done (old, new).
pub async fn adopt(conn: &mut PgConnection, g: &UpGeofence) -> Result<Option<(i64, i64)>, sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM geofences WHERE id = $1)").bind(g.geofence_id).fetch_one(&mut *conn).await?;
    let mut moved = None;
    if exists && origin_of(conn, g.geofence_id).await? == GeofenceOrigin::Aperture {
        let new = next_free_id(conn, g.geofence_id).await?;
        renumber(conn, g.geofence_id, new).await?;
        moved = Some((g.geofence_id, new));
    }
    apply_row(conn, g).await?;
    bump_sequence(conn).await?;
    Ok(moved)
}

// ------------------------------------------------------------------ read sync

/// Outcome of one geofence sync step.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SyncOutcome {
    pub mode: Option<GeofenceSync>,
    /// TeslaMate geofences mirrored this run.
    pub upstream: usize,
    /// Aperture-only geofences renumbered because TeslaMate uses their id: (old, new).
    pub renumbered: Vec<(i64, i64)>,
}

/// Makes the local geofences match TeslaMate's list (docs/API.md "Read sync", steps 1–5), in one
/// transaction. Returns the renumberings.
pub async fn apply_list(pool: &PgPool, rows: &[UpGeofence]) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    ensure_schema(&mut tx).await?;
    let mut local = local_circles(&mut tx).await?;
    let teslamate = teslamate_ids(&mut tx).await?;
    let up_ids: HashSet<i64> = rows.iter().map(|r| r.geofence_id).collect();
    let max_up = up_ids.iter().copied().max().unwrap_or(0);

    // 1. Aperture-only geofences holding a TeslaMate id move to fresh ids.
    let mut colliding: Vec<i64> = local.keys().copied().filter(|id| !teslamate.contains(id) && up_ids.contains(id)).collect();
    colliding.sort_unstable();
    let mut renumbered = Vec::new();
    let mut next = next_free_id(&mut tx, max_up).await?;
    for old in colliding {
        renumber(&mut tx, old, next).await?;
        if let Some(c) = local.remove(&old) {
            local.insert(next, c);
        }
        renumbered.push((old, next));
        next += 1;
    }

    // 2. Upsert; remember every circle whose membership may have changed.
    let mut affected: Vec<Circle> = Vec::new();
    for g in rows {
        let old = upsert_row(&mut tx, g).await?;
        set_origin(&mut tx, g.geofence_id, GeofenceOrigin::Teslamate).await?;
        let new = g.circle();
        match old {
            Some(o) if o.same(&new) => {}
            Some(o) => affected.extend([o, new]),
            None => affected.push(new),
        }
    }

    // 3. TeslaMate geofences gone upstream.
    for id in teslamate.iter().copied().filter(|id| !up_ids.contains(id)) {
        match local.get(&id) {
            Some(c) => {
                affected.push(*c);
                delete_local(&mut tx, id).await?;
            }
            None => forget_origin(&mut tx, id).await?,
        }
    }

    // 4. TeslaMate's apply_geofence for each changed circle; 5. the sequence.
    for c in &affected {
        gdb::recompute_circle(&mut tx, c.lat, c.lon, c.radius).await?;
    }
    bump_sequence(&mut tx).await?;
    tx.commit().await?;
    Ok(renumbered)
}

#[derive(Deserialize)]
struct ListData {
    geofences: Option<Vec<Value>>,
}

/// One sync step, called right after `/cars` succeeded in the same run: detects the endpoints
/// (404 = not supported), probes whether writes are allowed, then [`apply_list`]. Upstream
/// errors other than a 404 keep the previous state and don't fail the run; only network /
/// policy errors and Aperture's database stop it.
pub async fn sync(c: &Client<'_>, pool: &PgPool) -> Result<SyncOutcome, MirrorError> {
    {
        let mut conn = pool.acquire().await?;
        ensure_schema(&mut conn).await?;
    }
    let prev = capability(pool).await;
    let (status, v) = c.raw(Method::GET, "/geofences", None).await?;
    let rows: Vec<UpGeofence> = match status {
        404 => {
            save_capability(pool, Capability { supported: false, writes: Writes::Unknown }).await?;
            return Ok(SyncOutcome { mode: Some(GeofenceSync::ApertureOnly), ..Default::default() });
        }
        200..=299 => match serde_json::from_value::<ListData>(v.get("data").cloned().unwrap_or(Value::Null)) {
            Ok(d) => {
                let all = d.geofences.unwrap_or_default();
                let n = all.len();
                let ok: Vec<UpGeofence> =
                    all.into_iter().filter_map(|g| serde_json::from_value::<UpGeofence>(g).ok()).filter(UpGeofence::usable).collect();
                if ok.len() < n {
                    tracing::warn!(skipped = n - ok.len(), "TeslaMateApi geofences Aperture can't store were skipped");
                }
                ok
            }
            Err(_) => {
                tracing::warn!("unexpected TeslaMateApi geofence list; geofence sync skipped this run");
                return Ok(SyncOutcome { mode: Some(prev.mode()), ..Default::default() });
            }
        },
        s => {
            tracing::warn!(status = s, error = error_text(&v).unwrap_or_default(), "TeslaMateApi geofence list failed; kept the previous state");
            return Ok(SyncOutcome { mode: Some(prev.mode()), ..Default::default() });
        }
    };
    // Side-effect-free write probe: an id no geofence has, an empty body.
    let writes = match c.raw(Method::PUT, &format!("/geofences/{PROBE_ID}"), Some(&json!({}))).await {
        Ok((403, b)) if error_text(&b).is_some_and(|m| m.starts_with(WRITES_OFF)) => Writes::Denied,
        Ok((404, _)) => Writes::Allowed,
        _ => if prev.supported { prev.writes } else { Writes::Unknown },
    };
    let cap = Capability { supported: true, writes };
    save_capability(pool, cap).await?;
    let renumbered = apply_list(pool, &rows).await?;
    if !renumbered.is_empty() {
        tracing::info!(count = renumbered.len(), "renumbered Aperture-only geofences whose ids TeslaMate uses");
    }
    Ok(SyncOutcome { mode: Some(cap.mode()), upstream: rows.len(), renumbered })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> UpGeofence {
        UpGeofence {
            geofence_id: 1,
            name: "Home".into(),
            latitude: 37.7694,
            longitude: -122.4862,
            radius: 50.0,
            billing_type: "per_kwh".into(),
            cost_per_unit: Some(0.32),
            session_fee: None,
            inserted_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn modes() {
        assert_eq!(Capability::default().mode(), GeofenceSync::ApertureOnly);
        assert_eq!(Capability { supported: true, writes: Writes::Unknown }.mode(), GeofenceSync::Synced);
        assert_eq!(Capability { supported: true, writes: Writes::Allowed }.mode(), GeofenceSync::Synced);
        assert_eq!(Capability { supported: true, writes: Writes::Denied }.mode(), GeofenceSync::SyncedReadOnly);
        assert_eq!(serde_json::to_value(GeofenceSync::SyncedReadOnly).unwrap(), "synced_read_only");
    }

    #[test]
    fn usable_rows() {
        assert!(g().usable());
        assert!(!UpGeofence { geofence_id: 0, ..g() }.usable());
        assert!(!UpGeofence { name: "  ".into(), ..g() }.usable());
        assert!(!UpGeofence { latitude: 91.0, ..g() }.usable());
        assert!(!UpGeofence { billing_type: "flat".into(), ..g() }.usable());
        assert!(!UpGeofence { cost_per_unit: Some(-1.0), ..g() }.usable());
    }

    #[test]
    fn circles_and_body() {
        let a = g().circle();
        assert!(a.same(&Circle { lat: 37.7694002, ..a }));
        assert!(!a.same(&Circle { radius: 60.0, ..a }));
        let i = GeofenceInput {
            name: " Home ".into(),
            latitude: 37.76940049,
            longitude: -122.4862,
            radius: 49.6,
            billing_type: "per_kwh".into(),
            cost_per_unit: None,
            session_fee: Some(1.5),
            id: None,
        };
        let b = body_of(&i);
        assert_eq!(b["name"], "Home");
        assert_eq!(b["radius"], 50);
        assert_eq!(b["latitude"], 37.7694);
        assert!(b["cost_per_unit"].is_null() && b.as_object().unwrap().contains_key("cost_per_unit"));
    }
}
