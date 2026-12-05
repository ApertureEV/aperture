//! `ParkingSettings` in `aperture.settings` under key `parking`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::KvStore;

/// `aperture.settings` key.
pub const KEY: &str = "parking";
pub const MAX_HIDDEN: usize = 50;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, utoipa::ToSchema)]
pub struct ParkingSettings {
    /// Stays inside these geofences are left out of the heat map and top spots.
    pub hidden_geofence_ids: Vec<i64>,
    /// Shorter stops are not stays.
    pub min_stay_minutes: f64,
}

impl Default for ParkingSettings {
    fn default() -> Self {
        Self { hidden_geofence_ids: Vec::new(), min_stay_minutes: 5.0 }
    }
}

#[derive(Deserialize, Debug, Default, Clone, utoipa::ToSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct ParkingSettingsPatch {
    #[garde(length(max = 50), inner(inner(range(min = 1))))]
    #[schema(max_items = 50)]
    pub hidden_geofence_ids: Option<Vec<i64>>,
    #[garde(range(min = 0.0, max = 240.0), custom(crate::api::rules::finite))]
    #[schema(minimum = 0.0, maximum = 240.0)]
    pub min_stay_minutes: Option<f64>,
}

impl ParkingSettingsPatch {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(ids) = &self.hidden_geofence_ids
            && (ids.len() > MAX_HIDDEN || ids.iter().any(|i| *i <= 0))
        {
            return Err(format!("hidden_geofence_ids must be ≤ {MAX_HIDDEN} positive ids"));
        }
        match self.min_stay_minutes {
            Some(m) if !m.is_finite() || !(0.0..=240.0).contains(&m) => Err("min_stay_minutes must be 0..240".into()),
            _ => Ok(()),
        }
    }
}

impl ParkingSettings {
    pub async fn load(kv: &KvStore) -> Self {
        let mut s = Self::default();
        if let Some(v) = kv.get(KEY).await
            && let Ok(p) = serde_json::from_value::<ParkingSettingsPatch>(v)
            && p.validate().is_ok()
        {
            s.apply(p);
        }
        s
    }

    pub async fn save(&self, kv: &KvStore) {
        kv.put(KEY, serde_json::to_value(self).unwrap_or(Value::Null)).await;
    }

    pub fn apply(&mut self, p: ParkingSettingsPatch) {
        if let Some(mut ids) = p.hidden_geofence_ids {
            ids.sort_unstable();
            ids.dedup();
            self.hidden_geofence_ids = ids;
        }
        if let Some(m) = p.min_stay_minutes {
            self.min_stay_minutes = m;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_and_validation() {
        let kv = KvStore::memory_only();
        assert_eq!(ParkingSettings::load(&kv).await, ParkingSettings::default());
        let p: ParkingSettingsPatch = serde_json::from_str(r#"{"hidden_geofence_ids":[3,1,3]}"#).unwrap();
        p.validate().unwrap();
        let mut s = ParkingSettings::load(&kv).await;
        s.apply(p);
        s.save(&kv).await;
        let l = ParkingSettings::load(&kv).await;
        assert_eq!(l.hidden_geofence_ids, vec![1, 3]);
        assert_eq!(l.min_stay_minutes, 5.0);
        for bad in [r#"{"min_stay_minutes":-1}"#, r#"{"min_stay_minutes":1000}"#, r#"{"hidden_geofence_ids":[0]}"#] {
            let p: ParkingSettingsPatch = serde_json::from_str(bad).unwrap();
            assert!(p.validate().is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<ParkingSettingsPatch>(r#"{"nope":1}"#).is_err());
    }
}
