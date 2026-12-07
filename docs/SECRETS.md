# Secrets and encryption at rest

Aperture holds API keys (AI providers, DCFC Tracker, EIA), notification targets, Tesla Fleet tokens (including
single-use, rotating refresh tokens) and the TeslaMate DB/MQTT passwords. This page covers where they live, how they
are protected, and what to do as an operator. API details: [`docs/API.md`](API.md) → "Secrets & encryption".

## The short version

```sh
cd aperture/deploy/compose                       # or deploy/basic
mkdir -p secrets
docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key && chmod 600 secrets/master.key
sudo chown 65532:65532 secrets/master.key        # the container user must be able to read it
docker compose ... up -d                         # compose mounts it as the aperture_master_key Docker secret
```

The compose files expect this file (compose refuses to start without it); to run without encryption at rest,
remove the `secrets:` entries from your compose file. Back up `secrets/master.key` **somewhere other than** your
`state/` backups. Settings → Privacy & Security shows "Encryption: On (age)".

## API keys come from the environment

API keys (Ion's AI providers, DCFC Tracker, EIA, the notification URL and token, Tesla connection tokens) and the
Privacy & Security switches are set on the server, not in the app. Settings shows only a status, never a value
(not even the last 4 characters) and never an input:

- *Configured via environment* / *Configured by file (_FILE)*: set by `VAR` / `VAR_FILE`;
- *Saved in an earlier version*: saved in Settings before this change; still used, read-only (see below);
- *Not configured*: the row names the variable to set.

Why: no API can write a key or loosen a switch, so a stolen browser session, an XSS or a CSRF bug can't point Ion at
someone else's account, burn your DCFC quota or turn Ultra Secure Mode off, and keys are never typed into a browser.
Every deployment target we document (Docker compose `.env`, Docker secrets, Railway/Render/Unraid/Portainer variable
editors) can set env vars; change one and restart (or redeploy) Aperture.

**Opt-in:** `APERTURE_ALLOW_UI_SECRETS=true` brings back saving and removing keys in Settings (into `secrets.age`, see
below) and the Privacy & Security switches. Use it only if you really can't set env vars; the startup log warns while
it is on. Even then the app never shows a key again.

**Upgrading with keys saved in Settings:** they keep working. Startup logs the variable names (never values) once;
move each key into the environment or a `_FILE` secret when convenient (you can copy it from your provider's
dashboard again). A Privacy & Security switch that an earlier version saved stricter than your environment (for
example Ultra Secure Mode on) stays in force; to undo it, start once with `APERTURE_ALLOW_UI_SECRETS=true`, turn it off,
then remove the variable again.

Not affected: the client id of a Tesla developer app, the local AI server URL, and every non-secret setting (on/off,
mode, caps, events) stay editable in Settings. Aperture itself still writes the **rotated Tesla refresh token** to
`secrets.age` (it is single use).

## Where secrets come from

For every secret Aperture checks, in order:

1. the plain environment variable, e.g. `APERTURE_ANTHROPIC_API_KEY` (shown as *Configured via environment*);
2. `<VAR>_FILE`, e.g. `APERTURE_ANTHROPIC_API_KEY_FILE=/run/secrets/anthropic`: the file's content with trailing
   newlines trimmed, the same convention as the official Postgres image (shown as *Configured by file (_FILE)*);
3. `$APERTURE_STATE_DIR/secrets.age`: the rotated Tesla refresh token, and keys saved in Settings by an earlier
   version or with `APERTURE_ALLOW_UI_SECRETS=true`.

**Prefer `_FILE` with Docker secrets** over plain env values: env values show up in `docker inspect` and in the
environment of every process in the container. A `_FILE` that is set but unreadable or empty stops Aperture at
startup with an error that names the variable (never the content).

Variables with a `_FILE` variant: `APERTURE_SESSION_SECRET`, `APERTURE_PASSWORD_HASH`, `APERTURE_PROXY_SECRET`,
`DATABASE_URL`, `DATABASE_PASS`, `APERTURE_DB_URL`, `APERTURE_DB_PASS`, `MQTT_PASSWORD`, `TESLAMATEAPI_TOKEN`, `APERTURE_ANTHROPIC_API_KEY`,
`APERTURE_OPENAI_API_KEY`, `APERTURE_GEMINI_API_KEY`, `APERTURE_LOCAL_AI_API_KEY`, `APERTURE_DCFC_API_KEY`,
`APERTURE_EIA_API_KEY`, `APERTURE_NOTIFY_URL`, `APERTURE_NOTIFY_TOKEN`, `APERTURE_MYTESLAMATE_TOKEN`,
`APERTURE_TESLEMETRY_TOKEN`, `APERTURE_TESLA_REFRESH_TOKEN`, `APERTURE_TMAPI_TOKEN` (the MyTeslaMate / TeslaMateApi password,
also saved from the first-run setup).

Example (compose):

```yaml
services:
  aperture:
    environment:
      DATABASE_PASS_FILE: /run/secrets/aperture_db_pass
    secrets: [aperture_master_key, aperture_db_pass]
secrets:
  aperture_db_pass:
    file: ./secrets/db_pass       # chmod 600, chown 65532:65532
```

## The master key

- An [age](https://age-encryption.org) X25519 identity (`AGE-SECRET-KEY-1...`), created by `aperture keygen`.
- Read from `APERTURE_MASTER_KEY_FILE`, default `/run/secrets/aperture_master_key` (the compose files mount
  `./secrets/master.key` there). It is **never** taken from an env var value, never stored in the state directory
  (Aperture refuses to start if the path is inside it), the database or the logs. Only the public recipient
  (`age1...`) is logged at startup.
- The repository's `.gitignore` covers `secrets/`, `*.key`, `secrets.env` and `secrets.age`.

### What it protects

| Data | Without a master key | With a master key |
|---|---|---|
| Keys saved in Settings (opt-in) | Not possible: saving returns 409 `encryption_key_missing` (never written in plaintext) | `state/secrets.age`, age-encrypted, mode 0600, atomic writes (temp file, fsync, rename) |
| Keys from env / `_FILE` | Work | Work (they win over `secrets.age`) |
| Rotated Tesla refresh token | Kept in memory only: re-enter a token after a restart | Saved in `secrets.age` on every rotation |
| Ion conversations (titles and messages) | Not stored: kept in memory (last 20), gone on restart | Stored in the DB, encrypted per value |
| Raw Tesla charging-history JSON | Not stored (`{}`) | Stored in the DB, encrypted |

DB fields use XChaCha20-Poly1305 (RustCrypto `chacha20poly1305`) with a key derived from the master identity by
HKDF-SHA256, a random 24-byte nonce per value and a versioned envelope (`v1:` + base64). The column name is bound as
associated data, so a value can't be moved to another column. Rows written before the key existed are encrypted at
the next start.

### Upgrading from a plaintext `secrets.env`

Older versions stored Settings keys in plaintext `state/secrets.env`. With a master key present, the next start
merges it into `secrets.age`, decrypts the result to verify it, then overwrites the plaintext file with zeros, fsyncs
and deletes it. Until a key is configured the plaintext file is **ignored** (not read) and Settings says so.

Overwriting a file doesn't guarantee the old blocks are gone on copy-on-write filesystems, SSD wear levelling or
backups. If a key sat in a plaintext `secrets.env`, **rotate it** at the provider.

### Back it up separately

`secrets.age` (in `state/`) is useless without `master.key`, and `master.key` alone holds nothing. Keep them in
**different** backups (for example the key in your password manager, the state folder in your normal backups), so a
single leaked backup doesn't expose your keys.

### If you lose the master key

There is no recovery. Move `state/secrets.age` away, create a new key with `aperture keygen`, restart, and provide the keys by env / `_FILE`
(or re-enter them in Settings with the opt-in). Ion history and stored raw Tesla JSON encrypted with the
old key can't be read: they show as "(encrypted with a different master key)" until you delete them. If a **wrong**
key is mounted while `secrets.age` exists, Aperture refuses to start rather than overwrite it.

### Rotating the master key

Stop Aperture first (the running process keeps using the old key), then:

```sh
docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key.new && chmod 600 secrets/master.key.new
sudo chown 65532:65532 secrets/master.key.new
docker compose -f compose.yml -f compose.tailscale.yml run --rm \
  -v "$PWD/secrets/master.key.new:/new-master.key:ro" \
  aperture rekey --new-key-file /new-master.key
mv secrets/master.key.new secrets/master.key
docker compose -f compose.yml -f compose.tailscale.yml up -d
```

`rekey` re-encrypts the encrypted DB fields and `secrets.age` to the new key. Values already under the new key are
skipped, so an interrupted run can simply be repeated. The DB fields are in Aperture's own database (`APERTURE_DB_*`;
docs/API.md "Aperture's database"). An old `aperture` schema still left in TeslaMate's database is not re-encrypted:
remove it first with `aperture drop-legacy-schema --yes`.

## In memory

- Secrets are held as `secrecy` types (`SecretString` / `SecretBox`): zeroized when dropped, redacted in `Debug`,
  and exposed only at the exact point of use (building a request header, signing a cookie). Intermediate buffers
  (decrypted `secrets.age`, `_FILE` reads) are `zeroize::Zeroizing`.
- Authentication headers are marked sensitive (`HeaderValue::set_sensitive`), so they are never logged or
  HPACK-indexed.
- Linux: at startup the process sets `PR_SET_DUMPABLE=0` (no core dumps, no `ptrace` or `/proc/<pid>/mem` reads by
  other processes of the same user) and `RLIMIT_CORE=0`.
- Not done: `mlock`ing the decrypted secrets. They are a few short heap strings that can't be pinned reliably without
  a custom allocator, containers usually have a tiny `RLIMIT_MEMLOCK`, and the deployments run without swap. Zeroize
  on drop is used instead.
- Driver limits: sqlx keeps its own copy of the DB password (`PgConnectOptions`), and rumqttc takes the MQTT password
  as a plain `String` at connect time.
- The EIA API requires its key in the URL query string; it is sent only over TLS through the egress guard and is
  scrubbed from errors.

## What the API returns

Never a secret, nor part of one. Each key is reported as `{configured, source: "env" | "file" | "settings"}` (`last4`
is always null). `GET /api/v1/settings` reports `ui_secrets` (the opt-in).
`GET /api/v1/security` includes `encryption: {at_rest, master_key: "present" | "missing", scheme: "age",
plaintext_pending, ion_history, tesla_raw_json}`.
