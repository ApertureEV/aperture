-- A RivianMate-shaped database for Aperture's RivianMate adapter tests.
--
-- Hand-written from RivianMate's documented table layout (v0.12.1): only the tables and columns
-- Aperture reads, with RivianMate's column types (text vehicle ids, smallint seq, real for most
-- measurements, numeric cost). Not RivianMate's migrations; no RivianMate code. Plus one table
-- Aperture must never read (`rivian_account`), so a test can prove it isn't touched.

CREATE TABLE vehicles (
    id text PRIMARY KEY,
    seq smallint GENERATED ALWAYS AS IDENTITY UNIQUE NOT NULL,
    vin text NOT NULL UNIQUE,
    name text,
    make text,
    model text,
    model_year integer,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE drives (
    id bigserial PRIMARY KEY,
    vehicle_id text NOT NULL REFERENCES vehicles(id),
    started_at timestamptz NOT NULL,
    ended_at timestamptz,
    start_lat double precision,
    start_lon double precision,
    end_lat double precision,
    end_lon double precision,
    distance_km real,
    start_mileage_m double precision,
    end_mileage_m double precision,
    start_battery real,
    end_battery real,
    battery_capacity_kwh real,
    elevation_gain_m real,
    start_range_km real,
    end_range_km real,
    start_place text,
    start_address text,
    end_place text,
    end_address text,
    avg_outside_temp_c real
);

CREATE TABLE location_points (
    vehicle_id text NOT NULL REFERENCES vehicles(id),
    ts timestamptz NOT NULL,
    lat double precision NOT NULL,
    lon double precision NOT NULL,
    speed_kmh real,
    bearing real,
    altitude real,
    drive_id bigint REFERENCES drives(id),
    PRIMARY KEY (vehicle_id, ts)
);

CREATE TABLE charging_sessions (
    id bigserial PRIMARY KEY,
    vehicle_id text NOT NULL REFERENCES vehicles(id),
    started_at timestamptz NOT NULL,
    ended_at timestamptz,
    charger_type text,
    start_soc real,
    end_soc real,
    energy_kwh real,
    pack_kwh real,
    range_added_km real,
    avg_power_kw real,
    max_power_kw real,
    cost numeric(10, 2),
    currency text,
    lat double precision,
    lon double precision,
    vendor text,
    city text,
    is_home_charger boolean
);

CREATE TABLE charging_curve_points (
    id bigserial PRIMARY KEY,
    session_id bigint NOT NULL REFERENCES charging_sessions(id) ON DELETE CASCADE,
    source text NOT NULL DEFAULT 'legacy',
    ts timestamptz NOT NULL,
    power_kw real,
    soc real
);

CREATE TABLE state_fields (
    id smallint PRIMARY KEY GENERATED ALWAYS AS IDENTITY,
    name text NOT NULL UNIQUE
);

CREATE TABLE state_changes (
    vehicle_seq smallint NOT NULL REFERENCES vehicles(seq),
    field_id smallint NOT NULL REFERENCES state_fields(id),
    at timestamptz NOT NULL,
    num double precision,
    value text,
    PRIMARY KEY (vehicle_seq, field_id, at)
);

-- Never read by Aperture (the test revokes access to it).
CREATE TABLE rivian_account (
    id integer PRIMARY KEY DEFAULT 1,
    email text NOT NULL,
    access_token_enc text NOT NULL
);
