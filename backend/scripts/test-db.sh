#!/usr/bin/env bash
# Throwaway PostgreSQL cluster for Aperture's integration tests.
#
#   scripts/test-db.sh up      # init cluster in target/pgtest, start on :55432, load fixtures
#   scripts/test-db.sh reseed  # drop + reload the fixture database
#   scripts/test-db.sh down    # stop the cluster and delete it
#
# Then: export TEST_DATABASE_URL=postgres://aperture_test:aperture_test@127.0.0.1:55432/teslamate
#       export TEST_APP_DATABASE_URL=postgres://aperture_test:aperture_test@127.0.0.1:55432/aperture_app
# TEST_APP_DATABASE_URL is Aperture's own (empty) database: the integration tests then run in the
# separate-database layout (the default deployment). Leave it unset, or set TEST_DB_LAYOUT=legacy,
# to keep Aperture's tables in the TeslaMate database (the legacy layout).
# The cluster only listens on 127.0.0.1 and uses throwaway credentials.
#
#   scripts/test-db.sh seed-only postgres://USER:password@HOST:PORT/teslamate
#
# Loads only the fixture DATA (seed.sql, seed_insights.sql) into an existing, already
# migrated database, e.g. one migrated by the real TeslaMate image (teslamate-compat CI
# job). The database must be named `teslamate` (the tests derive `teslamate_insights`
# from it); `teslamate_insights` is (re)created as a copy of it before seeding, and an
# empty `aperture_app` (Aperture's own database) next to it, so the user needs CREATE
# DATABASE and nothing else may be connected to them. Throwaway databases only: never
# point this at a real TeslaMate database.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
DIR="${PGTEST_DIR:-$HERE/target/pgtest}"
PORT="${PGTEST_PORT:-55432}"
USER_NAME=aperture_test
DB=teslamate
APP_DB=aperture_app
PGBIN="${PGBIN:-$(dirname "$(command -v pg_ctl || echo /opt/homebrew/bin/pg_ctl)")}"

psql_() { "$PGBIN/psql" -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$PORT" -U "$USER_NAME" "$@"; }

load() {
  psql_ -d postgres -c "DROP DATABASE IF EXISTS $DB" -c "CREATE DATABASE $DB"
  psql_ -d "$DB" -f "$HERE/tests/fixtures/schema.sql" >/dev/null
  psql_ -d "$DB" -f "$HERE/tests/fixtures/seed.sql" >/dev/null
  # Insights fixtures live in their own database so the main seed's counts stay stable.
  psql_ -d postgres -c "DROP DATABASE IF EXISTS ${DB}_insights" -c "CREATE DATABASE ${DB}_insights"
  psql_ -d "${DB}_insights" -f "$HERE/tests/fixtures/schema.sql" >/dev/null
  psql_ -d "${DB}_insights" -f "$HERE/tests/fixtures/seed_insights.sql" >/dev/null
  # Aperture's own database: empty (Aperture creates its tables).
  psql_ -d postgres -c "DROP DATABASE IF EXISTS $APP_DB" -c "CREATE DATABASE $APP_DB"
}

# seed-only: fixture data on top of an existing schema (see the header).
seed_only() {
  local url="$1" base db
  case "$url" in postgres://*/*|postgresql://*/*) ;; *) echo "seed-only: expected a postgres:// URL ending in /<database>" >&2; exit 2 ;; esac
  base="${url%/*}"; db="${url##*/}"
  case "$db" in *[!A-Za-z0-9_]*|"") echo "seed-only: database name must be a plain identifier (no query string)" >&2; exit 2 ;; esac
  local p=("$PGBIN/psql" -X -q -v ON_ERROR_STOP=1)
  "${p[@]}" -d "$base/postgres" -c "DROP DATABASE IF EXISTS ${db}_insights" -c "CREATE DATABASE ${db}_insights TEMPLATE $db"
  "${p[@]}" -d "$url" -f "$HERE/tests/fixtures/seed.sql" >/dev/null
  "${p[@]}" -d "$base/${db}_insights" -f "$HERE/tests/fixtures/seed_insights.sql" >/dev/null
  "${p[@]}" -d "$base/postgres" -c "DROP DATABASE IF EXISTS $APP_DB" -c "CREATE DATABASE $APP_DB"
  echo "TEST_DATABASE_URL=$url"
  echo "TEST_APP_DATABASE_URL=$base/$APP_DB"
}

case "${1:-}" in
  up)
    if [ ! -f "$DIR/data/PG_VERSION" ]; then
      mkdir -p "$DIR"
      pwfile="$(mktemp)"; echo "$USER_NAME" > "$pwfile"
      "$PGBIN/initdb" -D "$DIR/data" -U "$USER_NAME" --pwfile="$pwfile" --auth=scram-sha-256 -E UTF8 --no-locale >/dev/null
      rm -f "$pwfile"
    fi
    # TCP only: a Unix socket under a deep worktree path exceeds the 103-byte limit.
    if ! "$PGBIN/pg_ctl" -D "$DIR/data" status >/dev/null 2>&1; then
      "$PGBIN/pg_ctl" -D "$DIR/data" -l "$DIR/postgres.log" -w \
        -o "-p $PORT -c unix_socket_directories= -c listen_addresses=127.0.0.1 -c fsync=off -c shared_buffers=32MB -c max_connections=100" start >/dev/null
    fi
    export PGPASSWORD="$USER_NAME"
    load
    echo "TEST_DATABASE_URL=postgres://$USER_NAME:$USER_NAME@127.0.0.1:$PORT/$DB"
    echo "TEST_APP_DATABASE_URL=postgres://$USER_NAME:$USER_NAME@127.0.0.1:$PORT/$APP_DB"
    ;;
  reseed)
    export PGPASSWORD="$USER_NAME"
    load
    ;;
  down)
    if [ -f "$DIR/data/PG_VERSION" ]; then
      "$PGBIN/pg_ctl" -D "$DIR/data" -m fast stop >/dev/null 2>&1 || true
    fi
    rm -rf "$DIR"
    echo "test database stopped and removed"
    ;;
  seed-only)
    [ -n "${2:-}" ] || { echo "usage: $0 seed-only postgres://USER:password@HOST:PORT/teslamate" >&2; exit 2; }
    seed_only "$2"
    ;;
  *)
    echo "usage: $0 up|reseed|down|seed-only <url>" >&2
    exit 2
    ;;
esac
