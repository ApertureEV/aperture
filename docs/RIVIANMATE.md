# RivianMate (Rivian vehicles)

Aperture can mirror a [RivianMate](https://github.com/blike/rivianmate) install next to TeslaMate. RivianMate logs
your Rivian (R1T, R1S, R2) into its own Postgres; Aperture reads that database **read-only, over your internal
network**, and copies drives, GPS paths, charging sessions and curves, sleep/awake states and battery readings into
its own tables every 5 minutes. Status: Settings → Vehicle Connectivity.

RivianMate has no public API and no MQTT, so this is the only way in. Aperture never talks to Rivian's cloud and never
sends anything to the car; RivianMate stays the only thing signed in to your Rivian account.

> Tested with RivianMate v0.12.1. RivianMate calls its schema internal: if an update renames a column Aperture reads,
> the sync stops and Vehicle Connectivity lists the missing columns (nothing is half-written). Update Aperture.

> Mirrored Rivian data shows in Vehicle Connectivity today. The dashboard, drives and charging pages for more than one
> vehicle come with multi-vehicle support.

## 1. A read-only role in RivianMate's database

Run once against RivianMate's Postgres (choose your own password):

```sh
docker compose exec -T postgres psql -U rivianmate -d rivianmate -v pw='choose-a-password' <<'SQL'
SELECT format('CREATE ROLE aperture_ro LOGIN PASSWORD %L', :'pw')
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'aperture_ro')
\gexec
GRANT CONNECT ON DATABASE rivianmate TO aperture_ro;
GRANT USAGE ON SCHEMA public TO aperture_ro;
GRANT SELECT ON vehicles, drives, location_points, charging_sessions, charging_curve_points,
  state_fields, state_changes TO aperture_ro;
SQL
```

The role cannot read `rivian_account` (your encrypted Rivian tokens), `app_settings` (RivianMate's password hash and
notification settings) or anything else, and cannot change anything. Aperture also opens every session read-only.

## 2. Let Aperture reach it (internal network only)

RivianMate's Compose file does not publish Postgres. Either:

- **share RivianMate's Docker network** (usually `rivianmate_default`; check with `docker network ls`) with the Aperture
  container; the host is then `postgres`. Or
- publish Postgres on your **LAN address** only (a `docker-compose.override.yml` with `ports: ["192.168.x.y:5432:5432"]`).

Aperture refuses a host that resolves to a public internet address. Tailnet (100.64.0.0/10) addresses need
`APERTURE_EGRESS_ALLOW_TAILNET=1`. Never publish Postgres to the internet.

## 3. Configure Aperture

```sh
APERTURE_RIVIANMATE_DATABASE_URL=postgres://aperture_ro:${RIVIANMATE_RO_PASSWORD}@postgres:5432/rivianmate
# or keep it in a Docker secret:
APERTURE_RIVIANMATE_DATABASE_URL_FILE=/run/secrets/rivianmate_url
```

Restart Aperture. Settings → Vehicle Connectivity shows RivianMate as Connected with your vehicles and counts after the
first sync (a big history takes a few minutes). "Sync now" starts one at once.

Aperture keeps the copy in its own database (`APERTURE_DB_*`, schema `aperture`, tables `veh_*`); in the older layout
without `APERTURE_DB_*` that schema sits inside TeslaMate's database. Nothing is written to TeslaMate's own tables or to
RivianMate.

## What is copied

| RivianMate | Aperture (AVD) | Notes |
|---|---|---|
| `vehicles` | `veh_vehicles` | name, make, model, year (the VIN is kept server-side, never shown in full) |
| `drives` | `veh_drives` | odometer m → km; energy = SoC drop × reported pack capacity; top speed from the GPS points |
| `location_points` | `veh_positions` | |
| `charging_sessions` | `veh_charges` | `pack_kwh` → added, `energy_kwh` → used; AC/DC from peak power; cost + currency as recorded |
| `charging_curve_points` | `veh_charge_points` | best measured series per session; RivianMate's forecast is never used |
| `state_changes` (`powerState`) | `veh_states` | sleep → asleep, standby/ready/go → online |
| `state_changes` (battery) | `veh_battery` | SoC, range, Rivian-reported usable capacity, odometer |

Full mapping: [API.md → Vehicle connectivity](API.md#vehicle-connectivity).
