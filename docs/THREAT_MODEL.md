# Threat model

What Aperture protects, where the trust boundaries are, how each attack is handled, and what is **not** covered.
It describes the default deployment in [`deploy/compose/`](../deploy/compose/README.md). The basic install
([`deploy/basic/`](../deploy/basic/README.md)) drops the network layer and is weaker where noted.

## The design in one paragraph

The **Aperture container holds the API keys and is offline**: it sits only on `aperture_internal`, an
`internal: true` Docker network with no gateway, no NAT and no external DNS. Its only way out is the separate
**`aperture-egress`** proxy, which accepts `CONNECT <host>:443` for hosts in a read-only allowlist and passes the
**end-to-end-encrypted TLS tunnel** through after checking that the TLS SNI equals that host. TLS runs between
Aperture and the real API; the proxy never terminates it, so it never sees keys or payloads, and compromising it
can't leak secrets. Inbound, the access connector (Tailscale, Pangolin's newt or cloudflared) reaches only the web
UI on the internal network, and every request needs a signed-in identity.

```
  browser ──▶ access edge (tailnet / Pangolin SSO / Cloudflare Access)
                   │  ① identity                                   ┌──────── internet ────────┐
                   ▼                                               │  allowlisted APIs only   │
   ┌──── connector (tailscale | newt | cloudflared) ────┐          └────────────▲─────────────┘
   │          own network + aperture_internal           │                       │ ③ TLS, end to end
   └──────────────────────┬─────────────────────────────┘          aperture-egress (CONNECT, SNI,
                          │ HTTP :8080                              allowlist :ro, no private IPs)
   ═══════════════════════╪════ aperture_internal (internal: true) ════════╪═══════════════════
                          ▼                                                │
                     aperture  ── keys in /data/state/secrets.age (0600) ──┘
                          │ ② least-privilege DB role, MQTT
                          ▼
                 TeslaMate database, mosquitto        [ntfy] [teslamateapi] [local LLM]
```

## Assets

| Asset | Where it lives | Why it matters |
|---|---|---|
| TeslaMate data: locations, drives, charging, home/work places | TeslaMate's Postgres; read by Aperture with the `aperture` role | Reveals where you live, work and go |
| API keys and tokens: DCFC Tracker, AI provider, EIA, Tesla Fleet tokens | `./state/secrets.age` (age-encrypted, 0600), `_FILE` Docker secrets or env vars, **only** in the Aperture container | Cost (paid APIs), and Fleet tokens can reach your Tesla account |
| Car control | Only in the `aperture-car-control` image, off until `APERTURE_CAR_CONTROL=on`; commands go to TeslaMateApi | Unlocking, opening the charge port, climate, charging |
| Access secrets: `TS_AUTHKEY`, `NEWT_SECRET`, `TUNNEL_TOKEN`, `APERTURE_PROXY_SECRET` | `.env`, the connector containers | Let someone impersonate your access path |
| TeslaMate's Tesla tokens | TeslaMate's `tokens` table | Aperture's DB role has **no** access to it (`REVOKE ALL`) |

## Trust boundaries

1. **Browser ↔ access edge ↔ Aperture.** The edge authenticates you (tailnet identity, Pangolin SSO, Cloudflare
   Access). Aperture trusts an identity only from that path: from the connector's fixed IP (`APERTURE_TRUSTED_PROXIES`)
   in Tailscale mode, from newt's IP **and** a shared secret in Pangolin mode, and from a JWT it verifies itself
   (RS256, `aud`, `iss`, `exp`) in Cloudflare mode. `APERTURE_ALLOWED_USERS` is a second allowlist on top.
2. **Aperture ↔ TeslaMate DB / MQTT.** Plain TCP on `aperture_internal`. Aperture uses a least-privilege role
   ([`deploy/sql/aperture-role.sql`](../deploy/sql/aperture-role.sql)): read everything except `tokens`, write only
   geofences, charge cost and geofence assignments (its own data lives in its own database, `aperture-db`; older
   installs kept an `aperture` schema in TeslaMate's database, see docs/API.md "Aperture's database").
3. **Aperture ↔ egress proxy ↔ internet.** Aperture's in-code guard (`backend/src/egress.rs`) decides which feature
   may call which host, and only when you enabled it. The proxy enforces its own read-only allowlist, port 443 and
   SNI = host, independently of Aperture. TLS is validated by Aperture (rustls, bundled Mozilla roots), end to end.

## Attacker scenarios

### 1. The egress proxy is compromised

*Attacker controls `aperture-egress` (a bug in the proxy, or a malicious image).*

- **Can't read keys or data.** The proxy only relays bytes of a TLS session between Aperture and the API. It holds
  no keys and no CA trusted by Aperture, so it can't decrypt or alter the traffic without Aperture's TLS check
  failing.
- **Can't reach into Aperture's secrets.** Keys live only in Aperture's state volume; the proxy has no mount of it.
- **Can** see metadata: which hostnames (SNI) Aperture contacts, when, and how many bytes. It could drop or delay
  traffic (denial of service), or connect to the internet on its own, but it has nothing of yours to send.
- **Mitigations:** read-only rootfs, `cap_drop: [ALL]`, non-root, `mem_limit`/`pids_limit`, distroless; its source
  and example allowlist are pinned in `security/egress.lock`; the image is signed.

### 2. A third-party API is spoofed or compromised

*An attacker answers as `dcfctracker.com`, an AI provider, NHTSA, EIA, ECB or a Fleet provider, or that service
itself turns hostile.*

- **Spoofing fails at TLS.** Aperture validates the certificate chain and host name itself (rustls, bundled Mozilla
  roots, no system store). DNS tricks are covered twice: the proxy and Aperture each refuse answers pointing at
  private, loopback, link-local or metadata addresses. Redirects are never followed.
- **A hostile real API** can only return data. Responses are parsed into strict typed structs (serde), with size
  caps (4 MiB JSON by default) and timeouts; anything that doesn't fit is an error, not a partial import.
- **Writes need your approval.** Data from outside never changes your records on its own: DCFC prices are suggested
  for you to confirm (unless you turned on auto-apply), and the AI assistant can only *propose* changes, which run
  when you press Apply. Car commands always need a confirmation in the UI.
- **Residual:** an AI provider sees what you send it (that's the feature); choose a local model to avoid that.

### 3. A malicious UI request

*A request reaches Aperture's API: from a malicious page in your browser (CSRF), from another container on the
internal network, or from a signed-in user who shouldn't change things.*

- **Authentication on every API request**, with identity only from the trusted connector (boundary 1). Identity
  headers from any other peer get 401; `X-Forwarded-For` is never used for this decision.
- **CSRF:** every mutating request needs `X-Aperture: 1`, which a cross-site form or image can't send; cookies are
  `SameSite=Strict`, `HttpOnly`, `Secure`. The CSP is `'self'` only with `frame-ancestors 'none'`.
- **Strict validation:** request bodies are typed structs, most with unknown fields rejected; saved URLs pass the egress guard
  (`400 egress_blocked`).
- **In progress, PR `security/api-contract`:** an OpenAPI contract generated with utoipa and `garde` validation on
  every input, rate limits, a **View-only mode** (a user or the whole instance can read but not change anything),
  and an OWASP ZAP scan in CI.

### 4. A stolen session

*Someone copies your session cookie or SSO token.*

- In the SSO modes, sessions belong to the edge: revoke them there (Tailscale admin console, Pangolin dashboard,
  Cloudflare Access → revoke). Cloudflare tokens are verified on every request and expire.
- In `password` mode, the cookie is HMAC-signed, `HttpOnly`, `Secure`, `SameSite=Strict`, and expires after 30 days.
  **Residual:** there is no server-side session list; to cut every session, rotate `APERTURE_SESSION_SECRET` and
  restart.
- A stolen session can do whatever you can in the UI, but it **can't read keys**: the API never returns them.
  Car commands need confirmation and are logged in `aperture.command_log`; View-only mode (above) and Ultra Secure
  Mode (below) shrink what a session can do.

### 5. The Aperture container is compromised

*An attacker runs code inside the Aperture container (a bug in Aperture or a dependency, or a tampered image).*

- **No internet.** The network has no route out; the only exit is the proxy, which reaches only allowlisted API
  hosts on 443 with matching SNI. Exfiltration to an attacker's server fails. Docker (Engine 26 or later) also gives a
  container that is only on internal networks no external DNS, so DNS can't be used as a side channel.
- **Little to work with.** Read-only root filesystem, distroless image with **no shell** or package manager, all
  capabilities dropped, `no-new-privileges`, uid 65532. The only writable path is `/data/state`.
- **Database damage is bounded** by the least-privilege role: no access to TeslaMate's Tesla tokens, writes only to
  geofences, a few cost/assignment columns and Aperture's own schema.
- **Residual, by design:** the main container **holds the keys**, so code running in it can read them. It could
  misuse them against the allowlisted APIs themselves (for example spend your AI quota, or send data to an AI
  provider you allowlisted), because those tunnels are allowed. Trim the allowlist to what you use. With car control
  on, it could send commands TeslaMateApi permits; use TeslaMateApi's own command allowlist and keep car control off
  unless you need it.

### 6. A malicious pull request or supply-chain attack

*Someone sneaks a change into the code, a dependency, the build or the published image.*

- **Review gates:** `.github/CODEOWNERS` names the owner for the egress policy, `security/`, the proxy, the deploy
  files, hooks and workflows. `security/egress.lock` pins the hash of `egress.rs`, the allowlist and the proxy
  sources; the pre-commit hook and the `egress-integrity` CI job fail on an unreviewed change. The binary embeds a
  policy fingerprint, refuses to start on a mismatch and reports it in `/api/v1/health`, so you can compare it with
  the release notes.
- **CI** builds and tests every PR; gitleaks runs in pre-commit and CI.
- **Images** are built by GitHub Actions, multi-arch, and signed with cosign (keyless, GitHub OIDC). Verify them
  and pin by tag and digest ([deploy/compose/README.md → Images and pinning](../deploy/compose/README.md#images-and-pinning)).
- **In progress, PR `security/supply-chain`:** OpenSSF Scorecard, CodeQL, Dependabot, `cargo-deny` (licences,
  advisories, sources) and build provenance attestations for the images.
- **Residual:** the project has a **single maintainer account**, so "review from Code Owners" can't be enforced
  today: the owner can approve their own changes. CODEOWNERS and the lock make changes visible and deliberate, not
  independently reviewed. Signed images prove *where* an image was built, not that the code is good.

### 7. Ultra Secure Mode

`APERTURE_ULTRA_SECURE=on` is the answer for "I don't want this box to talk to anything" (`APERTURE_INTERNET_ACCESS=off`
for the internet half only). Since #54 the Privacy & Security switches and every API key come from the environment:
a stolen session or an XSS can't loosen them, swap a key or read part of one, because no API writes them
(`APERTURE_ALLOW_UI_SECRETS=true` opts back into editing them in Settings):

- every external purpose is blocked inside Aperture (DCFC, AI providers, NHTSA, EIA, ECB, Fleet); only Cloudflare
  Access signing keys stay allowed in `cloudflare_access` mode, or nobody could sign in;
- car control is disabled before any TeslaMateApi variable is read, whichever image runs;
- set by the env var it is locked for the life of the process: Settings can't loosen it, and `/api/v1/health`
  reports `egress.internet_access=false` and `egress.ultra_secure_locked=true`.

It is enforced in code, so it complements the network layer rather than replacing it: in the default deployment
a compromised container still meets the proxy; in the basic install it doesn't.

## Secrets

Details and operator steps: [`docs/SECRETS.md`](SECRETS.md).

- **At rest:** keys saved in Settings (earlier versions, or with `APERTURE_ALLOW_UI_SECRETS=true`) and the rotated
  Tesla refresh token live in `state/secrets.age`, age-encrypted to a master key that is mounted as a
  Docker secret (`secrets/master.key` → `/run/secrets/aperture_master_key`), never in the state volume, the DB or the
  logs. Ion conversations and raw Tesla charging JSON are encrypted per value in the DB (XChaCha20-Poly1305, key
  derived from the master key). Without a master key nothing secret is written: Settings refuses to save keys, Ion
  history stays in memory and raw JSON is skipped.
- **In transit to Aperture:** prefer `<VAR>_FILE` Docker secrets over env values (env values are visible in
  `docker inspect`).
- **In memory:** `secrecy`/`zeroize` types, sensitive auth headers, and on Linux a non-dumpable process with core dumps
  off. This raises the bar for a same-host process or a crash dump; it doesn't stop code already running inside the
  container (scenario 5).
- **What it buys:** a stolen `state/` backup, DB dump or disk image doesn't reveal keys or conversations unless the
  master key leaks too, so back the two up separately. **What it doesn't:** a compromised Aperture process has the
  decrypted keys, by design.

## Residual risks (summary)

| Risk | Why it remains | What you can do |
|---|---|---|
| A compromised Aperture container can read the keys | It needs them to call the APIs; that is the design | Allowlist only what you use; prefer `_FILE` keys you can rotate; Ultra Secure Mode if you need none |
| A lost master key makes saved keys unreadable | No key escrow, by design | Back `secrets/master.key` up separately from `state/`; re-enter keys if it is lost |
| Allowlisted hosts can be reached with any path or payload | The proxy limits *where*, not *what*, and can't see inside TLS | Trim the allowlist; keep the AI provider to one |
| The proxy sees metadata (SNI hostnames, timing, sizes) | It must read SNI to enforce the allowlist | Accept, or use Ultra Secure Mode |
| Code-owner review isn't enforceable | Single owner account | Watch the release notes' policy fingerprint; verify signatures |
| Containers on `aperture_internal` can reach each other | Docker has no per-container ACLs inside a network | Keep only Aperture's dependencies there; least-privilege DB role |
| Host services listening on all interfaces answer on the bridge IP | Docker gives the bridge a host address | Bind host services narrowly or firewall them ([Verify your lockdown](../deploy/compose/README.md#verify-your-lockdown)) |
| Cloudflare sees your traffic in `cloudflare_access` mode | TLS ends at Cloudflare's edge | Use Tailscale or Pangolin if that matters |
| Password-mode sessions can't be revoked one by one | Stateless signed cookies | Rotate `APERTURE_SESSION_SECRET`; prefer an SSO mode |
| The basic install has no network enforcement | No proxy, normal internet route | Use the default deployment |

Found something this model misses? Please report it privately through GitHub's "Report a vulnerability" on the
repository rather than in a public issue.
