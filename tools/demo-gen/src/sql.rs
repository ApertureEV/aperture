//! TeslaMate-compatible SQL seed (data only) for backend/tests/fixtures/schema.sql
//! (or a real TeslaMate schema). Load with psql:
//!   psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f austin.sql

use std::fmt::Write as _;
use std::io::Write;

use chrono::TimeZone;

use crate::sim::{ChargeSite, Sim};
use crate::sources::Sources;
use crate::web::{CAR_NAME, VIN, address_label, geofences};

fn ts(t: i64) -> String {
    chrono::Utc.timestamp_opt(t, 0).unwrap().format("%Y-%m-%d %H:%M:%S").to_string()
}
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}
fn opt<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "\\N".to_string(), |x| x.to_string())
}
fn b(v: bool) -> &'static str {
    if v { "t" } else { "f" }
}

pub fn write(s: &Sim, src: &Sources, w: &mut dyn Write) -> std::io::Result<()> {
    let geos = geofences(s, src);
    let now = ts(s.end);
    let first = ts(s.start - 86_400 * 400);
    let mut o = String::new();
    writeln!(o, "-- Aperture demo seed (tools/demo-gen, seed {}): fictional Austin, TX driver, 2022 Model 3 LR AWD.", s.seed).unwrap();
    writeln!(o, "-- Data only; load into an EMPTY TeslaMate-shaped database (backend/tests/fixtures/schema.sql).").unwrap();
    writeln!(o, "-- All timestamps are UTC. Generated; do not edit.").unwrap();
    writeln!(o, "BEGIN;").unwrap();
    writeln!(o, "INSERT INTO schema_migrations (version, inserted_at) VALUES (20261102130000, '{now}') ON CONFLICT DO NOTHING;").unwrap();
    writeln!(o, "INSERT INTO settings (id, inserted_at, updated_at, unit_of_length, unit_of_temperature, preferred_range, language, unit_of_pressure, theme_mode) VALUES (1, '{first}', '{now}', 'mi', 'F', 'rated', 'en', 'psi', 'system');").unwrap();
    writeln!(o, "INSERT INTO car_settings (id, suspend_min, suspend_after_idle_min, req_not_unlocked, free_supercharging, use_streaming_api, enabled, lfp_battery) VALUES (1, 21, 15, false, false, true, true, false);").unwrap();
    writeln!(
        o,
        "INSERT INTO cars (id, eid, vid, model, efficiency, inserted_at, updated_at, vin, name, trim_badging, settings_id, exterior_color, spoiler_type, wheel_type, display_priority, marketing_name) VALUES (1, 1000000000000001, 1000000001, '3', {}, '{first}', '{now}', '{VIN}', '{CAR_NAME}', '{}', 1, 'MidnightSilver', 'None', 'Pinwheel18', 1, '{}');",
        (s.rated_eff * 1e6).round() / 1e6,
        src.vehicle.trim_badging,
        src.vehicle.trim.replace('\'', "''")
    )
    .unwrap();
    // addresses (one per place) and geofences
    writeln!(o, "COPY addresses (id, display_name, latitude, longitude, name, road, city, state, country, inserted_at, updated_at) FROM stdin;").unwrap();
    for (i, p) in src.places.iter().enumerate() {
        let g = &geos[i];
        writeln!(
            o,
            "{}\t{}\t{:.6}\t{:.6}\t{}\t{}\t{}\tTexas\tUnited States\t{first}\t{now}",
            i + 1,
            esc(&format!("{}, {}", p.name, if p.address.is_empty() { address_label(src, &p.id) } else { p.address.clone() })),
            g.lat,
            g.lon,
            esc(&p.name),
            esc(&p.address),
            esc(&p.city)
        )
        .unwrap();
    }
    writeln!(o, "\\.").unwrap();
    writeln!(o, "COPY geofences (id, name, latitude, longitude, radius, inserted_at, updated_at, cost_per_unit, session_fee, billing_type) FROM stdin;").unwrap();
    for g in &geos {
        writeln!(o, "{}\t{}\t{:.6}\t{:.6}\t{}\t{first}\t{now}\t{}\t\\N\tper_kwh", g.id, esc(&g.name), g.lat, g.lon, g.radius, opt(g.cost_per_unit.map(|c| format!("{c:.4}")))).unwrap();
    }
    writeln!(o, "\\.").unwrap();
    w.write_all(o.as_bytes())?;
    o.clear();

    let place_idx = |id: &str| src.places.iter().position(|p| p.id == id).map(|i| i + 1);
    let geo_at = |id: &str, lat: f64, lon: f64| {
        geos.iter()
            .find(|g| g.place == id && crate::geo::haversine_km(g.lat, g.lon, lat, lon) * 1000.0 <= g.radius as f64)
            .map(|g| g.id)
    };

    // drives (position ids are set after the positions exist)
    writeln!(o, "COPY drives (id, start_date, end_date, outside_temp_avg, speed_max, power_max, power_min, start_ideal_range_km, end_ideal_range_km, start_km, end_km, distance, duration_min, car_id, inside_temp_avg, start_address_id, end_address_id, start_rated_range_km, end_rated_range_km, start_geofence_id, end_geofence_id, ascent, descent) FROM stdin;").unwrap();
    for d in &s.drives {
        let a = &s.positions[d.pos.0];
        let z = &s.positions[d.pos.1 - 1];
        writeln!(
            o,
            "{}\t{}\t{}\t{:.1}\t{}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{}\t1\t{:.1}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{}",
            d.id,
            ts(d.start),
            ts(d.end),
            d.outside_avg,
            d.speed_max,
            d.power_max,
            d.power_min,
            d.start_ideal,
            d.end_ideal,
            d.start_km,
            d.end_km,
            d.distance_km,
            ((d.end - d.start) as f64 / 60.0).round() as i64,
            d.inside_avg,
            opt(place_idx(&d.from)),
            opt(place_idx(&d.to)),
            d.start_rated,
            d.end_rated,
            opt(geo_at(&d.from, a.lat, a.lon)),
            opt(geo_at(&d.to, z.lat, z.lon)),
            d.ascent,
            d.descent
        )
        .unwrap();
    }
    writeln!(o, "\\.").unwrap();
    w.write_all(o.as_bytes())?;
    o.clear();

    writeln!(o, "COPY positions (id, date, latitude, longitude, speed, power, odometer, ideal_battery_range_km, battery_level, outside_temp, elevation, fan_status, driver_temp_setting, passenger_temp_setting, is_climate_on, is_rear_defroster_on, is_front_defroster_on, car_id, drive_id, inside_temp, battery_heater_on, battery_heater, battery_heater_no_power, est_battery_range_km, rated_battery_range_km, usable_battery_level, tpms_pressure_fl, tpms_pressure_fr, tpms_pressure_rl, tpms_pressure_rr) FROM stdin;").unwrap();
    for (i, p) in s.positions.iter().enumerate() {
        let set = if p.outside > 24.0 { 20.5 } else { 21.5 };
        writeln!(
            o,
            "{}\t{}\t{:.6}\t{:.6}\t{}\t{}\t{}\t{:.2}\t{}\t{:.1}\t{}\t{}\t{:.1}\t{:.1}\t{}\tf\tf\t1\t{}\t{:.1}\tf\tf\tf\t{:.2}\t{:.2}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
            i + 1,
            ts(p.t),
            p.lat,
            p.lon,
            opt(p.speed),
            p.power,
            (p.odometer * 1000.0).round() / 1000.0,
            p.ideal,
            p.battery_level,
            p.outside,
            p.elev,
            if p.climate_on { 3 } else { 0 },
            set,
            set,
            b(p.climate_on),
            opt(p.drive.map(|d| d + 1)),
            p.inside,
            p.est,
            p.rated,
            p.usable_level,
            p.tpms[0],
            p.tpms[1],
            p.tpms[2],
            p.tpms[3]
        )
        .unwrap();
        if o.len() > 1 << 20 {
            w.write_all(o.as_bytes())?;
            o.clear();
        }
    }
    writeln!(o, "\\.").unwrap();
    writeln!(o, "UPDATE drives d SET start_position_id = p.lo, end_position_id = p.hi FROM (SELECT drive_id, min(id) AS lo, max(id) AS hi FROM positions WHERE drive_id IS NOT NULL GROUP BY drive_id) p WHERE p.drive_id = d.id;").unwrap();

    writeln!(o, "COPY charging_processes (id, start_date, end_date, charge_energy_added, start_ideal_range_km, end_ideal_range_km, start_battery_level, end_battery_level, duration_min, outside_temp_avg, car_id, position_id, address_id, start_rated_range_km, end_rated_range_km, geofence_id, charge_energy_used, cost) FROM stdin;").unwrap();
    for c in &s.charges {
        writeln!(
            o,
            "{}\t{}\t{}\t{:.2}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{:.1}\t1\t{}\t{}\t{:.2}\t{:.2}\t{}\t{:.2}\t{:.2}",
            c.id,
            ts(c.start),
            ts(c.end),
            c.added,
            c.start_ideal,
            c.end_ideal,
            c.start_level,
            c.end_level,
            ((c.end - c.start) as f64 / 60.0).round() as i64,
            c.outside_avg,
            c.position + 1,
            opt(place_idx(&c.place)),
            c.start_rated,
            c.end_rated,
            opt(geo_at(&c.place, c.lat, c.lon)),
            c.used,
            c.cost
        )
        .unwrap();
    }
    writeln!(o, "\\.").unwrap();
    writeln!(o, "COPY charges (id, date, battery_heater_on, battery_level, charge_energy_added, charger_actual_current, charger_phases, charger_pilot_current, charger_power, charger_voltage, fast_charger_present, conn_charge_cable, fast_charger_brand, fast_charger_type, ideal_battery_range_km, not_enough_power_to_heat, outside_temp, charging_process_id, battery_heater, battery_heater_no_power, rated_battery_range_km, usable_battery_level) FROM stdin;").unwrap();
    let mut cid = 0;
    for c in &s.charges {
        // Superchargers report brand/type "Tesla"; other DC through the CCS adapter: brand NULL, type "CCS"
        let dc = c.site.is_dc();
        let tesla = c.site == ChargeSite::Supercharger;
        for x in &s.csamples[c.samples.0..c.samples.1] {
            cid += 1;
            writeln!(
                o,
                "{cid}\t{}\tf\t{}\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\tf\t{:.1}\t{}\tf\tf\t{:.2}\t{}",
                ts(x.t),
                x.level,
                x.added,
                x.current,
                opt(x.phases),
                opt(x.pilot),
                x.power,
                x.voltage,
                b(dc),
                if dc { "IEC" } else { "SAE" },
                if tesla { "Tesla" } else { "\\N" },
                if tesla { "Tesla" } else if dc { "CCS" } else { "<invalid>" },
                x.ideal,
                x.outside,
                c.id,
                x.rated,
                x.usable
            )
            .unwrap();
        }
        if o.len() > 1 << 20 {
            w.write_all(o.as_bytes())?;
            o.clear();
        }
    }
    writeln!(o, "\\.").unwrap();

    // states: TeslaMate only knows online/offline/asleep
    writeln!(o, "COPY states (id, state, start_date, end_date, car_id) FROM stdin;").unwrap();
    let mut merged: Vec<(i64, i64, &str)> = vec![];
    for x in &s.states {
        let st = x.state.teslamate();
        match merged.last_mut() {
            Some(l) if l.2 == st && l.1 == x.start => l.1 = x.end,
            _ => merged.push((x.start, x.end, st)),
        }
    }
    for (i, (a, z, st)) in merged.iter().enumerate() {
        let end = if i + 1 == merged.len() { "\\N".to_string() } else { ts(*z) };
        writeln!(o, "{}\t{st}\t{}\t{end}\t1", i + 1, ts(*a)).unwrap();
    }
    writeln!(o, "\\.").unwrap();
    writeln!(o, "COPY updates (id, start_date, end_date, version, car_id) FROM stdin;").unwrap();
    writeln!(o, "1\t{}\t{}\t{}\t1", ts(s.start - 86_400 * 40), ts(s.start - 86_400 * 40 + 1800), s.first_version).unwrap();
    for (i, u) in s.updates.iter().enumerate() {
        writeln!(o, "{}\t{}\t{}\t{}\t1", i + 2, ts(u.start), ts(u.end), u.version).unwrap();
    }
    writeln!(o, "\\.").unwrap();
    for (t, seq) in [
        ("addresses", "addresses_id_seq"),
        ("geofences", "geofences_id_seq"),
        ("positions", "positions_id_seq"),
        ("drives", "drives_id_seq"),
        ("charging_processes", "charging_processes_id_seq"),
        ("charges", "charges_id_seq"),
        ("states", "states_id_seq"),
        ("updates", "updates_id_seq"),
        ("cars", "cars_id_seq"),
        ("car_settings", "car_settings_id_seq"),
        ("settings", "settings_id_seq"),
    ] {
        writeln!(o, "SELECT setval('{seq}', (SELECT COALESCE(max(id), 1) FROM {t}));").unwrap();
    }
    writeln!(o, "COMMIT;").unwrap();
    w.write_all(o.as_bytes())
}
