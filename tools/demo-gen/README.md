# demo-gen

`demo-gen` is a deterministic, seeded simulator that produces a year of TeslaMate-shaped data for Aperture's
Austin demo. The driver is a fictional UT Austin student (18–23) with a 2022 Model 3 Long Range AWD. Inputs
are the public sources in `sources/austin/`; see `sources/README.md`. The crate is its own Cargo workspace,
so building it never touches `backend/`.

```sh
cd tools/demo-gen
export CARGO_TARGET_DIR=../../backend/target            # optional: shared target dir
nice -n 10 cargo run --release -j 2                      # web dataset → web/src/mocks/datasets/austin/ (runs check first)
nice -n 10 cargo run --release -j 2 -- check             # yearly summary + all consistency checks
nice -n 10 cargo run --release -j 2 -- --format sql > austin.sql   # TeslaMate SQL seed (~33 MB, not committed)
nice -n 10 cargo run --release -j 2 -- plan              # the planned visits, one per line
nice -n 10 cargo test -j 2                               # unit + end-to-end tests on tests/fixtures
```

Options: `--seed N` (default 20221014), `--start YYYY-MM-DD` (default: the first full month of
`weather.json`), `--months N` (default 12), `--sources DIR`, `--out DIR`.

## Running the real backend on the seed

The seed is data only. Load it into an empty database that has TeslaMate's schema, either the test
fixture or a fresh TeslaMate:

```sh
createdb aperture_demo
psql -d aperture_demo -v ON_ERROR_STOP=1 -f backend/tests/fixtures/schema.sql
psql -d aperture_demo -v ON_ERROR_STOP=1 -f austin.sql
DATABASE_URL=postgres://localhost/aperture_demo APERTURE_AUTH=none APERTURE_BIND=127.0.0.1:8080 aperture
```

## Model

- **Schedule** (`schedule.rs`, America/Chicago):
  - Semester class blocks on a MWF/TTh pattern; none in breaks or summer.
  - Exams on the calendar's finals days.
  - 3–4 Starbucks shifts a week (opening 05:30, mid, closing to 21:30).
  - The gym most evenings, with skips.
  - Chipotle several times a week. Austin has no Qdoba, so Qdoba appears only on trips and on visits to a friend at Texas State.
  - Target once a week after work or school; Costco 1–2× a month.
  - A movie every 3–4 months, friends and late nights (then a sleep-in), errands, summer Lake Travis days.
  - Three road trips (Thanksgiving, spring break, a June weekend): the source route chains, reversed for the way home, with side trips at the destination.
  - Flexible stops are only inserted where they fit, including travel time.
- **Drive physics** (`physics.rs`):
  - The route is resampled every 10 m.
  - Speed is the OSRM speed × the driver's factor (1.05–1.12, plus AR(1) noise and rush-hour traffic), capped by road class, curvature (lateral acceleration) and traffic stops.
  - A forward/backward pass applies the acceleration and braking limits.
  - Road-load energy per step: mass, Cd·A, Crr, grade, drivetrain efficiency, and regen limited by power, SoC and cold.
  - HVAC load comes from a cabin model (heavy A/C in summer, heat pump in winter, preconditioning).
  - Samples every ~5 s.
- **Battery and parking** (`sim.rs`):
  - Usable capacity starts 5 % degraded and drifts 0.10–0.20 %/month.
  - Rated range = energy / TeslaMate's rated constant (152 Wh/km).
  - Parked: online after each stop, then asleep, with wake-ups. Sentry in public lots. Rare offline spells.
  - Overnight software updates.
  - Tyre pressures follow temperature, a slow leak and top-ups.
- **Charging** (`charging.rs`):
  - Home 48 A × 240 V; campus ~6.6 kW for at most 4 h; V3 Supercharging with stall-sharing derates and V2 site caps.
  - Non-Tesla DC fast charging (`Charger::Ccs`, places of kind `dcfc`) through the Model 3's CCS adapter:
    the V3 curve × 0.92, a harder taper above 60 %, capped at the car's typical peak at that site
    (`car_max_kw`: EA 175, EVgo 165, Mercedes-Benz HPC 185 kW), a 90–150 s ramp, a paired-stall derate in
    1 of 5 sessions and a 40–110 s dropout (re-handshake) in 1 of 4. TeslaMate sees brand `NULL`, type `CCS`.
  - When non-Tesla DC is used (decisions on their own RNG stream, `dcfc`): each `dcfc` place sits next to an
    existing place (`at`) and reuses its routes; the session's position and geofence are the site's own.
    - Electrify America (Hancock Center, from its 2026-01-09 opening) at gym visits, EVgo (Target, Research
      Blvd) on Costco runs: when the battery is low, before a trip, and on Costco runs now and then.
    - Home charging pauses: about every other month 4–7 days without plugging in (unless ≤ 35 %), and two
      fictional Wall Connector outages (2026-02-17..27, 2026-07-28..08-07).
    - Mercedes-Benz HPC at the New Braunfels Buc-ee's replaces that Supercharger stop on the San Antonio trip
      when the battery is under 75 % (holiday queue), charging to 84–90 %.
  - Costs:
    - Home: Austin Energy's all-in rate.
    - Campus: the UT rate.
    - Superchargers: each site's time-of-use price per interval.
    - Non-Tesla DC: as DCFC Tracker prices it (backend/src/dcfc/pricing.rs): the price list in force on the
      session day (`rates.json` → `dcfc.sites`), time-weighted over every minute of the session, ×
      max(used, added), rounded to cents. The charge gets `cost_source: "dcfc"` and an auto-applied
      `price_suggestion`; idle fees are not modelled.
- **Charging networks**: `charges.json` gives every session a `network` (`NetworkRef`) by the ordered rules
  in docs/API.md, computed in `web.rs` (`network_ref`, unit-tested).

`check.rs` asserts the invariants listed in `web/src/mocks/datasets/austin/SCHEMA.md`, plus the yearly
plausibility checks: 250–320 Wh/mi, parked drain of 0.3–2 %/day, 6,000–16,000 mi/year, and an energy balance.
