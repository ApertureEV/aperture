# Reaching Aperture: Tailscale, Pangolin or Cloudflare

Aperture never publishes a host port. Pick **one** way in. In the default deployment
([`deploy/compose/`](../deploy/compose/README.md)) each way in is one compose overlay on top of `compose.yml`:
`docker compose -f compose.yml -f compose.<tailscale|pangolin|cloudflare>.yml up -d`. The connector reaches only
Aperture's web UI on the internal network; Aperture itself stays offline behind the egress proxy
([THREAT_MODEL.md](THREAT_MODEL.md)). In every option you sign in once (to your tailnet,
to Pangolin or to Cloudflare Access) and land straight on the dashboard, with no second Aperture login.

| | Tailscale | Pangolin | Cloudflare Tunnel + Access |
|---|---|---|---|
| Reachable from | your tailnet devices only | the public internet, behind Pangolin SSO | the public internet, behind Cloudflare Access SSO |
| Client app needed | Tailscale on each device | none (browser) | none (browser) |
| Who runs the edge | you (tailnet, `tailscale serve`) | you (a VPS running Pangolin + Gerbil + Traefik) | Cloudflare |
| TLS terminates at | your Tailscale sidecar | your Pangolin server | Cloudflare's edge (Cloudflare can see the traffic) |
| `APERTURE_AUTH` | `tailscale` | `pangolin` | `cloudflare_access` |
| How Aperture knows who you are | `Tailscale-User-Login` from `tailscale serve`, trusted only from the sidecar's IP | `Remote-Email` / `Remote-User`, trusted only from newt's IP **and** with a shared-secret header | signed RS256 JWT, verified on every request |
| Sign out | n/a (device-level) | Pangolin dashboard (optional `APERTURE_LOGOUT_URL`) | `/cdn-cgi/access/logout` |
| Outbound calls for sign-in | none | none | Cloudflare's JWKS (`https://<team>/cdn-cgi/access/certs`) only |

All three honour `APERTURE_ALLOWED_USERS` as a second allowlist on top of the proxy's own policy.

For everything Aperture itself may contact (DCFC Tracker, the AI provider, ntfy, TeslaMateApi), see
[NETWORK.md](NETWORK.md).

---

## Tailscale

The default and most private option. Overlay: [`deploy/compose/compose.tailscale.yml`](../deploy/compose/compose.tailscale.yml).

0. Enable **HTTPS Certificates** for your tailnet (admin console, DNS page). `tailscale serve` needs them to issue the `*.ts.net` certificate.
1. Create a Tailscale auth key and set `TS_AUTHKEY` in `deploy/compose/.env`.
2. `docker compose -f compose.yml -f compose.tailscale.yml up -d` (full steps: [`deploy/compose/README.md`](../deploy/compose/README.md#install)).
3. Open `https://aperture.<your-tailnet>.ts.net`.

The sidecar (`hostname: aperture`) has the fixed address `172.31.251.10` on `aperture_internal` and runs
`tailscale serve` → `http://aperture-app:8080` ([`serve.json`](../deploy/compose/serve.json)). Aperture runs with
`APERTURE_TRUSTED_PROXIES=172.31.251.10/32`: it accepts `Tailscale-User-Login` only when the TCP peer is the
sidecar, and answers 401 to the same header from any other container. In the less isolated
[`deploy/basic/`](../deploy/basic/README.md) layout, Aperture instead binds `127.0.0.1` inside the sidecar's network
namespace, so only `tailscale serve` can reach it.

---

## Pangolin

[Pangolin](https://github.com/fosrl/pangolin) is a self-hosted tunnelled reverse proxy with SSO. The `newt`
connector runs next to Aperture, dials out to your Pangolin server over WireGuard, and forwards each request to
`http://aperture-app:8080`. After Pangolin SSO, Pangolin's Badger middleware adds `Remote-User`, `Remote-Email`,
`Remote-Name` and `Remote-Role` headers, and strips any copies the client sent.

Overlay: [`deploy/compose/compose.pangolin.yml`](../deploy/compose/compose.pangolin.yml).

1. **Site.** In the Pangolin dashboard go to *Sites → Add site → Newt*, and copy the endpoint, ID and secret into
   `deploy/compose/.env` (start from `.env.example`).
2. **Shared secret.** Run `openssl rand -hex 32` and put the result in `.env` as `APERTURE_PROXY_SECRET`.
3. **Start.** In `deploy/compose/`, run `docker compose -f compose.yml -f compose.pangolin.yml up -d`. Newt gets
   the fixed address `172.31.251.11` on `aperture_internal`, and Aperture trusts identity headers only from it.
4. **Resource.** Go to *Resources → Add resource*:
   - HTTPS resource on e.g. `aperture.example.com`, using the newt site.
   - Target: method `http`, host `aperture`, port `8080`.
   - **Authentication → Use Platform SSO: on.** Allow only the users or roles who may see the car.
   - **Forward identity headers: on** (the default since Pangolin 1.25).
   - **Proxy → Custom Headers:** add `X-Aperture-Proxy-Secret: <the value from step 2>`, then click *Save Proxy Settings*.
   - Don't use share links, PIN or password auth for this resource. They don't carry a user identity, so Aperture would return 401.
5. Open `https://aperture.example.com`, sign in at Pangolin, and you land on the dashboard.

Aperture settings (`APERTURE_AUTH=pangolin`):

| Variable | Meaning |
|---|---|
| `APERTURE_TRUSTED_PROXIES` | CIDRs allowed to send identity headers; matched against the **TCP peer** (newt). Example: `172.31.251.11/32` |
| `APERTURE_PROXY_SECRET` | ≥ 32 chars; must equal the custom header Pangolin adds. Compared in constant time |
| `APERTURE_PROXY_SECRET_HEADER` | default `X-Aperture-Proxy-Secret` |
| `APERTURE_PROXY_USER_HEADER` | override the identity header(s); default `Remote-Email,Remote-User` (the first non-empty one wins) |
| `APERTURE_LOGOUT_URL` | optional; where "Sign out" sends the browser, e.g. your Pangolin dashboard URL |

At least one of `APERTURE_TRUSTED_PROXIES` or `APERTURE_PROXY_SECRET` is required, or Aperture refuses to start.
Setting both is recommended. **Sign out:** Pangolin's resource session cookie is HttpOnly and scoped to the resource
domain, and Pangolin has no public logout URL that an app can redirect to. Signing out of the Pangolin dashboard
also ends its resource sessions. Set `APERTURE_LOGOUT_URL` to the dashboard URL so the UI's "Sign out" takes you there.

Other SSO proxies (oauth2-proxy, Authelia, authentik and so on) can use `APERTURE_AUTH=proxy_header` with
`APERTURE_PROXY_USER_HEADER` set to their identity header. The same trusted-peer and secret rules apply.

---

## Cloudflare Tunnel + Access

`cloudflared` runs next to Aperture and connects out to Cloudflare. Cloudflare Access puts SSO in front of the
hostname and adds a signed JWT (`Cf-Access-Jwt-Assertion` header and `CF_Authorization` cookie) to every request.
Aperture verifies that JWT itself on every API request.

Overlay: [`deploy/compose/compose.cloudflare.yml`](../deploy/compose/compose.cloudflare.yml). Aperture fetches the
signing keys through `aperture-egress`, so put your exact team domain (`your-team.cloudflareaccess.com`) in the proxy
allowlist.

1. **Tunnel.** In Zero Trust, go to *Networks → Tunnels → Create a tunnel → Cloudflared* and copy the token into
   `deploy/compose/.env` as `TUNNEL_TOKEN`.
2. **Public hostname.** Add a public hostname to the tunnel: `aperture.example.com` → service `http://aperture-app:8080`.
3. **Access application.** Go to *Access → Applications → Add an application → Self-hosted* and set the domain to
   `aperture.example.com`. Add an **Allow** policy that includes only you (e.g. *Emails* → `you@example.com`).
4. **AUD tag and team domain.** Open the application. Under *Additional settings*, copy the **Application Audience
   (AUD) Tag** into `APERTURE_CF_AUD`. Set `APERTURE_CF_TEAM_DOMAIN=your-team.cloudflareaccess.com`.
5. Optionally, for defence in depth, turn on *Protect with Access* in the tunnel hostname's settings with the same AUD
   tag, so `cloudflared` also rejects requests without a valid token.
6. In `deploy/compose/`, run `docker compose -f compose.yml -f compose.cloudflare.yml up -d`, open `https://aperture.example.com` and sign in at Access.

What Aperture checks for every request (`APERTURE_AUTH=cloudflare_access`):
- The token comes from the `Cf-Access-Jwt-Assertion` header, falling back to the `CF_Authorization` cookie.
- The signature is RS256, checked against the team's JWKS at `https://<team>/cdn-cgi/access/certs`.
- `aud` contains `APERTURE_CF_AUD`, and `iss` equals `https://<team>`.
- `exp` and `nbf` are checked with 30 s of leeway, and `type` is `app`.
- `email` must be present. Service tokens have no email and are rejected.
- `Cf-Access-Authenticated-User-Email` is **never** trusted on its own.

How the signing keys are handled:
- Keys are cached and refreshed hourly.
- A token with an unknown `kid` (after a key rotation) triggers an immediate refetch, at most once every 30 s.
- If a fetch fails, the cached keys stay in use. Cloudflare rotates keys every 6 weeks and keeps the old key valid for 7 days.
- The fetch goes through the egress guard: only `https://<team>.cloudflareaccess.com` on port 443, no redirects, and a
  256 KiB size cap. The team domain must end in `.cloudflareaccess.com`. It uses rustls with the bundled Mozilla roots,
  so no system CA store is needed. See [NETWORK.md](NETWORK.md).

**Sign out:** the UI sends you to `/cdn-cgi/access/logout`. This ends your Access session for **every** application
in your Cloudflare team, not just Aperture.

### Cloudflare caching and streaming notes
- **Live updates (SSE)** are sent as `text/event-stream` with `Cache-Control: no-cache`, `X-Accel-Buffering: no` and
  no compression. Cloudflare Tunnel doesn't buffer `text/event-stream`. Cloudflare closes responses that stay idle
  for about 100–125 s (HTTP 524). Aperture sends a keep-alive comment every 15 s, so the stream stays open.
- **API and `index.html`** are `no-store`, so Cloudflare never caches them and a new deploy shows up on reload.
  Hashed `/assets/*` are `immutable` for a year and are safe to cache at the edge.
- **PMTiles basemap.** `/tiles/*.pmtiles` is served with HTTP Range (`206 Partial Content`), uncompressed, and with
  `Cache-Control: private, max-age=3600, no-transform`. Cloudflare caches by file extension, and `.pmtiles` isn't on
  its default list, so Range requests pass straight through to Aperture.
  **Don't add a "Cache Everything" rule for `/tiles/*`.** On a cacheable miss, Cloudflare may drop the `Range` header
  and fetch the whole file, which can be hundreds of MB. Files over 512 MB (Free/Pro/Business) can't be cached at all.
  Access is enforced before the cache, but `private` also keeps any shared cache from storing tiles.

---

## Security notes

- **Identity headers are only as good as the network path.** In `pangolin` and `proxy_header` modes, Aperture accepts
  `Remote-*` headers only when the TCP peer is in `APERTURE_TRUSTED_PROXIES` and/or the request carries the shared
  secret. It uses the socket peer address; `X-Forwarded-For` is never used for this decision. It is only read for
  log lines, and only when the peer is already trusted.
- **Use both protections.** The trusted-proxy check stops other containers from spoofing headers. The secret covers
  Docker IP reuse and misconfigured networks. In the default deployment newt and Aperture share only `aperture_internal`.
- **Cloudflare mode verifies cryptographically,** so anything else that can reach port 8080 (e.g. other containers on
  the TeslaMate network) still needs a valid Access token for your AUD. Never trust a tunnel alone: Cloudflare's own
  docs say a tunnel doesn't validate tokens by itself.
- **Defence in depth:** keep `APERTURE_ALLOWED_USERS` set to your own email(s), so a too-broad proxy policy still can't
  reach your car's data.
- The `none` mode stays loopback-only and `tailscale` stays loopback-only unless `APERTURE_TRUSTED_PROXIES` names the tailscale sidecar (the header is then accepted only from that peer; see `deploy/compose/`) or `APERTURE_ALLOW_NON_LOOPBACK` is set.
  The SSO modes bind `0.0.0.0` inside the container on purpose and rely on the checks above instead.
- Mutating requests still require `X-Aperture: 1` (CSRF), and the CSP stays `'self'`. SSO adds no third-party origins
  to the browser.
- Secrets (`TUNNEL_TOKEN`, `NEWT_SECRET`, `APERTURE_PROXY_SECRET`, DB password) belong in an untracked `.env` only.
  `Debug` output and logs redact them.

## Sources
- Pangolin forwarded headers: https://docs.pangolin.net/manage/access-control/forwarded-headers
- Pangolin custom headers / targets: https://docs.pangolin.net/manage/resources/public/targets
- Badger (header injection and stripping): https://github.com/fosrl/badger
- newt (TCP proxy to targets): https://github.com/fosrl/newt
- Cloudflare: validating Access JWTs: https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/validating-json/
- Cloudflare: application token claims: https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/application-token/
- Cloudflare: session management and logout: https://developers.cloudflare.com/cloudflare-one/access-controls/access-settings/session-management/
- Cloudflare Tunnel origin parameters (`access`): https://developers.cloudflare.com/tunnel/reference/origin-parameters/
- Cloudflare Tunnel troubleshooting (SSE not buffered): https://developers.cloudflare.com/tunnel/troubleshooting/
- Cloudflare connection limits (proxy read timeout): https://developers.cloudflare.com/fundamentals/reference/connection-limits/
- Cloudflare default cache behaviour: https://developers.cloudflare.com/cache/concepts/default-cache-behavior/
- Cloudflare Range requests: https://developers.cloudflare.com/cache/reference/range-requests/
