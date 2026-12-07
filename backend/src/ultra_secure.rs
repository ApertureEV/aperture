//! Settings → Privacy & Security: Ultra Secure Mode, the Internet Access switch, the
//! Vehicle Controls switch (docs/API.md "Ultra Secure Mode") and View-only mode
//! (docs/API.md "View-only mode").
//!
//! Stored in `aperture.settings` under [`KEY`] and applied to two process-wide gates at
//! startup and on every change:
//! - internet: `egress::set_internet_access(!ultra_secure && internet_access && !APERTURE_INTERNET_ACCESS=off)` (egress.rs
//!   itself ignores the call while `APERTURE_ULTRA_SECURE` locks it);
//! - vehicle controls: [`crate::control::set_runtime_block`].

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{config::Config, control::RuntimeBlock, settings::KvStore};

/// `APERTURE_VIEW_ONLY=on` (set once at startup by `main`).
static VIEW_ONLY_ENV: AtomicBool = AtomicBool::new(false);

/// Locks View-only mode on for the life of the process (`APERTURE_VIEW_ONLY=on`).
pub fn lock_view_only() {
    VIEW_ONLY_ENV.store(true, Ordering::SeqCst);
}

/// Whether `APERTURE_VIEW_ONLY=on` locked View-only mode at startup.
pub fn view_only_env_locked() -> bool {
    VIEW_ONLY_ENV.load(Ordering::SeqCst)
}

/// `APERTURE_INTERNET_ACCESS=off` (set once at startup by `main`).
static INTERNET_OFF_ENV: AtomicBool = AtomicBool::new(false);

/// Locks internet access off for the life of the process (`APERTURE_INTERNET_ACCESS=off`): turns
/// it off now, and [`SecurityState::apply`] never turns it back on.
pub fn lock_internet_off() {
    INTERNET_OFF_ENV.store(true, Ordering::SeqCst);
    crate::egress::set_internet_access(false);
}

/// Whether `APERTURE_INTERNET_ACCESS=off` locked internet access off at startup.
pub fn internet_locked_off() -> bool {
    INTERNET_OFF_ENV.load(Ordering::SeqCst)
}

/// View-only mode in effect: forced by the environment, or switched on in Settings.
pub async fn view_only_active(cfg: &Config, kv: &KvStore) -> bool {
    cfg.view_only || SecurityState::load(kv).await.view_only
}

/// `aperture.settings` key.
pub const KEY: &str = "security";

/// The three switches as stored.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct SecurityState {
    pub ultra_secure: bool,
    pub internet_access: bool,
    pub vehicle_controls: bool,
    /// View-only mode: every mutating API route answers 403 `view_only`, except turning
    /// this switch back off (with a confirmation).
    pub view_only: bool,
}

impl Default for SecurityState {
    fn default() -> Self {
        Self { ultra_secure: false, internet_access: true, vehicle_controls: true, view_only: false }
    }
}

/// `PUT /api/v1/security` body.
#[derive(Deserialize, Debug, Default, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct SecurityPatch {
    #[garde(skip)]
    pub ultra_secure: Option<bool>,
    #[garde(skip)]
    pub internet_access: Option<bool>,
    #[garde(skip)]
    pub vehicle_controls: Option<bool>,
    /// Turning View-only mode off needs `confirm: true`.
    #[garde(skip)]
    pub view_only: Option<bool>,
    /// `true` to confirm loosening a switch (Ultra Secure Mode or View-only mode off).
    #[serde(default)]
    #[garde(skip)]
    pub confirm: Option<bool>,
}

/// Why a patch was refused (mapped to HTTP by the handler).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    /// `APERTURE_ULTRA_SECURE=on`: nothing can be loosened (409 `ultra_secure_locked`).
    Locked,
    /// Turning Ultra Secure or View-only off needs `confirm: true` (400 `confirmation_required`).
    ConfirmationRequired,
    /// View-only mode is on: the only accepted change is turning it off (403 `view_only`).
    ViewOnly,
}

impl SecurityState {
    pub async fn load(kv: &KvStore) -> Self {
        kv.get(KEY).await.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    pub async fn save(&self, kv: &KvStore) {
        kv.put(KEY, serde_json::to_value(self).unwrap_or(Value::Null)).await;
    }

    /// Internet access for external purposes, given the env lock.
    pub fn internet_allowed(&self, env_locked: bool) -> bool {
        !env_locked && !self.ultra_secure && self.internet_access
    }

    /// The run-time vehicle-controls block, given the env lock.
    pub fn controls_block(&self, env_locked: bool) -> Option<RuntimeBlock> {
        if env_locked || self.ultra_secure {
            Some(RuntimeBlock::UltraSecure)
        } else if self.view_only {
            Some(RuntimeBlock::ViewOnly)
        } else if !self.vehicle_controls {
            Some(RuntimeBlock::SwitchedOff)
        } else {
            None
        }
    }

    /// Pushes this state into the egress guard and the vehicle-controls gate.
    pub fn apply(&self) {
        let locked = crate::egress::ultra_secure_locked();
        crate::egress::set_internet_access(!self.ultra_secure && self.internet_access && !internet_locked_off());
        crate::control::set_runtime_block(self.controls_block(locked));
    }

    /// Loads the stored state and applies it (startup).
    pub async fn load_and_apply(kv: &KvStore) -> Self {
        let s = Self::load(kv).await;
        s.apply();
        if s.ultra_secure {
            tracing::warn!("Ultra Secure Mode is on (Settings): no vehicle controls, no internet access");
        } else {
            if !s.internet_access {
                tracing::info!("internet access is off (Settings → Privacy & Security)");
            }
            if !s.vehicle_controls {
                tracing::info!("vehicle controls are off (Settings → Privacy & Security)");
            }
        }
        s
    }

    /// The new state after `p`, or why it is refused.
    pub fn patched(&self, p: &SecurityPatch, env_locked: bool) -> Result<Self, PatchError> {
        if self.view_only {
            let only_off = p.view_only == Some(false)
                && p.ultra_secure.is_none()
                && p.internet_access.is_none()
                && p.vehicle_controls.is_none();
            if !only_off {
                return Err(PatchError::ViewOnly);
            }
            if p.confirm != Some(true) {
                return Err(PatchError::ConfirmationRequired);
            }
            return Ok(Self { view_only: false, ..*self });
        }
        if env_locked && (p.ultra_secure == Some(false) || p.internet_access == Some(true) || p.vehicle_controls == Some(true)) {
            return Err(PatchError::Locked);
        }
        if self.ultra_secure && p.ultra_secure == Some(false) && p.confirm != Some(true) {
            return Err(PatchError::ConfirmationRequired);
        }
        let mut n = *self;
        if let Some(v) = p.ultra_secure {
            n.ultra_secure = v;
        }
        if let Some(v) = p.internet_access {
            n.internet_access = v;
        }
        if let Some(v) = p.vehicle_controls {
            n.vehicle_controls = v;
        }
        if let Some(v) = p.view_only {
            n.view_only = v;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(u: Option<bool>, i: Option<bool>, v: Option<bool>, confirm: bool) -> SecurityPatch {
        SecurityPatch { ultra_secure: u, internet_access: i, vehicle_controls: v, view_only: None, confirm: confirm.then_some(true) }
    }

    #[tokio::test]
    async fn persists_and_defaults() {
        let kv = KvStore::memory_only();
        assert_eq!(SecurityState::load(&kv).await, SecurityState::default());
        let s = SecurityState { ultra_secure: true, internet_access: false, vehicle_controls: true, view_only: false };
        s.save(&kv).await;
        assert_eq!(SecurityState::load(&kv).await, s);
        // Missing fields fall back to the defaults; garbage falls back entirely.
        kv.put(KEY, serde_json::json!({"ultra_secure": true})).await;
        assert_eq!(SecurityState::load(&kv).await, SecurityState { ultra_secure: true, ..Default::default() });
        kv.put(KEY, serde_json::json!("nope")).await;
        assert_eq!(SecurityState::load(&kv).await, SecurityState::default());
    }

    #[test]
    fn effective_gates() {
        let d = SecurityState::default();
        assert!(d.internet_allowed(false));
        assert_eq!(d.controls_block(false), None);
        let ultra = SecurityState { ultra_secure: true, ..d };
        assert!(!ultra.internet_allowed(false));
        assert_eq!(ultra.controls_block(false), Some(RuntimeBlock::UltraSecure));
        let net_off = SecurityState { internet_access: false, ..d };
        assert!(!net_off.internet_allowed(false));
        assert_eq!(net_off.controls_block(false), None);
        let ctl_off = SecurityState { vehicle_controls: false, ..d };
        assert!(ctl_off.internet_allowed(false));
        assert_eq!(ctl_off.controls_block(false), Some(RuntimeBlock::SwitchedOff));
        // The env lock overrides everything stored.
        assert!(!d.internet_allowed(true));
        assert_eq!(d.controls_block(true), Some(RuntimeBlock::UltraSecure));
    }

    #[test]
    fn turning_on_is_instant_turning_off_needs_confirmation() {
        let d = SecurityState::default();
        let on = d.patched(&patch(Some(true), None, None, false), false).unwrap();
        assert!(on.ultra_secure);
        assert_eq!(on.patched(&patch(Some(false), None, None, false), false), Err(PatchError::ConfirmationRequired));
        let off = on.patched(&patch(Some(false), None, None, true), false).unwrap();
        assert_eq!(off, d);
        // Sub-switches are independent and keep their value under Ultra Secure.
        let s = d.patched(&patch(None, Some(false), Some(false), false), false).unwrap();
        assert_eq!(s, SecurityState { ultra_secure: false, internet_access: false, vehicle_controls: false, view_only: false });
        // A no-op "off" while already off needs nothing.
        assert!(d.patched(&patch(Some(false), None, None, false), false).is_ok());
    }

    #[test]
    fn env_lock_cannot_be_loosened() {
        let d = SecurityState::default();
        for p in [patch(Some(false), None, None, true), patch(None, Some(true), None, false), patch(None, None, Some(true), false)] {
            assert_eq!(d.patched(&p, true), Err(PatchError::Locked));
        }
        // Tightening is still accepted (it is stored for when the lock goes away).
        assert!(d.patched(&patch(Some(true), Some(false), Some(false), false), true).is_ok());
    }

    #[test]
    fn view_only_only_accepts_turning_itself_off() {
        let d = SecurityState::default();
        let on = d.patched(&SecurityPatch { view_only: Some(true), ..Default::default() }, false).unwrap();
        assert!(on.view_only);
        assert_eq!(on.controls_block(false), Some(RuntimeBlock::ViewOnly));
        // Nothing else can change while it is on.
        for p in [
            patch(Some(true), None, None, true),
            patch(None, Some(false), None, true),
            patch(None, None, Some(false), true),
            SecurityPatch { view_only: Some(false), vehicle_controls: Some(true), confirm: Some(true), ..Default::default() },
            SecurityPatch { view_only: Some(true), ..Default::default() },
        ] {
            assert_eq!(on.patched(&p, false), Err(PatchError::ViewOnly), "{p:?}");
        }
        // Turning it off needs the confirmation.
        let off = SecurityPatch { view_only: Some(false), ..Default::default() };
        assert_eq!(on.patched(&off, false), Err(PatchError::ConfirmationRequired));
        let off = SecurityPatch { view_only: Some(false), confirm: Some(true), ..Default::default() };
        assert_eq!(on.patched(&off, false).unwrap(), d);
    }
}
