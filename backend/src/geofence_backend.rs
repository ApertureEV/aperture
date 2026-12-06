//! Where geofence writes go (docs/API.md "Data source: MyTeslaMate" → Geofences):
//!
//! * [`GeofenceBackend::Db`]: TeslaMate's own database (self-hosted TeslaMate), or a mirror whose
//!   TeslaMateApi has no geofence endpoints (`aperture_only`): the local functions in
//!   `db::geofences` / `tariff::store`, exactly as before.
//! * [`GeofenceBackend::TmApi`]: a synced mirror. TeslaMate geofences change upstream first: the
//!   local change runs inside the caller's transaction, the resulting fields go to the TeslaMateApi,
//!   its answer is applied locally, and the caller commits only after that succeeded (an error
//!   drops the transaction, so nothing changes locally). Aperture-only geofences stay local; in
//!   `synced_read_only` writes to TeslaMate geofences are refused.
//!
//! The API handlers and Ion's proposals (apply/undo) call these with their own [`Tx2`] and commit
//! order. In a mirror both sides of a `Tx2` are the same database, so it is one transaction.

use axum::http::StatusCode;
use sqlx::PgConnection;

use crate::{
    appdb::{CommitOrder, Tx2},
    db::geofences::{self as gdb, Geofence, GeofenceInput, GeofenceOrigin},
    error::AppError,
    mirror::geofences::{self as mg, GeofenceSync, UpError},
    state::AppState,
    tariff::{RateSchedule, store as tariff_store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeofenceBackend {
    /// Local writes only: TeslaMate's database, or an `aperture_only` mirror (`mirror` = true).
    Db { mirror: bool },
    /// A mirror whose TeslaMateApi serves geofences.
    TmApi { read_only: bool },
}

pub fn read_only_error() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "geofences_read_only",
        "Your TeslaMateApi doesn't allow geofence changes. Turn on geofence editing in your TeslaMateApi (ENABLE_GEOFENCE_WRITES).",
    )
}

fn upstream_error(msg: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_GATEWAY, "teslamate_api_error", msg)
}

impl From<UpError> for AppError {
    fn from(e: UpError) -> Self {
        match e {
            UpError::ReadOnly => read_only_error(),
            UpError::NotFound => upstream_error("TeslaMate doesn't have this geofence anymore; the next sync removes it here"),
            UpError::Failed(m) => upstream_error(m),
        }
    }
}

fn same(a: &GeofenceInput, b: &GeofenceInput) -> bool {
    let close = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-6,
        (None, None) => true,
        _ => false,
    };
    a.name.trim() == b.name.trim()
        && mg::Circle::of(a).same(&mg::Circle::of(b))
        && a.billing_type == b.billing_type
        && close(a.cost_per_unit, b.cost_per_unit)
        && close(a.session_fee, b.session_fee)
}

impl GeofenceBackend {
    /// The backend for the current data source and the last sync's capability.
    pub async fn of(st: &AppState) -> Self {
        if !st.mirror.enabled() {
            return GeofenceBackend::Db { mirror: false };
        }
        let Some(pool) = st.db() else { return GeofenceBackend::Db { mirror: true } };
        match mg::capability(pool).await.mode() {
            GeofenceSync::ApertureOnly => GeofenceBackend::Db { mirror: true },
            GeofenceSync::Synced => GeofenceBackend::TmApi { read_only: false },
            GeofenceSync::SyncedReadOnly => GeofenceBackend::TmApi { read_only: true },
        }
    }

    fn synced(self) -> bool {
        matches!(self, GeofenceBackend::TmApi { .. })
    }

    /// Fills `Geofence.origin`: `teslamate` in TeslaMate mode, `aperture` in an `aperture_only`
    /// mirror, else from `aperture.geofence_origin`.
    pub async fn annotate(self, st: &AppState, list: &mut [Geofence]) -> Result<(), AppError> {
        match self {
            GeofenceBackend::Db { mirror: false } => list.iter_mut().for_each(|g| g.origin = GeofenceOrigin::Teslamate),
            GeofenceBackend::Db { mirror: true } => list.iter_mut().for_each(|g| g.origin = GeofenceOrigin::Aperture),
            GeofenceBackend::TmApi { .. } => {
                let mut conn = st.pool()?.acquire().await?;
                let tm = mg::teslamate_ids(&mut conn).await?;
                for g in list {
                    g.origin = if tm.contains(&g.id) { GeofenceOrigin::Teslamate } else { GeofenceOrigin::Aperture };
                }
            }
        }
        Ok(())
    }

    /// Takes the geofence sync lock (synced mirror only). Callers that lock other rows first
    /// (Ion proposals) call this right after beginning their transaction.
    pub async fn lock(self, tx: &mut Tx2) -> Result<(), AppError> {
        if self.synced() {
            mg::lock(tx.tm()).await?;
        }
        Ok(())
    }

    /// Whether `id` is a TeslaMate geofence whose writes go upstream.
    async fn upstream_row(self, conn: &mut PgConnection, id: i64) -> Result<bool, AppError> {
        Ok(self.synced() && mg::origin_of(conn, id).await? == GeofenceOrigin::Teslamate)
    }

    /// Creates a geofence; returns its id. Synced: created in TeslaMate first (its id is kept).
    /// Read-only: created Aperture-only.
    pub async fn create_in(self, st: &AppState, tx: &mut Tx2, i: &GeofenceInput) -> Result<i64, AppError> {
        self.lock(tx).await?;
        match self {
            GeofenceBackend::TmApi { read_only: false } => {
                check_radius(i)?;
                let pool = st.pool()?;
                let c = st.mirror.client().map_err(|e| upstream_error(e.to_string()))?;
                let g = mg::up_create(&c, pool, i).await?;
                mg::adopt(tx.tm(), &g).await?;
                Ok(g.geofence_id)
            }
            _ => {
                let id = gdb::create_in(tx.tm(), i).await?;
                Ok(id)
            }
        }
    }

    /// Updates a geofence (false: no such geofence). Commit with `gdb::UPDATE_COMMIT_ORDER`.
    pub async fn update_in(self, st: &AppState, tx: &mut Tx2, id: i64, i: &GeofenceInput) -> Result<bool, AppError> {
        self.lock(tx).await?;
        if !self.upstream_row(tx.tm(), id).await? {
            return Ok(gdb::update_in(tx, id, i).await?);
        }
        let Some(before) = gdb::input_for_update(tx.tm(), id).await? else { return Ok(false) };
        if !gdb::update_in(tx, id, i).await? {
            return Ok(false);
        }
        self.push(st, tx, id, &before).await?;
        Ok(true)
    }

    /// Deletes a geofence (false: no such geofence). Commit with `gdb::DELETE_COMMIT_ORDER`.
    pub async fn delete_in(self, st: &AppState, tx: &mut Tx2, id: i64) -> Result<bool, AppError> {
        self.lock(tx).await?;
        if !self.upstream_row(tx.tm(), id).await? {
            let ok = gdb::delete_in(tx, id).await?;
            if ok && self.synced() {
                mg::forget_origin(tx.tm(), id).await?;
            }
            return Ok(ok);
        }
        if self == (GeofenceBackend::TmApi { read_only: true }) {
            return Err(read_only_error());
        }
        if !gdb::delete_in(tx, id).await? {
            return Ok(false);
        }
        mg::forget_origin(tx.tm(), id).await?;
        let c = st.mirror.client().map_err(|e| upstream_error(e.to_string()))?;
        mg::up_delete(&c, st.pool()?, id).await?;
        Ok(true)
    }

    /// Saves and switches a schedule (`None`: no such geofence). Commit with
    /// `tariff_store::set_commit_order(enabled)`.
    pub async fn set_tariff_in(self, st: &AppState, tx: &mut Tx2, id: i64, enabled: bool, s: &RateSchedule) -> Result<Option<()>, AppError> {
        self.lock(tx).await?;
        let up = self.upstream_row(tx.tm(), id).await?;
        let before = if up { gdb::input_for_update(tx.tm(), id).await? } else { None };
        let r = tariff_store::set_in(tx, id, enabled, s).await?;
        if let (Some(()), Some(b)) = (r, before) {
            self.push(st, tx, id, &b).await?;
        }
        Ok(r)
    }

    /// Deletes a schedule (false: none). Commit with `tariff_store::DELETE_COMMIT_ORDER`.
    pub async fn delete_tariff_in(self, st: &AppState, tx: &mut Tx2, id: i64) -> Result<bool, AppError> {
        self.lock(tx).await?;
        let up = self.upstream_row(tx.tm(), id).await?;
        let before = if up { gdb::input_for_update(tx.tm(), id).await? } else { None };
        let r = tariff_store::delete_in(tx, id).await?;
        if let (true, Some(b)) = (r, before) {
            self.push(st, tx, id, &b).await?;
        }
        Ok(r)
    }

    /// After a local change to TeslaMate geofence `id` inside `tx`: sends the resulting fields
    /// upstream when they differ from `before`, and applies TeslaMate's answer.
    async fn push(self, st: &AppState, tx: &mut Tx2, id: i64, before: &GeofenceInput) -> Result<(), AppError> {
        let after = gdb::input_for_update(tx.tm(), id).await?.ok_or_else(|| AppError::not_found("no such geofence"))?;
        if same(&after, before) {
            return Ok(());
        }
        if self == (GeofenceBackend::TmApi { read_only: true }) {
            return Err(read_only_error());
        }
        check_radius(&after)?;
        let c = st.mirror.client().map_err(|e| upstream_error(e.to_string()))?;
        let g = mg::up_update(&c, st.pool()?, id, &after).await?;
        if g.geofence_id != id {
            return Err(upstream_error("TeslaMateApi answered with another geofence"));
        }
        // `gdb::update_in` already reassigned for the local edit; TeslaMate's rule for the
        // circle before the edit too (apply_row only sees the circle it overwrites).
        let old = mg::Circle::of(before);
        let new = mg::Circle::of(&after);
        mg::apply_row(tx.tm(), &g).await?;
        if !old.same(&new) {
            gdb::recompute_circle(tx.tm(), old.lat, old.lon, old.radius).await?;
            gdb::recompute_circle(tx.tm(), new.lat, new.lon, new.radius).await?;
        }
        Ok(())
    }

    /// `POST /geofences/:id/copy-to-teslamate`: creates the Aperture-only geofence upstream and
    /// adopts TeslaMate's id. Returns the new id.
    pub async fn copy_to_teslamate(self, st: &AppState, id: i64) -> Result<i64, AppError> {
        match self {
            GeofenceBackend::TmApi { read_only: false } => {}
            GeofenceBackend::TmApi { read_only: true } => return Err(read_only_error()),
            GeofenceBackend::Db { .. } => {
                return Err(AppError::new(
                    StatusCode::CONFLICT,
                    "geofence_sync_unavailable",
                    "geofences can only be copied when your TeslaMateApi syncs them",
                ));
            }
        }
        let (pool, app) = st.pools()?;
        let mut tx = Tx2::begin(pool, app).await?;
        self.lock(&mut tx).await?;
        let Some(input) = gdb::input_for_update(tx.tm(), id).await? else { return Err(AppError::not_found("no such geofence")) };
        if mg::origin_of(tx.tm(), id).await? == GeofenceOrigin::Teslamate {
            return Err(AppError::new(StatusCode::CONFLICT, "already_in_teslamate", "this geofence is already in TeslaMate"));
        }
        check_radius(&input)?;
        let c = st.mirror.client().map_err(|e| upstream_error(e.to_string()))?;
        let g = mg::up_create(&c, pool, &input).await?;
        let new = g.geofence_id;
        if new != id {
            // Another Aperture-only geofence holding TeslaMate's id moves away first.
            let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM geofences WHERE id = $1)").bind(new).fetch_one(tx.tm()).await?;
            if taken {
                if mg::origin_of(tx.tm(), new).await? == GeofenceOrigin::Teslamate {
                    return Err(upstream_error("TeslaMateApi answered with the id of another TeslaMate geofence"));
                }
                let free = mg::next_free_id(tx.tm(), new).await?;
                mg::renumber(tx.tm(), new, free).await?;
            }
            mg::renumber(tx.tm(), id, new).await?;
        }
        mg::apply_row(tx.tm(), &g).await?;
        mg::bump_sequence(tx.tm()).await?;
        tx.commit(CommitOrder::TmFirst).await?;
        refresh_parking_cache(st).await;
        Ok(new)
    }

    /// After a committed synced write: an adopted id may have renumbered an Aperture-only
    /// geofence, so the cached parking setting is re-read.
    pub async fn after_commit(self, st: &AppState) {
        if self.synced() {
            refresh_parking_cache(st).await;
        }
    }
}

fn check_radius(i: &GeofenceInput) -> Result<(), AppError> {
    if i.radius.round() >= mg::MAX_RADIUS {
        return Err(AppError::bad_request("TeslaMate geofences must have a radius under 5000 m"));
    }
    Ok(())
}

/// Re-reads the `parking` setting (its `hidden_geofence_ids` follow renumbered geofences) into
/// the settings cache.
pub async fn refresh_parking_cache(st: &AppState) {
    let Some(pool) = st.db() else { return };
    match sqlx::query_scalar::<_, serde_json::Value>("SELECT value FROM aperture.settings WHERE key = $1")
        .bind(crate::parking::settings::KEY)
        .fetch_optional(pool)
        .await
    {
        Ok(Some(v)) => st.kv.set_cached(crate::parking::settings::KEY, v).await,
        Ok(None) => {}
        Err(e) => tracing::debug!(error = %e, "parking setting not re-read"),
    }
}
