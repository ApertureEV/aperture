-- Fake data for the Insights integration tests (tests/insights.rs), loaded into
-- its own database (`teslamate_insights`) after schema.sql so the main seed's
-- counts stay unchanged. Everything is made up: car "Demo" with an all-zero VIN,
-- public city centres around the San Francisco Bay Area, no tokens.
--
-- Shape:
--   * One home AC charge per month Jan–Oct 2026 (79 → 80 %), with the rated range
--     per % falling from 5.00 to 4.80 km: battery health 480 / 500 = 96 %.
--   * November: a home charge, a two-leg road trip with a DC stop (200 km), a
--     180 km drive back, two short errands, and a final home charge. Rated range
--     is 4.8 km per % and the car loses 1–2 % while parked.

INSERT INTO schema_migrations (version, inserted_at) VALUES (20261102130000, '2026-11-05 10:00:00')
ON CONFLICT (version) DO NOTHING;
DELETE FROM settings;
INSERT INTO settings (inserted_at, updated_at, unit_of_length, unit_of_temperature, preferred_range, language)
VALUES ('2026-01-01 00:00:00', '2026-01-01 00:00:00', 'km', 'C', 'rated', 'en');
INSERT INTO car_settings (id, free_supercharging) VALUES (1, false);
INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, vin, name, trim_badging, settings_id, display_priority)
VALUES (1, 1000001, 2000001, '3', 0.16, '2026-01-01 00:00:00', '2026-01-01 00:00:00', '5YJ3E1EA0XF000000', 'Demo', 'P74D', 1, 1);

INSERT INTO addresses (id, display_name, latitude, longitude, name, city, state, country, inserted_at, updated_at, osm_id, osm_type) VALUES
  (1, 'Civic Center, San Francisco, CA, USA', 37.779300, -122.419300, 'Civic Center', 'San Francisco', 'California', 'USA', now(), now(), 1, 'node'),
  (2, 'Gilroy, CA, USA', 37.005800, -121.568300, 'Gilroy', 'Gilroy', 'California', 'USA', now(), now(), 2, 'node'),
  (3, 'Monterey, CA, USA', 36.600200, -121.894700, 'Monterey', 'Monterey', 'California', 'USA', now(), now(), 3, 'node'),
  (4, 'Ferry Building, San Francisco, CA, USA', 37.795500, -122.393700, 'Ferry Building', 'San Francisco', 'California', 'USA', now(), now(), 4, 'node');
INSERT INTO geofences (id, name, latitude, longitude, radius, inserted_at, updated_at, cost_per_unit, billing_type)
VALUES (1, 'Home', 37.779300, -122.419300, 60, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 0.30, 'per_kwh');
SELECT setval('addresses_id_seq', 4);
SELECT setval('geofences_id_seq', 1);

-- A drive with 10 positions in a straight line; summary columns set explicitly.
CREATE FUNCTION pg_temp.ins_drive(t0 timestamp, t1 timestamp, lat1 float8, lng1 float8, lat2 float8, lng2 float8,
                                  km float8, soc0 int, soc1 int, a1 int, a2 int) RETURNS integer LANGUAGE plpgsql AS $$
DECLARE d integer; i int; f float8; pid int; first_id int; last_id int; soc float8;
BEGIN
  INSERT INTO drives (start_date, car_id, start_address_id, end_address_id) VALUES (t0, 1, a1, a2) RETURNING id INTO d;
  FOR i IN 0..9 LOOP
    f := i / 9.0;
    soc := soc0 + (soc1 - soc0) * f;
    INSERT INTO positions (date, latitude, longitude, speed, power, odometer, battery_level, usable_battery_level,
                           rated_battery_range_km, ideal_battery_range_km, car_id, drive_id)
    VALUES (t0 + (t1 - t0) * f, round((lat1 + (lat2 - lat1) * f)::numeric, 6), round((lng1 + (lng2 - lng1) * f)::numeric, 6),
            CASE WHEN i IN (0, 9) THEN 0 ELSE 90 END, CASE WHEN i IN (0, 9) THEN 0 ELSE 25 END,
            10000 + km * f, round(soc)::int, round(soc)::int, soc * 4.8, soc * 5.0, 1, d)
    RETURNING id INTO pid;
    IF i = 0 THEN first_id := pid; END IF;
    last_id := pid;
  END LOOP;
  UPDATE drives SET end_date = t1, start_position_id = first_id, end_position_id = last_id,
    distance = km, start_km = 10000, end_km = 10000 + km,
    duration_min = round(extract(epoch FROM t1 - t0) / 60)::int,
    start_rated_range_km = soc0 * 4.8, end_rated_range_km = soc1 * 4.8,
    start_ideal_range_km = soc0 * 5.0, end_ideal_range_km = soc1 * 5.0,
    speed_max = 110, power_max = 60, power_min = -30, outside_temp_avg = 15, inside_temp_avg = 21,
    start_geofence_id = CASE WHEN a1 = 1 THEN 1 END, end_geofence_id = CASE WHEN a2 = 1 THEN 1 END
  WHERE id = d;
  RETURN d;
END $$;

-- A charge with a start and an end sample; `per_pct` = rated km per % of SoC.
CREATE FUNCTION pg_temp.ins_charge(t0 timestamp, t1 timestamp, lat float8, lng float8, addr int, soc0 int, soc1 int,
                                   per_pct float8, dc boolean, added float8, used float8, cost float8) RETURNS integer LANGUAGE plpgsql AS $$
DECLARE cp integer; pid integer;
BEGIN
  INSERT INTO positions (date, latitude, longitude, battery_level, usable_battery_level, rated_battery_range_km, car_id)
  VALUES (t0, lat, lng, soc0, soc0, soc0 * per_pct, 1) RETURNING id INTO pid;
  INSERT INTO charging_processes (start_date, end_date, car_id, position_id, address_id, geofence_id, duration_min,
      charge_energy_added, charge_energy_used, start_battery_level, end_battery_level,
      start_rated_range_km, end_rated_range_km, start_ideal_range_km, end_ideal_range_km, outside_temp_avg, cost)
  VALUES (t0, t1, 1, pid, addr, CASE WHEN addr = 1 THEN 1 END, round(extract(epoch FROM t1 - t0) / 60)::int,
      added, used, soc0, soc1, soc0 * per_pct, soc1 * per_pct, soc0 * 5.0, soc1 * 5.0, 12, cost)
  RETURNING id INTO cp;
  INSERT INTO charges (date, battery_level, usable_battery_level, charge_energy_added, charger_power, charger_phases,
                       fast_charger_present, fast_charger_brand, ideal_battery_range_km, rated_battery_range_km, charging_process_id)
  VALUES (t0, soc0, soc0, 0, CASE WHEN dc THEN 150 ELSE 11 END, CASE WHEN dc THEN NULL ELSE 3 END, dc,
          CASE WHEN dc THEN 'Tesla' END, soc0 * 5.0, soc0 * per_pct, cp),
         (t1, soc1, soc1, added, CASE WHEN dc THEN 60 ELSE 11 END, CASE WHEN dc THEN NULL ELSE 3 END, dc,
          CASE WHEN dc THEN 'Tesla' END, soc1 * 5.0, soc1 * per_pct, cp);
  RETURN cp;
END $$;

-- Monthly home top-ups (battery health trend).
SELECT pg_temp.ins_charge(make_timestamp(2026, m, 10, 1, 0, 0), make_timestamp(2026, m, 10, 1, 30, 0),
                          37.7793, -122.4193, 1, 79, 80, p, false, 0.8, 0.9, 0.27)
FROM (VALUES (1, 5.00), (2, 4.98), (3, 4.99), (4, 4.95), (5, 4.92), (6, 4.90), (7, 4.88), (8, 4.85), (9, 4.80), (10, 4.80)) v(m, p);

-- November.
SELECT pg_temp.ins_charge('2026-11-10 01:00', '2026-11-10 05:00', 37.7793, -122.4193, 1, 40, 80, 4.8, false, 30.0, 33.0, 9.90);
SELECT pg_temp.ins_drive('2026-11-14 08:00', '2026-11-14 10:00', 37.7793, -122.4193, 37.0058, -121.5683, 90, 78, 62, 1, 2);
SELECT pg_temp.ins_charge('2026-11-14 10:10', '2026-11-14 10:40', 37.0058, -121.5683, 2, 62, 85, 4.8, true, 18.0, 19.0, 9.50);
SELECT pg_temp.ins_drive('2026-11-14 10:50', '2026-11-14 12:30', 37.0058, -121.5683, 36.6002, -121.8947, 110, 85, 65, 2, 3);
SELECT pg_temp.ins_drive('2026-11-15 16:00', '2026-11-15 18:20', 36.6002, -121.8947, 37.7793, -122.4193, 180, 63, 30, 3, 1);
SELECT pg_temp.ins_drive('2026-11-20 09:00', '2026-11-20 09:20', 37.7793, -122.4193, 37.7955, -122.3937, 10, 29, 27, 1, 4);
SELECT pg_temp.ins_drive('2026-11-20 12:20', '2026-11-20 12:40', 37.7955, -122.3937, 37.7793, -122.4193, 10, 27, 25, 4, 1);
SELECT pg_temp.ins_charge('2026-11-20 22:00', '2026-11-21 02:00', 37.7793, -122.4193, 1, 25, 80, 4.8, false, 42.0, 46.0, 13.80);

-- Mostly asleep while parked.
INSERT INTO states (state, start_date, end_date, car_id) VALUES
  ('online', '2026-11-10 05:00', '2026-11-10 06:00', 1),
  ('asleep', '2026-11-10 06:00', '2026-11-14 07:50', 1),
  ('online', '2026-11-14 07:50', '2026-11-14 13:30', 1),
  ('asleep', '2026-11-14 13:30', '2026-11-15 15:50', 1),
  ('online', '2026-11-15 15:50', '2026-11-15 19:30', 1),
  ('asleep', '2026-11-15 19:30', NULL, 1);
