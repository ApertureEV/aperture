# Network policy (egress)

Aperture talks to TeslaMate's database and MQTT broker on your Docker network. Outbound HTTP is limited to two
kinds of destination, and the limit is enforced in code by `backend/src/egress.rs`:

- **Internet:** only the APIs of features you turned on: DCFC Tracker, the AI provider you selected for the
  assistant (Ion), the opt-in public data sources (EIA fuel prices, ECB exchange rates, NHTSA), and Cloudflare's key
  endpoint in `cloudflare_access` mode.
- **Your Docker network:** notifications (ntfy or a webhook) and TeslaMateApi. These never reach the internet.

## What is allowed

| Purpose | Kind | May reach | Active when |
|---|---|---|---|
| DCFC Tracker | external | `https://dcfctracker.com` (port 443) | a DCFC API key is configured |
| NHTSA vPIC (VIN decode) | external | `https://vpic.nhtsa.dot.gov` | enabled in Settings (sends the VIN) |
| NHTSA recalls | external | `https://api.nhtsa.gov` | enabled in Settings (sends make/model/year only) |
| EIA fuel prices | external | `https://api.eia.gov` | "Fetch average fuel prices from EIA" on, with an EIA key (sends the key and region; at most daily) |
| ECB exchange rates | external | `https://www.ecb.europa.eu` | "Fetch exchange rates from the ECB" on and the app currency is not USD (sends nothing about you; at most daily) |
| AI provider: Anthropic | external | `https://api.anthropic.com` (port 443) | selected in settings |
| AI provider: OpenAI | external | `https://api.openai.com` (port 443) | selected in settings |
| AI provider: Google Gemini | external | `https://generativelanguage.googleapis.com` (port 443) | selected in settings |
| AI provider: Local (Ollama / OpenAI-compatible) | internal | private addresses on the Docker network (or tailnet with the flag) | selected in settings |
| Cloudflare Access keys | external | `https://<team>.cloudflareaccess.com` (port 443) | `APERTURE_AUTH=cloudflare_access` |
| Notifications (ntfy / webhook) | internal | private addresses on the Docker network | a notification URL is saved |
| TeslaMateApi | internal | private addresses on the Docker network | a TeslaMateApi URL is saved |
| MyTeslaMate (TeslaMate API mirror) | external | `https://<instance>.api.myteslamate.com` (port 443), only the one selected host (`APERTURE_TMAPI_URL`, or the URL saved in Settings → MyTeslaMate); the in-app Test may reach the validated host under test | `APERTURE_SOURCE=teslamateapi` with a MyTeslaMate URL, or a MyTeslaMate config saved in the app (sends the Basic/Bearer credential; reads your TeslaMate data) |
| TeslaMateApi mirror: self-hosted | internal | private addresses on the Docker network | `APERTURE_SOURCE=teslamateapi` with a private URL, or one saved in the app |

- Only the AI provider selected in settings is active. A client for any other provider can't be built, and an existing
  one stops sending when the selection changes. External providers have no configurable base URL.
- **External** clients reach only their exact host name over HTTPS on port 443, with rustls and the bundled Mozilla
  roots. That host must also resolve to a public IP address, so a DNS answer pointing at your LAN is refused.
- **Internal** clients reach only private addresses: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` and IPv6
  ULA `fd00::/8`. Docker service names such as `ntfy` or `teslamateapi` resolve to these, so `http://ntfy:80/topic`
  works. Public addresses are refused.
- **Always refused**, for every client:
  - loopback (`127.0.0.0/8`, `::1`)
  - link-local (`169.254.0.0/16`, `fe80::/10`)
  - cloud metadata (`169.254.169.254`, `fd00:ec2::254`, and Alibaba Cloud's metadata address)
  - multicast and broadcast
  - `0.0.0.0` and `::`
  - other reserved ranges

  IPv4-mapped IPv6 addresses are judged by their IPv4 address. For example, `::ffff:10.0.0.1` counts as private.

## How it is enforced

- **One way to build a client.** `egress::external(Purpose)`, `egress::cloudflare_jwks(team)` and
  `egress::internal(Purpose)` are the only constructors. `backend/clippy.toml` forbids `reqwest::Client::new`,
  `reqwest::Client::builder`, `reqwest::ClientBuilder::new` and `reqwest::get` everywhere else, and the crate turns
  that lint into an error.
- **Checked when connecting, not just on the URL.** Every client has its own DNS resolver. It looks up the name,
  drops every address the policy forbids, and fails if none are left. A name that resolves to an allowed address at
  save time and to `169.254.169.254` later still can't be reached.
- **URL check before sending.** Each request URL is checked for scheme, port, an exact host match (external clients)
  and IP literals, which never pass through the resolver.
- **No redirects.** A `302` is returned to the caller, never followed.
- **No proxy from the environment.** `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` are ignored (see
  `APERTURE_EGRESS_PROXY` below).
- **Timeouts and size limits.** Connections time out after 5 s, and every purpose has read and total timeouts.
  Response bodies are read through a size cap (4 MiB for JSON by default, 256 KiB for Cloudflare keys).
- **Checked when you save.** A notification, webhook or TeslaMateApi URL must parse, use `http` or `https`, and
  resolve to an allowed private address. Otherwise the save fails with `400 egress_blocked`:
  *"Notifications can only be sent to services on your private Docker network (e.g. http://ntfy:80/topic)"*.
- **Visible.** At startup Aperture logs, for example,
  `egress: external=[dcfctracker.com,api.openai.com] internal=[] ai=api.openai.com tailnet=off`.
  `GET /api/v1/health` reports the same information as `egress`.

## Integrity and fingerprint

- `security/egress.lock` pins the sha256 of `backend/src/egress.rs` and the external allowlist. The pre-commit hook
  and the CI job `egress-integrity` run `scripts/check-egress-lock.sh`, and fail if either changed without a lock
  update. `.github/CODEOWNERS` makes the owner the required reviewer for `egress.rs`, `security/`, the hooks and
  the workflows.
- `backend/build.rs` embeds a fingerprint: sha256 over the source hash and the allowlist. At startup the binary logs
  `egress policy fingerprint: <hex>`, derives the value again from its compiled-in allowlist, and refuses to start if
  the two differ. `GET /api/v1/health` returns it as `egress.fingerprint`.
- **Check your build:** compare `egress.fingerprint` (or the startup log line) with the value published in the
  release notes, which is the `fingerprint` line of `security/egress.lock` for that release. A different value means
  the binary was built from a modified network policy.

Tests reach their mock servers over loopback with a debug-build-only switch (`egress::testing::allow_loopback`).
That switch is not compiled into release builds, so the release image can never reach loopback.

## Options

| Variable | Default | Effect |
|---|---|---|
| `APERTURE_EGRESS_ALLOW_TAILNET` | `0` | `1` also lets internal clients reach Tailscale/CGNAT addresses (`100.64.0.0/10`), e.g. an ntfy server on another tailnet machine. External clients are unaffected. |
| `APERTURE_EGRESS_PROXY` | unset | An `http://` or `https://` forward proxy. External clients use only this proxy, and internal clients never use a proxy. The host allowlist, HTTPS and port checks still apply, and the proxy itself may be private or public (never loopback or metadata). |

An invalid value stops Aperture at startup.

## Lock it down at the Docker level (the default deployment)

The code-level guard runs inside Aperture, so it only holds while the Aperture binary is the one you built. The
default deployment, [`deploy/compose/`](../deploy/compose/README.md), enforces the policy at the network level as
well, so it holds even against a modified or compromised container:

- Aperture, TeslaMate's database and MQTT broker (and optionally ntfy and teslamateapi) share `aperture_internal`, an
  `internal: true` Docker network with **no route to the internet**. Aperture is on no other network.
- The only way out is [`aperture-egress`](../egress-proxy/), a small Rust CONNECT proxy on both `aperture_internal` and
  `aperture_egress`. It opens TLS tunnels only to `host:443` for hosts in its read-only allowlist file, checks that
  the TLS SNI equals that host, and refuses DNS answers that point at private, loopback, link-local or metadata
  addresses. It never terminates TLS, so it never sees API keys or payloads. Aperture uses it through
  `APERTURE_EGRESS_PROXY=http://aperture-egress:3128`.
- The access connector (tailscale, newt or cloudflared, one compose overlay each) has its own network plus
  `aperture_internal`.
- Trim the proxy allowlist to the features you use: [deploy/compose/README.md → Trim the allowlist](../deploy/compose/README.md#trim-the-allowlist).
  Check the result with [Verify your lockdown](../deploy/compose/README.md#verify-your-lockdown).

[`deploy/basic/`](../deploy/basic/README.md) skips the proxy and relies on the code-level guard alone (less
isolated). Why each layer exists, and what it doesn't cover: [THREAT_MODEL.md](THREAT_MODEL.md).

The proxy's source and example allowlist are covered by `security/egress.lock` (`proxy-file` lines), and its
example allowlist must stay a subset of the allowlist in `egress.rs`; `scripts/check-egress-lock.sh` checks both.

## Ultra Secure Mode
`APERTURE_ULTRA_SECURE=on` puts Aperture in **Ultra Secure Mode** for the life of the process:
- **No internet access.** Every external purpose is blocked (DCFC Tracker, AI providers, NHTSA, EIA, ECB). The one exception is Cloudflare Access signing keys in `cloudflare_access` mode, because without them nobody could sign in.
- **No vehicle controls.** Car control is disabled before any TeslaMateApi variable is read, whatever `APERTURE_CAR_CONTROL` says and whichever image you run.
- **It can't be turned off from Settings.** `/api/v1/health` reports `egress.internet_access=false` and `egress.ultra_secure_locked=true`, and the startup log says so.

Internal services (TeslaMate DB/MQTT, ntfy, a local AI model) keep working.

`APERTURE_INTERNET_ACCESS=off` blocks only the internet half (every external purpose, same Cloudflare exception) and
leaves car control to `APERTURE_CAR_CONTROL`. It is locked for the life of the process too.

These switches come from the environment (#54). **Settings → Privacy & Security** shows View-only mode, Ultra Secure
Mode, Internet Access and Vehicle Controls as read-only status with the variable that sets each one. A stricter state
that an earlier version saved in `aperture.settings` (`security`) still applies on top of the environment, so an
upgrade never loosens anything. `APERTURE_ALLOW_UI_SECRETS=true` brings back the in-app switches (and in-app API keys):
turning Ultra Secure on is instant, turning it off needs a confirmation. See docs/API.md "Ultra Secure Mode".
