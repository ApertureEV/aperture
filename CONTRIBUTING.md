# Contributing

Thanks for helping. Aperture is a small project; the rules below keep it safe and easy to review.

## Ground rules
- **Public repo, no secrets.** Never commit tokens, keys, real hostnames, IPs, VINs or real coordinates, in code,
  tests, fixtures, screenshots or PR text. Use the fake demo data (car "Demo", VIN `5YJ3E1EA0XF000000`, Austin, TX).
  Enable the pre-commit scan once: `git config core.hooksPath .githooks`.
- **`docs/API.md` is the contract** between `backend/` (Rust) and `web/` (React). Change it first.
- **UI follows [docs/MOBILE.md](docs/MOBILE.md):** one layout for phone and desktop, same features; check 390 px and 1440 px.
- **Security issues:** report privately, see [SECURITY.md](SECURITY.md). Don't open a public issue.

## Workflow
1. Open an issue for anything non-trivial, or just send a small PR.
2. Branch from `main`; never push to it. `main` is protected: changes land by pull request with passing CI.
3. Every PR is reviewed (an automated first pass plus the maintainer) and must pass all required checks.
4. Squash-merge; keep history linear.

## Tests (required for new behavior)
New features and bug fixes come with tests, and CI must pass:
- Backend: `cd backend && scripts/test-db.sh up` (throwaway Postgres), then `cargo clippy --all-targets -- -D warnings`
  and `cargo test`. Parsers of untrusted input should also get a fuzz target in `backend/fuzz/`.
- Web: `cd web && pnpm lint && pnpm test`. UI work can run on demo data with `pnpm dev:mock`.

### TeslaMate schema compatibility
`backend/tests/fixtures/schema.sql` is a hand-written copy of the part of TeslaMate's schema Aperture uses
(same column types, indexes and constraints as TeslaMate's migrations); `seed.sql` and `seed_insights.sql` are
fake data on top. The **teslamate-compat** workflow (`.github/workflows/teslamate-compat.yml`) checks it against
the real thing: nightly, on demand, and on PRs touching `backend/src`, `backend/tests` or `backend/scripts`. For
TeslaMate `latest` and the pinned release it lets the official image migrate an empty Postgres, uploads the
`pg_dump -s` as an artifact, fails if the fixture's tables/columns/enums differ from the real ones, loads the
fixture data on top and runs `cargo test`, and runs `aperture schema-check`.

When TeslaMate changes a table Aperture uses, update `schema.sql` (and the seeds) to match. Locally (no Docker
needed for the fixture checks):
- `scripts/test-db.sh up` loads the fixture schema and data; the seeds must load under its constraints.
- `scripts/schema-diff.sh REAL_URL FIXTURE_URL` compares the fixture with any migrated TeslaMate database. It
  only reads `information_schema`/`pg_catalog`; `FIXTURE_URL` can be the `teslamate` database from `up`.
- `scripts/test-db.sh seed-only postgres://…/teslamate` loads only the fixture data into an existing, already
  migrated throwaway database (with Docker: `docker run --rm --network host -e DATABASE_USER=… -e DATABASE_PASS=…
  -e DATABASE_HOST=127.0.0.1 -e DATABASE_NAME=teslamate -e DISABLE_MQTT=true teslamate/teslamate:<tag> true`
  migrates one). Never point it at a real TeslaMate database.

Changes to the network policy, `.github/workflows/`, `deny.toml` or `security/` get extra scrutiny (see
[CODEOWNERS](.github/CODEOWNERS)).

## License
Contributions are under the project's [MIT license](LICENSE).
