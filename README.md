<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup-white.svg">
    <img src="brand/lockup.svg" alt="Aperture" height="64">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/ApertureEV/aperture/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/ApertureEV/aperture/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/ApertureEV/aperture"><img alt="OpenSSF Scorecard" src="https://api.scorecard.dev/projects/github.com/ApertureEV/aperture/badge"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
</p>

# Aperture

A self-hosted web UI for [TeslaMate](https://github.com/teslamate-org/teslamate). It reads TeslaMate's database
and MQTT feed, shows your car, drives and charging, and is read-only unless you opt in to car commands.

**[Try the live demo](https://apertureev.github.io/aperture/)** (runs in your browser on a fictional driver in
Austin, TX; nothing leaves the page).

<p align="center">
  <img src="docs/screenshots/overview.jpg" alt="Aperture overview: battery, range, charging time and a live map" width="100%">
</p>
<p align="center">
  <img src="docs/screenshots/map.jpg" alt="Energy map of drives around Austin, TX" width="49%">
  <img src="docs/screenshots/charging.jpg" alt="Charging page: cost, energy and AC/DC split" width="49%">
</p>

## What you get

- **Live car status** from TeslaMate's MQTT: battery, range, charging, climate, locks, tire pressure, location.
- **Charging costs**: per session, location and month, cost per kWh, AC vs DC, charger efficiency.
- **Drives and energy**: efficiency vs temperature and speed, routes, and an H3 heat map of where energy goes.
- **Geofences** with pricing; edit them and recalculate past costs.
- **Ion**, an optional AI assistant (bring your own Anthropic, OpenAI, Gemini or Ollama setup). It only proposes changes; you apply them.
- **DCFC Tracker prices** (optional, bring your own key) for fast-charging sessions with no price.

## Quick start

Needs a running TeslaMate and Docker Compose. This is the hardened default: the Aperture container has no
internet route, and a separate allowlist proxy handles any outbound traffic.

```sh
git clone https://github.com/ApertureEV/aperture.git && cd aperture/deploy/compose
cp .env.example .env && cp ../../egress-proxy/allowlist.example.toml allowlist.toml
chmod 644 allowlist.toml   # the egress proxy (UID 65532) must be able to read it
mkdir -p state tiles secrets && sudo chown 65532:65532 state && $EDITOR .env allowlist.toml
docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key && chmod 600 secrets/master.key && sudo chown 65532:65532 secrets/master.key
openssl rand -hex 32 > secrets/aperture_db_password && sudo chown 999:65532 secrets/aperture_db_password && chmod 440 secrets/aperture_db_password
docker compose -f compose.yml -f compose.tailscale.yml up -d     # or compose.pangolin.yml / compose.cloudflare.yml
```

Then, in your TeslaMate folder, add `deploy/compose/teslamate.override.yml` as `docker-compose.override.yml`,
create the read-only DB role from [`deploy/sql/aperture-role.sql`](deploy/sql/aperture-role.sql), and run
`docker compose up -d`. Full steps and checks: [`deploy/compose/README.md`](deploy/compose/README.md).

### Aperture's database

Aperture keeps its own data (settings, schedules, cost sources, Ion history, caches) in its own Postgres,
`aperture-db`, not in TeslaMate's database, so TeslaMate's backup and restore never trip over it. TeslaMate's
database only gets the edits TeslaMate's own UI can make (geofences, session costs, geofence assignments).
Upgrading from a version that kept an `aperture` schema in TeslaMate's database: create
`secrets/aperture_db_password` and restart; the data is copied over once, automatically. When Aperture looks right,
remove the old schema with `aperture drop-legacy-schema --yes`. **Back up both databases** (and `state/`, and the
master key separately). Details: [deploy/compose/README.md](deploy/compose/README.md#apertures-database) and
[docs/API.md](docs/API.md) ("Aperture's database").

Prefer fewer moving parts? [`deploy/basic/`](deploy/basic/README.md) is one container plus Tailscale, with less isolation.

Use **MyTeslaMate** instead of your own TeslaMate? Start with `compose.myteslamate.yml` and Aperture asks "Where is
your TeslaMate?" on first open: paste your MyTeslaMate TeslaMate API endpoint and password, test, save, and it imports
your history (no restart). Optional pay-as-you-go API Access adds what Tesla billed for Supercharger sessions. Guide:
[docs/MYTESLAMATE.md](docs/MYTESLAMATE.md).

## Configuration and security

- **Access:** Tailscale, Pangolin or Cloudflare Tunnel; no host ports are published. See [docs/ACCESS.md](docs/ACCESS.md).
- **Master key:** `secrets/master.key` encrypts keys you save in Settings, Ion history and stored Tesla charging
  data. Back it up separately from `state/`. See [docs/SECRETS.md](docs/SECRETS.md).
- **Car control is off by default.** The default image has no command code at all. Commands need the
  `aperture-car-control` image and `APERTURE_CAR_CONTROL=on`, and every command is confirmed in the UI and logged.
  Details: [deploy/compose/README.md](deploy/compose/README.md).
- **Outbound traffic:** only features you turn on (DCFC Tracker, your AI provider, Cloudflare's key endpoint in
  Cloudflare mode) leave your network, and only from the backend. See [docs/NETWORK.md](docs/NETWORK.md).
- **Maps:** add a regional [Protomaps](https://docs.protomaps.com/pmtiles/cli) extract at
  `deploy/compose/tiles/basemap.pmtiles` for a street basemap; without it maps draw on a plain background.
- **More:** [threat model](docs/THREAT_MODEL.md), [API contract](docs/API.md), [architecture](PLAN.md), [SECURITY.md](SECURITY.md).

## Images

Tagged releases publish signed multi-arch images (amd64, arm64) to GHCR: `ghcr.io/apertureev/aperture` (default,
read-only), `aperture-car-control`, and `aperture-egress` (the allowlist proxy). Pin a version with
`APERTURE_VERSION` in `.env`, and verify before running:

```sh
cosign verify ghcr.io/apertureev/aperture:<version> \
  --certificate-identity-regexp '^https://github.com/ApertureEV/aperture/.github/workflows/release.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

v0.1.0 was signed with the older cosign v2 format; with cosign v3 add `--new-bundle-format=false` to that command.
Later releases verify with the command above as is.

## Development

```sh
cd web && pnpm install && pnpm dev:mock                    # frontend on the Austin demo data
cd web && pnpm build:demo && pnpm smoke:demo               # the Pages demo build and its smoke test
cd backend && scripts/test-db.sh up                        # throwaway seeded Postgres for backend tests
APERTURE_AUTH=none DATABASE_URL=postgres://... APERTURE_DB_URL=postgres://... cargo run   # backend
```

Contributing: [CONTRIBUTING.md](CONTRIBUTING.md) · Docs: [github.com/ApertureEV/docs](https://github.com/ApertureEV/docs) · License: [MIT](LICENSE)
