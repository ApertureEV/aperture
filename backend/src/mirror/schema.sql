-- Aperture's mirror database (APERTURE_SOURCE=teslamateapi, docs/API.md "Data source:
-- TeslaMateApi mirror"): TeslaMate's table layout for every table Aperture reads or writes
-- (db/schema_check.rs REQUIRED), copied from backend/tests/fixtures/schema.sql (which the
-- teslamate-compat CI job diffs against a database migrated by the real TeslaMate image),
-- plus Aperture's own bookkeeping in schema `aperture`.
--
-- Run once, in one transaction, on an EMPTY database only (mirror::prepare_database checks).
-- Never run this against a real TeslaMate database.

CREATE EXTENSION IF NOT EXISTS cube WITH SCHEMA public;
CREATE EXTENSION IF NOT EXISTS earthdistance WITH SCHEMA public;

CREATE TYPE billing_type AS ENUM ('per_kwh', 'per_minute');
CREATE TYPE unit_of_length AS ENUM ('km', 'mi');
CREATE TYPE unit_of_temperature AS ENUM ('C', 'F');
CREATE TYPE unit_of_pressure AS ENUM ('bar', 'psi');
CREATE TYPE preferred_range AS ENUM ('ideal', 'rated');
CREATE TYPE states_status AS ENUM ('online', 'offline', 'asleep');

CREATE TABLE schema_migrations (
    version bigint PRIMARY KEY,
    inserted_at timestamp(0) without time zone
);

CREATE TABLE settings (
    id bigserial PRIMARY KEY,
    inserted_at timestamp(0) without time zone NOT NULL,
    updated_at timestamp(0) without time zone NOT NULL,
    unit_of_length unit_of_length NOT NULL DEFAULT 'km',
    unit_of_temperature unit_of_temperature NOT NULL DEFAULT 'C',
    preferred_range preferred_range NOT NULL DEFAULT 'rated',
    base_url varchar(255),
    grafana_url varchar(255),
    language text NOT NULL DEFAULT 'en',
    unit_of_pressure unit_of_pressure NOT NULL DEFAULT 'bar',
    theme_mode text NOT NULL DEFAULT 'system'
);

CREATE TABLE car_settings (
    id bigserial PRIMARY KEY,
    suspend_min integer NOT NULL DEFAULT 21,
    suspend_after_idle_min integer NOT NULL DEFAULT 15,
    req_not_unlocked boolean NOT NULL DEFAULT false,
    free_supercharging boolean NOT NULL DEFAULT false,
    use_streaming_api boolean NOT NULL DEFAULT true,
    enabled boolean NOT NULL DEFAULT true,
    lfp_battery boolean NOT NULL DEFAULT false
);

CREATE TABLE cars (
    id smallserial PRIMARY KEY,
    eid bigint NOT NULL UNIQUE,
    vid bigint NOT NULL UNIQUE,
    model varchar(255),
    efficiency double precision,
    inserted_at timestamp(0) without time zone NOT NULL,
    updated_at timestamp(0) without time zone NOT NULL,
    vin text NOT NULL UNIQUE,
    name text,
    trim_badging text,
    settings_id bigint NOT NULL REFERENCES car_settings(id) ON DELETE CASCADE,
    exterior_color text,
    spoiler_type text,
    wheel_type text,
    display_priority smallint NOT NULL DEFAULT 1,
    marketing_name varchar(255)
);
CREATE UNIQUE INDEX cars_settings_id_index ON cars (settings_id);

CREATE TABLE addresses (
    id serial PRIMARY KEY,
    display_name varchar(512),
    latitude numeric(8,6),
    longitude numeric(9,6),
    name varchar(255),
    house_number varchar(255),
    road varchar(255),
    neighbourhood varchar(255),
    city varchar(255),
    county varchar(255),
    postcode varchar(255),
    state varchar(255),
    state_district varchar(255),
    country varchar(255),
    raw jsonb,
    inserted_at timestamp(0) without time zone NOT NULL,
    updated_at timestamp(0) without time zone NOT NULL,
    osm_id bigint,
    osm_type text,
    UNIQUE (osm_id, osm_type)
);

CREATE TABLE geofences (
    id serial PRIMARY KEY,
    name varchar(255) NOT NULL,
    latitude numeric(8,6) NOT NULL,
    longitude numeric(9,6) NOT NULL,
    radius smallint NOT NULL DEFAULT 25,
    inserted_at timestamp(0) without time zone NOT NULL,
    updated_at timestamp(0) without time zone NOT NULL,
    cost_per_unit numeric(9,4),
    session_fee numeric(14,2),
    billing_type billing_type NOT NULL DEFAULT 'per_kwh'
);

CREATE TABLE positions (
    id serial PRIMARY KEY,
    date timestamp without time zone NOT NULL,
    latitude numeric(8,6) NOT NULL,
    longitude numeric(9,6) NOT NULL,
    speed smallint,
    power smallint,
    odometer double precision,
    ideal_battery_range_km numeric(6,2),
    battery_level smallint,
    outside_temp numeric(4,1),
    elevation smallint,
    fan_status integer,
    driver_temp_setting numeric(4,1),
    passenger_temp_setting numeric(4,1),
    is_climate_on boolean,
    is_rear_defroster_on boolean,
    is_front_defroster_on boolean,
    car_id smallint NOT NULL REFERENCES cars(id) ON DELETE CASCADE,
    drive_id integer,
    inside_temp numeric(4,1),
    battery_heater_on boolean,
    battery_heater boolean,
    battery_heater_no_power boolean,
    est_battery_range_km numeric(6,2),
    rated_battery_range_km numeric(6,2),
    usable_battery_level smallint,
    tpms_pressure_fl numeric(4,1),
    tpms_pressure_fr numeric(4,1),
    tpms_pressure_rl numeric(4,1),
    tpms_pressure_rr numeric(4,1)
);
CREATE INDEX positions_car_id_index ON positions (car_id);
-- 20260411070212_improve_brin_indexes_on_positions
CREATE INDEX positions_date_timestamp_minmax_multi_ops_index ON positions
    USING brin (date timestamp_minmax_multi_ops) WITH (autosummarize = true, pages_per_range = 64);
CREATE INDEX positions_drive_id_date_timestamp_minmax_multi_ops_index ON positions
    USING brin (drive_id, date timestamp_minmax_multi_ops) WITH (autosummarize = true, pages_per_range = 64);
-- 20240915193446_composite_index_with_predicate_to_position
CREATE INDEX "positions_car_id_date__ideal_battery_range_km_IS_NOT_NULL_index" ON positions
    (car_id, date, (ideal_battery_range_km IS NOT NULL)) WHERE ideal_battery_range_km IS NOT NULL;

CREATE TABLE drives (
    id serial PRIMARY KEY,
    start_date timestamp without time zone NOT NULL,
    end_date timestamp without time zone,
    outside_temp_avg numeric(4,1),
    speed_max smallint,
    power_max smallint,
    power_min smallint,
    start_ideal_range_km numeric(6,2),
    end_ideal_range_km numeric(6,2),
    start_km double precision,
    end_km double precision,
    distance double precision,
    duration_min smallint,
    car_id smallint NOT NULL REFERENCES cars(id) ON DELETE CASCADE,
    inside_temp_avg numeric(4,1),
    start_address_id integer REFERENCES addresses(id) ON DELETE SET NULL,
    end_address_id integer REFERENCES addresses(id) ON DELETE SET NULL,
    start_rated_range_km numeric(6,2),
    end_rated_range_km numeric(6,2),
    start_position_id integer REFERENCES positions(id) ON DELETE SET NULL,
    end_position_id integer REFERENCES positions(id) ON DELETE SET NULL,
    start_geofence_id integer REFERENCES geofences(id) ON DELETE SET NULL,
    end_geofence_id integer REFERENCES geofences(id) ON DELETE SET NULL,
    ascent smallint,
    descent smallint
);
-- drives was created as trips (renamed in 20190812191616); its first indexes keep that name.
CREATE INDEX trips_car_id_index ON drives (car_id);
CREATE INDEX trips_start_address_id_index ON drives (start_address_id);
CREATE INDEX trips_end_address_id_index ON drives (end_address_id);
CREATE INDEX drives_start_position_id_index ON drives (start_position_id);
CREATE INDEX drives_end_position_id_index ON drives (end_position_id);
CREATE INDEX drives_start_geofence_id_index ON drives (start_geofence_id);
CREATE INDEX drives_end_geofence_id_index ON drives (end_geofence_id);
ALTER TABLE positions ADD CONSTRAINT positions_drive_id_fkey
    FOREIGN KEY (drive_id) REFERENCES drives(id) ON DELETE SET NULL;

CREATE TABLE charging_processes (
    id serial PRIMARY KEY,
    start_date timestamp without time zone NOT NULL,
    end_date timestamp without time zone,
    charge_energy_added numeric(8,2),
    start_ideal_range_km numeric(6,2),
    end_ideal_range_km numeric(6,2),
    start_battery_level smallint,
    end_battery_level smallint,
    duration_min smallint,
    outside_temp_avg numeric(4,1),
    car_id smallint NOT NULL REFERENCES cars(id) ON DELETE CASCADE,
    position_id integer NOT NULL REFERENCES positions(id),
    address_id integer REFERENCES addresses(id) ON DELETE SET NULL,
    start_rated_range_km numeric(6,2),
    end_rated_range_km numeric(6,2),
    geofence_id integer REFERENCES geofences(id) ON DELETE SET NULL,
    charge_energy_used numeric(8,2),
    cost numeric(14,2)
);
CREATE INDEX charging_processes_car_id_index ON charging_processes (car_id);
CREATE INDEX charging_processes_position_id_index ON charging_processes (position_id);
CREATE INDEX charging_processes_address_id_index ON charging_processes (address_id);

CREATE TABLE charges (
    id serial PRIMARY KEY,
    date timestamp without time zone NOT NULL,
    battery_heater_on boolean,
    battery_level smallint,
    charge_energy_added numeric(8,2) NOT NULL,
    charger_actual_current smallint,
    charger_phases smallint CONSTRAINT positive_charger_phases CHECK (charger_phases > 0),
    charger_pilot_current smallint,
    charger_power smallint NOT NULL,
    charger_voltage smallint,
    fast_charger_present boolean,
    conn_charge_cable varchar(255),
    fast_charger_brand varchar(255),
    fast_charger_type varchar(255),
    ideal_battery_range_km numeric(6,2) NOT NULL,
    not_enough_power_to_heat boolean,
    outside_temp numeric(4,1),
    charging_process_id integer NOT NULL REFERENCES charging_processes(id) ON DELETE CASCADE,
    battery_heater boolean,
    battery_heater_no_power boolean,
    rated_battery_range_km numeric(6,2),
    usable_battery_level smallint
);
CREATE INDEX charges_charging_process_id_index ON charges (charging_process_id);
CREATE INDEX charges_date_index ON charges (date);

CREATE TABLE states (
    id serial PRIMARY KEY,
    state states_status NOT NULL,
    start_date timestamp without time zone NOT NULL,
    end_date timestamp without time zone,
    car_id smallint NOT NULL REFERENCES cars(id) ON DELETE CASCADE,
    CONSTRAINT positive_duration CHECK (end_date >= start_date)
);
CREATE INDEX states_car_id_index ON states (car_id);
-- 20190821143938_add_constraints: at most one open state per car.
CREATE UNIQUE INDEX "states_car_id__end_date_IS_NULL_index" ON states (car_id, (end_date IS NULL))
    WHERE end_date IS NULL;

CREATE TABLE updates (
    id serial PRIMARY KEY,
    start_date timestamp without time zone NOT NULL,
    end_date timestamp without time zone,
    version varchar(255),
    car_id smallint NOT NULL REFERENCES cars(id) ON DELETE CASCADE,
    CONSTRAINT positive_duration CHECK (end_date >= start_date)
);
CREATE INDEX updates_car_id_index ON updates (car_id);

-- The TeslaMate migration this layout corresponds to (keep equal to the fixture's latest).
INSERT INTO schema_migrations (version, inserted_at) VALUES (20261102130000, now());

-- ------------------------------------------------------------------ Aperture bookkeeping
CREATE SCHEMA IF NOT EXISTS aperture;

-- One row: this database is an Aperture mirror (the startup safety check looks for it).
CREATE TABLE aperture.mirror_meta (
    id smallint PRIMARY KEY CHECK (id = 1),
    created_at timestamptz NOT NULL DEFAULT now(),
    tmapi_host text NOT NULL
);

-- Incremental list sync: everything that started before `synced_through` was fetched.
CREATE TABLE aperture.mirror_sync (
    car_id bigint NOT NULL,
    kind text NOT NULL,
    synced_through timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (car_id, kind)
);

-- Per drive/charge detail fetch (positions / charge curve). A finished drive or charge never
-- changes upstream, so a fetched detail is never fetched again. `attempts` caps retries of
-- details TeslaMateApi cannot serve (e.g. a NULL column it cannot scan).
CREATE TABLE aperture.mirror_details (
    kind text NOT NULL CHECK (kind IN ('drive', 'charge')),
    id bigint NOT NULL,
    car_id bigint NOT NULL,
    fetched_at timestamptz,
    points integer NOT NULL DEFAULT 0,
    attempts integer NOT NULL DEFAULT 0,
    last_error text,
    PRIMARY KEY (kind, id)
);
