# Default deployment (hardened)

This is the recommended way to run Aperture. The Aperture container holds your API keys and is **offline**: it
has no route to the internet. Its only way out is `aperture-egress`, a small proxy that passes **end-to-end
encrypted TLS tunnels** to the hosts in a read-only allowlist. The proxy never sees your keys or the payloads, so
compromising it can't leak them. Inbound, your access method (Tailscale, Pangolin or Cloudflare) reaches only the
web UI over the internal network, and only after you sign in. Why each piece is there: [docs/THREAT_MODEL.md](../../docs/THREAT_MODEL.md).

```
            internet                                   ▲ tailnet / Pangolin / Cloudflare
               ▲                                        │
     aperture_egress                      aperture_ts | aperture_newt | aperture_cf
               │                                        │
        aperture-egress                     tailscale | newt | cloudflared   (one overlay)
   (CONNECT :443, allowlist, SNI,                       │
    no private IPs, no decryption)                      │
               │                                        │
  ─────────────┴──────── aperture_internal (internal: true) ─┴──────────────────────
        aperture (keys)   aperture-db   TeslaMate database   mosquitto   [ntfy] [teslamateapi] [LLM]
```

## Files

| File | Purpose |
|---|---|
| `compose.yml` | the base: `aperture_internal` (`internal: true`), `aperture_egress`, `aperture-egress`, `aperture`, `aperture-db` (Aperture's own Postgres, see [below](#apertures-database)) |
| `compose.tailscale.yml` + `serve.json` | overlay: Tailscale sidecar (`tailscale serve` → `http://aperture-app:8080`) |
| `compose.pangolin.yml` | overlay: Pangolin's `newt` connector |
| `compose.cloudflare.yml` | overlay: `cloudflared` (Cloudflare Tunnel + Access) |
| `teslamate.override.yml` | goes into your TeslaMate folder: puts `database` and `mosquitto` on `aperture_internal` |
| `compose.myteslamate.yml` | data source: no TeslaMate of your own. MyTeslaMate (or a self-hosted TeslaMateApi) is set up in the app on first open; the copy is kept in `aperture-db`. Guide: [docs/MYTESLAMATE.md](../../docs/MYTESLAMATE.md) |
| `compose.mirror.yml` | the same, configured with `APERTURE_TMAPI_*` environment variables instead of the app (advanced; env wins). Guide: [docs/MYTESLAMATE.md](../../docs/MYTESLAMATE.md) |
| `.env.example` | every variable, placeholders only. Copy to `.env` (gitignored) |
| [`../../egress-proxy/allowlist.example.toml`](../../egress-proxy/allowlist.example.toml) | the proxy allowlist. Copy to `./allowlist.toml` and trim it |

The overlays use the standard Compose pattern: `docker compose -f compose.yml -f compose.<method>.yml`. Compose
merges the files, so the overlay adds a connector and sets `APERTURE_AUTH` on the `aperture` service from the base.
Use exactly **one** overlay. Without one, Aperture refuses to start (it won't bind a non-loopback address with
no trusted connector).

## Install

TeslaMate keeps running as its own compose project. Aperture is a second project next to it.

```sh
# 1. Get the files and fill in the settings
git clone https://github.com/ApertureEV/aperture.git && cd aperture/deploy/compose
cp .env.example .env && cp ../../egress-proxy/allowlist.example.toml allowlist.toml
chmod 644 allowlist.toml   # the egress proxy runs as UID 65532 and must be able to read it (not secret)
mkdir -p state tiles && sudo chown 65532:65532 state
# Master key for encryption at rest (docs/SECRETS.md). Back it up separately from state/.
mkdir -p secrets && docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key
chmod 600 secrets/master.key && sudo chown 65532:65532 secrets/master.key
# Aperture's own database password: readable by Postgres (999) and Aperture (65532) only
openssl rand -hex 32 > secrets/aperture_db_password
sudo chown 999:65532 secrets/aperture_db_password && chmod 440 secrets/aperture_db_password
$EDITOR .env allowlist.toml           # set APERTURE_VERSION, TESLAMATE_DB_PASS; trim the allowlist (below)

# 2. Start Aperture with ONE access overlay (this also creates aperture_internal)
docker compose -f compose.yml -f compose.tailscale.yml up -d

# 3. In your TeslaMate folder: create Aperture's DB role and join database + mosquitto to aperture_internal
cp /path/to/aperture/deploy/compose/teslamate.override.yml docker-compose.override.yml
docker compose exec -T database psql -U teslamate teslamate \
  -v pw="'<TESLAMATE_DB_PASS from .env>'" < /path/to/aperture/deploy/sql/aperture-role.sql
docker compose up -d
```

**Tailscale prerequisites:** HTTPS certificates must be enabled for your tailnet (admin console, DNS page, "HTTPS Certificates"), or `tailscale serve` can't issue the `*.ts.net` certificate. **File permissions:** `allowlist.toml` must be readable by UID 65532 (`chmod 644`, it holds no secrets); under a strict umask the proxy fails with `Permission denied` and `aperture` never starts (`aperture-egress is unhealthy`).

Then open `https://aperture.<your-tailnet>.ts.net` (or your Pangolin / Cloudflare hostname). Aperture starts without the
database and connects on demand once step 3 is done. If you already have a `docker-compose.override.yml` in the TeslaMate folder, merge
the lines from `teslamate.override.yml` into it instead of overwriting it.

To shorten the commands, put the file list in `.env`: `COMPOSE_FILE=compose.yml:compose.tailscale.yml`. Then
`docker compose up -d`, `docker compose ps` and `docker compose logs` use it automatically.

### Authenticated Mosquitto (read-only user)

If your Mosquitto has `allow_anonymous false`, give Aperture its own read-only user. It only subscribes, so
it never needs write access. In your TeslaMate folder:

```bash
# Add to your mosquitto.conf (or the ACL file it already uses):
#   acl_file /mosquitto/config/acl
# acl contents:
#   user aperture
#   topic read teslamate/#
docker compose exec mosquitto mosquitto_passwd -b /mosquitto/config/passwd aperture '<APERTURE_MQTT_PASSWORD>'
docker compose restart mosquitto
```

Then set `APERTURE_MQTT_USER=aperture` and `APERTURE_MQTT_PASS=<APERTURE_MQTT_PASSWORD>` in Aperture's `.env`
(or use `MQTT_PASSWORD_FILE` pointing at a Docker secret instead of the plain value). Keep your existing
TeslaMate user's ACL entry; adding an `acl_file` makes Mosquitto enforce it for every user.

### Access method setup

| Overlay | Fill in | Guide |
|---|---|---|
| `compose.tailscale.yml` | `TS_AUTHKEY` | [ACCESS.md → Tailscale](../../docs/ACCESS.md#tailscale) |
| `compose.pangolin.yml` | `PANGOLIN_ENDPOINT`, `NEWT_ID`, `NEWT_SECRET`, `APERTURE_PROXY_SECRET` | [ACCESS.md → Pangolin](../../docs/ACCESS.md#pangolin) |
| `compose.cloudflare.yml` | `TUNNEL_TOKEN`, `APERTURE_CF_TEAM_DOMAIN`, `APERTURE_CF_AUD` (and your team domain in the allowlist) | [ACCESS.md → Cloudflare](../../docs/ACCESS.md#cloudflare-tunnel--access) |

The Tailscale sidecar has the fixed address `172.31.251.10` (`APERTURE_TS_IP`) and newt `172.31.251.11`
(`APERTURE_NEWT_IP`). Aperture accepts identity headers only from that address (`APERTURE_TRUSTED_PROXIES` is derived
from it), plus the shared secret for Pangolin. Cloudflare mode verifies a signed JWT on every request instead.

If `172.31.251.0/24` collides with a network on your host (`docker network ls`, then `docker network inspect`),
set `APERTURE_SUBNET`, `APERTURE_TS_IP` and `APERTURE_NEWT_IP` in `.env` (the IPs must lie inside the subnet).
If `aperture_internal` already exists with the old subnet, `docker compose down` and `docker network rm
aperture_internal` first.

### TeslaMate uses other networks than `default`

`teslamate.override.yml` lists `networks: [default, aperture_internal]` for `database` and `mosquitto`. Setting
`networks:` replaces the service's list, so it must name every network that service is already on in your TeslaMate
file (for example `[backend, mqtt, aperture_internal]`); otherwise TeslaMate loses its route to it. Check with
`docker inspect -f '{{json .NetworkSettings.Networks}}' <db-container>`.

To avoid recreating the containers, attach them live instead of using the override (not persistent across a
recreate; repeat for the broker):

```bash
docker network connect --alias database aperture_internal <db-container>
docker network connect --alias mosquitto aperture_internal <mqtt-container>
```

The aliases must match `TESLAMATE_DB_HOST` / `TESLAMATE_MQTT_HOST`.

## Aperture's database

`aperture-db` holds Aperture's own data: settings, time-of-use schedules, cost sources, Ion history, the
DCFC / Tesla bill / fuel / vehicle caches, the command log (and, with `compose.myteslamate.yml` or `compose.mirror.yml`, the mirrored
TeslaMate data). TeslaMate's database only receives the edits TeslaMate's own UI can make: geofences, session
costs and geofence assignments. Nothing of Aperture's sits in TeslaMate's database, so TeslaMate's backup and
restore work as TeslaMate documents them.

**Backups: back up both.** TeslaMate's database as TeslaMate documents it, and Aperture's:

```sh
docker compose exec -T aperture-db pg_dump -U aperture -Fc aperture > aperture-$(date +%F).dump
# restore into a fresh aperture-db: docker compose exec -T aperture-db pg_restore -U aperture -d aperture --clean < aperture-....dump
```

Keep `state/` with it, and `secrets/master.key` **separately** (encrypted fields in the dump need it).

### Upgrading from a version that kept Aperture's data in TeslaMate's database

Earlier versions kept Aperture's tables in an `aperture` schema inside TeslaMate's database. They are copied over
once, automatically:

```sh
cd /path/to/aperture/deploy/compose
git pull                                   # the new compose.yml adds aperture-db
mkdir -p secrets
openssl rand -hex 32 > secrets/aperture_db_password
sudo chown 999:65532 secrets/aperture_db_password && chmod 440 secrets/aperture_db_password
# optional: rename APERTURE_DB_PASS to TESLAMATE_DB_PASS in .env (the old name still works)
docker compose -f compose.yml -f compose.tailscale.yml pull                 # your overlay
docker compose -f compose.yml -f compose.tailscale.yml up -d
docker compose -f compose.yml -f compose.tailscale.yml logs aperture | grep -i "copied Aperture's data"
```

On its first start with `aperture-db`, Aperture copies every row of the old schema in one transaction (encrypted
values unchanged; keep the same master key) and records that it did. Nothing in TeslaMate's database is changed.
If TeslaMate's database is down at that moment, the copy is retried at the next start. Once Aperture looks right,
remove the old schema (it refuses, and drops nothing, if its row counts changed since the copy):

```sh
docker compose -f compose.yml -f compose.tailscale.yml run --rm aperture drop-legacy-schema --yes   # your overlay
```

Without `aperture-db` (an older compose file), Aperture keeps working with the old layout and logs a
deprecation warning.

## Trim the allowlist

`allowlist.toml` is the proxy's whole world: a host that isn't listed can't be reached, whatever Aperture asks
for. Start from [`egress-proxy/allowlist.example.toml`](../../egress-proxy/allowlist.example.toml) and **delete every
host for a feature you don't use**. The list can't be empty (the proxy fails closed and won't start). If you use
no online feature at all, keep a single entry and set `APERTURE_ULTRA_SECURE=on`, which blocks every external call
inside Aperture as well.

| Keep | When |
|---|---|
| `dcfctracker.com` | a DCFC Tracker key is configured |
| one of `api.anthropic.com`, `api.openai.com`, `generativelanguage.googleapis.com` | that AI provider is selected for Ion |
| `your-team.cloudflareaccess.com` (replace the `*.` wildcard with your team) | `compose.cloudflare.yml` only |
| `vpic.nhtsa.dot.gov`, `api.nhtsa.gov`, `api.eia.gov`, `www.ecb.europa.eu` | that opt-in data source is on in Settings |
| one Fleet provider's hosts | that Tesla Fleet connection is selected |
| your exact `your-instance.api.myteslamate.com` (no wildcard) | MyTeslaMate (`compose.myteslamate.yml` or `compose.mirror.yml`) |

The proxy is a second, independent filter: a host must also be on Aperture's own allowlist in
`backend/src/egress.rs`, so this file can only narrow what Aperture may contact, never widen it. The proxy reads the
file once at startup. Check it and restart after editing:

```sh
docker run --rm -v "$PWD/allowlist.toml:/a.toml:ro" \
  ghcr.io/apertureev/aperture-egress:<VERSION> --check-config --config /a.toml   # exit 0 = valid
docker compose restart aperture-egress
```

The startup log shows the file's `allowlist_sha256` and the binary `version`, so you can confirm which policy runs.

## Images and pinning

All three images are published together for each release, multi-arch, and signed with cosign (keyless, GitHub
OIDC). `APERTURE_VERSION` pins the tag. For a stronger pin, add the digest from the release notes, which Docker
then checks on every pull:

```yaml
image: ghcr.io/apertureev/aperture:<VERSION>@sha256:<digest>
```

Verify before running:

```sh
cosign verify ghcr.io/apertureev/aperture:<VERSION> \
  --certificate-identity-regexp '^https://github.com/ApertureEV/aperture/.github/workflows/release.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

`aperture-car-control` is the same app with car-command code compiled in (still off until
`APERTURE_CAR_CONTROL=on`). Use it only if you want car control: set `APERTURE_IMAGE` in `.env`. The connector
images (tailscale, newt, cloudflared) can be pinned through `TAILSCALE_IMAGE`, `NEWT_IMAGE` and `CLOUDFLARED_IMAGE`,
and Aperture's own Postgres (`aperture-db`) through `APERTURE_DB_IMAGE`.

## Hardening in the files

| Container | Networks | Hardening |
|---|---|---|
| `aperture` | `aperture_internal` only | `read_only`, `cap_drop: [ALL]`, `no-new-privileges`, uid 65532, distroless (no shell), `pids_limit`; only `./state` is writable |
| `aperture-egress` | `aperture_internal` + `aperture_egress` | the same, plus `mem_limit: 64m`, `pids_limit: 64`, allowlist mounted `:ro`, healthcheck |
| `aperture-db` | `aperture_internal` only | `read_only` (tmpfs for the socket and `/tmp`), `cap_drop: [ALL]`, `no-new-privileges`, uid 999, `mem_limit: 512m`, `pids_limit: 128`, no published port, password from a `_FILE` secret, healthcheck, named volume `aperture-db` |
| tailscale | `aperture_ts` + `aperture_internal` (`.10`) | `NET_ADMIN` (needed for the tailnet interface), `no-new-privileges`, healthcheck |
| newt | `aperture_newt` + `aperture_internal` (`.11`) | no `NET_RAW`, `no-new-privileges` |
| cloudflared | `aperture_cf` + `aperture_internal` | `cap_drop: [ALL]`, `no-new-privileges`, healthcheck |
| TeslaMate `database`, `mosquitto` | their own `default` + `aperture_internal` | unchanged; Aperture uses a least-privilege DB role |

Aperture has no healthcheck: the distroless image has no shell or probe binary. `GET /api/v1/health` answers
through your access method and reports the egress state.

## Verify your lockdown

Aperture's image has no shell, so `docker compose exec aperture sh` doesn't work. Instead, start a throwaway curl
container on the same internal network: it gets exactly the network access Aperture has.

```sh
CURL="docker run --rm --network aperture_internal curlimages/curl:8.11.1 -sS -m 10"

# 1. aperture_internal is internal, and Aperture is on it and nothing else
docker network inspect -f '{{.Internal}}' aperture_internal             # expected: true
docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{end}}' \
  "$(docker compose ps -q aperture)"                                     # expected: aperture_internal

# 2. No direct internet: public DNS fails, and so does a raw IP
$CURL https://example.com              # expected: "Could not resolve host"
$CURL https://1.1.1.1                  # expected: timeout / "Network is unreachable"

# 3. The proxy refuses hosts that aren't allowlisted
$CURL -x http://aperture-egress:3128 https://example.com
#    expected: "CONNECT tunnel failed, response 403"

# 4. ...plain HTTP, other ports, and an SNI that differs from the CONNECT host
$CURL -x http://aperture-egress:3128 http://dcfctracker.com/          # expected: 405
$CURL -x http://aperture-egress:3128 https://dcfctracker.com:8443/    # expected: CONNECT ... 403
$CURL -x http://aperture-egress:3128 --connect-to example.com:443:dcfctracker.com:443 https://example.com/
#    expected: the TLS handshake fails (the proxy closes: sni_mismatch)

# 5. An allowlisted host works (use one that is in YOUR allowlist)
$CURL -x http://aperture-egress:3128 -o /dev/null -w '%{http_code}\n' https://dcfctracker.com/
#    expected: an HTTP status from that host (e.g. 200 or 30x)

# 6. The proxy logs decisions, never payloads
docker compose logs aperture-egress | tail
#    ts=... event=tunnel decision=deny reason=not_allowlisted peer=172.31.251.x:5xxxx method=CONNECT host=example.com ms=0
#    ts=... event=tunnel decision=allow reason=closed peer=... method=CONNECT host=dcfctracker.com ip=... bytes_up=... bytes_down=... ms=...

# 7. Identity headers are refused from anyone but the access connector (Tailscale / Pangolin)
$CURL -o /dev/null -w '%{http_code}\n' -H 'Tailscale-User-Login: you@example.com' http://aperture-app:8080/api/v1/auth/me
#    expected: 401

# 8. Tailscale overlay only: the sidecar resolves the proxy target to Aperture, not to itself
docker compose exec aperture-ts nslookup aperture-app          # expected: 172.31.251.x (not the sidecar's own .10)
docker compose exec aperture-ts wget -qO- http://aperture-app:8080/api/v1/health   # expected: an OK health body
```

Also check that nothing on the host itself answers on the internal network: Docker still gives the bridge an
address on the host (`172.31.251.1` here). Host services that listen on all interfaces may answer there, e.g.
`$CURL http://172.31.251.1:<port>/`. Bind host services to specific interfaces or add a host firewall rule if so.

## Residual risks

See [docs/THREAT_MODEL.md](../../docs/THREAT_MODEL.md) for the full list. In short:

- Anything on `aperture_internal` can talk to anything else on it (Docker has no per-container ACLs inside a
  network). Aperture reaches the database with its least-privilege role.
- The access connector and the proxy sit on both sides of the boundary; keep their images pinned and updated.
- An allowlisted host is reachable with any path and payload: the proxy limits *where*, not *what*.
- The proxy sees the hostnames (SNI) and traffic volumes, but not the content.
- TLS Encrypted Client Hello (ECH) puts a different public name in the outer SNI; such connections are refused.
