# Demo dataset sources

Real-world inputs for the Aperture demo simulator (`tools/demo-gen`). The driver is **fictional**:
an 18-23-year-old UT Austin student with a 2022 Model 3 Long Range AWD, living in Mueller, working
part-time at a Starbucks, charging at home (Austin Energy) and sometimes at UT's Manor Garage.

Everything here is public. **No private addresses or people**: `home` is a point on a public street
centreline (snapped with OSRM `/nearest`), labelled only "Home", with no house number or address. All
other places are public businesses, parks or charging sites.

Data is re-fetchable with the fetcher in `tools/demo-gen-fetch/` (see "Reproducing" below).

## Files (`austin/`)

| File | What | Source | Licence |
|---|---|---|---|
| `places.json` | 27 places: `id`, `name`, `kind`, `lat`, `lon`, `radius_m` (suggested geofence), `source` URL, plus per-kind extras (stalls/max_kw for Superchargers, network for the campus charger; for `dcfc` sites `network`, `at` (the existing place it is next to), `address`, `stalls`, `connector`, `max_kw` (site), `car_max_kw` (the Model 3's peak there through the CCS adapter), `opened`). `approx: true` marks estimated positions. | OpenStreetMap (node/way links), locations.qdoba.com, tesla.com/findus + supercharge.info, parking.utexas.edu, dcfctracker.com, evroamer.com | ODbL for OSM-derived coordinates; facts from the cited pages |
| `routes.json` | Road routes between place pairs, both directions (see `tools/demo-gen-fetch/austin_route_plan.json`). Each route: `id` (`from__to`), `from`, `to`, `purpose`, `distance_m`, `duration_s`, `n`, `points`. Each point is `[lon, lat, cum_dist_m, speed_kmh, elevation_m]`. | OSRM demo server (`router.project-osrm.org`, OSM data); elevation from OpenTopoData `srtm30m` | © OpenStreetMap contributors (ODbL), routing by OSRM; SRTM GL1 is public domain (NASA/USGS) |
| `weather.json` | Hourly 2 m air temperature (°C) at KAUS for 2025-11-01..2026-10-31 (8760 hours, UTC). `temp_c[i]` is the hour `start_utc + i h`. | Open-Meteo Historical Weather API (ERA5 reanalysis) | CC BY 4.0, "Weather data by Open-Meteo.com" |
| `rates.json` | Austin Energy residential tariff FY2026 and FY2027 (tiers, customer charge, PSA, community benefit, regulatory), a demo all-in `$0.14/kWh`, the UT Manor Garage charging price, Supercharger TOU prices per chosen site, and `dcfc.sites`: guest prices of the non-Tesla DC sites (`prices[]` with a `from` date, flat or TOU, plus `network` and DCFC Tracker's `station_name`). | Austin Energy tariff PDFs, parking.utexas.edu, ChargeHub, dcfctracker.com, evroamer.com, tesla.com, InsideEVs | Facts with citations |
| `vehicle.json` | 2022 Model 3 LR AWD: battery (82 nominal / ~76.5 usable kWh, Panasonic NCA), EPA range, rated Wh/km, mass, Cd, frontal area, Crr, AC/DC charging, a V3 charge curve, regen, HVAC draw, degradation. | fueleconomy.gov, InsideEVs, Electrek, EV-Database, Edmunds, CleanTechnica, Recurrent | Facts with citations |
| `calendar.json` | UT Austin Fall 2025 - Fall 2026 term dates (classes, breaks, finals), US federal and Texas state holidays. | registrar.utexas.edu, opm.gov, hr.sao.texas.gov | Facts with citations |

`kind` values: `home`, `work`, `school`, `gym`, `food`, `grocery`, `wholesale`, `entertainment`,
`supercharger`, `campus_charger`, `dcfc` (non-Tesla DC fast charging), `destination` (trip destinations).
The UT Manor Garage entry is `campus_charger` with `"also": "school"`: it is where the student parks for class.

### Non-Tesla DC fast-charging sites

Real public sites next to places the persona already visits, so no new routes were fetched (the car
drives to the `at` place and plugs in at the site's own coordinates):

| Place | Network | Next to | Price used | Sources |
|---|---|---|---|---|
| Electrify America — Regency Hancock Center, 1000 E 41st St (6 × 350 kW CCS, opened 2026-01-09) | Electrify America | 24 Hour Fitness (Hancock), same centre (~150 m) | $0.48/kWh, $0.52 from 2026-06-02 | [dcfctracker 449153](https://dcfctracker.com/stations/449153), [TDLR TABS2025000133](https://www.tdlr.texas.gov/TABS/Search/Print/TABS2025000133) |
| EVgo — Target #T2409, 10107 Research Blvd (4 × 350 kW) | EVgo | Costco Research Blvd (~400 m) | TOU $0.39 (00–05) / $0.58 (05–11, 18–24) / $0.60 (11–18) per kWh | [dcfctracker 373111](https://dcfctracker.com/stations/373111) |
| Mercedes-Benz HPC — Buc-ee's New Braunfels, 2760 I-35 (10 × 400 kW, CCS + NACS) | Mercedes-Benz HPC | the New Braunfels Supercharger, same Buc-ee's (~270 m) | $0.49/kWh (approx) | [EV Roamer](https://evroamer.com/charging/sites/US-CPI-L1225558028861686271), [EV Roamer, Temple](https://evroamer.com/charging/sites/US-CPI-L7211635041397873748), [Mercedes-Benz/Buc-ee's release](https://www.businesswire.com/news/home/20231107930689/en/Mercedes-Benz-Announces-Strategic-Agreement-with-Buc-ees-to-Join-Forces-to-Deliver-Premium-EV-Charging-Experience-at-Buc-ees-Locations-Nationwide) |

Coordinates come from the cited pages' map links (`approx`). `car_max_kw` is a typical Model 3 peak
through the CCS adapter, not the site rating. EVgo's earlier-month prices are assumed equal to the current
TOU list; the Mercedes-Benz price is a middle value between listings ($0.44 earlier, $0.55 in Dec 2026,
$0.49 at the Temple Buc-ee's). A Rivian Adventure Network site near the routes was considered, but the
nearest Texas sites (Waco S Valley Mills Dr, San Antonio La Cantera) are off the cached routes.

### routes.json details

- Geometry comes from OSRM `overview=full&geometries=geojson&annotations=distance,duration,speed` and is
  resampled to about one point per 25-40 m (a vertex is kept once it is >= 25 m from the last kept point;
  points are interpolated along straight stretches longer than 40 m).
- `cum_dist_m` follows OSRM's per-segment distances. `speed_kmh` is OSRM's free-flow speed over the
  stretch from this point to the next (distance / duration); the last point repeats the previous value.
  Real driving should add traffic and stops.
- Coordinates have 6 decimals, speed and elevation 1 decimal.
- Trips are chains of legs (e.g. `home__sc_waco`, `sc_waco__sc_dallas_riverfront`, ...); reverse the chain
  for the way home.

### Approximate values

Anything marked `approx` is an estimate. The main ones are: the UT charging price ($0.09/kWh from
ChargeHub; UT does not publish it), Supercharger prices at Waco, Columbus and Austin E 41st St
(regional estimates), and San Antonio Broadway / Houston Kipling / Dallas Riverfront (prices copied from
a nearby site in the same metro), the non-Tesla DC site coordinates, EVgo's and Mercedes-Benz HPC's
prices and the CCS-adapter peaks, the Manor Garage coordinates, the usable battery capacity, frontal
area, Crr, regen limit, HVAC draw, the V3 charge curve, the TeslaMate rated Wh/km and degradation.

Qdoba has no store in Austin (locations.qdoba.com lists none), so the two Qdoba places are on trip
corridors: Texas State's LBJ Student Center in San Marcos and Midway in Dallas.

## Reproducing

```sh
cd tools/demo-gen-fetch
nice -n 10 cargo run --release -j 2 -- all     # or: weather | routes
```

The fetcher reads `austin/places.json` and `austin_route_plan.json`, caches every raw response under
`tools/demo-gen-fetch/.cache/` (gitignored) and never requests the same route or elevation point twice.
It is strictly sequential with at least 1.2 s between requests to the same host, backs off on 429/5xx,
and sends `User-Agent: ApertureDemoGen/1.0 (+https://github.com/ApertureEV/aperture)`. All APIs used
are keyless.

Places were chosen by hand from Nominatim / OpenStreetMap searches and supercharge.info; that step is
not scripted. The home point was snapped once with `router.project-osrm.org/nearest`.
