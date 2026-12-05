-- Least-privilege role for Aperture. Run as the TeslaMate DB owner; safe to re-run:
--   docker compose exec -T database psql -U teslamate teslamate \
--     -v pw="'choose-a-strong-password'" < deploy/sql/aperture-role.sql
\set ON_ERROR_STOP on

-- Create the role, or just reset its password if it already exists.
SELECT format('%s ROLE aperture LOGIN PASSWORD %L',
              CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'aperture')
                   THEN 'ALTER' ELSE 'CREATE' END, :pw) \gexec
SELECT format('GRANT CONNECT ON DATABASE %I TO aperture', current_database()) \gexec
GRANT USAGE ON SCHEMA public TO aperture;

-- Read everything TeslaMate logs ...
GRANT SELECT ON ALL TABLES IN SCHEMA public TO aperture;
-- ... except the encrypted Tesla API tokens: `private.tokens` on current TeslaMate (the whole
-- `private` schema is never granted), `public.tokens` on older versions.
DO $$
BEGIN
  IF to_regclass('public.tokens') IS NOT NULL THEN
    REVOKE ALL ON TABLE public.tokens FROM aperture;
  END IF;
  IF to_regnamespace('private') IS NOT NULL THEN
    REVOKE ALL ON SCHEMA private FROM aperture;
    REVOKE ALL ON ALL TABLES IN SCHEMA private FROM aperture;
  END IF;
END $$;

-- Geofence editor
GRANT INSERT, UPDATE, DELETE ON public.geofences TO aperture;
GRANT USAGE ON SEQUENCE public.geofences_id_seq TO aperture;
-- Geofence (re)assignment and charge cost edits
GRANT UPDATE (cost, geofence_id) ON public.charging_processes TO aperture;
GRANT UPDATE (start_geofence_id, end_geofence_id) ON public.drives TO aperture;

-- Aperture keeps its own data in its own database (aperture-db, APERTURE_DB_*), not here.
-- Only for the legacy layout (no APERTURE_DB_*, deprecated): uncomment to let it keep a schema here.
-- An existing install's schema is copied to aperture-db automatically, then removed with
-- `aperture drop-legacy-schema --yes` (docs/API.md "Aperture's database").
-- CREATE SCHEMA IF NOT EXISTS aperture AUTHORIZATION aperture;
