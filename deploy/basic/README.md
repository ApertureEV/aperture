# Basic install (less isolated)

> **Less isolated than the default.** Use [`../compose/`](../compose/README.md) unless you have a reason not to.

One Aperture container with a Tailscale sidecar, and **no egress proxy**. Aperture joins TeslaMate's own Docker
network, which has a normal internet route. What Aperture contacts is then limited only by its in-code egress
guard (`backend/src/egress.rs`, see [docs/NETWORK.md](../../docs/NETWORK.md)). That guard holds while the binary is
the one we ship. If the image or container were compromised, nothing at the network level would stop it from
sending your API keys or TeslaMate data anywhere.

| | Default (`../compose/`) | Basic (this folder) |
|---|---|---|
| Containers | aperture, aperture-egress, one connector | aperture, tailscale |
| Aperture's internet route | none (only through the allowlist proxy) | yes, via TeslaMate's network |
| Egress policy enforced by | the network **and** the code | the code only |
| Access methods | Tailscale, Pangolin, Cloudflare | Tailscale |
| Changes to TeslaMate's compose file | one override file | none |

The container is still hardened the same way (read-only, all capabilities dropped, no-new-privileges, uid 65532,
distroless), and it listens on `127.0.0.1` inside the sidecar's network namespace, so `tailscale serve` is the only
way in.

## Install

```sh
git clone https://github.com/ApertureEV/aperture.git && cd aperture/deploy/basic
cp .env.example .env && mkdir -p state tiles && sudo chown 65532:65532 state
# Master key for encryption at rest (docs/SECRETS.md); back it up separately from state/
mkdir -p secrets && docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key
chmod 600 secrets/master.key && sudo chown 65532:65532 secrets/master.key
# Aperture's own database password (aperture-db): readable by Postgres (999) and Aperture (65532) only
openssl rand -hex 32 > secrets/aperture_db_password
sudo chown 999:65532 secrets/aperture_db_password && chmod 440 secrets/aperture_db_password
$EDITOR .env          # APERTURE_VERSION, TESLAMATE_DB_PASS, TS_AUTHKEY, TESLAMATE_NETWORK (docker network ls)
# In your TeslaMate folder, once: create Aperture's least-privilege DB role
#   docker compose exec -T database psql -U teslamate teslamate -v pw="'<TESLAMATE_DB_PASS>'" < /path/to/aperture/deploy/sql/aperture-role.sql
docker compose up -d
```

Aperture keeps its own data in `aperture-db` (back up its volume as well as TeslaMate's database). Upgrading an
install that kept it in TeslaMate's database: create `secrets/aperture_db_password` as above and
`docker compose up -d`; the data is copied over once. See
[`../compose/README.md`](../compose/README.md#apertures-database) for checking it and removing the old schema.

Open `https://aperture.<your-tailnet>.ts.net`. To move to the default later, `docker compose down` here and follow
[`../compose/README.md`](../compose/README.md); the `state` and `secrets` folders can be moved across as is.
