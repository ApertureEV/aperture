# MyTeslaMate (and other TeslaMateApi mirrors)

Aperture normally reads TeslaMate's own database and MQTT feed. If you don't run TeslaMate yourself, for example
because you use **MyTeslaMate**'s hosted TeslaMate, Aperture can read its **TeslaMate API** instead and keep its own
copy of your data. Every screen works from that copy: heat maps, Insights, stats.

- Aperture never signs in to your MyTeslaMate account. It only talks to your own TeslaMate API endpoint.
- The copy lives in `aperture-db`, Aperture's own Postgres (part of `compose.yml`), which only Aperture can reach (no
  published port). Back up its volume (`docker compose exec aperture-db pg_dump -U aperture -Fc aperture > aperture.dump`).
- Aperture never uses `streaming.myteslamate.com`: that would take over your hosted TeslaMate's stream.

Contract details (sync schedule, safety checks, egress rules): [API.md → Data source: MyTeslaMate (TeslaMateApi
mirror)](API.md#data-source-myteslamate-teslamateapi-mirror).

## What you pay MyTeslaMate for, and what Aperture uses

MyTeslaMate is a subscription (about €4–5 a month at the time of writing; check their current pricing). Aperture
uses two separate parts of it:

| | What it is | In Aperture |
|---|---|---|
| **1. TeslaMate API** (included with the subscription as an add-on: "Connectivity: TeslaMate API & MQTT") | Your hosted TeslaMate's API at `https://<your-instance>.api.myteslamate.com` | **The main data source.** Drives, charges, live status. Set up in the app (below). |
| **2. API Access** (optional, pay as you go: credits, about 500 per €1) | Tesla's Fleet API through `api.myteslamate.com` | **Extras from Tesla itself.** Today: what Tesla actually billed for each Supercharger session. More may follow. |

You need only the first. The second is a separate token you can add any time (Settings → MyTeslaMate → API Access).

## Set up in the app (recommended)

### 1. Turn on the TeslaMate API in MyTeslaMate

1. Sign in to MyTeslaMate and open your TeslaMate's add-ons / service page.
2. Turn on **TeslaMate API**.
3. Choose **Basic Auth**.
4. Copy the **endpoint URL** (`https://<your-instance>.api.myteslamate.com`), the **login** and the **password**.

> Labels in MyTeslaMate's dashboard may differ slightly and may change. What Aperture needs is the TeslaMate API
> endpoint of your instance, with Basic Auth.

**Why Basic Auth:** MyTeslaMate's gateway checks Basic Auth on every endpoint. With Bearer, the token is
TeslaMateApi's own `API_TOKEN`, which upstream TeslaMateApi doesn't check on its read endpoints: your drives and
charges would then be protected only by whatever else sits in front of the API.

### 2. Start Aperture without a TeslaMate database

In `deploy/compose` (base install: [deploy/compose/README.md](../deploy/compose/README.md), including the master key,
which is required here because the password is stored encrypted):

```sh
cp .env.example .env && cp ../../egress-proxy/allowlist.example.toml allowlist.toml
mkdir -p state tiles secrets && sudo chown 65532:65532 state
docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key
chmod 600 secrets/master.key && sudo chown 65532:65532 secrets/master.key

# Aperture's own database password (readable by Postgres and by Aperture only)
openssl rand -hex 32 > secrets/aperture_db_password
sudo chown 999:65532 secrets/aperture_db_password && chmod 440 secrets/aperture_db_password
```

In `allowlist.toml`, keep only what you use and add your **exact** host. The egress proxy doesn't accept a wildcard
for it, so this one step stays on the server:

```toml
hosts = [
  "your-instance.api.myteslamate.com",
  # "api.myteslamate.com",   # only for the optional API Access (Supercharger bills)
]
```

Start with the `compose.myteslamate.yml` overlay (no `TESLAMATE_DB_PASS` in `.env`, no `teslamate.override.yml`):

```sh
docker compose -f compose.yml -f compose.myteslamate.yml -f compose.tailscale.yml up -d   # or your access overlay
```

### 3. Connect in the app

Open Aperture. With no data source yet, it asks **Where is your TeslaMate?**

1. Choose **MyTeslaMate**, paste the endpoint URL; the login is filled in from your instance name; enter the
   password. **Test** shows the car(s) found. **Save** starts the import, with no restart.
2. Optional: **Add API Access for Supercharger bills** with your MyTeslaMate API Access token, or **Skip**.
3. **Importing your history…** shows the progress, then you're in the app.

The password is encrypted in `state/secrets.age` (never shown again, only its last 4 characters); the URL and login
are in Aperture's database. Later, **Settings → MyTeslaMate** shows the connection, the import progress and **Sync
now**, and lets you **Change** or **Disconnect** it. Switching to a *different* instance asks for confirmation,
because it deletes the copy of the old instance's history (your geofences and Aperture's own settings stay).
Disconnecting keeps the copy; saving the same instance again resumes.

If the test can't reach MyTeslaMate, check the allowlist entry above. If it says the login was not accepted, check
the login and password. If nothing answers, the TeslaMate API add-on is probably off.

Choosing **I host TeslaMate myself** instead explains the direct-database setup (`DATABASE_*`, the default
`compose.yml` with `teslamate.override.yml`); that one is configured on the server, not in the app.

## Set up with environment variables (advanced)

Environment variables win over the app: when they are set, Settings shows the connection read-only. Use the
`compose.mirror.yml` overlay instead of `compose.myteslamate.yml`, plus the password as a file:

```sh
printf '%s' '<YOUR_PASSWORD_OR_TOKEN>' > secrets/tmapi_token
sudo chown 65532:65532 secrets/tmapi_token && chmod 400 secrets/tmapi_token
```

In `.env`:

```sh
APERTURE_VERSION=<VERSION>
APERTURE_TMAPI_URL=https://your-instance.api.myteslamate.com
APERTURE_TMAPI_AUTH=basic
# APERTURE_TMAPI_USER=                       # only if your login is not "your-instance"
```

```sh
docker compose -f compose.yml -f compose.mirror.yml -f compose.tailscale.yml up -d   # or your access overlay
```

The login defaults to the first part of the host (`your-instance`). Set `APERTURE_TMAPI_USER` if MyTeslaMate gave
you a different one. The same rules apply as in the app (one validation for both).

Upgrading a mirror set up with an earlier version: get the new compose files and `docker compose up -d`. The
database (`aperture-db`, its volume and `secrets/aperture_db_password`) is the same; it now comes from `compose.yml`
and is passed as `APERTURE_DB_*` (the old `DATABASE_*` names still work, with a warning in the log). You can drop
`APERTURE_DB_PASS=unused` from `.env`.

## Self-hosted TeslaMateApi

If TeslaMateApi runs in your own Docker setup, put it on `aperture_internal` so Aperture reaches it by name. In the
app, enter its URL in the same form (e.g. `http://teslamateapi:8080`; for a private address the form also offers
API-token sign-in), or use env:

```sh
APERTURE_TMAPI_URL=http://teslamateapi:8080
APERTURE_TMAPI_AUTH=bearer        # TeslaMateApi's API_TOKEN goes in secrets/tmapi_token
```

- The address must be a private Docker-network address; Aperture refuses anything else. It's internal traffic,
  so it doesn't go through the egress proxy and needs no allowlist entry.
- `basic` works too if something in front of TeslaMateApi checks it; then a user name is required.
- Remember that upstream TeslaMateApi doesn't protect its read endpoints with `API_TOKEN`: keep it off any network
  you don't trust.
- If you already run TeslaMate itself, you don't need this mode. Use the default (direct database) instead.
- Aperture calls it **TeslaMateApi** in the UI (Settings → Data source); **MyTeslaMate** is used only for
  `*.api.myteslamate.com` hosts.

## What works and what doesn't

| | |
|---|---|
| Drives, charging, maps, heat maps, Insights, stats | Yes, from Aperture's copy |
| Live status (battery, charging, location) | Yes, polled from the TeslaMate API every 30 s while the app is open, otherwise every 5 min |
| Charge costs, tariffs, Tesla bills | Edits are **local only**: saved in Aperture's copy, never sent to MyTeslaMate. A later sync doesn't overwrite them |
| Geofences | Local only today ("Aperture only"). Synced with TeslaMate only with a TeslaMateApi that has geofence support, which isn't released yet: see [Geofences](#geofences) |
| TPMS (tire pressure) history | No: the TeslaMate API doesn't provide it |
| Sleep and vampire-drain stats | Only for the time Aperture has been running (state changes are recorded as Aperture sees them) |
| Positions outside drives | No |
| Car commands through this API | No |

**First import:** the drive and charge lists come in on the first sync. Routes and charge curves are fetched a few
at a time (at most 2 requests per second and 300 per sync, every 5 minutes), so a large history takes a while:
roughly `(drives + charges) ÷ 300 × 5 minutes`, e.g. about an hour for 3,000 drives and 800 charges. **Sync now**
in Settings runs the next batch right away. Until a drive's route arrives, it shows without a map.

**Ultra Secure Mode** blocks the MyTeslaMate host like any other external host; Settings → MyTeslaMate says so and
syncing pauses. The in-app test reports it too.

## Geofences

> **Depends on an unreleased TeslaMateApi change.** Geofence endpoints for TeslaMateApi are a *proposed* upstream
> change and aren't in any released TeslaMateApi yet. MyTeslaMate's TeslaMate API doesn't offer them either. Until
> your TeslaMateApi has them, Aperture works exactly as before: geofences stay in Aperture.

Aperture checks on every sync what your TeslaMateApi can do and shows it on the Geofences page:

| State | When | What you see |
|---|---|---|
| **Aperture only** | Your TeslaMateApi has no geofence endpoints (every released version, MyTeslaMate today) | Geofences live in Aperture's copy only. Drives and charges get the geofence that contains them after each sync, the way TeslaMate would assign them. TeslaMate itself never sees these geofences. |
| **Synced with TeslaMate** | Your TeslaMateApi has geofence support and geofence editing is on | Aperture shows TeslaMate's own geofences. Creating, editing or deleting one, or switching a time-of-use schedule on or off (which clears or restores its flat price), changes it in TeslaMate first. If TeslaMate refuses or can't be reached, Aperture shows the error and changes nothing. |
| **Synced, view-only** | Geofence support is there, but editing is off | TeslaMate's geofences are shown but can't be edited. The page shows "Turn on geofence editing in your TeslaMateApi (ENABLE_GEOFENCE_WRITES)". |

**Turning on editing:** geofence writes are off by default in a TeslaMateApi that has geofence support. Start it
with `ENABLE_GEOFENCE_WRITES=true` (and, as for its car commands, its `API_TOKEN`). Aperture notices on the next sync
(within 5 minutes, or press **Sync now**). It also notices right away if a change is refused.

**Geofences you made in Aperture before syncing** stay. They're marked **Aperture only**, and with editing on each
one has a **Copy to TeslaMate** button. If one of them has the same number (id) as a TeslaMate geofence, Aperture
gives it a new number. Its drives, charges, schedule and parking-privacy setting move with it, so nothing is lost.

**What TeslaMate is told and when:** a change made through Aperture updates TeslaMate's geofences and re-links
TeslaMate's drives and charges right away, and new drives and charges use it at once. TeslaMate's live "current
geofence" for a parked car only updates when the car next moves, because the TeslaMateApi can't notify TeslaMate
itself.

## API Access: Supercharger bills (optional)

The mirror has what TeslaMate recorded, not what Tesla billed. For the amounts Tesla actually charged at
Superchargers, add MyTeslaMate's pay-as-you-go **API Access** in Settings → MyTeslaMate (or in the onboarding's
second step). Aperture saves it as its Tesla Fleet connection with provider MyTeslaMate; it's a separate token from
the TeslaMate API password, and you can disconnect it any time. Each call uses MyTeslaMate credits; Settings shows the
calls made today and Aperture's daily cap. Add `api.myteslamate.com` to `allowlist.toml` for it. See
[tesla-connection.mdx](tesla-connection.mdx).
