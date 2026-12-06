#!/usr/bin/env bash
# Compares the test fixture's schema (tests/fixtures/schema.sql) with a real TeslaMate schema.
#
#   scripts/schema-diff.sh REAL_URL FIXTURE_URL
#
# REAL_URL:    a database migrated by TeslaMate (the teslamate-compat CI job migrates one
#              with the TeslaMate image).
# FIXTURE_URL: a database with only tests/fixtures/schema.sql loaded (or the `teslamate`
#              database from `scripts/test-db.sh up`; seed data does not matter).
#
# Read-only on both: it only queries information_schema and pg_catalog.
# For every table in the fixture (schemas public and private) it compares each column's
# (table, column, data_type, udt_name, length, numeric precision/scale, datetime precision),
# and for every enum type in the fixture its labels. It fails when a fixture table, column
# or enum is missing from the real schema or has a different type/labels. Columns the
# real schema has but the fixture leaves out are listed for information only.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 REAL_URL FIXTURE_URL" >&2
  exit 2
fi
REAL_URL="$1"
FIXTURE_URL="$2"
PSQL="${PGBIN:+$PGBIN/}psql"

COLUMNS_SQL="
SELECT c.table_schema || '.' || c.table_name, c.column_name, c.data_type, c.udt_name,
       coalesce(c.character_maximum_length::text, '-'), coalesce(c.numeric_precision::text, '-'),
       coalesce(c.numeric_scale::text, '-'), coalesce(c.datetime_precision::text, '-')
FROM information_schema.columns c
JOIN information_schema.tables t ON t.table_schema = c.table_schema AND t.table_name = c.table_name
WHERE t.table_type = 'BASE TABLE' AND c.table_schema IN ('public', 'private')
ORDER BY 1, 2"

ENUMS_SQL="
SELECT 'enum ' || t.typname, string_agg(e.enumlabel, ',' ORDER BY e.enumsortorder)
FROM pg_type t JOIN pg_enum e ON e.enumtypid = t.oid
JOIN pg_namespace n ON n.oid = t.typnamespace
WHERE n.nspname = 'public'
GROUP BY t.typname
ORDER BY 1"

q() { "$PSQL" -X -q -At -F '|' -v ON_ERROR_STOP=1 -d "$1" -c "$2"; }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

q "$FIXTURE_URL" "$COLUMNS_SQL" | LC_ALL=C sort > "$tmp/fixture_cols"
q "$REAL_URL" "$COLUMNS_SQL" | LC_ALL=C sort > "$tmp/real_cols_all"
q "$FIXTURE_URL" "$ENUMS_SQL" | LC_ALL=C sort > "$tmp/fixture_enums"
q "$REAL_URL" "$ENUMS_SQL" | LC_ALL=C sort > "$tmp/real_enums_all"

if [ ! -s "$tmp/fixture_cols" ]; then
  echo "schema-diff: the fixture database has no tables; load tests/fixtures/schema.sql first" >&2
  exit 2
fi

# Only the tables and enums the fixture has: Aperture does not use the rest.
cut -d'|' -f1 "$tmp/fixture_cols" | LC_ALL=C sort -u > "$tmp/tables"
awk -F'|' 'NR == FNR { keep[$1] = 1; next } keep[$1]' "$tmp/tables" "$tmp/real_cols_all" | LC_ALL=C sort > "$tmp/real_cols"
cut -d'|' -f1 "$tmp/fixture_enums" | LC_ALL=C sort -u > "$tmp/enums"
awk -F'|' 'NR == FNR { keep[$1] = 1; next } keep[$1]' "$tmp/enums" "$tmp/real_enums_all" | LC_ALL=C sort > "$tmp/real_enums"

cat "$tmp/fixture_cols" "$tmp/fixture_enums" | LC_ALL=C sort > "$tmp/fixture"
cat "$tmp/real_cols" "$tmp/real_enums" | LC_ALL=C sort > "$tmp/real"

LC_ALL=C comm -23 "$tmp/fixture" "$tmp/real" > "$tmp/drift"
LC_ALL=C comm -13 "$tmp/fixture" "$tmp/real" > "$tmp/real_only"

fmt='table|column|data_type|udt_name|length|precision|scale|datetime_precision'
if [ -s "$tmp/real_only" ]; then
  echo "In the real schema only (the fixture's version is listed below if it differs):"
  echo "  $fmt"
  sed 's/^/  /' "$tmp/real_only"
  echo
fi
if [ -s "$tmp/drift" ]; then
  echo "FAIL: the fixture (tests/fixtures/schema.sql) differs from the real TeslaMate schema:"
  echo "  $fmt"
  sed 's/^/  /' "$tmp/drift"
  exit 1
fi
echo "OK: $(wc -l < "$tmp/tables" | tr -d ' ') tables, $(wc -l < "$tmp/fixture_cols" | tr -d ' ') columns and $(wc -l < "$tmp/enums" | tr -d ' ') enums of the fixture match the real schema."
