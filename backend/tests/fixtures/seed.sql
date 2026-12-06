-- Fake test data for Aperture's integration tests. Everything here is made
-- up: car "Demo" with an all-zero VIN, public San Francisco landmarks as
-- places, no tokens. Load after schema.sql.

-- Also loads on top of a schema migrated by the real TeslaMate image
-- (scripts/test-db.sh seed-only): migrations already exist there, and
-- TeslaMate's first migration inserts a settings row, which is replaced.
INSERT INTO schema_migrations (version, inserted_at) VALUES
  (20261014120000, '2026-10-20 10:00:00'),
  (20261102130000, '2026-11-05 10:00:00')
ON CONFLICT (version) DO NOTHING;

DELETE FROM settings;
INSERT INTO settings (inserted_at, updated_at, unit_of_length, unit_of_temperature, preferred_range, language)
VALUES ('2026-01-01 00:00:00', '2026-01-01 00:00:00', 'km', 'C', 'rated', 'en');

INSERT INTO car_settings (id, free_supercharging) VALUES (1, true);

INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, vin, name, trim_badging,
                  settings_id, exterior_color, wheel_type, display_priority, marketing_name)
VALUES (1, 1000001, 2000001, '3', 0.153, '2026-01-01 00:00:00', '2026-01-01 00:00:00',
        '5YJ3E1EA0XF000000', 'Demo', 'P74D', 1, 'MidnightSilver', 'Pinwheel18', 1, 'Long Range');

INSERT INTO addresses (id, display_name, latitude, longitude, name, house_number, road, city, state, country,
                       inserted_at, updated_at, osm_id, osm_type) VALUES
  (1, 'Civic Center, San Francisco, CA, USA', 37.779300, -122.419300, 'Civic Center', NULL, 'Polk Street', 'San Francisco', 'California', 'USA', now(), now(), 1, 'node'),
  (2, 'Ferry Building, San Francisco, CA, USA', 37.795500, -122.393700, 'Ferry Building', NULL, 'The Embarcadero', 'San Francisco', 'California', 'USA', now(), now(), 2, 'node'),
  (3, '1 Example Street, San Francisco, CA, USA', 37.768000, -122.392000, NULL, '1', 'Example Street', 'San Francisco', 'California', 'USA', now(), now(), 3, 'way'),
  (4, 'Golden Gate Park, San Francisco, CA, USA', 37.769400, -122.486200, 'Golden Gate Park', NULL, NULL, 'San Francisco', 'California', 'USA', now(), now(), 4, 'way'),
  (5, '2 Sample Avenue, San Francisco, CA, USA', 37.783800, -122.406000, NULL, '2', 'Sample Avenue', 'San Francisco', 'California', 'USA', now(), now(), 5, 'way'),
  (6, '3 Demo Plaza, San Francisco, CA, USA', 37.770100, -122.387000, 'Demo Plaza', '3', 'Demo Plaza', 'San Francisco', 'California', 'USA', now(), now(), 6, 'way');

INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at, cost_per_unit, session_fee, billing_type) VALUES
  (1, 'Home',        37.779300, -122.419300, 60,  '2026-01-01 00:00:00', '2026-01-01 00:00:00', 0.3000, NULL, 'per_kwh'),
  (2, 'Work',        37.795500, -122.393700, 80,  '2026-01-01 00:00:00', '2026-01-01 00:00:00', NULL,   NULL, 'per_kwh'),
  (3, 'Supercharger SoMa', 37.783800, -122.406000, 50, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 0.4800, NULL, 'per_kwh'),
  (4, 'Fast Charger Dogpatch', 37.768000, -122.392000, 50, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 0.2600, 1.00, 'per_minute'),
  (5, 'Demo Garage', 37.776400, -122.434600, 50, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 0.3100, NULL, 'per_kwh');
SELECT setval('geofences_id_seq', 5);
SELECT setval('addresses_id_seq', 6);
SELECT setval('car_settings_id_seq', 1);
SELECT setval('cars_id_seq', 1);

-- TeslaMate's geofence lookup: nearest geofence containing the point.
CREATE FUNCTION pg_temp.find_geofence(lat float8, lng float8) RETURNS integer LANGUAGE sql AS $$
  SELECT g.id FROM geofences g
  WHERE earth_box(ll_to_earth(g.latitude, g.longitude), g.radius) @> ll_to_earth(lat, lng)
    AND earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth(lat, lng)) < g.radius
  ORDER BY earth_distance(ll_to_earth(g.latitude, g.longitude), ll_to_earth(lat, lng))
  LIMIT 1
$$;

-- A drive of n samples every 4 s from (lat1,lng1) to (lat2,lng2). Power
-- swings between consumption and regen; `gap_at` inserts a 90 s GPS gap.
CREATE FUNCTION pg_temp.make_drive(
  t0 timestamp, lat1 float8, lng1 float8, lat2 float8, lng2 float8, n int, soc0 int,
  addr1 int, addr2 int, odo0 float8, temp float8, gap_at int DEFAULT -1
) RETURNS integer LANGUAGE plpgsql AS $$
DECLARE
  d integer; i int; f float8; t timestamp := t0; lat float8; lng float8; soc float8;
  pw int; first_id int; last_id int; pid int; odo float8 := odo0; plat float8 := lat1; plng float8 := lng1;
BEGIN
  INSERT INTO drives (start_date, car_id, start_address_id, end_address_id) VALUES (t0, 1, addr1, addr2) RETURNING id INTO d;
  FOR i IN 0..n-1 LOOP
    f := i::float8 / (n - 1);
    lat := lat1 + (lat2 - lat1) * f + 0.0004 * sin(f * 9.0);
    lng := lng1 + (lng2 - lng1) * f;
    odo := odo + 6371.0 * 2 * asin(sqrt(sin(radians(lat - plat) / 2) ^ 2
             + cos(radians(plat)) * cos(radians(lat)) * sin(radians(lng - plng) / 2) ^ 2));
    plat := lat; plng := lng;
    soc := soc0 - (n / 100.0) * f;
    pw := round(14 + 26 * sin(i / 6.0))::int;           -- -12 .. 40 kW, negative = regen
    IF i = 0 OR i = n - 1 THEN pw := 0; END IF;
    INSERT INTO positions (date, latitude, longitude, speed, power, odometer, battery_level, usable_battery_level,
                           ideal_battery_range_km, rated_battery_range_km, est_battery_range_km,
                           outside_temp, inside_temp, elevation, is_climate_on, car_id, drive_id,
                           tpms_pressure_fl, tpms_pressure_fr, tpms_pressure_rl, tpms_pressure_rr)
    VALUES (t, round(lat::numeric, 6), round(lng::numeric, 6),
            CASE WHEN i IN (0, n - 1) THEN 0 ELSE round(35 + 20 * sin(i / 9.0))::int END,
            pw, odo, round(soc)::int, round(soc)::int - 1,
            round((soc * 5.1)::numeric, 2), round((soc * 4.9)::numeric, 2), round((soc * 4.2)::numeric, 2),
            temp, 21.0, round(20 + 15 * sin(f * 3.1))::int, true, 1, d, 2.9, 2.9, 2.8, 2.9)
    RETURNING id INTO pid;
    IF i = 0 THEN first_id := pid; END IF;
    last_id := pid;
    t := t + CASE WHEN i = gap_at THEN interval '90 seconds' ELSE interval '4 seconds' END;
  END LOOP;

  UPDATE drives SET
    end_date = s.end_date, start_position_id = first_id, end_position_id = last_id,
    start_km = s.start_km, end_km = s.end_km, distance = s.end_km - s.start_km,
    duration_min = round(extract(epoch FROM s.end_date - t0) / 60)::int,
    speed_max = s.speed_max, power_max = s.power_max, power_min = s.power_min,
    outside_temp_avg = s.outside_temp_avg, inside_temp_avg = s.inside_temp_avg,
    start_ideal_range_km = s.start_ideal, end_ideal_range_km = s.end_ideal,
    start_rated_range_km = s.start_rated, end_rated_range_km = s.end_rated,
    ascent = s.ascent, descent = s.descent,
    start_geofence_id = pg_temp.find_geofence(lat1, lng1),
    end_geofence_id = pg_temp.find_geofence(lat2, lng2)
  FROM (
    SELECT max(date) AS end_date, min(odometer) AS start_km, max(odometer) AS end_km,
           max(speed) AS speed_max, max(power) AS power_max, min(power) AS power_min,
           avg(outside_temp) AS outside_temp_avg, avg(inside_temp) AS inside_temp_avg,
           (SELECT ideal_battery_range_km FROM positions WHERE id = first_id) AS start_ideal,
           (SELECT ideal_battery_range_km FROM positions WHERE id = last_id) AS end_ideal,
           (SELECT rated_battery_range_km FROM positions WHERE id = first_id) AS start_rated,
           (SELECT rated_battery_range_km FROM positions WHERE id = last_id) AS end_rated,
           (SELECT sum(GREATEST(e, 0)) FROM (SELECT elevation - lag(elevation) OVER (ORDER BY date) AS e FROM positions WHERE drive_id = d) x) AS ascent,
           (SELECT sum(GREATEST(-e, 0)) FROM (SELECT elevation - lag(elevation) OVER (ORDER BY date) AS e FROM positions WHERE drive_id = d) x) AS descent
    FROM positions WHERE drive_id = d
  ) s
  WHERE id = d;
  RETURN d;
END $$;

-- A charging session with n samples one minute apart.
CREATE FUNCTION pg_temp.make_charge(
  t0 timestamp, lat float8, lng float8, addr int, n int, soc0 int, soc1 int, power_kw int,
  phases int, voltage int, current int, fast boolean, brand text, ftype text, temp float8
) RETURNS integer LANGUAGE plpgsql AS $$
DECLARE
  cp integer; pid integer; i int; f float8; soc float8; added float8 := 0; pw int;
  used float8 := 0;
BEGIN
  INSERT INTO positions (date, latitude, longitude, speed, power, odometer, battery_level, usable_battery_level,
                         rated_battery_range_km, ideal_battery_range_km, outside_temp, car_id)
  VALUES (t0, lat, lng, NULL, 0, 12000, soc0, soc0, soc0 * 4.9, soc0 * 5.1, temp, 1)
  RETURNING id INTO pid;
  INSERT INTO charging_processes (start_date, car_id, position_id, address_id, geofence_id)
  VALUES (t0, 1, pid, addr, pg_temp.find_geofence(lat, lng)) RETURNING id INTO cp;
  FOR i IN 0..n-1 LOOP
    f := i::float8 / (n - 1);
    soc := soc0 + (soc1 - soc0) * f;
    pw := CASE WHEN fast THEN GREATEST(round(power_kw * (1.0 - 0.6 * f))::int, 20) ELSE power_kw END;
    IF i > 0 THEN added := added + pw / 60.0 * 0.93; used := used + pw / 60.0; END IF;
    INSERT INTO charges (date, battery_level, usable_battery_level, charge_energy_added, charger_actual_current,
                         charger_phases, charger_pilot_current, charger_power, charger_voltage,
                         fast_charger_present, fast_charger_brand, fast_charger_type, conn_charge_cable,
                         ideal_battery_range_km, rated_battery_range_km, outside_temp, charging_process_id)
    VALUES (t0 + i * interval '1 minute', round(soc)::int, round(soc)::int, round(added::numeric, 2),
            CASE WHEN fast THEN round(pw * 1000.0 / 400)::int ELSE current END,
            CASE WHEN fast THEN NULL ELSE phases END, CASE WHEN fast THEN NULL ELSE current END,
            pw, CASE WHEN fast THEN 400 ELSE voltage END,
            fast, brand, ftype, CASE WHEN fast THEN 'IEC' ELSE 'IEC' END,
            round((soc * 5.1)::numeric, 2), round((soc * 4.9)::numeric, 2), temp, cp);
  END LOOP;
  UPDATE charging_processes SET
    end_date = t0 + (n - 1) * interval '1 minute',
    duration_min = n - 1,
    charge_energy_added = round(added::numeric, 2),
    charge_energy_used = round(used::numeric, 2),
    start_battery_level = soc0, end_battery_level = soc1,
    start_rated_range_km = soc0 * 4.9, end_rated_range_km = soc1 * 4.9,
    start_ideal_range_km = soc0 * 5.1, end_ideal_range_km = soc1 * 5.1,
    outside_temp_avg = temp
  WHERE id = cp;
  RETURN cp;
END $$;

-- Drives (Home ↔ Work, to the Supercharger, to the park and back).
SELECT pg_temp.make_drive('2026-10-05 15:00:00', 37.77930, -122.41930, 37.79550, -122.39370, 110, 80, 1, 2, 11800.0, 14.0);
SELECT pg_temp.make_drive('2026-10-05 23:30:00', 37.79550, -122.39370, 37.77930, -122.41930, 120, 74, 2, 1, 11804.0, 9.0, 60);
SELECT pg_temp.make_drive('2026-11-12 17:00:00', 37.77930, -122.41930, 37.78380, -122.40600, 70, 52, 1, 5, 11830.0, 12.0);
SELECT pg_temp.make_drive('2026-11-20 18:00:00', 37.78380, -122.40600, 37.76940, -122.48620, 140, 90, 5, 4, 11900.0, 6.0);

-- Charges: home AC (priced per kWh), free Tesla Supercharger (DC), third-party
-- DC per minute (cost not yet calculated), an AC session at an unknown place, and a
-- third-party DC session with no geofence and no cost (the DCFC Tracker fallback case).
SELECT pg_temp.make_charge('2026-10-04 22:00:00', 37.77931, -122.41929, 1, 180, 35, 80, 11, 3, 230, 16, false, NULL, NULL, 12.0);
SELECT pg_temp.make_charge('2026-11-12 17:10:00', 37.78381, -122.40601, 5, 22, 45, 90, 150, NULL, NULL, NULL, true, 'Tesla', 'Tesla', 11.0);
SELECT pg_temp.make_charge('2026-11-18 12:00:00', 37.76801, -122.39201, 3, 30, 20, 75, 120, NULL, NULL, NULL, true, 'Electrify America', 'Combo', 15.0);
SELECT pg_temp.make_charge('2026-11-25 09:00:00', 37.76000, -122.43000, NULL, 60, 60, 72, 7, 1, 240, 30, false, NULL, NULL, 10.0);
SELECT pg_temp.make_charge('2026-11-08 18:00:00', 37.77010, -122.38700, 6, 26, 30, 80, 150, NULL, NULL, NULL, true, 'Electrify America', 'Combo', 13.0);

-- Time-of-use fixtures at "Demo Garage" (America/Los_Angeles): a Sunday 20:00–23:00 PST session
-- (crosses the end of a Fri 21:00 → Sun 21:00 free window) and a Tuesday 18:00–20:00 PST session.
SELECT pg_temp.make_charge('2026-11-23 04:00:00', 37.77641, -122.43459, NULL, 181, 40, 85, 11, 3, 230, 16, false, NULL, NULL, 9.0);
SELECT pg_temp.make_charge('2026-11-25 02:00:00', 37.77641, -122.43459, NULL, 121, 50, 80, 11, 3, 230, 16, false, NULL, NULL, 9.0);

-- Costs as TeslaMate would have stored them on completion.
UPDATE charging_processes SET cost = round(0.30 * GREATEST(charge_energy_used, charge_energy_added), 2) WHERE geofence_id = 1;
UPDATE charging_processes SET cost = round(0.31 * GREATEST(charge_energy_used, charge_energy_added), 2) WHERE geofence_id = 5;
UPDATE charging_processes SET cost = 0 WHERE geofence_id = 3;

INSERT INTO states (state, start_date, end_date, car_id) VALUES
  ('online', '2026-11-20 17:50:00', '2026-11-20 19:00:00', 1),
  ('asleep', '2026-11-20 19:00:00', NULL, 1);

INSERT INTO updates (start_date, end_date, version, car_id) VALUES
  ('2026-11-01 03:00:00', '2026-11-01 03:30:00', '2026.38.6 0000000000ab', 1);
