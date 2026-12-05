-- Fake data only: a demo R1S around Austin, TX; zeroed VIN; no real places or accounts.

INSERT INTO vehicles (id, vin, name, make, model, model_year)
VALUES ('01-demo-r1s', '7PDSGABA0PN000000', 'Demo R1S', 'Rivian', 'R1S', 2025);

INSERT INTO rivian_account (email, access_token_enc) VALUES ('demo@example.com', 'not-a-token');

-- Drive 1: finished, with GPS points.
INSERT INTO drives (vehicle_id, started_at, ended_at, start_lat, start_lon, end_lat, end_lon, distance_km,
    start_mileage_m, end_mileage_m, start_battery, end_battery, battery_capacity_kwh, elevation_gain_m,
    start_range_km, end_range_km, start_place, start_address, end_place, end_address, avg_outside_temp_c)
VALUES ('01-demo-r1s', '2026-11-02 14:00:00+00', '2026-11-02 14:25:00+00', 30.2672, -97.7431, 30.3072, -97.7559, 18.4,
    12000000, 12018400, 82, 76, 128.5, 42, 480, 445, 'Home', '100 Demo St, Austin, TX', 'Demo Market', 'Demo Market, Austin, TX', 21.5);

INSERT INTO location_points (vehicle_id, ts, lat, lon, speed_kmh, bearing, altitude, drive_id) VALUES
    ('01-demo-r1s', '2026-11-02 14:00:00+00', 30.2672, -97.7431, 0, 10, 150, 1),
    ('01-demo-r1s', '2026-11-02 14:10:00+00', 30.2850, -97.7480, 72.5, 12, 160, 1),
    ('01-demo-r1s', '2026-11-02 14:20:00+00', 30.3000, -97.7530, 96.0, 15, 175, 1),
    ('01-demo-r1s', '2026-11-02 14:25:00+00', 30.3072, -97.7559, 0, 15, 180, 1);

-- Charge 1: DC fast charge with two curve sources and a forecast.
INSERT INTO charging_sessions (vehicle_id, started_at, ended_at, charger_type, start_soc, end_soc, energy_kwh, pack_kwh,
    range_added_km, avg_power_kw, max_power_kw, cost, currency, lat, lon, vendor, city, is_home_charger)
VALUES ('01-demo-r1s', '2026-11-03 18:00:00+00', '2026-11-03 18:30:00+00', 'rivian_charger', 20, 70, 66.2, 64.5,
    260, 129.0, 205.5, 24.50, 'USD', 30.4000, -97.7200, NULL, 'Austin', false);
-- Charge 2: home AC.
INSERT INTO charging_sessions (vehicle_id, started_at, ended_at, charger_type, start_soc, end_soc, energy_kwh, pack_kwh,
    range_added_km, avg_power_kw, max_power_kw, cost, currency, lat, lon, vendor, city, is_home_charger)
VALUES ('01-demo-r1s', '2026-11-04 03:00:00+00', '2026-11-04 07:00:00+00', 'wallbox', 55, 85, 40.1, 38.6,
    160, 9.6, 11.5, NULL, NULL, 30.2672, -97.7431, NULL, 'Austin', true);

INSERT INTO charging_curve_points (session_id, source, ts, power_kw, soc) VALUES
    (1, 'graph', '2026-11-03 18:00:00+00', 180, 20),
    (1, 'observed', '2026-11-03 18:01:00+00', 190, 22),
    (1, 'observed', '2026-11-03 18:15:00+00', 150, 50),
    (1, 'forecast', '2026-11-03 18:40:00+00', 40, 80),
    (2, 'legacy', '2026-11-04 03:05:00+00', 11.5, 56);

INSERT INTO state_fields (name) VALUES ('powerState'), ('batteryLevel'), ('distanceToEmpty'), ('batteryCapacity'), ('vehicleMileage'), ('gearStatus');

INSERT INTO state_changes (vehicle_seq, field_id, at, num, value)
SELECT 1, f.id, v.at::timestamptz, v.num, v.value FROM (VALUES
    ('powerState',      '2026-11-02 13:00:00+00', NULL::float8, 'sleep'),
    ('powerState',      '2026-11-02 13:58:00+00', NULL, 'standby'),
    ('powerState',      '2026-11-02 14:00:00+00', NULL, 'go'),
    ('powerState',      '2026-11-02 14:40:00+00', NULL, 'sleep'),
    ('batteryCapacity', '2026-11-02 13:00:00+00', 128.5, NULL),
    ('vehicleMileage',  '2026-11-02 13:00:00+00', 12000000, NULL),
    ('batteryLevel',    '2026-11-02 14:00:00+00', 82, NULL),
    ('distanceToEmpty', '2026-11-02 14:00:00+00', 480, NULL),
    ('batteryLevel',    '2026-11-02 14:25:00+00', 76, NULL),
    ('vehicleMileage',  '2026-11-02 14:25:00+00', 12018400, NULL),
    ('gearStatus',      '2026-11-02 14:25:00+00', NULL, 'park')
) AS v(field, at, num, value) JOIN state_fields f ON f.name = v.field;
