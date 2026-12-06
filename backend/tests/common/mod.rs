//! Shared integration-test helpers: an age master key per state dir, generated in-test.
//!
//! The key lives in memory (keyed by state dir); for each `Config` a throwaway key file is
//! written outside the state dir and deleted right after the config has loaded it.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use aperture::vault::MasterKey;
use secrecy::{ExposeSecret, SecretString};

static KEYS: LazyLock<Mutex<HashMap<PathBuf, SecretString>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn identity_for(state_dir: &Path) -> SecretString {
    KEYS.lock().unwrap().entry(state_dir.to_path_buf()).or_insert_with(|| MasterKey::generate().identity_string()).clone()
}

/// The master key of `state_dir` (stable for the life of the test process).
pub fn master_key(state_dir: &Path) -> MasterKey {
    MasterKey::parse(identity_for(state_dir).expose_secret()).unwrap()
}

/// Adds `APERTURE_MASTER_KEY_FILE` to `env`. Keep the returned file alive until
/// `Config::from_lookup` has run; it is deleted on drop.
pub fn with_master_key(env: &mut HashMap<String, String>, state_dir: &Path) -> tempfile::NamedTempFile {
    let f = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(f.path(), identity_for(state_dir).expose_secret()).unwrap();
    env.insert("APERTURE_MASTER_KEY_FILE".into(), f.path().display().to_string());
    f
}

/// The decrypted `secrets.age` of `state_dir`.
pub fn read_secrets(state_dir: &Path) -> String {
    let ct = std::fs::read(state_dir.join("secrets.age")).unwrap();
    String::from_utf8(master_key(state_dir).decrypt(&ct).unwrap().to_vec()).unwrap()
}

/// Writes a legacy plaintext `secrets.env` (migrated into `secrets.age` when the app starts).
pub fn write_legacy(state_dir: &Path, content: &str) {
    std::fs::write(state_dir.join("secrets.env"), content).unwrap();
}

/// Aperture's own database for a test (docs/API.md "Aperture's database"):
/// `TEST_APP_DATABASE_URL` (the separate-database layout, the default deployment), or the
/// TeslaMate pool itself (legacy layout) when that is unset or `TEST_DB_LAYOUT=legacy`.
pub async fn app_db(tm: &sqlx::PgPool) -> aperture::appdb::AppDb {
    use aperture::appdb::AppDb;
    let legacy = std::env::var("TEST_DB_LAYOUT").is_ok_and(|v| v == "legacy");
    match std::env::var("TEST_APP_DATABASE_URL").ok().filter(|_| !legacy) {
        Some(url) => AppDb::separate(
            sqlx::postgres::PgPoolOptions::new().max_connections(3).connect(&url).await.expect("connect TEST_APP_DATABASE_URL"),
        ),
        None => AppDb::shared(tm.clone()),
    }
}
