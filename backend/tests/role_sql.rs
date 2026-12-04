//! `deploy/sql/aperture-role.sql` must work on TeslaMate >= 4.x (tokens in `private.tokens`), on
//! older installs (`public.tokens`), and when run twice. Runs the real file through `psql`.
//!
//! Skipped unless `TEST_DATABASE_URL` (a superuser on the throwaway cluster) is set and `psql` exists.

use std::{io::Write, process::{Command, Stdio}};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

const SCRIPT: &str = include_str!("../../deploy/sql/aperture-role.sql");
const SCHEMA: &str = include_str!("fixtures/schema.sql");

fn psql(url: &str, db: &str, args: &[&str], stdin: &str) -> bool {
    let base = url.rsplit_once('/').map(|(b, _)| b).unwrap_or(url);
    let mut child = Command::new("psql")
        .args(["-X", "-q", "-v", "ON_ERROR_STOP=1", &format!("{base}/{db}")])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("psql");
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    child.wait().unwrap().success()
}

async fn can(pool: &sqlx::PgPool, sql: &'static str) -> bool {
    sqlx::query(sql).execute(pool).await.is_ok()
}

async fn run_case(url: &str, db: &str, legacy_tokens: bool) {
        assert!(psql(url, "postgres", &[], &format!("DROP DATABASE IF EXISTS {db} WITH (FORCE); CREATE DATABASE {db};")));
    assert!(psql(url, db, &[], SCHEMA), "load fixture schema");
    if legacy_tokens {
        assert!(psql(url, db, &[], "DROP TABLE private.tokens; CREATE TABLE public.tokens (id int, access text);"));
    }
    // Run twice: second run proves idempotence (role exists).
    for _ in 0..2 {
        assert!(psql(url, db, &["-v", "pw='aperture_test_pw'"], SCRIPT), "aperture-role.sql failed");
    }

    let app = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(url.parse::<PgConnectOptions>().unwrap().database(db).username("aperture").password("aperture_test_pw"))
        .await
        .expect("connect as aperture");
    assert!(can(&app, "SELECT 1 FROM public.drives LIMIT 1").await, "reads public tables");
    assert!(can(&app, "UPDATE public.geofences SET name = name WHERE false").await, "geofence write grant applied");
    assert!(can(&app, "CREATE TABLE aperture.t (x int)").await, "owns aperture schema");
    if legacy_tokens {
        assert!(!can(&app, "SELECT 1 FROM public.tokens").await, "public.tokens must be blocked");
    } else {
        assert!(!can(&app, "SELECT 1 FROM private.tokens").await, "private.tokens must be blocked");
        let usage: bool = sqlx::query_scalar("SELECT has_schema_privilege('aperture', 'private', 'USAGE')")
            .fetch_one(&app).await.unwrap();
        assert!(!usage, "no USAGE on schema private");
    }
}

#[tokio::test]
async fn role_script_handles_private_and_public_tokens_and_reruns() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        return eprintln!("TEST_DATABASE_URL not set; skipping");
    };
    if Command::new("psql").arg("--version").stdout(Stdio::null()).status().is_err() {
        return eprintln!("psql not installed; skipping");
    }
    run_case(&url, "teslamate_role_private", false).await;
    run_case(&url, "teslamate_role_public", true).await;
}
