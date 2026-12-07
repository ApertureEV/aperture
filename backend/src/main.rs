// Outbound HTTP clients are built only in `aperture::egress` (see clippy.toml).
#![deny(clippy::disallowed_methods)]

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use aperture::{
    AppState,
    appdb::{AppDb, legacy},
    build_router,
    config::{Config, DbLayout},
    mqtt,
    settings::KvStore,
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tracing_subscriber::{EnvFilter, fmt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Before anything holds a secret: no core dumps, not ptrace-able by same-user processes (Linux).
    let hardening = aperture::hardening::apply();
    fmt()
        .with_env_filter(EnvFilter::try_from_env("RUST_LOG").unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,sqlx=warn")))
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_writer(std::io::stderr)
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => {}
        Some("keygen") => return keygen(),
        Some("rekey") => return rekey(&args[1..]).await,
        Some("schema-check") => return schema_check().await,
        Some("drop-legacy-schema") => return drop_legacy_schema(&args[1..]).await,
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some(other) => anyhow::bail!("unknown command {other:?}\n{USAGE}"),
    }
    tracing::info!("process hardening: {hardening}");

    let cfg = Config::from_env()?;
    match &cfg.master_key {
        Some(k) => tracing::info!(recipient = %k.recipient(), "encryption at rest: on (age master key loaded)"),
        None => tracing::warn!(
            path = %cfg.master_key_path.display(),
            "encryption at rest: OFF (no master key). Secrets can come only from env/_FILE; Ion history is not saved; \
             raw Tesla charging JSON is skipped. See docs/SECRETS.md"
        ),
    }
    if !cfg.file_secrets.is_empty() {
        tracing::info!(vars = ?cfg.file_secrets, "secrets read from _FILE");
    }
    // Ultra Secure Mode (APERTURE_ULTRA_SECURE=on): internet off and locked, controls off.
    if aperture::egress::init_ultra_secure_from_env() {
        tracing::warn!("Ultra Secure Mode is on (APERTURE_ULTRA_SECURE): no vehicle controls, no internet access");
    }
    // APERTURE_INTERNET_ACCESS=off: internet access for external purposes off and locked.
    if !cfg.internet_access {
        aperture::ultra_secure::lock_internet_off();
        tracing::warn!("internet access is off (APERTURE_INTERNET_ACCESS)");
    }
    if cfg.allow_ui_secrets {
        tracing::warn!("APERTURE_ALLOW_UI_SECRETS is on: API keys and Privacy & Security switches can be changed in Settings");
    }
    // View-only mode (APERTURE_VIEW_ONLY=on): no mutating route is registered, locked on.
    if cfg.view_only {
        aperture::ultra_secure::lock_view_only();
        tracing::warn!("View-only mode is on (APERTURE_VIEW_ONLY): the API only reads");
    }
    // Refuse to start if the compiled-in allowlist does not match the build fingerprint.
    let fingerprint = aperture::egress::verify_fingerprint()?;
    tracing::info!("egress policy fingerprint: {fingerprint}");
    aperture::egress::init_from_env()?;
    // Mirror mode with MyTeslaMate: the one TeslaMateApi host this process may reach.
    if let Some(t) = cfg.source.tmapi().filter(|t| t.external) {
        aperture::egress::select_tmapi_host(&t.host)?;
    }
    tracing::info!(
        bind = %cfg.bind,
        auth = cfg.auth.as_str(),
        db = %cfg.db_display,
        app_db = %cfg.app_db_display,
        db_layout = cfg.db_layout.as_str(),
        mqtt = cfg.mqtt.as_ref().map(|m| m.host.as_str()).unwrap_or("<disabled>"),
        "starting aperture {}",
        env!("CARGO_PKG_VERSION")
    );

    aperture::control::log_startup(&cfg);
    // Car control on: TESLAMATEAPI_URL must be a private Docker-network service.
    aperture::control::validate_startup(&cfg).await?;

    let pool = cfg.db.clone().map(lazy_pool);
    if let Some(p) = &pool
        && let Err(e) = sqlx::query("SELECT 1").execute(p).await
    {
        tracing::warn!(error = %e, "database not reachable at startup; will retry on demand");
    }
    // Aperture's own tables (docs/API.md "Aperture's database").
    let app_db: Option<AppDb> = match &cfg.app_db {
        // No TeslaMate database yet (first run): Aperture's database will also hold the mirror once
        // it is set up in the app, so it is the shared layout from the start.
        Some(opts) if pool.is_none() => Some(AppDb::shared(lazy_pool(opts.clone()))),
        Some(opts) => Some(AppDb::separate(lazy_pool(opts.clone()))),
        None => pool.clone().map(AppDb::shared),
    };
    match cfg.db_layout {
        DbLayout::Legacy if pool.is_some() => tracing::warn!(
            "deprecated: Aperture's own data is kept in TeslaMate's database (schema aperture), which TeslaMate's \
             backup/restore does not expect. Give Aperture its own database with APERTURE_DB_* and restart: the data \
             is copied over automatically (docs/API.md \"Aperture's database\")"
        ),
        DbLayout::Mirror { from_database_env: true } => tracing::warn!(
            "deprecated: APERTURE_SOURCE=teslamateapi reads Aperture's database from DATABASE_*; rename them to \
             APERTURE_DB_* (same meaning)"
        ),
        _ => {}
    }
    if let (DbLayout::Separate, Some(app)) = (cfg.db_layout, &app_db) {
        match legacy::check_not_teslamate(app).await {
            Ok(true) => {
                // One-time copy of the legacy `aperture` schema out of TeslaMate's database.
                if let (Some(tm), false) = (&pool, cfg.no_migrate) {
                    legacy::migrate_on_startup(tm, app).await;
                }
            }
            Ok(false) => tracing::warn!("Aperture's database not reachable at startup; will retry on demand"),
            Err(e) => anyhow::bail!(e),
        }
    }

    // Mirror mode: Aperture's own database gets TeslaMate's layout (once); a real TeslaMate
    // database is refused. Never in `teslamate` mode.
    if let Some(t) = cfg.source.tmapi() {
        let Some(p) = &pool else {
            anyhow::bail!("APERTURE_SOURCE=teslamateapi needs Aperture's own database (APERTURE_DB_URL or APERTURE_DB_HOST)");
        };
        aperture::mirror::prepare_on_startup(p, t).await?;
    }
    let kv = KvStore::init(app_db.clone(), cfg.no_migrate).await;
    let live = Arc::new(mqtt::LiveHub::new());
    let mqtt_task = cfg.mqtt.clone().map(|m| tokio::spawn(mqtt::run(m, live.clone())));
    if mqtt_task.is_none() && cfg.source.tmapi().is_none() && pool.is_some() {
        tracing::warn!("MQTT_HOST not set; live state comes from the database only");
    }

    let bind = cfg.bind;
    let master_key = cfg.master_key.clone();
    let state = AppState::with_app_db(cfg, pool.clone(), app_db.clone(), live, kv);
    if state.secrets.load_state() == aperture::secrets_file::LoadState::WrongKey {
        anyhow::bail!(
            "secrets.age in {} cannot be decrypted with the master key at {}: restore the original key file \
             (or move secrets.age away and re-enter the keys in Settings)",
            state.cfg.state_dir.display(),
            state.cfg.master_key_path.display()
        );
    }
    // Keys saved in Settings by an earlier version keep working (read-only unless APERTURE_ALLOW_UI_SECRETS).
    if !state.cfg.allow_ui_secrets {
        use aperture::secrets_file::{TESLA_REFRESH_SEED, TESLA_REFRESH_TOKEN, UI_KEYS};
        // A rotated refresh token with a chain seed descends from the env token: not a Settings entry.
        let rotated = state.secrets.get(TESLA_REFRESH_SEED).is_some();
        let saved: Vec<&str> = UI_KEYS
            .into_iter()
            .filter(|k| state.secrets.get(k).is_some() && !(rotated && *k == TESLA_REFRESH_TOKEN))
            .collect();
        if !saved.is_empty() {
            tracing::info!(
                vars = ?saved,
                "keys saved in Settings by an earlier version are still used (read-only); move them to the environment \
                 or _FILE secrets. See docs/SECRETS.md"
            );
        }
    }
    // Encrypt Ion history / raw Tesla JSON rows written before the master key existed.
    if let (Some(p), Some(k)) = (&app_db, master_key) {
        tokio::spawn(aperture::encrypted_fields::migrate_on_startup(p.clone(), k));
    }
    // Settings → Privacy & Security: Ultra Secure Mode, Internet Access, Vehicle Controls.
    aperture::ultra_secure::SecurityState::load_and_apply(&state.kv).await;
    // Only the AI provider selected for Ion (if it is enabled) may be contacted.
    aperture::ai::sync_egress(&aperture::ai::settings::AiSettings::load(&state.kv).await);
    // NHTSA lookups (opt-in): blocked by the guard unless enabled in Settings.
    aperture::vehicle::settings::VehicleSettings::load_synced(&state.kv).await;
    // EIA fuel prices / ECB exchange rates: reachable only while enabled in settings.
    aperture::fuel::sync_egress(&aperture::insights::InsightSettings::load(&state.kv).await);
    // Tesla Fleet connection: only the provider selected in Settings (none by default).
    aperture::fleet::settings::FleetSettings::load_synced(&state.kv).await;
    // First run: a MyTeslaMate / TeslaMateApi config saved in the app (env wins) starts mirror mode.
    aperture::mirror::setup::load_on_startup(&state).await;
    if pool.is_none() && state.db().is_none() {
        tracing::info!(
            can_configure = aperture::mirror::setup::can_configure(&state),
            "no TeslaMate data source configured yet: the app shows the first-run setup"
        );
    }
    aperture::egress::log_startup(&state);
    if let Some(cf) = state.cf.clone() {
        // Warm the Cloudflare Access key cache (only in this mode).
        tokio::spawn(async move { cf.jwks.refresh().await });
    }
    // TeslaMate schema check: at startup, then periodically (reported in Settings → About).
    let check_writes = !state.cfg.view_only;
    let schema_task = tokio::spawn(aperture::db::schema_check::run_when_configured(state.clone(), check_writes));
    let dcfc_task = tokio::spawn(aperture::dcfc::run_background(state.clone()));
    let fuel_task = tokio::spawn(aperture::fuel::run_background(state.clone()));
    // Notifications: watches live state; sends only when enabled and a URL is configured.
    let notify_task = tokio::spawn(aperture::notify::run_background(state.clone()));
    // Time-of-use schedules: prices new sessions in geofences with an enabled schedule (DB only, no network).
    let tariff_task = tokio::spawn(aperture::tariff::store::run_background(state.clone()));
    // Tesla Fleet: charging history + FSD history, and the FSD stream while a car is driving.
    let fleet_task = tokio::spawn(aperture::fleet::run_background(state.clone()));
    let fsd_task = tokio::spawn(aperture::fleet::run_fsd_stream(state.clone()));
    // TeslaMateApi mirror (APERTURE_SOURCE=teslamateapi only; return at once otherwise).
    let mirror_task = tokio::spawn(aperture::mirror::run_background(state.clone()));
    let mirror_live_task = tokio::spawn(aperture::mirror::live::run(state.clone()));
    // Vehicle connectivity: RivianMate mirror (only when APERTURE_RIVIANMATE_DATABASE_URL is set).
    let provider_tasks = aperture::connectivity::spawn_background(&state);
    // Smart-charging automation: only exists with car control compiled in and enabled.
    #[cfg(feature = "car-control")]
    let smart_task = aperture::smart_charge::scheduler::spawn(state.clone());
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(bind).await.with_context(|| format!("binding {bind}"))?;
    tracing::info!("listening on http://{bind}");
    // Connect info gives the auth layer the socket peer (trusted-proxy checks).
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown())
        .await?;

    schema_task.abort();
    dcfc_task.abort();
    fuel_task.abort();
    notify_task.abort();
    tariff_task.abort();
    fleet_task.abort();
    fsd_task.abort();
    mirror_task.abort();
    mirror_live_task.abort();
    for t in provider_tasks {
        t.abort();
    }
    #[cfg(feature = "car-control")]
    if let Some(t) = smart_task {
        t.abort();
    }
    if let Some(t) = mqtt_task {
        t.abort();
    }
    if let Some(p) = pool {
        p.close().await;
    }
    if let Some(a) = app_db.filter(AppDb::is_separate) {
        a.pg().close().await;
    }
    tracing::info!("stopped");
    Ok(())
}

const USAGE: &str = "usage: aperture [serve]
       aperture schema-check                 check TeslaMate's database has every table/column Aperture needs
                                             (exit 0 ok, 1 mismatch, 2 unreachable)
       aperture keygen                       print a new age master key (identity) to stdout
       aperture rekey --new-key-file PATH    re-encrypt secrets.age and the encrypted DB fields to a new master key
                                             (stop the server first; the current key is read from APERTURE_MASTER_KEY_FILE)
       aperture drop-legacy-schema --yes     after the move to Aperture's own database (APERTURE_DB_*): drop the old
                                             `aperture` schema from TeslaMate's database, only if its row counts still
                                             match the copy";

fn lazy_pool(opts: PgConnectOptions) -> PgPool {
    let opts = opts.application_name("aperture").options([("statement_timeout", "60s")]);
    PgPoolOptions::new().max_connections(5).acquire_timeout(Duration::from_secs(5)).connect_lazy_with(opts)
}

/// `aperture drop-legacy-schema --yes`: see `appdb::legacy::drop_legacy`.
async fn drop_legacy_schema(args: &[String]) -> anyhow::Result<()> {
    let yes = match args {
        [] => false,
        [a] if a == "--yes" => true,
        _ => anyhow::bail!("usage: aperture drop-legacy-schema --yes"),
    };
    if !yes {
        eprintln!("{}", legacy::DropError::NotConfirmed);
        eprintln!("usage: aperture drop-legacy-schema --yes");
        std::process::exit(1);
    }
    let cfg = Config::from_env()?;
    let (Some(tm), Some(app), DbLayout::Separate) = (cfg.db.clone(), cfg.app_db.clone(), cfg.db_layout) else {
        anyhow::bail!("needs APERTURE_SOURCE=teslamate with both TeslaMate's database (DATABASE_*) and Aperture's (APERTURE_DB_*)");
    };
    let connect = |o: PgConnectOptions| PgPoolOptions::new().max_connections(2).acquire_timeout(Duration::from_secs(10)).connect_with(o);
    let tm = connect(tm).await.context("connecting to TeslaMate's database")?;
    let app = AppDb::separate(connect(app).await.context("connecting to Aperture's database")?);
    let r = legacy::drop_legacy(&tm, &app, yes).await;
    tm.close().await;
    app.pg().close().await;
    match r {
        Ok(legacy::Dropped::NothingThere) => {
            println!("TeslaMate's database has no aperture schema: nothing to drop.");
            Ok(())
        }
        Ok(legacy::Dropped::Dropped(counts)) => {
            for (t, n) in &counts {
                println!("aperture.{t}: {n} rows (copied to Aperture's database)");
            }
            println!("dropped schema aperture from TeslaMate's database.");
            Ok(())
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// `aperture keygen`: a new age X25519 identity on stdout (nothing else is written).
fn keygen() -> anyhow::Result<()> {
    use secrecy::ExposeSecret;
    use std::io::Write;
    let k = aperture::vault::MasterKey::generate();
    let id = k.identity_string();
    let out = zeroize::Zeroizing::new(format!(
        "# created: {}\n# public key: {}\n{}\n",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
        k.recipient(),
        id.expose_secret()
    ));
    let mut so = std::io::stdout().lock();
    so.write_all(out.as_bytes())?;
    so.flush()?;
    Ok(())
}

/// `aperture rekey --new-key-file PATH`: re-encrypts `secrets.age` and every encrypted DB value
/// from the current master key to the new one. Resumable: values already under the new key are skipped.
async fn rekey(args: &[String]) -> anyhow::Result<()> {
    let new_path = match args {
        [flag, p] if flag == "--new-key-file" => std::path::PathBuf::from(p),
        [a] if a.starts_with("--new-key-file=") => std::path::PathBuf::from(&a["--new-key-file=".len()..]),
        _ => anyhow::bail!("usage: aperture rekey --new-key-file PATH"),
    };
    let cfg = Config::from_env()?;
    let Some(old) = cfg.master_key.clone() else {
        anyhow::bail!("no current master key at {} (APERTURE_MASTER_KEY_FILE)", cfg.master_key_path.display());
    };
    let new = aperture::vault::MasterKey::load_configured(&new_path, &cfg.state_dir)
        .map_err(|e| anyhow::anyhow!("new key {}: {e}", new_path.display()))?
        .ok_or_else(|| anyhow::anyhow!("new key file {} does not exist", new_path.display()))?;
    if new.recipient() == old.recipient() {
        anyhow::bail!("the new key is the same as the current key");
    }
    // The encrypted fields live in Aperture's own tables.
    if let Some(opts) = cfg.app_db.clone().or_else(|| cfg.db.clone()) {
        let pool = PgPoolOptions::new().max_connections(2).acquire_timeout(Duration::from_secs(10)).connect_with(opts).await.context("connecting to the database")?;
        let app = AppDb::shared(pool);
        let s = aperture::encrypted_fields::rekey(&app, old.fields(), new.fields()).await.context("re-encrypting database fields")?;
        eprintln!("database: {} values re-encrypted, {} already under the new key", s.rewritten, s.skipped);
        app.pg().close().await;
    } else {
        eprintln!("database: not configured, skipped");
    }
    let secrets = aperture::secrets_file::SecretsFile::open(&cfg.state_dir, Some(old));
    let rewrote = secrets.rekey(&new).map_err(|e| anyhow::anyhow!("secrets.age: {e}"))?;
    eprintln!("secrets.age: {}", if rewrote { "re-encrypted" } else { "nothing to do" });
    eprintln!("done. Now replace the master key file with {} and restart Aperture.", new_path.display());
    Ok(())
}

/// `aperture schema-check`: the startup schema check, once, on stdout.
async fn schema_check() -> anyhow::Result<()> {
    let cfg = Config::from_env()?;
    let Some(opts) = cfg.db.clone() else { anyhow::bail!("no database configured (DATABASE_URL or DATABASE_HOST)") };
    let pool = match PgPoolOptions::new().max_connections(1).acquire_timeout(Duration::from_secs(10)).connect_with(opts).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("database not reachable: {e}");
            std::process::exit(2);
        }
    };
    let r = aperture::db::schema_check::check(&pool, !cfg.view_only).await;
    pool.close().await;
    match r {
        Ok(r) => {
            print!("{}", aperture::db::schema_check::render(&r));
            if r.status != aperture::db::schema_check::SchemaStatus::Ok {
                std::process::exit(1);
            }
            Ok(())
        }
        Err(e) => {
            eprintln!("schema check failed: {e}");
            std::process::exit(2);
        }
    }
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
