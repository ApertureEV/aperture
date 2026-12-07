# Aperture API v1 — contract

The human overview of the API between `backend/` and `web/`. Change it here first, then in code.

**Machine contract: [`docs/openapi.json`](openapi.json)** (OpenAPI 3.1). It is generated from the backend's route
annotations (`utoipa`; every route is registered through `utoipa_axum::routes!`, so router and spec cannot drift) and
checked in CI: `cargo test --test contract` fails while it is stale (regenerate with
`APERTURE_UPDATE_OPENAPI=1 cargo test --test contract openapi_spec_is_current`). The web types in
`web/src/api/schema.d.ts` are generated from it with `openapi-typescript` (`pnpm gen:api`; CI runs `pnpm check:api`).
Debug builds also serve it at `GET /api/v1/openapi.json`; release builds do not, and there is no Swagger UI.

## Conventions
- Base path `/api/v1`. JSON, `snake_case` keys. Timestamps are ISO-8601 UTC strings (`"2026-11-30T14:00:00Z"`).
- **All units are metric** (km, km/h, °C, kWh, kW, Wh/km, bar). The client converts for display.
- Money is a plain number in the configured currency (`AppSettings.currency`). Unknown cost → `null`.
- Errors: HTTP 4xx/5xx with body `{ "error": { "code": string, "message": string, "auth_mode"?: AuthMode } }`
  (`auth_mode` is present on every 401). Messages never contain internals (SQL, parser positions, echoed values).
- **Strict input.** Every body and query is checked against the contract before a handler runs: unknown fields are
  rejected (`deny_unknown_fields`), every field has bounds (`garde`: ranges, lengths, enums, ISO timestamps, lat/lon,
  money ≥ 0, ids ≥ 1), path ids are positive integers (or `[A-Za-z0-9_-]{1,64}` keys). Any failure, and any semantic
  validation error, is 400 `invalid_request` (formerly `bad_request`).
- Bodies are JSON only: a mutating request with a body needs `Content-Type: application/json` (else 415
  `unsupported_media_type`); bodies over 64 KiB → 413 `payload_too_large`. Bodiless POSTs (sync, accept, …) need no body.
- Rate limits (per client: the socket peer, or the first untrusted `X-Forwarded-For` hop behind a trusted proxy):
  every `/api` and `/mcp` request `APERTURE_RATE_LIMIT_PER_MIN` (default 600) with bursts of
  `APERTURE_RATE_LIMIT_BURST` (120); login, Ion chat and car commands also `APERTURE_RATE_LIMIT_STRICT_PER_MIN` (10)
  with bursts of `APERTURE_RATE_LIMIT_STRICT_BURST` (10). Over the limit → 429 `rate_limited` with `Retry-After`.
  `APERTURE_RATE_LIMIT=off` turns both off.
- Pagination: `?limit=` (default 50, max 500) and `?cursor=` (opaque). Response `{ items, next_cursor: string|null }`.
- Date filters: `?from=` / `?to=` (ISO-8601, both optional, inclusive/exclusive).
- Mutating requests (`POST/PUT/PATCH/DELETE`) must send header `X-Aperture: 1` (CSRF guard); otherwise 403.
- Auth failure → 401 `{error:{code:"unauthorized", message, auth_mode}}`. See "Auth & SSO proxies" below for
  how the UI must react to each `auth_mode`.

## Types (TypeScript notation)

```ts
type ISO = string;

interface Health {
  status: "ok" | "degraded"; db: boolean; mqtt: boolean; teslamate_schema_version: string | null; version: string;
  teslamate_schema: SchemaStatus /* details (authenticated): Settings.teslamate_schema */;
  source: DataSource /* where TeslaMate data comes from; see "Data source: MyTeslaMate (TeslaMateApi mirror)" */;
  egress: EgressStatus;
  car_control: CarControlStatus; car_control_reason: CarControlReason | null /* null when enabled */;
}
// docs/NETWORK.md. external: public hosts Aperture may contact right now (e.g. "dcfctracker.com");
// internal_allowed: internal clients are limited to private Docker-network addresses (always true);
// internal: active internal purposes: "notifications" (a notification URL is configured), "teslamate_api" (car control
//   compiled in and on), "ai_local" (Ion enabled with the local provider); tailnet: APERTURE_EGRESS_ALLOW_TAILNET.
// ai_provider: the AI provider selected in settings; ai_host: its host ("local" for the internal provider).
// fingerprint: sha256 build fingerprint of the egress policy; compare with the release notes.
// internet_access: false while Ultra Secure Mode (or the Internet Access switch) has external purposes off;
// ultra_secure_locked: APERTURE_ULTRA_SECURE=on forces the mode for the life of the process.
// The selected Tesla Fleet provider's hosts (TeslaFleetSettings) appear in `external` while internet access is on.
interface EgressStatus {
  external: string[]; internal_allowed: boolean; internal: string[]; tailnet: boolean;
  ai_provider: "anthropic" | "openai" | "gemini" | "local" | null; ai_host: string | null;
  internet_access: boolean; ultra_secure_locked: boolean; fingerprint: string;
}

type AuthMode = "tailscale" | "password" | "none" | "cloudflare_access" | "pangolin" | "proxy_header";
interface Me {
  user: string | null;          // email (cloudflare_access), Remote-Email or Remote-User (pangolin), "admin" (password)
  auth_mode: AuthMode;
  logout_url: string | null;    // navigate here to end the SSO session; "/cdn-cgi/access/logout" for cloudflare_access,
                                // APERTURE_LOGOUT_URL if configured, else null
}

interface Settings {
  teslamate: { unit_of_length: "km" | "mi"; unit_of_temperature: "C" | "F"; preferred_range: "ideal" | "rated"; language: string };
  app: AppSettings;
  car_control: CarControlStatus; car_control_reason: CarControlReason | null;
  car_commands: CarCommandName[] /* allowlisted commands; [] when disabled */;
  view_only: boolean /* View-only mode is on (Settings or APERTURE_VIEW_ONLY): the UI shows no edit controls */;
  teslamate_schema: SchemaReport;
  ui_secrets: boolean /* APERTURE_ALLOW_UI_SECRETS=true: API keys and the Privacy & Security switches can be changed in
                         Settings. false (default): they come only from the environment; the UI shows status only */;
}
type DataSource = "teslamate" /* TeslaMate's Postgres + MQTT (default) */ | "teslamateapi" /* mirror of a TeslaMateApi, e.g. MyTeslaMate */;
// GET /api/v1/mirror (authenticated). Present in both modes; in "teslamate" mode only `source` is meaningful.
interface MirrorStatus {
  source: DataSource;
  host: string | null            /* TeslaMateApi host, e.g. "demo.api.myteslamate.com"; never the token */;
  auth: "basic" | "bearer" | null;
  token_last4: null /* always null (#54); kept for compatibility */;
  reachable: boolean | null      /* result of the last request; null before the first */;
  blocked_reason: string | null  /* e.g. Ultra Secure Mode blocks an external host */;
  syncing: boolean;
  last_sync_at: string | null; last_success_at: string | null; last_error: string | null;
  live_polled_at: string | null  /* last successful /status poll */;
  counts: { cars: number; drives: number; drives_with_path: number; charges: number; charges_with_curve: number; updates: number };
  backfill_complete: boolean     /* every finished drive/charge has its detail */;
  config_source: "env" | "file" | "settings" | null /* where the mirror config came from: APERTURE_TMAPI_* env (token
                                    from env / _FILE), or saved in the UI (aperture.settings + secrets.age); null = none */;
  provider: MirrorProvider | null /* "myteslamate" for a *.api.myteslamate.com host, else "teslamateapi"; null = none */;
  user: string | null            /* Basic-auth user name (not a secret); null for bearer */;
  geofences: GeofenceSync | null /* how geofences relate to the user's TeslaMate; null in "teslamate" mode (Aperture
                                    edits TeslaMate's own table there). See "Data source: MyTeslaMate" → Geofences */;
}
// "aperture_only": the TeslaMateApi has no geofence endpoints (every released TeslaMateApi, MyTeslaMate): geofences
//                  live in Aperture only;
// "synced": the TeslaMateApi serves /api/v1/geofences and accepts writes: TeslaMate's geofences are mirrored and every
//           edit goes to TeslaMate first;
// "synced_read_only": geofences are mirrored, but the TeslaMateApi refuses writes (ENABLE_GEOFENCE_WRITES is off):
//                     TeslaMate's geofences are view-only, Aperture-only ones stay editable.
type GeofenceSync = "aperture_only" | "synced" | "synced_read_only";
type MirrorProvider = "myteslamate" /* MyTeslaMate's hosted "TeslaMate API" add-on */ | "teslamateapi" /* self-hosted TeslaMateApi */;
// GET /api/v1/setup (authenticated): what the first-run onboarding needs.
//   "teslamate": TeslaMate's database (DATABASE_*) is configured (self-hosted TeslaMate; not switchable from the UI);
//   "myteslamate" / "teslamateapi": the mirror is configured (env or UI), by MirrorProvider;
//   "unconfigured": neither: the UI shows the onboarding instead of empty screens.
type SetupState = "unconfigured" | "teslamate" | "myteslamate" | "teslamateapi";
interface SetupStatus {
  state: SetupState;
  can_configure_mirror: boolean /* PUT /mirror/config can work: no DATABASE_*, Aperture's own database (APERTURE_DB_*)
                                   is configured, and the mirror is not set via APERTURE_TMAPI_* env */;
  encryption: boolean /* master key loaded: the password/token can be saved (else 409 encryption_key_missing) */;
  view_only: boolean /* View-only mode: nothing can be saved */;
}
// POST /api/v1/mirror/test and PUT /api/v1/mirror/config body.
interface MirrorConfigInput {
  url: string /* ≤ 255; https://<instance>.api.myteslamate.com, or http(s):// on the private network; no path/query/credentials */;
  auth: "basic" | "bearer";
  user?: string | null /* ≤ 128, no ":"; basic: default = the instance name of a *.api.myteslamate.com host */;
  token: string /* 8..512, no spaces: the password (basic) or API token (bearer); write-only, never returned */;
  reset?: boolean /* PUT only: switching to another instance clears the mirrored TeslaMate tables first */;
}
interface MirrorTestResult {
  ok: boolean;
  provider: MirrorProvider;
  cars: { id: number; name: string | null }[] /* from /api/v1/cars; [] when !ok */;
  units: { length: "km" | "mi"; temperature: "C" | "F" } | null /* TeslaMate's display units (/globalsettings) */;
  error: string | null /* safe, user-facing; never contains the token or the URL path */;
  error_code: "blocked" | "unauthorized" | "addon_off" | "unreachable" | "upstream" | null;
}
// TeslaMate schema check (see "TeslaMate schema check" below). "degraded" is not used: any problem is "mismatch".
type SchemaStatus = "ok" | "mismatch" | "unchecked" /* no database yet */;
type SchemaFeature = "core" | "dashboard" | "drives" | "charges" | "costs" | "geofences" | "map" | "insights";
interface SchemaReport {
  status: SchemaStatus; checked_at: string | null /* RFC 3339 */; teslamate_schema_version: string | null;
  problems: { kind: "table" | "column" | "enum_value" | "extension" | "privilege";
              object: string /* "positions.elevation", "billing_type.per_minute", "earthdistance", "UPDATE drives" */;
              features: SchemaFeature[] }[];
  affected: SchemaFeature[] /* sorted union of problems[].features */;
}
interface AppSettings { currency: string /* ISO 4217, default "USD" */; heatmap_default_resolution: number /* 6..11, default 9 */; theme: "system" | "dark" | "light" /* default "light" */ }

interface Car {
  id: number; name: string | null; model: string | null; trim_badging: string | null;
  vin: string | null /* MASKED: "***********" + the last 6 characters; the full VIN is never returned */;
  efficiency: number | null /* kWh per rated km: cars.efficiency, else the median of this car's charges (kWh added / rated km gained), else the spec's rated Wh/km ÷ 1000 */;
  exterior_color: string | null; wheel_type: string | null;
  free_supercharging: boolean;
  battery_capacity_kwh: number | null; // estimate: from recent charges, (energy_added / ΔSoC%) × 100, median of last 20 with ΔSoC ≥ 20; else null
  source: ProviderId /* which data provider (logger) records this car */;
  nickname: string | null /* Aperture-owned (aperture.vehicle_profiles in Aperture's database), e.g. "Steve's"; never written to TeslaMate */;
  note: string | null     /* Aperture-owned free text, e.g. "Lease ends 2027-06" */;
  label: string           /* what the UI shows: nickname ?? name ?? "Car {id}" */;
}
// `source`: Vehicle Connectivity's `ProviderId` (below), one enum for both. Cars from /cars are "teslamate" today;
// other providers' vehicles join when they are listed here. Aperture-owned per-vehicle data (profiles, driver
// assignments) is keyed by (source, car id).
// PUT /cars/:id/profile body. Trimmed; empty string → null. nickname ≤ 40 chars, note ≤ 500 chars, no control chars
// (newlines allowed in note), no "<" or ">" in either (400 invalid_request, like geofence names).
interface VehicleProfileInput { nickname: string | null; note: string | null }

// ---- Garage: combined statistics over several cars ("All vehicles"). `car_ids` query: comma-separated
// positive ids, optional (default: every car), ≤ 100, duplicates ignored; an id that is not a car → 404.
interface GarageCarSummary { car_id: number; odometer_km: number | null; lifetime: CarSummary["lifetime"]; last_30d: CarSummary["last_30d"] }
interface GarageSummary {
  car_ids: number[] /* the cars included, in Car[] order */;
  lifetime: CarSummary["lifetime"] /* sums over the cars; efficiency is distance-weighted; cost null only when every car's is null */;
  last_30d: CarSummary["last_30d"];
  cars: GarageCarSummary[] /* one per included car, same order as car_ids */;
}
interface GarageDriveStats extends DriveStats {
  car_ids: number[];
  by_car: { car_id: number; drives: number; distance_km: number; duration_min: number; energy_kwh: number; efficiency_wh_km: number | null }[];
}
interface GarageChargeStats extends ChargeStats {
  car_ids: number[];
  by_car: { car_id: number; sessions: number; energy_added_kwh: number; cost: number | null; avg_cost_per_kwh: number | null }[];
}

// Departure planner ("Time to go"), stored in aperture.settings under key `departure:{car_id}`
interface DeparturePlan {
  car_id: number; enabled: boolean;
  time: string /* "HH:MM" local to `timezone` */; days: number[] /* 0=Sun..6=Sat; empty = next occurrence only */;
  timezone: string /* IANA, sent by the browser */; target_soc: number | null /* null = use charge_limit_soc */;
  precondition: boolean /* "Precondition before departure"; default false; only acted on when car control is enabled */;
  charge_ready: boolean /* "Start charging so it's ready" (off-peak charging, done by departure); default false */;
}
// precondition/charge_ready are optional in the PUT body (default false). Saving the plan never sends a command:
// the UI then asks for confirmation and sends `set_scheduled_departure` through the command endpoint.
// Readiness is computed client-side from LiveState + Car.battery_capacity_kwh:
// kwh_needed = max(0, target - battery_level)/100 × capacity; eta = now + kwh_needed / charger_power (or time_to_full_charge when target == limit)

// ---- Smart charge scheduling ("Time to go" → Departure → Smart charging). Prices per kWh in AppSettings.currency.
// Stored in aperture.settings under key `smart_charge:{car_id}`.
interface SmartChargeSettings {
  car_id: number;
  enabled: boolean            /* "Smart charging" toggle; default false */;
  default_power_kw: number    /* 1..250, default 7.4: used when there is no live power and no past session at the geofence */;
  automation: boolean         /* "Automatically start/stop charging for this plan"; can only be true with car control enabled */;
  paused: boolean             /* "Pause automation" kill switch; default false */;
  automation_enabled_by: string | null; automation_enabled_at: ISO | null; // who confirmed automation, when
}
// PUT body (all optional): { enabled, default_power_kw, automation, paused, confirm: true }
//   automation: true needs `confirm: true` (400 confirmation_required), car control enabled (409 car_control_disabled) and
//   charge_start + charge_stop + set_charge_limit allowlisted (409 commands_not_allowed). automation: false is always accepted.
type RateKind = "free" | "cheap" | "regular"; // free: price 0; regular: the highest price in the horizon; cheap: anything between
interface RateSpan { start: ISO; end: ISO; price_per_kwh: number; kind: RateKind }
interface ChargeWindow extends RateSpan { energy_kwh: number /* into the battery */; cost: number; soc_from: number; soc_to: number }
interface SmartChargePlan {
  computed_at: ISO; departure: ISO; timezone: string /* the departure plan's IANA zone, for labels */;
  geofence: { id: number; name: string } /* the schedule in use: the geofence the car is in */;
  current_soc: number; target_soc: number /* DeparturePlan.target_soc ?? charge_limit_soc ?? 80 */;
  capacity_kwh: number; capacity_source: "profile" | "estimate";
  power_kw: number; power_source: "live" | "last_session" | "default";
  energy_needed_kwh: number /* into the battery */; charge_hours: number /* incl. taper */;
  windows: ChargeWindow[]     /* chronological, adjacent pieces merged; empty when already at target */;
  rates: RateSpan[]           /* the schedule from now to departure (timeline background) */;
  cost: number                /* the session as it will be billed (price_session): energy × rate + per-minute time + session fee */;
  session_fee: number | null  /* the schedule's per-session fee, included in cost and charge_now_cost */;
  charge_now_cost: number     /* charging continuously from now, same energy */; savings: number /* max(0, charge_now_cost − cost) */;
  start_at: ISO | null        /* first window start */; ready_at: ISO | null /* target reached; null when it won't be */;
  meets_target: boolean; soc_at_departure: number;
  earliest_ready_at: ISO      /* if charging started now and never paused */;
  advice: string              /* "Start charging at 21:00 Friday" (departure time zone) */;
}
type SmartChargeStatus =
  | "off"                       /* smart charging is off */
  | "planner_off"               /* the departure planner is off */
  | "not_at_scheduled_geofence" /* the car is not inside a geofence with a rate schedule: no plan */
  | "no_data"                   /* SoC, position or battery capacity unknown */
  | "ready"                     /* already at or above the target */
  | "planned";
type AutomationState = "inactive" | "paused" | "waiting" | "charging" | "done" | "blocked" | "backoff" | "failed";
interface SmartChargeAutomation {
  available: boolean /* car control compiled in AND enabled AND the 3 commands allowlisted; false → the UI shows nothing */;
  active: boolean    /* available && settings.automation && !settings.paused */;
  state: AutomationState; message: string | null /* e.g. "Not plugged in", "Retrying at 21:04" */;
  last_command: { command: "charge_start" | "charge_stop" | "set_charge_limit" | "wake_up"; at: ISO; ok: boolean; detail: string | null } | null;
  failures: number /* consecutive */; retry_at: ISO | null;
}
interface SmartCharge {
  car_id: number; settings: SmartChargeSettings;
  status: SmartChargeStatus; reason: string | null /* human sentence for every status except "planned" */;
  plan: SmartChargePlan | null /* null unless status is "planned" or "ready" */;
  automation: SmartChargeAutomation;
}

// Live state — every field nullable; populated from MQTT topics teslamate/cars/{id}/{field}
interface LiveState {
  car_id: number; updated_at: ISO | null;
  display_name: string | null;
  state: "online" | "asleep" | "offline" | "driving" | "charging" | "updating" | "suspended" | string | null;
  since: ISO | null; healthy: boolean | null; version: string | null;
  update_available: boolean | null; update_version: string | null;
  latitude: number | null; longitude: number | null; heading: number | null; elevation: number | null;
  geofence: string | null; shift_state: string | null; speed: number | null; power: number | null;
  odometer: number | null;
  battery_level: number | null; usable_battery_level: number | null;
  est_battery_range_km: number | null; rated_battery_range_km: number | null; ideal_battery_range_km: number | null;
  plugged_in: boolean | null; charge_port_door_open: boolean | null;
  charge_energy_added: number | null; charge_limit_soc: number | null;
  charger_power: number | null; charger_voltage: number | null; charger_actual_current: number | null; charger_phases: number | null;
  charge_current_request: number | null; charge_current_request_max: number | null;
  time_to_full_charge: number | null /* hours */; scheduled_charging_start_time: ISO | null;
  locked: boolean | null; sentry_mode: boolean | null; windows_open: boolean | null; doors_open: boolean | null;
  trunk_open: boolean | null; frunk_open: boolean | null; is_user_present: boolean | null;
  is_climate_on: boolean | null; is_preconditioning: boolean | null; inside_temp: number | null; outside_temp: number | null;
  tpms_pressure_fl: number | null; tpms_pressure_fr: number | null; tpms_pressure_rl: number | null; tpms_pressure_rr: number | null;
  active_route_destination: string | null; active_route_minutes_to_arrival: number | null;
  active_route_miles_to_arrival: number | null /* TeslaMate publishes miles; backend ALSO sets km below */;
  active_route_km_to_arrival: number | null;
  active_route_energy_at_arrival: number | null /* % SoC */; active_route_traffic_minutes_delay: number | null;
  center_display_state: number | null /* TeslaMate `center_display_state` topic; 7 = Sentry Mode alert shown */;
}

interface CarSummary {
  car_id: number; odometer_km: number | null;
  lifetime: { distance_km: number; drives: number; energy_used_kwh: number; charges: number; energy_added_kwh: number; cost: number | null; efficiency_wh_km: number | null };
  last_30d: { distance_km: number; drives: number; energy_added_kwh: number; cost: number | null; efficiency_wh_km: number | null };
  last_drive: DriveSummary | null; last_charge: ChargeSummary | null;
}

interface Place { address: string | null; geofence_id: number | null; geofence_name: string | null; latitude: number | null; longitude: number | null }

interface DriveSummary {
  id: number; car_id: number; start_date: ISO; end_date: ISO | null; duration_min: number | null;
  start: Place; end: Place;
  distance_km: number | null; speed_max: number | null; power_max: number | null; power_min: number | null;
  start_battery_level: number | null; end_battery_level: number | null;
  start_range_km: number | null; end_range_km: number | null /* preferred_range */;
  energy_kwh: number | null /* (start_range - end_range) × Car.efficiency (with its fallbacks) */;
  efficiency_wh_km: number | null; outside_temp_avg: number | null; inside_temp_avg: number | null;
  ascent: number | null; descent: number | null;
}
// Path sample: [lat, lon, unix_ms, speed_kmh|null, power_kw|null, elevation_m|null, battery_level|null]
type PathPoint = [number, number, number, number | null, number | null, number | null, number | null];
interface DriveDetail extends DriveSummary { path: PathPoint[] /* downsampled to ≤ 2000 pts */ }

interface ChargeSummary {
  id: number; car_id: number; start_date: ISO; end_date: ISO | null; duration_min: number | null;
  place: Place; kind: "ac" | "dc" | null; fast_charger_brand: string | null;
  energy_added_kwh: number | null; energy_used_kwh: number | null; charger_efficiency: number | null /* added/used 0..1 */;
  start_battery_level: number | null; end_battery_level: number | null;
  start_range_km: number | null; end_range_km: number | null;
  power_max_kw: number | null; outside_temp_avg: number | null;
  cost: number | null; cost_per_kwh: number | null;
  cost_source: CostSource | null /* null when cost is null */;
  price_suggestion: PriceSuggestionBrief | null /* DCFC Tracker suggestion, any status */;
  tesla_bill: TeslaBillBrief | null /* the Tesla-billed session matched to this charge (Tesla Fleet connection), any status */;
  network: NetworkRef | null /* charging network, see "Charging networks"; null only when kind is null and nothing identifies it */;
}
// "teslamate": stored by TeslaMate (incl. free Supercharging) or imported; "geofence": the session's geofence has a tariff;
// "manual": edited via PATCH /charges/:id; "dcfc": applied from a DCFC Tracker suggestion (accepted or auto);
// "schedule": priced by Aperture from the geofence's time-of-use schedule (RateSchedule);
// "tesla": the amount Tesla billed for this Supercharger session (charging history via the Tesla Fleet connection).
// manual/dcfc/schedule/tesla only while the stored cost still equals the value written.
type CostSource = "teslamate" | "geofence" | "manual" | "dcfc" | "schedule" | "tesla";
// Charge sample: [unix_ms, battery_level, charger_power_kw, charger_voltage, charger_actual_current, outside_temp]
type ChargePoint = [number, number | null, number | null, number | null, number | null, number | null];
interface ChargeDetail extends ChargeSummary {
  samples: ChargePoint[];
  cost_breakdown: CostBreakdown | null /* only when the session's geofence has an enabled schedule; computed live */;
}

type Bucket = "day" | "week" | "month" | "year";

interface DriveStats {
  totals: { drives: number; distance_km: number; duration_min: number; energy_kwh: number; efficiency_wh_km: number | null; speed_max: number | null; avg_speed_kmh: number | null };
  buckets: { start: ISO; drives: number; distance_km: number; duration_min: number; energy_kwh: number; efficiency_wh_km: number | null }[];
  efficiency_by_temp: { temp_c: number /* bucket floor, 5°C steps */; efficiency_wh_km: number; distance_km: number }[];
  efficiency_by_speed: { speed_kmh: number /* 10 km/h steps, by drive avg speed */; efficiency_wh_km: number; distance_km: number }[];
}

interface ChargeStats {
  totals: { sessions: number; energy_added_kwh: number; energy_used_kwh: number; cost: number | null; avg_cost_per_kwh: number | null; charger_efficiency: number | null; duration_min: number; ac_kwh: number; dc_kwh: number; free_kwh: number };
  buckets: { start: ISO; sessions: number; energy_added_kwh: number; cost: number | null; ac_kwh: number; dc_kwh: number }[];
  by_location: { geofence_id: number | null; name: string /* geofence name or address */; sessions: number; energy_added_kwh: number; cost: number | null; cost_per_kwh: number | null }[]; // top 15 by energy
  soc_start_histogram: { soc: number /* 10% steps */; count: number }[];
  soc_end_histogram: { soc: number; count: number }[];
}

// ---- Charging networks: every session grouped by the network it charged on (Tesla Supercharger, EVgo, …).
// Classification of one session, first match wins (backend/src/networks):
//   1. tesla_bill present                                                  → "tesla"           source "tesla_bill"
//   2. kind "dc" and (fast_charger_brand = "Tesla" (any case) or fast_charger_type starts with "Tesla") → "tesla"  "teslamate"
//   3. price_suggestion present (any status) with a network                → known key, else slug  "dcfc"
//   4. a known network's pattern in the geofence name, else the DCFC station name, else (DC only) TeslaMate's
//      fast_charger_brand (never the street address;
//      "tesla"/"supercharger" count only for DC sessions)                  → known key       "name"
//   5. kind "dc" → "other_dc"; kind "ac" and the geofence name contains the word "home" → "home"; other AC → "other_ac"  "kind"
// Known keys and names (patterns are case-insensitive substrings of the same words; "bp pulse"/"bppulse", "flying j"/"pilot"):
//   tesla "Tesla Supercharger" · evgo "EVgo" · electrify_america "Electrify America" · rivian "Rivian Adventure Network" ·
//   chargepoint "ChargePoint" · blink "Blink" · ionna "IONNA" · mercedes "Mercedes-Benz HPC" · bp_pulse "bp pulse" ·
//   shell_recharge "Shell Recharge" · evcs "EVCS" · francis "Francis Energy" · walmart "Walmart" · pilot_flying_j "Pilot Flying J" ·
//   circle_k "Circle K" · other_dc "Other DC fast charging" · home "Home" · other_ac "Other AC (Level 2)".
// An unrecognised DCFC Tracker network gets key = slug (lowercase ASCII letters/digits, runs of anything else → "_", ≤ 40
// chars) and its own name.
type NetworkKey = string /* a known key above, or a slug: ^[a-z0-9_]{1,40}$ */;
type NetworkSource = "tesla_bill" | "teslamate" | "dcfc" | "name" | "kind";
interface NetworkRef { key: NetworkKey; name: string; source: NetworkSource }

interface StationStats {
  name: string /* DCFC station name, else the Tesla bill's site name, else geofence name, else address, else "Unknown" */;
  geofence_id: number | null; latitude: number | null; longitude: number | null /* of the most recent session */;
  sessions: number; energy_added_kwh: number; cost: number | null; cost_per_kwh: number | null /* priced sessions only */;
  duration_min: number; avg_power_kw: number | null /* Σ added / Σ hours */; power_max_kw: number | null; last_date: ISO;
}
interface NetworkStats {
  key: NetworkKey; name: string; kind: "ac" | "dc" /* the kind of most of its sessions; ties → dc */;
  sessions: number; priced_sessions: number /* cost known */; free_sessions: number /* cost = 0 */;
  energy_added_kwh: number; energy_used_kwh: number;
  cost: number | null /* Σ known costs */; cost_per_kwh: number | null /* Σ cost / Σ added over priced sessions */;
  cost_per_session: number | null /* Σ cost / priced_sessions */;
  duration_min: number; avg_duration_min: number | null; avg_energy_kwh: number | null;
  avg_power_kw: number | null /* Σ added / Σ hours (sessions with duration > 0) */; power_max_kw: number | null /* max of sessions */;
  avg_soc_start: number | null; avg_soc_end: number | null;
  share_cost: number | null /* 0..1 of the window's Σ cost */; share_energy: number /* 0..1 of the window's Σ added */;
  first_date: ISO; last_date: ISO;
  stations: StationStats[] /* ≤ 20, most sessions first, then energy */;
}
interface ChargingNetworks {
  totals: { sessions: number; energy_added_kwh: number; cost: number | null; duration_min: number; networks: number }
    /* every session of the window, also those with network null; shares are of these totals */;
  networks: NetworkStats[] /* most cost first (null = 0), then energy, then name */;
  buckets: { start: ISO; networks: { key: NetworkKey; sessions: number; energy_added_kwh: number; cost: number | null }[] }[]
    /* chronological; only buckets with sessions; per bucket only networks with sessions */;
}
// Charging curve of one network: power against state of charge, per session and typical, plus a monthly trend.
// Sample bins: floor(battery_level / 2) × 2 (2 % SoC steps); a session's bin value is the mean charger_power of its samples
// with charger_power > 0 in that bin.
interface NetworkCurveSession {
  charge_id: number; start_date: ISO; station: string /* as StationStats.name */;
  soc_start: number | null; soc_end: number | null; power_max_kw: number | null; energy_added_kwh: number | null;
  outside_temp_avg: number | null; points: [number, number][] /* [soc bin, kW], ascending soc */;
}
interface NetworkCurve {
  key: NetworkKey; name: string;
  typical: { soc: number; power_kw: number /* median of the sessions' bin values */; sessions: number }[] /* bins with ≥ 1 session */;
  sessions: NetworkCurveSession[] /* newest first, ≤ 40 */;
  trend: { start: ISO /* month (UTC) */; sessions: number; avg_power_kw: number | null; power_max_kw: number | null; cost_per_kwh: number | null }[];
}

interface Geofence {
  id: number; name: string; latitude: number; longitude: number; radius: number /* m */;
  billing_type: "per_kwh" | "per_minute"; cost_per_unit: number | null; session_fee: number | null;
  inserted_at: ISO; updated_at: ISO;
  stats: { charges: number; drives_start: number; drives_end: number };
  tariff: GeofenceTariff | null /* time-of-use schedule, if one was ever saved */;
  origin: GeofenceOrigin;
}
// "teslamate": TeslaMate's geofence (always in "teslamate" mode; mirrored from the TeslaMateApi in a synced mirror).
// "aperture": exists in Aperture only (every geofence of an "aperture_only" mirror; in a synced mirror, the ones made
// before sync was possible or while writes were off). Only "aperture" ones can be copied to TeslaMate.
type GeofenceOrigin = "teslamate" | "aperture";
interface GeofenceInput { name: string /* 1..255, no control characters, no "<" or ">" (400 invalid_request) */; latitude: number; longitude: number; radius: number; billing_type: "per_kwh" | "per_minute"; cost_per_unit: number | null; session_fee: number | null }
interface GeofenceImpact { // preview of what saving would change
  charges_matched: number; drives_start_matched: number; drives_end_matched: number;
  overlaps: { id: number; name: string }[];
  charges_cost_recalculable: number; // charges inside the fence
}
interface RecalcResult {
  dry_run: boolean; mode: "flat" | "schedule" /* schedule when the geofence's tariff is enabled */;
  charges_updated: number; skipped_manual: number /* manual and Tesla-billed costs left alone (overwrite_manual=false) */;
  total_cost_before: number | null; total_cost_after: number | null;
  sample: { charge_id: number; start_date: ISO; before: number | null; after: number | null; segments: CostSegment[] | null /* schedule mode */ }[] /* ≤ 20 */;
}

// ---- Time-of-use pricing (backend/src/tariff). All rule times are local wall-clock in `timezone` (DST-correct).
type Weekday = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";
interface WeekTime { day: Weekday; time: string /* "HH:MM", 00:00..23:59 */ }
type Rate = { type: "free" } | { type: "per_kwh"; price: number } | { type: "per_minute"; price: number }; // price 0..99999
interface RateRule {
  name: string /* 1..60 chars */;
  start: WeekTime; end: WeekTime /* half-open [start, end) on the weekly clock; end ≤ start wraps (Fri 21:00 → Sun 21:00
    is 48 h; Sun 23:00 → Mon 07:00 wraps the week); end == start = all week */;
  months: number[] | null /* 1..12, local month of the instant; null = every month */;
  rate: Rate; priority: number /* -1000..1000; the highest matching wins, ties → earlier in the list */;
}
interface RateSchedule {
  timezone: string /* IANA, e.g. "America/Los_Angeles" */; default: Rate /* when no rule matches */;
  rules: RateRule[] /* ≤ 64 */; session_fee: number | null /* added once per session */;
}
interface GeofenceTariff {
  geofence_id: number; enabled: boolean; schedule: RateSchedule; updated_at: ISO;
  enabled_at: ISO | null /* last switched on; the background job prices sessions that end after it */;
  saved_flat: { billing_type: "per_kwh" | "per_minute"; cost_per_unit: number | null; session_fee: number | null } | null
    /* TeslaMate's flat tariff, recorded on enable and restored on disable */;
}
interface CostSegment { start: ISO; end: ISO; rate: Rate; rule: string | null /* null = default */; energy_kwh: number; minutes: number; cost: number }
interface CostBreakdown {
  total: number | null /* rounded to cents; null when a per-kWh rate applies and energy is unknown */;
  session_fee: number | null; free_supercharging: boolean /* wins over the schedule: total 0, no segments */;
  energy_kwh: number | null /* billed: max(energy_used, energy_added) */; segments: CostSegment[];
}
interface TariffPreview {
  from: ISO; to: ISO; segments: { start: ISO; end: ISO; rate: Rate; rule: string | null }[];
  hours: { rate: Rate; hours: number }[] /* per distinct rate, most hours first */;
}

interface HeatCell { h3: string; kwh: number /* consumed, >0 only */; regen_kwh: number; km: number; wh_per_km: number | null; samples: number }
interface Heatmap { resolution: number; metric: "energy" | "efficiency"; cells: HeatCell[]; max_kwh: number; max_wh_per_km: number | null; drives: number; bounds: [number, number, number, number] | null /* [minLon,minLat,maxLon,maxLat] */ }

interface MapConfig { pmtiles_url: string | null /* e.g. "/tiles/basemap.pmtiles" */; attribution: string | null }

type LiveEvent = { type: "state"; car_id: number; state: LiveState } // full snapshot each time (simple, small)

// ---- DCFC Tracker price fallback (PLAN.md §5b). Prices are USD.
type SuggestionStatus = "pending" | "accepted" | "rejected" | "auto" | "undone";
interface PriceSuggestionBrief {
  cost: number /* USD */; rate: number; unit: "kWh" | "minute"; station_name: string; network: string | null; status: SuggestionStatus;
  converted: FxConverted | null;
}
// USD → app currency with the ECB reference rate of the session day (or the newest earlier one, ≤ 7 days back). Present
// only when the app currency is not USD, ECB exchange rates are enabled (InsightSettings.ecb_enabled) and a rate is cached.
// Accepting / auto-applying writes `converted.cost` (else `cost`). The UI shows "converted at ECB rate of <date>".
interface FxConverted { currency: string; cost: number; rate: number /* 1 USD in `currency` */; date: string /* YYYY-MM-DD */; source: "ecb" }
interface PriceSuggestion {
  charge_id: number; station_id: string; station_name: string; network: string | null;
  station_url: string | null /* https://dcfctracker.com/… only; for attribution links */;
  distance_m: number /* session position → station, ≤ 150 */;
  unit: "kWh" | "minute"; rate: number /* USD per unit */; session_fee: number | null; cost: number /* USD, 2 decimals */;
  currency: "USD"; member_rate: boolean /* Tesla member (vehicle) rate used */;
  price_basis: "history" | "current" /* priceHistory snapshot before the session, or current pricing */;
  price_captured_at: ISO | null; applied_cost: number | null /* value written to the session (accepted/auto), app currency */;
  converted: FxConverted | null;
  status: SuggestionStatus; created_at: ISO; updated_at: ISO;
}
interface DcfcSettings {
  enabled: boolean; mode: "suggest" | "auto";
  effective_mode: "suggest" | "auto" /* auto only when auto_available */;
  use_member_rate: boolean; currency: string;
  auto_available: boolean /* currency == "USD", or ECB conversion enabled (fx_enabled) */;
  fx_enabled: boolean /* InsightSettings.ecb_enabled: USD prices are converted with ECB rates */;
  key: {
    configured: boolean; source: "env" | "file" | "settings" | null; last4: null /* always null (#54); kept for compatibility */;
    writable: boolean /* state dir writable: keys can be saved from Settings */; state_dir: string;
  };
}
// PUT body (all optional): { enabled, mode, use_member_rate, api_key /* write-only */, clear_key: true }
interface DcfcTestResult { ok: true; plan: string; limit: number; used: number; remaining: number; resets_at: ISO | null }
interface DcfcRunResult { processed: number; suggested: number; auto_applied: number; unmatched: number; errors: number }
interface DcfcStatus {
  enabled: boolean; configured: boolean; running: boolean;
  last_sync: ISO | null; last_result: DcfcRunResult | null; last_error: string | null;
  pending: number /* suggestions waiting for accept/reject */;
  quota: { limit: number | null; remaining: number | null; reset_at: ISO | null; plan: string | null; updated_at: ISO | null } | null;
}

// ---- Insights pack (PLAN.md §5c). Computed from TeslaMate's tables. The only egress is the opt-in fuel-price (EIA)
// and exchange-rate (ECB) fetch, both off by default (see "Fuel prices and exchange rates" below).
// Every computation is a plain Rust service function in backend/src/insights/ (reusable by the AI agent / MCP tools).
interface InsightSettings {               // aperture.settings key `insights`
  trip_gap_hours: number;                 // 0.5..48, default 4: consecutive drives closer than this form one trip
  trip_min_km: number;                    // 10..5000, default 150: a trip needs distance > this OR a DC charge
  grid_co2_g_per_kwh: number;             // 0..2000, default 400: grid carbon intensity at the wall
  vehicle_mode: "auto" | "class" | "custom"; // default "auto": comparison vehicle class picked from cars.model
  vehicle_class: VehicleClassId | null;   // used when vehicle_mode = "class"
  petrol_l_per_100km: number;             // 1..40, default 8: custom comparison consumption (vehicle_mode = "custom");
                                          // the UI shows/enters MPG (US) when TeslaMate uses miles: L/100 km = 235.215 / MPG
  fuel_grade: "auto" | FuelGrade;         // default "auto": the comparison class's grade (regular for custom)
  fuel_price_source: "manual" | "eia";    // default "manual". "eia" needs eia_enabled + a key + cached prices
  petrol_price_per_l: number;             // 0..20, default 1.8: "My price", app currency per litre (UI may enter per gallon)
  eia_enabled: boolean;                   // default false: "Fetch average fuel prices from EIA (api.eia.gov)"
  eia_area: EiaArea;                      // default "NUS"
  ecb_enabled: boolean;                   // default false: "Fetch exchange rates from the ECB (www.ecb.europa.eu)"
}
// PUT body: Partial<InsightSettings>; 400 on out-of-range values or unknown enum values.

// ---- Cost savings vs. gas: comparison vehicle and fuel prices
type VehicleClassId = "midsize_sedan_v6" | "large_luxury_sedan_v8" | "midsize_suv_v6" | "large_suv_v8" | "fullsize_pickup_v8";
type FuelGrade = "regular" | "premium";
// Curated larger-engine classes (representative fueleconomy.gov combined ratings; sources in backend/src/fuel/classes.rs).
// Auto: Model 3 → midsize_sedan_v6, Model S → large_luxury_sedan_v8, Model Y → midsize_suv_v6, Model X → large_suv_v8,
// Cybertruck → fullsize_pickup_v8; unknown models → midsize_sedan_v6.
interface VehicleClass {
  id: VehicleClassId; label: string /* "Midsize SUV (V6)" */; mpg: number /* combined, US gal */; l_per_100km: number;
  grade: FuelGrade; examples: string; tesla_models: string[] /* auto-matched, e.g. ["Model Y"] */;
}
interface ComparisonVehicle {
  mode: "auto" | "class" | "custom"; class_id: VehicleClassId | null; label: string /* class label or "Custom" */;
  mpg: number; l_per_100km: number; grade: FuelGrade /* effective, after fuel_grade */; car_model: string | null /* cars.model */;
}
// EIA weekly retail gasoline areas: U.S. average, PADD 1–5, California.
type EiaArea = "NUS" | "R10" | "R20" | "R30" | "R40" | "R50" | "SCA";
interface FuelStatus {                    // GET /insights/fuel?car_id=
  vehicle: ComparisonVehicle | null /* null without car_id */; classes: VehicleClass[];
  areas: { id: EiaArea; label: string }[];
  units: "km" | "mi" /* TeslaMate unit_of_length */; currency: string;
  eia: {
    enabled: boolean; area: EiaArea; grade: FuelGrade;
    key: { configured: boolean; source: "env" | "file" | "settings" | null; last4: null /* always null */; writable: boolean; state_dir: string };
    last_sync: ISO | null; last_error: string | null; running: boolean;
    weeks: number /* cached weeks for area + grade */; history_from: string | null /* YYYY-MM-DD, oldest cached week */;
    latest: { week: string /* YYYY-MM-DD */; usd_per_gal: number } | null;
  };
  ecb: {
    enabled: boolean; needed: boolean /* currency != USD */; last_sync: ISO | null; last_error: string | null;
    history_from: string | null; latest: { date: string; rate: number /* 1 USD in the app currency */ } | null;
  };
  // Today's comparison price in the app currency (what a drive today is priced at).
  price: { source: "manual" | "eia"; per_l: number; per_gal: number; week: string | null; fx_date: string | null;
           fallback_reason: "eia_disabled" | "no_key" | "no_data" | "no_fx" | null /* why EIA was not used */ };
}
// PUT /insights/fuel body: { eia_api_key?: string /* write-only */, clear_eia_key?: true }.

// Battery health: for each finished charge with end SoC ≥ 50 %, rated range at 100 % =
// end_rated_range_km / SoC × 100 (SoC = the last sample's usable_battery_level, else end_battery_level);
// capacity = range_at_100 × cars.efficiency. Median per calendar month (UTC).
interface BatteryMonth { month: ISO; capacity_kwh: number; range_at_100_km: number; samples: number }
interface BatteryHealth {
  car_id: number; samples: number;
  baseline_capacity_kwh: number | null;   // "new": highest monthly median among the first 3 months with data
  baseline_range_at_100_km: number | null;
  current_capacity_kwh: number | null;    // median of the samples in the last 3 months with data
  current_range_at_100_km: number | null;
  nominal_capacity_kwh: number | null;    // usable capacity when new, from the vehicle spec table (VehicleSpec.usable_kwh)
  basis: "nominal" | "estimate";          // what health_pct compares against
  health_pct: number | null;              // current / nominal × 100 when a spec matched (basis "nominal"), else
                                          // current / baseline × 100 (basis "estimate"); ≤ 100
  degradation_pct: number | null;         // 100 − health_pct
  months: BatteryMonth[];                 // oldest first
  points: [number, number][];             // [unix_ms, capacity_kwh] per charge, ≤ 1000 (downsampled)
}

// Vampire drain: idle periods are gaps ≥ 1 h between the end of one drive/charge and the start of the next.
interface IdlePeriod {
  start: ISO; end: ISO; hours: number;
  start_soc: number | null; end_soc: number | null; soc_lost: number | null;
  start_range_km: number | null; end_range_km: number | null; range_lost_km: number | null; // rated range
  energy_kwh: number | null;              // range_lost_km × cars.efficiency
  asleep_pct: number | null;              // share of the period asleep per TeslaMate `states`, 0..100
  per_day_km: number | null; per_day_pct: number | null; per_day_kwh: number | null;
}
interface VampireDrain {
  car_id: number; min_hours: number /* 1 */;
  totals: {
    periods: number; hours: number; range_lost_km: number; soc_lost: number; energy_kwh: number;
    per_day_km: number | null; per_day_pct: number | null; per_day_kwh: number | null; asleep_pct: number | null;
  };
  rates: { asleep_w: number | null; awake_w: number | null }; // fitted mean drain power asleep vs awake (sentry, climate)
  periods: IdlePeriod[];                  // newest first, ≤ 200
}
// Energy breakdown: driving, charging losses and standby
interface EnergyBreakdown {
  car_id: number; from: ISO | null; to: ISO | null;
  charged_kwh: number;        // from chargers: Σ energy_used (energy_added when unknown)
  added_kwh: number;          // into the battery: Σ energy_added
  charging_loss_kwh: number;  // charged − added (≥ 0)
  driving_kwh: number;        // Σ drive energy
  idle_kwh: number;           // Σ idle-period energy (periods that lost range only)
  idle_awake_kwh: number;     // estimate of idle_kwh spent awake (sentry, climate, online), from VampireDrain.rates
  idle_asleep_kwh: number;
  other_kwh: number;          // added − driving − idle: short stops, net SoC change, rounding (may be negative)
}

// CO₂ and savings vs the comparison gas car. Gas cost is per drive: distance ÷ MPG (= km × L/100 km ÷ 100) × the
// price of that drive's week (EIA weekly price ≤ drive start, converted USD/gal → app currency/L with the ECB rate of that
// day), else "My price". Gas CO₂: 8.887 kg per US gallon (mi units) / 2.31 kg per litre (km units), tank-to-wheel.
interface Savings {
  car_id: number; from: ISO | null; to: ISO | null;
  distance_km: number;
  ev_kwh: number;              // from the grid (EnergyBreakdown.charged_kwh)
  ev_cost: number | null;      // Σ known session costs (TeslaMate, geofence TOU tariffs, manual, DCFC)
  uncosted_kwh: number;        // grid kWh of sessions without a cost
  ev_cost_complete: boolean;   // false when uncosted_kwh > 0: show savings as "incomplete"
  petrol_litres: number; petrol_cost: number;
  saved: number | null;        // petrol_cost − ev_cost
  ev_co2_kg: number; petrol_co2_kg: number; co2_saved_kg: number;
  petrol_co2_kg_per_l: number;
  fuel: {
    vehicle: ComparisonVehicle;
    price_source: "manual" | "eia"; // configured source that priced this response
    grade: FuelGrade; area: EiaArea | null /* null for manual */;
    avg_price_per_l: number | null; // distance-weighted gas price, app currency per litre (null without distance)
    eia_km: number;                 // distance priced with the EIA price of its week
    fallback_km: number;            // distance priced with "My price" although EIA was selected (no week or FX rate)
    fx: { source: "ecb"; currency: string; date: string /* newest rate date used */ } | null;
  };
  settings: InsightSettings;
}

// Trips: consecutive drives with gaps < trip_gap_hours; qualifies with a DC charge or distance > trip_min_km.
// Charges that start inside the trip window belong to it. `id` is the first drive's id.
interface TripSummary {
  id: number; car_id: number; start_date: ISO; end_date: ISO;
  duration_min: number; driving_min: number; charging_min: number;
  start: Place; end: Place; farthest: Place /* drive end farthest from the start */;
  distance_km: number; energy_kwh: number; efficiency_wh_km: number | null;
  charged_kwh: number; cost: number | null /* Σ known charge costs */;
  drives: number; charging_stops: number; dc_stops: number;
  start_battery_level: number | null; end_battery_level: number | null;
  drive_ids: number[]; charge_ids: number[];
}
type TripLeg = { kind: "drive"; drive: DriveSummary } | { kind: "charge"; charge: ChargeSummary };
interface TripDetail extends TripSummary {
  legs: TripLeg[];             // chronological
  path: PathPoint[];           // all drives combined, ≤ 3000 pts (streamed + strided)
}

// Monthly report / yearly "Wrapped"
interface Recap {
  car_id: number; period: "month" | "year"; label: string /* "2026-11" | "2026" */; from: ISO; to: ISO;
  distance_km: number; drives: number; driving_min: number; days_driven: number;
  energy_kwh: number; efficiency_wh_km: number | null;
  charged_kwh: number; added_kwh: number; charging_sessions: number; ac_kwh: number; dc_kwh: number;
  cost: number | null; cost_per_100km: number | null;
  idle_kwh: number;
  savings: Savings;
  top_places: { name: string; geofence_id: number | null; visits: number }[]; // ≤ 5, by drive arrivals
  longest_trip: TripSummary | null; longest_drive: DriveSummary | null;
  most_efficient_drive: DriveSummary | null;   // lowest Wh/km among drives ≥ 10 km
  buckets: { start: ISO; distance_km: number; energy_kwh: number; cost: number | null }[]; // days (month) or months (year)
}

// ---- Vehicle profile (PLAN.md §5f): offline VIN decode + a reviewed spec table compiled into the backend.
// NHTSA lookups are opt-in (VehicleSettings, both off by default). The VIN never leaves the backend unmasked.
type Chemistry = "lfp" | "nca" | "nmc" | "unknown"; // from VIN position 7 (F = LFP per Tesla), else the spec row
interface VinCode { code: string; label: string /* "unknown" when the code is not in the reviewed table; never guessed */; known: boolean }
interface VinDecode {
  valid_format: boolean;     // 17 characters, A–Z / 0–9 without I, O, Q
  check_digit_ok: boolean;   // position 9 (49 CFR 565.15)
  manufacturer: VinCode;     // positions 1–3 (WMI), e.g. 5YJ / 7SA / 7G2 / LRW / XP7
  region: string | null;     // "North America" | "Asia" | "Europe"
  model: VinCode;            // 4: S | 3 | X | Y | C (Cybertruck) | R | T
  body: VinCode;             // 5: body type / line / drive side
  restraints: VinCode;       // 6
  battery: VinCode;          // 7: battery / energy type
  chemistry_hint: Chemistry; // only when the position-7 code itself names a chemistry, else "unknown"
  drive_unit: VinCode;       // 8: motor / drive unit
  motors: number | null;
  model_year: number | null; // 10 (Tesla years 2008..next year only)
  plant: VinCode;            // 11
}
type Confidence = "exact" | "approx";
interface Warranty { years: number; km: number | null /* null = unlimited */; min_retention_pct: number | null }
interface WheelSpec { wheel_type: string; diameter_in: number | null; tyre_front: string | null; tyre_rear: string | null; confidence: Confidence }
interface VehicleSpec {
  id: string; label: string /* "Model 3 Long Range AWD (2021–2023)" */;
  usable_kwh: number /* nominal usable capacity when new */; chemistry: Chemistry;
  epa_range_km: number | null; rated_wh_km: number | null /* battery side: usable_kwh / epa_range_km */;
  peak_dc_kw: number | null; battery_warranty: Warranty; drive_unit_warranty: Warranty;
  confidence: Confidence /* "approx" when sources disagree or are secondary */; sources: string[] /* URLs */;
  matched_on: string[] /* subset of "model" | "year" | "battery_code" | "drive_code" | "trim_badging" | "marketing_name" */;
}
interface NhtsaCheck { field: "model" | "model_year" | "plant"; offline: string | null; nhtsa: string | null; agree: boolean | null }
interface NhtsaDecode {
  fetched_at: ISO; make: string | null; model: string | null; model_year: number | null; series: string | null; trim: string | null;
  body_class: string | null; drive_type: string | null; plant_city: string | null; plant_country: string | null;
  electrification_level: string | null; battery_type: string | null; battery_kwh: number | null; error_code: string | null;
  cross_check: NhtsaCheck[];
  filled: string[] /* profile fields that came from NHTSA because the offline decode was "unknown" */;
}
interface VehicleProfile {
  car_id: number; name: string | null;
  vin_masked: string | null;          // "***********" + last 6
  model_name: string | null;          // "Model 3"
  model_year: number | null; factory: string | null; drive_unit: string | null; battery: string | null;
  chemistry: Chemistry; chemistry_source: "vin" | "spec" | "nhtsa" | null;
  vehicle_class: "sedan" | "suv" | "pickup" | "roadster" | "truck" | null; // e.g. for a comparison gas vehicle
  trim_badging: string | null; marketing_name: string | null; wheel_type: string | null;
  decode: VinDecode | null;           // null when TeslaMate has no VIN
  spec: VehicleSpec | null;           // null when no row matches (needs model + model year)
  wheels: WheelSpec | null;
  nhtsa: NhtsaDecode | null;          // cached NHTSA decode (fetched while nhtsa_vin_decode was on); else null
}
interface ChargeAdvice {
  chemistry: Chemistry; daily_limit_pct: number /* LFP 100, NCA/NMC 80, unknown 80 */; weekly_full: boolean /* LFP */;
  headline: string; detail: string;
}
interface SlowSession {
  charge_id: number; start_date: ISO; place_name: string | null /* geofence name, else address */; geofence_id: number | null;
  fast_charger_brand: string | null;
  start_battery_level: number | null; power_max_kw: number; ratio_pct: number /* power_max / rated peak × 100 */;
}
interface ChargingCurveCheck {
  rated_peak_kw: number | null; threshold_pct: number /* 50 */; min_start_soc: number /* 40 */;
  sessions: number /* finished DC sessions starting at ≤ min_start_soc with a peak */;
  median_peak_kw: number | null; median_ratio_pct: number | null;
  slow: SlowSession[] /* peak < threshold_pct of the rated peak; newest first, ≤ 20 */; slow_count: number;
}
interface EfficiencyCheck {
  rated_wh_km: number | null; real_wh_km: number | null /* lifetime driving, battery side (like DriveSummary) */;
  ratio_pct: number | null /* real / rated × 100 */; distance_km: number;
}
interface WarrantyItem { years: number; km: number | null; ends_on: string /* YYYY-MM-DD */; days_left: number; km_left: number | null; active: boolean }
interface WarrantyStatus {
  delivery_date: string /* YYYY-MM-DD */; delivery_source: "override" | "teslamate" /* earliest TeslaMate data */;
  odometer_km: number | null; battery: WarrantyItem; drive_unit: WarrantyItem;
}
interface VehicleSettings { nhtsa_vin_decode: boolean /* default false; sends the VIN */; nhtsa_recalls: boolean /* default false; sends make + model + year */ }
interface VehicleReport {
  profile: VehicleProfile; advice: ChargeAdvice; charging_curve: ChargingCurveCheck; efficiency: EfficiencyCheck;
  warranty: WarrantyStatus | null /* null without a spec or any TeslaMate data */;
  battery: { nominal_capacity_kwh: number | null; current_capacity_kwh: number | null; health_pct: number | null;
             degradation_pct: number | null; basis: "nominal" | "estimate" };
  delivery_override: string | null /* YYYY-MM-DD */;
  settings: VehicleSettings; nhtsa_error: string | null /* last decode error, e.g. "blocked by the egress policy" */;
}
interface Recall {
  campaign: string /* NHTSA campaign number */; report_date: string | null /* YYYY-MM-DD */;
  component: string | null; summary: string | null; consequence: string | null; remedy: string | null;
  park_it: boolean; park_outside: boolean; ota: boolean | null;
}
interface RecallList {
  enabled: boolean; make: "TESLA"; model: string | null /* "Model 3" */; model_year: number | null;
  fetched_at: ISO | null; items: Recall[] /* newest first */; error: string | null;
}

// ---- "Can I make it?" range predictor (backend/src/range/). Offline: computed only from the user's own TeslaMate
// data (drives, elevation of drive endpoints, charges, addresses, geofences, live state). No routing/geocoding API.
type PlaceHitKind = "geofence" | "address";
interface PlaceHit {
  kind: PlaceHitKind; id: number /* geofence id | address id */; label: string;
  latitude: number; longitude: number; visits: number /* drives of this car ending there */;
}
interface SocBand { p10: number; p50: number; p90: number } // % SoC; p10 = pessimistic (high consumption), p90 = optimistic
type RangeVerdict = "yes" | "tight" | "charge_first" | "stop_needed";
interface PastCharger {
  name: string /* geofence name, else address */; geofence_id: number | null; latitude: number; longitude: number;
  sessions: number; last_used: ISO; max_power_kw: number | null;
  along_km: number /* from the origin along the straight line */; off_route_km: number;
}
interface RangePrediction {
  car_id: number;
  origin: { latitude: number; longitude: number; label: string | null; source: "live" | "last_drive" | "input" };
  destination: { latitude: number; longitude: number; label: string | null };
  route: {
    source: "past_drive" | "estimate";
    distance_km: number /* one way */; straight_km: number;
    detour_factor: number | null /* estimate only (default 1.25) */;
    drive_id: number | null /* best matching past drive */; matched_drives: number; reversed: boolean /* matched the return direction */;
    ascent_m: number | null; descent_m: number | null /* one way */;
    elevation_source: "past_drive" | "endpoints" | null /* endpoints: net Δ between known drive-endpoint elevations */;
    speed_kmh: number /* assumed average speed */; duration_min: number /* one way */;
  };
  round_trip: boolean;
  start_soc: number; start_soc_source: "live" | "input";
  outside_temp_c: number | null; temp_source: "live" | "input" | "history" | null;
  reserve_pct: number;
  model: {
    base_wh_km: number /* speed band × temperature band, climate- and elevation-adjusted */;
    speed_band_kmh: number | null; temp_band_c: number | null;
    base_source: "history" | "car_efficiency" | "default";
    climate_kw: number; climate_kwh: number /* whole trip */;
    elevation_kwh: number /* whole trip, net: ascent − regen fraction × descent */;
    regen_fraction: number; regen_source: "learned" | "default";
    mass_kg: number; capacity_kwh: number; capacity_source: "estimate" | "vehicle_profile" | "default" /* charging-history estimate, else the spec table */;
    spread: [number, number] /* P10/P90 ratio of actual to predicted drive energy */; samples: number /* drives used */;
  };
  energy_kwh: { p10: number; p50: number; p90: number } /* whole trip (both legs when round_trip); p90 = most energy */;
  arrival: SocBand /* at the destination */;
  return: SocBand | null /* back at the origin (round_trip) */;
  verdict: RangeVerdict; headline: string /* "Yes, with ~34% left" | "Charge to 80% first" | … */;
  min_departure_soc: number /* % needed so the pessimistic case still ends ≥ reserve; may exceed 100 */;
  chargers: PastCharger[] /* DC chargers used before near the route; only for long trips (≥ 150 km) or verdict ≠ yes; ≤ 5 */;
  notes: string[];
}

// ---- Parking history (backend/src/parking/). Stays are derived from drives: end of a drive → start of the next.
interface ParkingStay {
  start: ISO /* end of the arriving drive */; end: ISO | null /* start of the next drive; null = still parked */;
  hours: number; drive_id: number /* arriving drive */; next_drive_id: number | null;
  place: Place; latitude: number; longitude: number;
  start_soc: number | null; end_soc: number | null /* at the next drive's start */;
  soc_lost: number | null /* drain: start − end + SoC added by charges during the stay */;
  charged: boolean; charged_kwh: number | null;
  outside_temp: number | null /* mean of the arriving and departing drives' outside_temp_avg */;
  awake_pct: number | null /* share of the stay not asleep per TeslaMate `states` */;
  sentry_likely: boolean | null /* heuristic: ≥ 2 h, not charging, awake ≥ 50 % (TeslaMate does not log Sentry Mode) */;
}
interface ParkingCell { h3: string; hours: number; stays: number }
interface ParkingHeatmap {
  resolution: number; cells: ParkingCell[]; max_hours: number; total_hours: number; stays: number;
  hidden_stays: number /* left out because they are inside a hidden geofence */;
  bounds: [number, number, number, number] | null;
}
interface ParkingSpot {
  key: string /* "g:<geofence_id>" | "h:<h3 res 10>" */; label: string; geofence_id: number | null;
  latitude: number; longitude: number; stays: number; total_hours: number; avg_hours: number; last_parked: ISO;
  soc_lost_per_day: number | null;
}
interface ParkingSettings {                // aperture.settings key `parking`
  hidden_geofence_ids: number[];          // ≤ 50; stays inside these geofences are left out of the heat map and spots
  min_stay_minutes: number;               // 0..240, default 5: shorter stops are not stays
}
// PUT body: Partial<ParkingSettings>.

// ---- Tesla Fleet connection (optional, off by default; backend/src/fleet). Aperture's own connection for two extras:
// billed Supercharger sessions (charging history) and FSD miles (Teslemetry only). TeslaMate's connection to Tesla is
// separate and unaffected (the Owner API stays the recommended choice for TeslaMate: about 1 s streaming resolution).
type FleetProviderId = "none" | "myteslamate" | "teslemetry" | "tesla_na" | "tesla_eu" | "tesla_cn";
interface FleetProviderInfo {
  id: FleetProviderId; label: string /* "MyTeslaMate" | "Teslemetry" | "Tesla Fleet API (North America / Asia-Pacific)" … | "Off" */;
  kind: "none" | "proxy" | "direct";
  host: string | null /* API host, e.g. "api.teslemetry.com"; null for none */;
  auth_host: string | null /* token refresh host (Tesla direct only) */;
  charging_history: boolean /* true for every provider but none */;
  fsd_miles: boolean /* true for teslemetry only */;
  token_kind: "api_token" | "refresh_token" | null /* proxies: static API token; Tesla direct: OAuth refresh token */;
  pricing_url: string | null; token_url: string | null /* where the user creates the token */;
}
interface FleetSecretView { configured: boolean; source: "env" | "file" | "settings" | null; last4: null /* always null (#54) */ }
interface TeslaFleetSettings {
  provider: FleetProviderId /* default "none" */;
  client_id: string | null /* Tesla direct: the client id of your developer.tesla.com app (not a secret) */;
  import_charging: boolean /* default true: write billed amounts to matched sessions (else match only) */;
  overwrite_manual: boolean /* default false: a manual cost (cost_source "manual") is never replaced */;
  fsd_enabled: boolean /* default true; only acted on with provider "teslemetry" */;
  daily_call_cap: number /* 10..5000, default 200: REST calls per UTC day to the provider (SSE connections not counted) */;
  backfill_from: string | null /* YYYY-MM-DD; null = 2 years before today */;
  providers: FleetProviderInfo[] /* all six, in display order */;
  token: FleetSecretView /* the selected provider's token; configured: false for "none" */;
  writable: boolean /* state dir writable: tokens can be saved from Settings */; state_dir: string;
  internet_access: boolean; ultra_secure_locked: boolean /* = Health.egress; the UI says the connection is blocked */;
}
// PUT body (all optional): { provider, client_id /* "" clears */, import_charging, overwrite_manual, fsd_enabled,
//   daily_call_cap, backfill_from /* "" clears */, token /* write-only, for the provider in this body or the current one */,
//   clear_token: true }
interface TeslaFleetTestResult { ok: true; provider: FleetProviderId; vehicles: number; matched_cars: number /* vehicles whose VIN is a TeslaMate car */ }
interface TeslaSyncResult { fetched: number; new: number; matched: number; applied: number; unmatched: number; skipped_manual: number; needs_fx: number }
interface TeslaFleetStatus {
  provider: FleetProviderId; configured: boolean /* provider selected + token (+ client_id for Tesla direct) */;
  blocked: string | null /* why nothing can be sent right now, e.g. "internet access is off (Ultra Secure Mode)" */;
  running: boolean; last_sync: ISO | null; last_result: TeslaSyncResult | null; last_error: string | null;
  backfill_done: boolean; synced_through: ISO | null /* charging history fetched up to here */;
  calls_today: number; daily_call_cap: number; retry_after: ISO | null /* provider rate limit (429) */;
  sessions: { total: number; applied: number; matched: number; unmatched: number; needs_fx: number; skipped_manual: number };
  fsd: {
    available: boolean /* provider teslemetry and fsd_enabled */; stream: "off" | "idle" | "connected" | "error";
    last_sample_at: ISO | null; samples: number; history_synced_at: ISO | null; last_error: string | null;
  };
}
// applied: cost written; matched: matched, not written (import_charging off, or the cost already equals it);
// unmatched / ambiguous: no single TeslaMate session fits; skipped_manual: the session has a manual cost (overwrite_manual off);
// needs_fx: the bill's currency differs from AppSettings.currency and no ECB rate is available (Settings → Insights);
// no_car: the VIN is not a TeslaMate car.
type TeslaSessionStatus = "applied" | "matched" | "unmatched" | "ambiguous" | "skipped_manual" | "needs_fx" | "no_car";
// 1 `from` in `to`, ECB reference rates of the session day (newest ≤ that day, ≤ 7 days back), via USD.
interface TeslaFx { from: string; to: string; rate: number; date: string /* YYYY-MM-DD */; source: "ecb" }
interface TeslaFee { type: string | null /* "CHARGING" | "PARKING" (idle) | … */; currency: string | null; uom: string | null /* "kWh" | "min" | … */; usage: number | null; rate: number | null; total: number | null }
interface TeslaChargingSession {
  id: string /* Tesla sessionId */; car_id: number | null; start: ISO; end: ISO | null;
  site_name: string | null; location: string | null /* "state postal, country" from the bill */;
  total: number | null /* Σ fees, in `currency` */; currency: string | null; energy_kwh: number | null /* CHARGING fee usage in kWh */;
  minutes: number | null /* per-minute billing */; fees: TeslaFee[];
  charge_id: number | null /* matched charging_processes.id */; score: number | null /* 0..1 */; status: TeslaSessionStatus;
  applied_cost: number | null /* written to the session, app currency */; fx: TeslaFx | null; has_invoice: boolean; fetched_at: ISO;
}
interface TeslaBillBrief {
  session_id: string; site_name: string | null; total: number | null; currency: string | null; energy_kwh: number | null;
  fx: TeslaFx | null; applied_cost: number | null; status: TeslaSessionStatus;
}
interface TeslaRematchResult { sessions: number; matched: number; applied: number; unmatched: number }

// ---- Vehicle connectivity (Settings → Vehicle Connectivity; see "Vehicle connectivity" below)
type ProviderId = "teslamate" | "rivianmate" | "lucidmate" | "bydmate" | "xiaomimate";
type ProviderStatus = "connected" | "pending" /* configured, first sync not done */ | "error" | "not_configured" | "planned";
interface ConnectedVehicle { name: string | null; model: string | null; model_year: number | null } // never a VIN
interface ConnectivityCounts { vehicles: number; drives: number; charges: number; positions: number }
interface ConnectivityProvider {
  id: ProviderId; name: string /* "RivianMate" */; make: string /* "Rivian" */; status: ProviderStatus;
  host: string | null /* host:port/database, never user or password */; config_source: "env" | "file" | null;
  mode: "direct" /* Aperture reads the logger's tables (TeslaMate) */ | "mirror" /* copied into Aperture's database: AVD tables, or TeslaMate's layout for TeslaMateApi (APERTURE_SOURCE=teslamateapi) */;
  vehicles: ConnectedVehicle[]; counts: ConnectivityCounts | null /* mirror providers */;
  last_sync_at: ISO | null; last_success_at: ISO | null; last_error: string | null;
  schema_missing: string[] /* "table.column" the logger's database lacks */; syncing: boolean;
  setup_env: string | null /* env var that configures it; null for planned providers */;
}
interface Connectivity { providers: ConnectivityProvider[] } // always all five, in this order

// ---- FSD miles (Teslemetry only). Samples of the Fleet Telemetry counters SelfDrivingMilesSinceReset (HW4, firmware
// 2025.44.25.5+, 1-mile steps) and MilesSinceReset, stored in aperture.fsd_samples. An APPROXIMATION: the counter says how
// many FSD miles were added and roughly when, not when FSD was engaged (there is no engagement-state field).
interface FsdSegment { start_ms: number; end_ms: number; km: number /* counter steps × 1.609 */ }
interface DriveFsd {
  drive_id: number;
  available: boolean /* a sample exists at or before the drive's start; else every other field is null/0/[] */;
  fsd_km: number | null; driven_km: number | null /* MilesSinceReset delta when it covers the drive, else the drive distance */;
  pct: number | null /* fsd_km / driven_km × 100, ≤ 100 */; denominator: "telemetry" | "distance" | null;
  increments: number /* counter steps attributed to the drive */;
  segments: FsdSegment[] /* path time ranges driven before each step, ≈ 1 mile each: shade as "≈ FSD (1-mile resolution)" */;
}
interface FsdMonth { month: ISO; fsd_km: number; driven_km: number; pct: number | null }
interface FsdDrive { drive_id: number; start_date: ISO; distance_km: number | null; fsd_km: number; pct: number | null }
interface FsdSummary {
  car_id: number; from: ISO | null; to: ISO | null;
  available: boolean /* any samples for this car */; first_sample: ISO | null; last_sample: ISO | null;
  fsd_km: number; driven_km: number; pct: number | null /* drives starting at or after first_sample only */;
  months: FsdMonth[] /* oldest first, UTC months with covered drives */;
  covered_drives: number /* all covered drives in the window */;
  drives: FsdDrive[] /* covered drives, newest first, ≤ 100 */;
}

// ---- Notifications (opt-in egress, PLAN.md §5c)
type NotifyEvent = "charge_complete" | "plugged_not_charging" | "unplugged_below" | "sentry_triggered" | "update_available"
  | "smart_charge_failed" /* smart-charging automation gave up (car control builds only; the UI hides it otherwise) */;
interface NotificationSettings {
  enabled: boolean; provider: "ntfy" | "webhook";
  events: Record<NotifyEvent, boolean>;   // default all true
  unplugged_below_pct: number;            // 5..95, default 50
  target: {
    configured: boolean; source: "env" | "file" | "settings" | null;
    host: string | null;                  // host only; the path (ntfy topic) and query are never returned
    writable: boolean; state_dir: string;
  };
  token: { configured: boolean; source: "env" | "file" | "settings" | null; last4: null /* always null (#54) */ };
  last_sent: ISO | null; last_error: string | null;
}
// PUT body (all optional): { enabled, provider, events: Partial<Record<NotifyEvent, boolean>>, unplugged_below_pct,
//   url /* write-only */, clear_url: true, token /* write-only */, clear_token: true }
interface NotificationTestResult { ok: true; status: number /* upstream HTTP status */ }

// ---- Ion: the AI assistant ("Ask Ion") + MCP server (PLAN.md §5e). Money in USD.
type AiProvider = "anthropic" | "openai" | "gemini" | "local";
type AiEffort = "low" | "medium" | "high";
interface AiModelInfo { id: string; label: string; input_usd_per_mtok: number; output_usd_per_mtok: number; cache_read_usd_per_mtok: number | null }
interface AiUsage {
  month: string /* "2026-11" (UTC) */; spent_usd: number; cap_usd: number; remaining_usd: number;
  requests: number; input_tokens: number; output_tokens: number; cache_read_tokens: number; cache_write_tokens: number;
  unpriced_requests: number /* calls to models without a known price (local / custom): not in spent_usd */;
}
interface AiProviderView {
  id: AiProvider; label: string;
  host: string | null /* fixed host (api.anthropic.com | api.openai.com | generativelanguage.googleapis.com); null = local */;
  key_required: boolean /* false for local */;
  key: { configured: boolean; source: "env" | "file" | "settings" | null; last4: null /* always null (#54) */ };
  model: string /* the model Ion uses with this provider */;
  models: AiModelInfo[] /* curated list (empty for local); any other id may be typed */;
  priced: boolean /* price of `model` known → counted by the spend cap */;
}
interface AiSettings {
  enabled: boolean;
  provider: AiProvider /* default anthropic */; model: string /* of the selected provider; default claude-opus-5-5 */;
  local_url: string | null /* OpenAI-compatible server on the internal network, e.g. http://ollama:11434 */;
  effort: AiEffort /* default medium */;
  monthly_cap_usd: number /* 0..1000, default 10; 0 blocks every priced call */;
  share_precise_locations: boolean /* default false: coordinates rounded to ~1 km, addresses reduced to the city */;
  mcp_enabled: boolean /* default false: /mcp answers 404 */;
  providers: AiProviderView[]; keys_writable: boolean; state_dir: string; usage: AiUsage;
}
// PUT body (all optional): { enabled, provider, model /* for `provider`, else the current one */, local_url /* "" clears */,
//   effort, monthly_cap_usd, share_precise_locations, mcp_enabled,
//   api_key /* write-only, for `provider` (else the current one) */, clear_key: true }

interface AiConversation { id: string; title: string; car_id: number | null; model: string; spent_usd: number; created_at: ISO; updated_at: ISO }
interface AiToolActivity { id: string; name: string; label: string; ok: boolean | null /* null while running */ }
interface AiMessage {
  id: string /* turn id + role */; role: "user" | "assistant"; text: string;
  tools: AiToolActivity[]; proposals: AiProposal[]; created_at: ISO;
  stop_reason: "end_turn" | "max_tokens" | "iteration_limit" | "spend_cap" | null;
}
interface AiConversationDetail { conversation: AiConversation; messages: AiMessage[] }

type AiProposalKind = "charge_cost" | "geofence_create" | "geofence_update" | "geofence_delete" | "geofence_schedule" /* apply-only */ | "dcfc_accept" | "departure_plan"
  | "smart_charge_plan" /* apply-only: not undoable; never turns automation on */
  | "car_command" /* car-control builds with car control on only; not undoable */;
type AiProposalStatus = "pending" | "applied" | "dismissed" | "undone" | "expired";
interface AiProposal {
  id: string; kind: AiProposalKind; status: AiProposalStatus;
  title: string /* "Set charge cost" */; summary: string /* one human sentence */; reason: string | null /* the model's why */;
  before: Record<string, unknown> | null; after: Record<string, unknown> | null /* flat field → value maps for the diff */;
  target: { type: "charge" | "geofence" | "car"; id: number | null };
  undoable: boolean /* applied and the feature supports undo */;
  source: "chat" | "mcp"; source_label: string /* "Ion" | "MCP: <client name>" */;
  conversation_id: string | null; error: string | null;
  created_at: ISO; applied_at: ISO | null; expires_at: ISO /* created + 7 days */;
}
interface AiAuditEntry { id: number; at: ISO; actor: string | null; action: "propose" | "apply" | "undo" | "dismiss"; proposal_id: string | null; kind: string | null; summary: string | null }

interface McpClient { id: string; name: string; token_prefix: string /* "apmcp_1a2b3c4d" */; created_at: ISO; last_used_at: ISO | null; revoked_at: ISO | null }
interface McpClientCreated { client: McpClient; token: string /* shown once; only an argon2 hash is stored */ }

// POST /ai/chat streams Server-Sent Events: `event: <type>` + `data: <AiChatEvent JSON>`.
type AiChatEvent =
  | { type: "conversation"; conversation_id: string; turn_id: string }
  | { type: "text"; delta: string }
  | { type: "tool"; id: string; name: string; label: string; status: "running" | "ok" | "error" }
  | { type: "proposal"; proposal: AiProposal }
  | { type: "notice"; code: "fallback" | "max_tokens" | "iteration_limit"; message: string }
  | { type: "done"; stop_reason: AiMessage["stop_reason"]; cost_usd: number; month_spent_usd: number;
      usage: { input_tokens: number; output_tokens: number; cache_read_input_tokens: number; cache_creation_input_tokens: number } }
  | { type: "error"; code: string /* refusal | spend_cap_reached | ai_invalid_key | ai_rate_limited | ai_unavailable | ai_bad_request | internal */; message: string };
```

// ---- Privacy & Security: Ultra Secure Mode (aperture.settings key `security`; see "Ultra Secure Mode" below)
interface SecuritySettings {
  ultra_secure: boolean      /* effective: the stored switch, or forced by APERTURE_ULTRA_SECURE (default false) */;
  internet_access: boolean   /* the Internet Access switch as stored (default true); ignored while ultra_secure */;
  internet_locked: boolean   /* APERTURE_INTERNET_ACCESS=off: internet access for external purposes is forced off */;
  vehicle_controls: boolean  /* the Vehicle Controls switch as stored (default true); ignored while ultra_secure */;
  locked: boolean            /* APERTURE_ULTRA_SECURE=on: nothing here can be loosened */;
  effective: {
    internet: boolean         /* = Health.egress.internet_access: external purposes may reach the internet now */;
    vehicle_controls: boolean /* commands can be sent now (car control enabled and not blocked) */;
  };
  car_control: CarControlStatus /* as configured at startup (compile time + env), ignoring the runtime block */;
  car_control_reason: CarControlReason | null /* configured reason; null when configured enabled */;
  view_only: boolean        /* View-only mode in effect: the stored switch, or forced by APERTURE_VIEW_ONLY */;
  view_only_locked: boolean /* APERTURE_VIEW_ONLY=on: can't be turned off; PUT /security does not exist */;
  encryption: EncryptionStatus /* read-only; see "Secrets & encryption" below */;
  ui_secrets: boolean       /* = Settings.ui_secrets: false (default) → PUT /security answers 409 env_only */;
}
interface EncryptionStatus {
  at_rest: boolean            /* true when the master key is loaded: secrets.age, Ion history and raw Tesla JSON are encrypted */;
  master_key: "present" | "missing" /* the age identity at APERTURE_MASTER_KEY_FILE (default /run/secrets/aperture_master_key) */;
  scheme: "age"               /* secrets file format (age X25519); DB fields use XChaCha20-Poly1305 with an HKDF-derived key */;
  plaintext_pending: boolean  /* a legacy plaintext secrets.env exists and is ignored until a master key is configured */;
  ion_history: boolean        /* Ion conversations are stored (encrypted); false without a master key (kept in memory only) */;
  tesla_raw_json: boolean     /* raw Tesla charging-history JSON is stored (encrypted); false without a master key (skipped) */;
}
// PUT body: { ultra_secure?: boolean; internet_access?: boolean; vehicle_controls?: boolean; view_only?: boolean;
//             confirm?: boolean }
//   view_only true → false needs confirm: true. While view_only is on, { view_only: false, confirm: true } is the only
//   accepted body (anything else → 403 view_only).
//   ultra_secure true → false needs confirm: true (400 confirmation_required).
//   While locked, ultra_secure: false, internet_access: true or vehicle_controls: true → 409 ultra_secure_locked.
//   While internet_locked, internet_access: true → 409 internet_locked.
//   Without APERTURE_ALLOW_UI_SECRETS=true every PUT → 409 env_only (see "API keys and security switches come from the
//   environment" below).

// ---- Car control (optional, off by default; see "Car control" below)
type CarControlStatus = "enabled" | "disabled";
// "Ultra Secure Mode": APERTURE_ULTRA_SECURE=on, or Ultra Secure Mode switched on in Settings → Privacy & Security;
// "turned off in Settings": the Vehicle Controls switch is off. Both runtime blocks report car_commands: [].
type CarControlReason = "disabled by environment" | "not compiled in" | "Ultra Secure Mode" | "turned off in Settings" | "View-only mode";
type CarCommandName =
  | "wake_up" | "charge_start" | "charge_stop" | "set_charge_limit" | "set_charging_amps"
  | "charge_port_door_open" | "charge_port_door_close" | "auto_conditioning_start" | "auto_conditioning_stop"
  | "set_temps" | "door_lock" | "door_unlock" | "honk_horn" | "flash_lights" | "set_scheduled_departure";
// Typed params per command (any other command takes no params; extra keys are rejected with 400):
//   set_charge_limit        { percent: 50..100 }
//   set_charging_amps       { charging_amps: 1..48 }
//   set_temps               { driver_temp: 15..28 (°C), passenger_temp?: 15..28 (defaults to driver_temp) }
//   set_scheduled_departure { enable: boolean, departure_time: 0..1439 (minutes after local midnight),
//                             preconditioning_enabled: boolean, off_peak_charging_enabled: boolean }
interface CarCommandRequest { confirm: true; params?: Record<string, number | boolean> }
interface CommandResult {
  id: number /* audit log id */; car_id: number; command: CarCommandName;
  ok: boolean /* the car accepted it (Tesla `response.result`) */; reason: string | null /* car/Tesla reason when !ok */;
  at: ISO;
}
interface CommandLogEntry {
  id: number; at: ISO; car_id: number; user: string | null; via: "ui" | string /* later: "agent" for applied AI proposals */;
  command: CarCommandName; params: Record<string, number | boolean>;
  result: "ok" | "failed" | "error" | "pending"; detail: string | null /* reason or error code */; duration_ms: number | null;
}

// ---- Drivers (groundwork for clock-in/out)
// Drivers are PROFILES (data the owner manages), not login accounts: no auth changes. Writes use the normal
// owner-authenticated API (X-Aperture header, View-only guard, rate limits). Stored in `aperture.drivers` /
// `aperture.driver_assignments`, never in TeslaMate. Invariants (enforced in one transaction): a car has at most one
// driver at any instant, a driver is on at most one car at any instant, end > start.
interface Driver { id: number; name: string; note: string | null;
  login: string | null /* reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today */;
  active: boolean; created_at: ISO; updated_at: ISO;
  current: DriverAssignment | null /* open assignment (clocked in), if any */ }
interface DriverInput { name: string /* 1..60 */; note?: string | null /* <=500 */; login?: string | null /* <=200 */; active?: boolean /* default true */ }
// name, note and login: no control characters, no "<" or ">" (400 invalid_request, like geofence names).
interface DriverAssignment { id: number; driver_id: number; car_id: number; source: ProviderId /* "teslamate" */;
  start: ISO; end: ISO | null /* null = still clocked in */; note: string | null; created_by: string /* the authenticated user who recorded it */; created_at: ISO }
interface ClockInInput { car_id: number; at?: ISO /* default now; not in the future (+2 min slack) */; note?: string | null /* <=500, no "<" or ">" */ }
interface ClockOutInput { at?: ISO /* default now; > start */ }
interface AssignmentInput { driver_id: number; car_id: number; start: ISO; end: ISO /* > start */; note?: string | null /* <=500, no "<" or ">" */ } // manual backfill
interface CarDriver { car_id: number; at: ISO; driver: Driver | null; assignment: DriverAssignment | null }
// Multi-user levels (future; only level 0 exists today). 0: owner-only, drivers are plain data the owner edits.
// 1: `Driver.login` maps an SSO identity to a driver, plus scoped kiosk tokens that may only clock in/out.
// 2: owner/driver roles; a driver's read scope is limited to the vehicles and time windows they were assigned.
// Never multi-tenant: one owner, one instance.

## Endpoints

| Method | Path | Returns | Notes |
|---|---|---|---|
| GET | `/api/v1/health` | `Health` | no auth |
| GET | `/api/v1/auth/me` | `Me` | |
| POST | `/api/v1/auth/login` | `Me` | body `{password}`; only in `password` mode; no auth, still requires `X-Aperture` |
| POST | `/api/v1/auth/logout` | 204 | clears the password-mode cookie; in SSO modes the UI then navigates to `Me.logout_url` |
| GET | `/api/v1/settings` | `Settings` | |
| PUT | `/api/v1/settings` | `Settings` | body `Partial<AppSettings>` |
| GET | `/api/v1/security` | `SecuritySettings` | |
| PUT | `/api/v1/security` | `SecuritySettings` | body see `SecuritySettings`; applied at once (egress + vehicle-controls gate); 400 `confirmation_required`, 409 `env_only` (default: no APERTURE_ALLOW_UI_SECRETS) / `ultra_secure_locked` / `internet_locked` |
| GET | `/api/v1/map/config` | `MapConfig` | |
| GET | `/api/v1/cars` | `Car[]` | |
| PUT | `/api/v1/cars/:id/profile` | `Car` | body `VehicleProfileInput`; stored in Aperture's own database (`aperture.vehicle_profiles`), never in TeslaMate; 503 `profile_store_unavailable` without it |
| GET | `/api/v1/garage/summary` | `GarageSummary` | `car_ids` (see Garage); lifetime + last 30 days, combined and per car |
| GET | `/api/v1/garage/drives/stats` | `GarageDriveStats` | `car_ids,from,to,bucket` (default `month`); same rules as the per-car stats, over the set |
| GET | `/api/v1/garage/charges/stats` | `GarageChargeStats` | `car_ids,from,to,bucket`; `by_location` merges the cars |
| GET | `/api/v1/cars/:id/state` | `LiveState` | MQTT cache; falls back to latest DB position/state |
| GET | `/api/v1/cars/:id/summary` | `CarSummary` | |
| GET | `/api/v1/cars/:id/departure` | `DeparturePlan` | defaults `{enabled:false,time:"08:00",days:[1,2,3,4,5],timezone:"UTC",target_soc:null}` |
| PUT | `/api/v1/cars/:id/departure` | `DeparturePlan` | body `DeparturePlan` minus `car_id`; validate time/days/soc 1..100 |
| GET | `/api/v1/cars/:id/smart-charge` | `SmartCharge` | plan computed on request from live state, departure plan and the geofence's rate schedule |
| PUT | `/api/v1/cars/:id/smart-charge` | `SmartCharge` | body see `SmartChargeSettings`; 400 `bad_request` / `confirmation_required`, 409 `car_control_disabled` / `commands_not_allowed` |
| GET | `/api/v1/stream` | SSE | `event: state`, `data: LiveEvent`; 15 s keep-alive comments; `Cache-Control: no-cache`, `X-Accel-Buffering: no`, never compressed |
| GET | `/api/v1/cars/:id/drives` | `Page<DriveSummary>` | `from,to,limit,cursor,geofence_id` newest first |
| GET | `/api/v1/cars/:id/drives/stats` | `DriveStats` | `from,to,bucket` (default `month`) |
| GET | `/api/v1/drives/:id` | `DriveDetail` | |
| GET | `/api/v1/cars/:id/charges` | `Page<ChargeSummary>` | `from,to,limit,cursor,geofence_id,kind,network` (`network` = a `NetworkKey`; filtered after classification, same cursor semantics) |
| GET | `/api/v1/cars/:id/charges/stats` | `ChargeStats` | `from,to,bucket` |
| GET | `/api/v1/cars/:id/charges/networks` | `ChargingNetworks` | `from,to,bucket` (default `month`); sessions starting in the window, all kinds |
| GET | `/api/v1/cars/:id/charges/networks/:key/curve` | `NetworkCurve` | `from,to`; `key` must match `^[a-z0-9_]{1,40}$` (400); a key with no sessions in the window → 200 with empty arrays |
| GET | `/api/v1/charges/:id` | `ChargeDetail` | |
| PATCH | `/api/v1/charges/:id` | `ChargeSummary` | body `{cost: number|null}`; marks `cost_source: "manual"` |
| GET | `/api/v1/charges/:id/price-suggestion` | `PriceSuggestion` | 404 when none |
| POST | `/api/v1/charges/:id/price-suggestion/accept` | `PriceSuggestion` | writes `cost` only if still NULL (else 409 `cost_already_set`); from pending/rejected/undone |
| POST | `/api/v1/charges/:id/price-suggestion/reject` | `PriceSuggestion` | from pending/undone; never writes `cost` |
| POST | `/api/v1/charges/:id/price-suggestion/undo` | `PriceSuggestion` | accepted/auto → `cost = NULL` only if it still equals `applied_cost` (else 409 `cost_changed`) |
| GET | `/api/v1/integrations/dcfc` | `DcfcSettings` | never contains the key |
| PUT | `/api/v1/integrations/dcfc` | `DcfcSettings` | body see `DcfcSettings`; `api_key`/`clear_key` → 409 `env_only` unless APERTURE_ALLOW_UI_SECRETS=true, then → `$APERTURE_STATE_DIR/secrets.age`; 409 `state_not_writable` / `encryption_key_missing` / `key_set_via_env` |
| POST | `/api/v1/integrations/dcfc/test` | `DcfcTestResult` | `GET /usage` upstream (not counted); 400 `dcfc_not_configured` / `dcfc_invalid_key` / `dcfc_plan_required`, 429 `dcfc_rate_limited`, 502 `dcfc_unavailable` |
| GET | `/api/v1/integrations/dcfc/status` | `DcfcStatus` | |
| POST | `/api/v1/integrations/dcfc/sync` | 202 `DcfcStatus` | starts a run now (new sessions + retries) in the background |
| GET | `/api/v1/ai/settings` | `AiSettings` | never contains the key |
| PUT | `/api/v1/ai/settings` | `AiSettings` | `api_key`/`clear_key` → 409 `env_only` unless APERTURE_ALLOW_UI_SECRETS=true, then → `$APERTURE_STATE_DIR/secrets.age`; 400 bad key/model/effort/cap/`egress_blocked` (local_url not internal); 409 `state_not_writable` / `encryption_key_missing` / `key_set_via_env` |
| GET | `/api/v1/ai/conversations` | `AiConversation[]` | newest first, ≤ 50 |
| GET | `/api/v1/ai/conversations/:id` | `AiConversationDetail` | |
| DELETE | `/api/v1/ai/conversations/:id` | 204 | deletes its messages; proposals and the audit log stay |
| POST | `/api/v1/ai/chat` | SSE `AiChatEvent` | body `{conversation_id?: string \| null, message: string (1..4000), car_id?: number \| null, timezone?: string \| null}`; pre-stream errors are JSON: 409 `ai_disabled`, 400 `ai_not_configured`, 409 `spend_cap_reached`, 404 conversation |
| GET | `/api/v1/ai/proposals` | `AiProposal[]` | `?status=pending` (default all), `?conversation_id=`; newest first, ≤ 100 |
| POST | `/api/v1/ai/proposals/:id/apply` | `AiProposal` | the **only** path that writes; 409 `proposal_not_pending` / `proposal_stale` / `proposal_expired` |
| POST | `/api/v1/ai/proposals/:id/dismiss` | `AiProposal` | pending → dismissed |
| POST | `/api/v1/ai/proposals/:id/undo` | `AiProposal` | applied → undone; 409 `not_undoable` / `proposal_stale` |
| GET | `/api/v1/ai/audit` | `AiAuditEntry[]` | newest first, ≤ 200 |
| GET | `/api/v1/ai/mcp/clients` | `McpClient[]` | |
| POST | `/api/v1/ai/mcp/clients` | 201 `McpClientCreated` | body `{name: string (1..60, no control characters, no "<" or ">": 400 invalid_request)}`; the token is never shown again |
| DELETE | `/api/v1/ai/mcp/clients/:id` | 204 | revokes (row kept for the audit trail) |
| POST / GET / DELETE | `/mcp` | MCP Streamable HTTP | see "MCP server" below; 404 `mcp_disabled` unless enabled |
| GET | `/api/v1/geofences` | `Geofence[]` | |
| POST | `/api/v1/geofences` | `Geofence` | body `GeofenceInput`; assigns geofence to drives/charges whose position is inside and which have none |
| PUT | `/api/v1/geofences/:id` | `Geofence` | body `GeofenceInput`; reassigns membership (clears rows no longer inside, sets rows now inside & unassigned) |
| DELETE | `/api/v1/geofences/:id` | 204 | nulls references first (same as TeslaMate) |
| POST | `/api/v1/geofences/impact` | `GeofenceImpact` | body `GeofenceInput & {id?: number}`; read-only preview |
| POST | `/api/v1/geofences/:id/recalculate-costs` | `RecalcResult` | body `{dry_run: boolean, only_empty: boolean, overwrite_manual?: boolean /* default false */}`; uses the schedule when enabled |
| GET | `/api/v1/geofences/:id/tariff` | `GeofenceTariff` | 404 `not_found` when none was saved |
| PUT | `/api/v1/geofences/:id/tariff` | `GeofenceTariff` | body `{enabled: boolean, schedule: RateSchedule}`; 400 on an invalid schedule. Enable records + clears TeslaMate's flat `cost_per_unit`/`session_fee`; disable restores them |
| DELETE | `/api/v1/geofences/:id/tariff` | 204 | restores the flat tariff if enabled, then deletes the schedule |
| POST | `/api/v1/geofences/:id/copy-to-teslamate` | `Geofence` | bodiless; synced mirror only: creates the Aperture-only geofence in TeslaMate and adopts TeslaMate's id (the returned `Geofence.id` may differ). 409 `geofence_sync_unavailable` (not a `synced` mirror), `geofences_read_only`, `already_in_teslamate`; 502 `teslamate_api_error` |
| POST | `/api/v1/tariffs/preview` | `TariffPreview` | body `{schedule: RateSchedule, from?: ISO, to?: ISO}` (default: the current local week, Mon 00:00 → next Mon; ≤ 31 days); read-only, validates |
| POST | `/api/v1/cars/:id/commands/:command` | `CommandResult` | **only registered when car control is enabled** (else 404). Body `CarCommandRequest`. See "Car control" |
| GET | `/api/v1/commands/log` | `CommandLogEntry[]` | newest first, `?limit=` (default 50, max 500), `?car_id=`; only registered when car control is enabled |
| GET | `/api/v1/insights/settings` | `InsightSettings` | |
| PUT | `/api/v1/insights/settings` | `InsightSettings` | body `Partial<InsightSettings>`; 400 on out-of-range values; updates the EIA/ECB egress switches and wakes the fuel sync |
| GET | `/api/v1/insights/fuel` | `FuelStatus` | `car_id` (optional) resolves `vehicle`; never contains the EIA key |
| PUT | `/api/v1/insights/fuel` | `FuelStatus` | body `{eia_api_key?, clear_eia_key?}`; 409 `env_only` unless APERTURE_ALLOW_UI_SECRETS=true, then key → `$APERTURE_STATE_DIR/secrets.age`; 400 invalid key; 409 `state_not_writable` / `encryption_key_missing` / `key_set_via_env` |
| POST | `/api/v1/insights/fuel/sync` | 202 `FuelStatus` | fetches now (ignores the once-a-day limit) in the background |
| GET | `/api/v1/cars/:id/insights/battery` | `BatteryHealth` | |
| GET | `/api/v1/cars/:id/insights/vampire` | `VampireDrain` | `from,to` (periods starting in the window) |
| GET | `/api/v1/cars/:id/insights/energy` | `EnergyBreakdown` | `from,to` |
| GET | `/api/v1/cars/:id/insights/savings` | `Savings` | `from,to` |
| GET | `/api/v1/cars/:id/insights/recap` | `Recap` | exactly one of `year=YYYY` or `month=YYYY-MM` (UTC) |
| GET | `/api/v1/cars/:id/trips` | `{ items: TripSummary[] }` | `from,to`; newest first (no pagination: trips are few) |
| GET | `/api/v1/trips/:id` | `TripDetail` | `id` = first drive id; 404 when that drive does not start a trip |
| GET | `/api/v1/cars/:id/vehicle` | `VehicleReport` | offline decode + spec + checks; when `nhtsa_vin_decode` is on and nothing is cached, decodes once via NHTSA (cached permanently) |
| PUT | `/api/v1/cars/:id/vehicle` | `VehicleReport` | body `{delivery_date: "YYYY-MM-DD" \| null}` (warranty start override; null = earliest TeslaMate data) |
| GET | `/api/v1/cars/:id/vehicle/recalls` | `RecallList` | `enabled: false, items: []` while `nhtsa_recalls` is off; else NHTSA by make/model/year, cached 24 h |
| GET | `/api/v1/vehicle/settings` | `VehicleSettings` | |
| PUT | `/api/v1/vehicle/settings` | `VehicleSettings` | body `Partial<VehicleSettings>`; updates the egress guard immediately |
| GET | `/api/v1/cars/:id/places/search` | `PlaceHit[]` | `q` (≤ 100 chars; empty = most visited); geofences + TeslaMate `addresses` this car drove to; ≤ 10, local only |
| GET | `/api/v1/cars/:id/range` | `RangePrediction` | destination: exactly one of `lat`+`lon` (+ optional `label`), `geofence_id`, `address_id`, `drive_id` (its end point); optional `origin_lat`+`origin_lon`, `start_soc` (1..100), `temp_c` (−40..55), `round_trip` (bool), `reserve_pct` (0..50, default 10), `climate` (bool, default true), `detour` (1.0..2.0, default 1.25) |
| GET | `/api/v1/cars/:id/parking/stays` | `{ items: ParkingStay[] }` | `from,to` (stays overlapping the window), `limit` (default 100, ≤ 500); newest first. "Where was I parked on <date>": pass the local day as `from`/`to` |
| GET | `/api/v1/cars/:id/parking/heatmap` | `ParkingHeatmap` | `from,to,resolution (6..11, default 9)`; hours parked per H3 cell, hidden geofences left out |
| GET | `/api/v1/cars/:id/parking/spots` | `{ items: ParkingSpot[] }` | `from,to,limit` (default 10, ≤ 50); by total time, hidden geofences left out |
| GET | `/api/v1/parking/settings` | `ParkingSettings` | |
| PUT | `/api/v1/parking/settings` | `ParkingSettings` | body `Partial<ParkingSettings>`; 400 on out-of-range values, 422 on unknown fields |
| GET | `/api/v1/integrations/notifications` | `NotificationSettings` | never contains the URL path or token |
| PUT | `/api/v1/integrations/notifications` | `NotificationSettings` | `url`/`clear_url`/`token`/`clear_token` → 409 `env_only` unless APERTURE_ALLOW_UI_SECRETS=true, then → `$APERTURE_STATE_DIR/secrets.age`; 400 `bad_request` (invalid URL) / `egress_blocked` (not on the private network), 409 `state_not_writable` / `encryption_key_missing` / `set_via_env` |
| POST | `/api/v1/integrations/notifications/test` | `NotificationTestResult` | sends one test message; 400 `notify_not_configured`, 502 `notify_failed` |
| GET | `/api/v1/integrations/tesla` | `TeslaFleetSettings` | never contains a token |
| PUT | `/api/v1/integrations/tesla` | `TeslaFleetSettings` | body see `TeslaFleetSettings`; `token`/`clear_token` → 409 `env_only` unless APERTURE_ALLOW_UI_SECRETS=true, then → `$APERTURE_STATE_DIR/secrets.age`; 400 bad value / token for `none`; 409 `state_not_writable` / `encryption_key_missing` / `key_set_via_env` |
| POST | `/api/v1/integrations/tesla/test` | `TeslaFleetTestResult` | `GET /api/1/vehicles` at the provider (1 call); 400 `tesla_not_configured` / `tesla_invalid_token` / `egress_blocked`, 429 `tesla_rate_limited`, 502 `tesla_unavailable` |
| GET | `/api/v1/integrations/tesla/status` | `TeslaFleetStatus` | |
| POST | `/api/v1/integrations/tesla/sync` | 202 `TeslaFleetStatus` | body `{backfill?: boolean}` (true restarts the backfill from `backfill_from`); charging history + FSD history now, in the background; 400 `tesla_not_configured` |
| POST | `/api/v1/integrations/tesla/rematch` | `TeslaRematchResult` | re-matches stored sessions (no network); applies costs per the settings |
| GET | `/api/v1/integrations/tesla/sessions` | `{ items: TeslaChargingSession[] }` | `?status=`, `?limit=` (default 50, max 500); newest first |
| GET | `/api/v1/setup` | `SetupStatus` | first-run state; see "Data source: MyTeslaMate (TeslaMateApi mirror)" |
| GET | `/api/v1/mirror` | `MirrorStatus` | present in every mode |
| POST | `/api/v1/mirror/sync` | 202 `MirrorStatus` | 404 `not_found` while no mirror is configured, 409 `busy` |
| POST | `/api/v1/mirror/test` | `MirrorTestResult` | body `MirrorConfigInput` (`reset` ignored); dry run (`/cars` + `/globalsettings`), stores nothing; upstream failures are 200 `ok: false`; 400 `invalid_request` / `egress_blocked` (self-hosted URL not on the private network); strict rate limit |
| PUT | `/api/v1/mirror/config` | `MirrorStatus` | body `MirrorConfigInput`; runs the test first (400 `mirror_test_failed`); switches to mirror mode without a restart; 409 `set_via_env` / `teslamate_mode` / `no_app_database` / `mirror_not_empty` (another instance's data: resend with `reset: true`) / `busy` / `not_a_mirror_database` / `encryption_key_missing` / `state_not_writable`; strict rate limit |
| DELETE | `/api/v1/mirror/config` | `MirrorStatus` | UI-saved config only (409 `set_via_env`): stops syncing and forgets the URL, user and token; the mirrored data stays |
| GET | `/api/v1/connectivity` | `Connectivity` | every provider, status, vehicles, mirror counts |
| POST | `/api/v1/connectivity/rivianmate/sync` | 202 `Connectivity` | wakes the RivianMate mirror now (background); 400 `rivianmate_not_configured` |
| GET | `/api/v1/drives/:id/fsd` | `DriveFsd` | |
| GET | `/api/v1/cars/:id/insights/fsd` | `FsdSummary` | `from,to` (drives starting in the window) |
| GET | `/api/v1/cars/:id/heatmap` | `Heatmap` | `from,to,drive_ids=1,2,3,resolution (6..11),metric` |
| GET | `/api/v1/drivers` | `Driver[]` | active first, then name |
| POST | `/api/v1/drivers` | 201 `Driver` | body `DriverInput` |
| PUT | `/api/v1/drivers/:id` | `Driver` | body `DriverInput`; 404 unknown |
| DELETE | `/api/v1/drivers/:id` | 204 | 409 `driver_has_assignments` when it has any (deactivate instead) |
| POST | `/api/v1/drivers/:id/clock-in` | 201 `DriverAssignment` | body `ClockInInput`; 404 unknown driver/car, 409 `driver_inactive` / `driver_clocked_in` (open assignment exists) / `car_in_use` (the car has an assignment overlapping `[at, ∞)`) |
| POST | `/api/v1/drivers/:id/clock-out` | `DriverAssignment` | body `ClockOutInput` (optional); 400 when `at` <= start, 409 `not_clocked_in` |
| GET | `/api/v1/drivers/assignments` | `{ items: DriverAssignment[] }` | `driver_id,car_id,from,to,limit` (default 50, max 500); newest start first; assignments overlapping the window |
| POST | `/api/v1/drivers/assignments` | 201 `DriverAssignment` | body `AssignmentInput` (manual backfill); 404 unknown driver/car, 409 `assignment_overlap` (same car or same driver, open assignments count as running to infinity) |
| DELETE | `/api/v1/drivers/assignments/:id` | 204 | 404 unknown |
| GET | `/api/v1/cars/:id/driver` | `CarDriver` | `at` (ISO, default now); who was driving then |
| GET | `/tiles/:name.pmtiles` | bytes | Range requests; name must match `[a-z0-9_-]+` |
| GET | `/*` | SPA | `index.html` fallback for client routes |

## Implementation notes (backend, binding)
- `POST /geofences` returns **201**.
- Names people type (geofence names, MCP client names) reject `<` and `>` with 400 `invalid_request` ("must not contain < or >"),
  in the API and in Ion's geofence proposals. Defence in depth: responses are JSON and the UI renders text, so nothing
  is ever interpreted as markup; this also keeps stored-XSS probes (ZAP 40014) from being stored at all.
- Geofence PUT/DELETE: rows that leave a fence are moved to the nearest *other* containing geofence, else set to NULL (TeslaMate's own behaviour).
- Geofence writes in a synced mirror (`MirrorStatus.geofences` `synced` / `synced_read_only`; see "Data source:
  MyTeslaMate" → Geofences) cover `POST`/`PUT`/`DELETE /geofences`, `PUT`/`DELETE /geofences/:id/tariff` and Ion's
  geofence proposals (apply and undo): a change to a TeslaMate geofence goes to the TeslaMateApi first and is kept
  locally only when that succeeds. Errors: 409 `geofences_read_only` (writes are off upstream), 502
  `teslamate_api_error` (any other upstream failure; short message, nothing changed locally), 400 `invalid_request`
  for a TeslaMate geofence with `radius ≥ 5000` (TeslaMate's limit).
- Free supercharging applies when the session's `fast_charger_type` starts with `Tesla` and `car_settings.free_supercharging` is on.
- Time-of-use pricing (`backend/src/tariff/`, the shared model also used by charge scheduling):
  - Storage: `aperture.geofence_tariffs(geofence_id PK, schedule jsonb, enabled, enabled_at, saved_flat jsonb, updated_at)`
    (no FK into TeslaMate's tables; the row is deleted with its geofence).
  - Enable (one transaction, geofence row locked): record TeslaMate's flat `billing_type`/`cost_per_unit`/`session_fee` in
    `saved_flat` (unless already recorded), then set `cost_per_unit = session_fee = NULL` so TeslaMate stores no
    conflicting cost (it writes NULL, or 0 for free Supercharging). Disable/delete: restore `saved_flat`. A geofence PUT
    while the schedule is enabled stores the flat fields in `saved_flat` instead of on the geofence.
  - Session cost: free Supercharging first (0). Otherwise the session `[start_date, end_date]` is split at every rate change
    (rule boundaries, month changes, DST transitions); `charges.charge_energy_added` deltas between samples (negative
    deltas → 0) are spread over each sample interval by time and scaled so their sum is `max(energy_used, energy_added)`
    (TeslaMate's billed energy; no samples → spread evenly over the session). Each kWh is priced at the rate in force when
    it was added; per-minute rates use the minutes inside the segment; `free` is 0; `session_fee` is added once. Total
    rounded to cents.
  - Writes: `charging_processes.cost` plus `aperture.cost_sources(source = 'schedule', cost)`. A cost whose source is
    `manual` (and still equals the manual value) is never overwritten unless `overwrite_manual: true` (flat mode too).
  - In a synced mirror, enabling/disabling/deleting a schedule on a TeslaMate geofence writes the changed
    `billing_type`/`cost_per_unit`/`session_fee` to the TeslaMateApi first (see "Data source: MyTeslaMate" → Geofences).
  - Background job (every 5 min, and right after a schedule is enabled): finished sessions in geofences with an enabled
    schedule, `cost IS NULL`, ending after `enabled_at`. Older sessions are priced only through `recalculate-costs`.
  - DCFC Tracker skips sessions in geofences with an enabled schedule.
- Error codes: `teslamate_api_error` (502: a synced mirror's TeslaMateApi refused or failed a geofence write), `geofences_read_only` (409), `schema_mismatch` (503, see "TeslaMate schema check"), `unauthorized` (401, also for users outside the allowlist), `csrf` (403), `bad_request` (400, e.g. login when not in password mode), `too_many_requests` (429 login throttle), `not_found` (404), `egress_blocked` (400: a saved notification/webhook/TeslaMateApi URL is not an allowed private Docker-network address, see docs/NETWORK.md).
- Outbound HTTP (backend only) goes through `backend/src/egress.rs`. External: `dcfctracker.com`, opt-in `api.eia.gov` / `www.ecb.europa.eu` (fuel prices / exchange rates), the selected AI provider (`api.anthropic.com` | `api.openai.com` | `generativelanguage.googleapis.com`; no custom base URL), `<team>.cloudflareaccess.com`, the selected Tesla Fleet provider (see "Tesla Fleet connection"), HTTPS:443 only, each only when its feature is configured. The `local` AI provider is internal. Internal (ntfy/webhook, TeslaMateApi): RFC 1918 / `fd00::/8` only (plus `100.64.0.0/10` with `APERTURE_EGRESS_ALLOW_TAILNET=1`). URLs that users save for internal services are checked with `egress::validate_internal_url` before they are stored.
- In password mode `Me.user` is `"admin"`.
- The SPA's static assets are served without auth; `/api/*` (except `health` and `auth/login`) and `/tiles/*` require it.
- TeslaMate ≥ 2.x publishes navigation as a JSON `active_route` topic; the backend parses it into the flat `active_route_*` fields.
- Env: `APERTURE_NO_MIGRATE=1` skips creating the `aperture` schema (in-memory settings) and the one-time copy
  described in "Aperture's database". Tailscale auth on a non-loopback bind needs `APERTURE_TRUSTED_PROXIES` (the tailscale sidecar's address; the header is then accepted only from that socket peer) or `APERTURE_ALLOW_NON_LOOPBACK=1` (`none` always needs loopback).
  `cloudflare_access`, `pangolin` and `proxy_header` bind non-loopback by design and are protected as described below.
- Cache headers: `/api/*` → `no-store` (SSE: `no-cache`); `index.html` / SPA fallback → `no-store`;
  hashed `/assets/*` → `public, max-age=31536000, immutable`; `/tiles/*` → `private, max-age=3600, no-transform`
  (Range-served, never compressed, never stored by shared caches).
- Tesla Fleet connection (`backend/src/fleet/`; optional, off by default):
  - Providers (`TeslaFleetSettings.provider`): `myteslamate` (`api.myteslamate.com`, static API token), `teslemetry`
    (`api.teslemetry.com`, static API token; REST + SSE on the same host), `tesla_na` / `tesla_eu` / `tesla_cn` (Tesla
    Fleet API directly with the user's own developer app: `fleet-api.prd.{na,eu}.vn.cloud.tesla.com` /
    `fleet-api.prd.cn.vn.cloud.tesla.cn`; token refresh at `fleet-auth.prd.vn.cloud.tesla.com`, China `auth.tesla.cn`).
    Charging history works with every provider; FSD miles only with Teslemetry. MyTeslaMate's streaming is never used
    (it would take over TeslaMate's own stream).
  - Egress: `egress::select_fleet_provider` is set at startup and on every settings change (`none` → nothing reachable);
    API calls (and the Teslemetry SSE) use `egress::external(Purpose::TeslaFleet(p))`, Tesla-direct token refresh uses
    `egress::external(Purpose::TeslaFleetAuth(p))`. HTTPS:443 only, certificates always verified. Ultra Secure Mode (internet
    access off) blocks all of it; the settings and status say so.
  - Secrets (env, then `_FILE`, win over `secrets.age`, never in the DB, never returned (not even last4), never logged; env-only unless APERTURE_ALLOW_UI_SECRETS):
    `APERTURE_MYTESLAMATE_TOKEN`, `APERTURE_TESLEMETRY_TOKEN`, `APERTURE_TESLA_REFRESH_TOKEN` (Tesla direct). Tesla refresh
    tokens are single-use: every refresh writes the new one to `secrets.age` atomically (temp file + rename, 0600) before the
    new access token is used, under one mutex (no concurrent refreshes). The access token lives in memory only. When the seed
    comes from the env var, the rotated token is stored in `secrets.age` together with `APERTURE_TESLA_REFRESH_SEED` (a
    sha256 prefix of the env value); it is used only while the env value is unchanged, so a new env value always wins.
    Refresh: `POST /oauth2/v3/token` form `grant_type=refresh_token&client_id&refresh_token`.
  - Charging history: `GET /api/1/dx/charging/history?vin&startTime&endTime&pageNo&pageSize=50&sortBy=chargeStartDateTime&sortOrder=ASC`
    per TeslaMate car VIN, `response.data[]` until `hasMoreData` is false. Field names are provisional (Tesla publishes no
    schema): items are parsed leniently (`sessionId`, `chargeStartDateTime`, `chargeStopDateTime`, `siteLocationName`,
    `country`, `state`, `postalCode`, `billingType`, `fees[]` {`feeType`, `currencyCode`, `pricingType`, `uom`, `rateBase`,
    `usageBase`, `totalDue`}, `invoices[]` {`contentId`}); an unknown shape is logged with its key names only (never
    values) and skipped. The raw item (minus `vin`) is stored for re-matching. Backfill from `backfill_from` (default 2
    years), ≤ 20 pages per run; then a daily sync from `synced_through − 7 days`. Each REST call counts towards
    `daily_call_cap`; a 429 sets `retry_after` (from `Retry-After`, default 1 h) and stops the run.
  - Storage: `aperture.tesla_charging_sessions(id text PK, car_id, start_at, end_at, site_name, location, total, currency,
    energy_kwh, minutes, fees jsonb, raw jsonb, has_invoice, charge_id, score, status, applied_cost, fx jsonb,
    prev_cost, prev_source, fetched_at, updated_at)`.
  - Matching (pure, `fleet/matcher.rs`): candidates are the car's finished TeslaMate sessions overlapping the bill's
    `[start − 10 min, end + 10 min]`. Score = 0.5 × time (overlap ÷ the shorter session, minus start offset) + 0.25 ×
    place (token overlap of the bill's site/location with the session's address and geofence name; 0.5 when either side
    is empty) + 0.25 × energy (bill kWh vs `max(energy_used, energy_added)`; 0.5 when unknown); AC sessions × 0.5.
    Best ≥ 0.55 and ≥ 0.1 ahead of the runner-up → matched; else `ambiguous` (or `unmatched` below 0.55). A charge is
    matched to at most one bill (the first one matched keeps it).
  - Applying: the bill total in `AppSettings.currency` (same currency, or converted with ECB rates when
    `InsightSettings.ecb_enabled`; else `needs_fx`) is written to `charging_processes.cost` with
    `aperture.cost_sources(source = 'tesla')`, the previous cost/source kept in `prev_cost`/`prev_source`. Precedence:
    the Tesla bill replaces TeslaMate, geofence, schedule and DCFC costs, never a manual one unless `overwrite_manual`.
    DCFC Tracker skips sessions with a Tesla bill; geofence recalculation leaves `tesla` costs alone (like manual ones)
    unless `overwrite_manual: true`.
  - FSD (Teslemetry, `fsd_enabled`): once per car (retried daily) Aperture adds `SelfDrivingMilesSinceReset`
    (`interval_seconds: 1`, `minimum_delta: 1`) and `MilesSinceReset` (`interval_seconds: 60`, `minimum_delta: 1`) to its own
    streaming fields (`PATCH /api/config/{vin}`; merged with other subscribers) and turns on Teslemetry's recording of both
    (`PATCH /api/config/{vin}/record`, `interval_seconds: 60`). Live: `GET /sse/{vin}?topics=data&cursor=` while TeslaMate
    reports the car `driving` (and 10 min after), one long-lived connection per car through
    `egress::external_stream` (no total timeout, closed after 90 s without data); a dropped connection resumes from the
    last `cursor`, with backoff (5 s doubling to 5 min) after failures or connections shorter than 10 s. Gaps: `GET /api/1/vehicles/{vin}/telemetry/history?fields=SelfDrivingMilesSinceReset;MilesSinceReset&cursor=`
    every 30 min and after each drive. Values are stored with their vehicle `createdAt` in
    `aperture.fsd_samples(car_id, ts, miles, total_miles, source)`, PK `(car_id, ts)`.
  - Attribution (pure, `fleet/fsd.rs`): each counter step (`Δ = v − v_prev`; a decrease is a reset, `Δ = v`) is attributed to
    the drive whose `[start − 1 min, end + 3 min]` contains its `createdAt`. FSD % uses the `MilesSinceReset` delta of the
    same window as the denominator when it is ≥ the FSD delta, else the drive distance. Map segments: from each step
    walk back along the drive path by `Δ × 1.609 km` (not before the previous step or the drive start).
- DCFC Tracker (PLAN.md §5b):
  - Key: env `APERTURE_DCFC_API_KEY` (source `env`, read-only in the UI) beats `$APERTURE_STATE_DIR/secrets.age`
    (default `/data/state`; source `settings`). The file is a strict `KEY=VALUE` overlay, written atomically with mode 0600,
    reloaded on save (no restart). The key is never stored in the database, returned, or logged; keys must match `dcfc_[A-Za-z0-9_-]+`.
  - Only the backend calls `https://dcfctracker.com/api/v1`, and only when a key is configured; the CSP stays `'self'`.
  - Matching: DC sessions (fast charger, or no AC phases) with `cost IS NULL`, finished, and no priced geofence. `GET /stations`
    with a ±400 m bbox around the session (position rounded to 0.001°; cached 24 h), keep stations ≤ 150 m (haversine), rank by
    distance (30 m buckets), then network ≈ `fast_charger_brand`/`fast_charger_type`, then `maxPowerKw ≥ peak`; `GET /stations/{id}`
    (cached 24 h) for the best ≤ 3 candidates until one has a price.
  - Price: newest `priceHistory` snapshot captured ≤ session start (connector match preferred), else current `pricing` with the
    time-of-use `schedule` evaluated per minute of the session in the site `timeZone` (time-weighted), else `flatRate`, else the
    station's `pricePerKwh`. Member track/snapshots only when `use_member_rate` and the network is Tesla.
    Cost = rate × max(energy_used, energy_added) (kWh) or rate × duration_min (minute), + `sessionFee`, rounded to cents.
  - Auto mode writes `charging_processes.cost` in the same transaction as the suggestion, only if still NULL. Auto requires
    currency USD, or ECB conversion enabled (`InsightSettings.ecb_enabled`); otherwise suggestions only. With ECB on and a
    non-USD currency, the USD cost is converted with the ECB rate of the session day (newest ≤ that day, ≤ 7 days back) and
    stored as `converted`; a session without a usable rate is only suggested.
  - Background job: every 15 min when enabled and configured (≤ 25 sessions/run, sequential, single in-flight request, stops when
    < 100 requests remain today), nightly retry (03:00 UTC) of sessions that found no price (≤ 5 attempts). 429 honours `Retry-After`.
- Ion (PLAN.md §5e):
  - Providers (one Rust trait, `backend/src/ai/providers/`): **Anthropic** (default; Messages API), **OpenAI** (Responses
    API, `store: false`, reasoning items passed back), **Google Gemini** (`streamGenerateContent?alt=sse`, thought
    signatures passed back on their parts), **Local** (OpenAI-compatible Chat Completions, e.g. Ollama / LM Studio).
  - Keys: `APERTURE_ANTHROPIC_API_KEY`, `APERTURE_OPENAI_API_KEY`, `APERTURE_GEMINI_API_KEY`, `APERTURE_LOCAL_AI_API_KEY`
    (optional) in the process env (source `env`) beat `secrets.age` (source `settings`), exactly like the DCFC key. Never
    stored in the DB, returned (not even `last4`), or logged.
  - Egress: only through the egress guard. Cloud providers use `egress::external(Purpose::AiProvider(p))` with their fixed
    host (no configurable base URL); Local uses `egress::internal` (private addresses only; `local_url` is checked with
    `egress::validate_internal_url` on save). `egress::select_ai_provider` is set at startup and on every settings change,
    so only the selected provider is reachable, and none while Ion is off.
  - Anthropic request: the selected model, `stream: true`, `max_tokens: 16000`, `thinking: {type: "adaptive"}`,
    `output_config: {effort}`, `tool_choice: {type: "auto"}`, every tool `strict: true` (`additionalProperties: false`,
    every property `required`, optional values nullable), tools sorted by name, `fallbacks: "default"` + beta
    `server-side-fallback-2026-07-01` (Opus 5.5 / Sonnet 5.5; Haiku 5.5 has no server-side fallback), `anthropic-version:
    2026-10-21`. Never `temperature`, `top_p`, `top_k`, `budget_tokens` or `thinking.type = "disabled"`. Prompt caching: a
    `cache_control` breakpoint on the static system prompt (caches tools + system) and one on the last message block.
    OpenAI: `instructions`, strict function tools, `reasoning.effort`, `max_output_tokens`. Gemini: `systemInstruction`,
    `functionDeclarations` (OpenAPI-subset schema), `toolConfig.functionCallingConfig.mode: AUTO`, `thinkingLevel`
    (Gemini 3+). Local: conservative Chat Completions fields only.
  - The current time, the user's time zone and the car's live state go in the **user turn**, never the system prompt.
    Conversations are stored in one canonical (Anthropic-shaped) form; provider-specific data (Anthropic thinking and
    `fallback` blocks, OpenAI reasoning items, Gemini thought signatures) is kept and sent back unchanged to its provider.
  - Agent loop: ≤ 12 model calls per user message; all tool results of one assistant turn go back together (one user
    message / one Gemini turn; `is_error` for failed tools). The month-to-date spend is checked before every call.
    Spend = usage × the provider's price table (input, output, cached input; Anthropic cache writes 1.25 × input), summed
    over `usage.iterations` after an Anthropic fallback. Models without a known price (local / custom ids) are recorded
    with `priced = false` and cannot be counted by the cap (the UI says so). `refusal`: the turn is discarded and an `error`
    event `refusal` is sent. `max_tokens` with an unfinished tool call is discarded the same way; otherwise the text is
    kept and a `notice` is sent.
  - Privacy: unless `share_precise_locations`, tool results round coordinates to 0.01° (~1 km), reduce addresses to the
    city, cap heat-map cells at H3 resolution 7, and never include VINs or drive paths.
  - Tools (`backend/src/ai/tools/`, one registry shared by chat and MCP). Read: `get_live_state`, `list_cars`,
    `search_drives`, `search_charges`, `get_drive_stats`, `get_charge_stats`, `get_charging_networks` (per-network stats
    without stations), `get_heatmap_summary`, `list_geofences`,
    `get_geofence_schedules`,
    `list_dcfc_suggestions`, `compare_periods`, `explain_drive_efficiency`, `get_smart_charge_plan`,
    `list_tesla_charges` (Tesla-billed sessions and their match), `get_fsd_summary` (FSD miles per period and drive,
    always labelled as an approximation), and the insights `get_battery_health`,
    `get_vampire_drain`, `get_energy_breakdown`, `get_savings`, `get_cost_savings` (period `YYYY` | `YYYY-MM` |
    `last_30_days` | `all`), `list_trips`, `get_recap`, and the vehicle tools
    `get_vehicle_profile` and `get_charging_advice` (decoded model info only, never the VIN), and `can_i_make_it`. Proposal-only (they write
    nothing): `propose_charge_cost`, `propose_geofence` (create/update/delete), `propose_geofence_schedule` (set, enable
    or disable a geofence's time-of-use schedule; apply-only, not undoable), `accept_dcfc_suggestion`,
    `propose_departure_plan`, `propose_smart_charge_plan` (apply-only), and `propose_car_command`, which exists **only** in `car-control` builds with
    `APERTURE_CAR_CONTROL=on` (otherwise it is not in the tool list at all).
  - A proposal is stored in `aperture.ai_proposals`; only `POST /ai/proposals/:id/apply` (user session + `X-Aperture`)
    executes it, through the same service functions as the normal endpoints, in one transaction with an
    `aperture.ai_audit` row, after checking the target still matches `before` (else 409 `proposal_stale`). Car commands
    run through `CarControl::execute` (allowlist, rate limit, command log with `via: "agent"`). Pending proposals expire
    after 7 days. Undo: charge cost, geofence create/update/delete (undoing a delete re-creates the geofence with a new id),
    DCFC accept, departure plan. `smart_charge_plan` is apply-only (no undo): it sets `SmartChargeSettings.enabled` and,
    when given, the departure plan's `time` / `target_soc`; it never turns automation on.
  - Storage: `aperture.ai_conversations`, `ai_messages` (canonical content), `ai_proposals`, `ai_audit`, `ai_usage`, `mcp_clients`.

## MCP server

`/mcp` serves the [Model Context Protocol](https://modelcontextprotocol.io) over Streamable HTTP (official Rust SDK `rmcp`,
stateless, JSON responses). It exposes the same tool registry as Ion: write tools only create proposals that the
user applies in the UI. See `integrations/claude-skill/aperture/README.md` for client setup.
- Off unless `AiSettings.mcp_enabled` (404 `mcp_disabled`). It is inbound only and needs no AI provider or key.
- Auth: `Authorization: Bearer apmcp_…` per client, created in Settings (only an argon2 hash is stored; the last-used
  time is kept; revoked or unknown tokens get 401 with `WWW-Authenticate: Bearer`). The normal auth layer still applies
  first (the `Tailscale-User-Login` of `tailscale serve`, Cloudflare Access, the SSO proxy). In `password` mode the
  bearer token stands in for the session cookie on `/mcp` only. `/mcp` is exempt from the `X-Aperture` CSRF header
  (a bearer token is never sent automatically by a browser) and rejects requests that carry a browser `Origin` header.

- "Can I make it?" (`backend/src/range/`; pure model in `range/model.rs`, route heuristics in `range/route.rs`):
  - Read-only, offline. Inputs: the car's drives (`DriveSummary`), the elevation of drive start/end positions, DC charges,
    geofences, `addresses` and live state (MQTT, else the DB fallback). No routing, geocoding or weather API.
  - Origin: `origin_lat/lon`, else the live position, else the last drive's end. Start SoC: `start_soc`, else live
    `battery_level` (400 `no_soc` when unknown). Outside temperature: `temp_c`, else live `outside_temp`, else the median
    `outside_temp_avg` of the last 10 drives.
  - Route match: past drives (≥ 1 km) whose start is within `r` of the origin and end within `r` of the destination,
    `r = clamp(5 % of the straight-line distance, 0.5, 3) km`; the reverse direction also matches (ascent/descent swapped).
    Best = smallest summed endpoint offset, ties → newest. Distance = median of the matches; ascent/descent from the best
    match that has them. Otherwise distance = straight line × `detour` (default 1.25), `route.source = "estimate"`, and
    the net elevation is the difference between the drive-endpoint elevations nearest (≤ 1 km) to origin and destination.
  - Speed: median average speed of the matches, else 35 km/h (< 10 km), 55 km/h (< 40 km), 90 km/h.
  - Climate power (kW) at outside temperature `t`: `min(4, 0.12 × max(0, 18 − t) + 0.08 × max(0, t − 24))` while driving
    (`climate=false` → 0).
  - Elevation (kWh): `mass × 9.81 × ascent / 0.9 / 3.6e6` (drivetrain) minus `regen_fraction × mass × 9.81 × descent / 3.6e6`.
    Mass by `cars.model`, else the vehicle profile's VIN model code: 3 1850, Y 2050, S 2200, X 2450, Cybertruck 3100 kg (else 2000) + 80 kg driver. `regen_fraction` is learned by least squares
    from drives with ≥ 30 m descent (≥ 5 drives, clamped 0..0.9), else 0.6.
  - Base Wh/km: each drive's energy is first adjusted by removing its climate (at `outside_temp_avg`) and elevation
    energy; then speed bands (10 km/h by average speed) and temperature bands (5 °C) are distance-weighted:
    `base = speed_band × temp_band / overall` (a band needs ≥ 10 km of drives, else the nearest band with data, else
    overall). No usable drives: `cars.efficiency` × 1000 × 1.1, else the vehicle profile's `rated_wh_km` × 1.1, else 160 Wh/km.
  - Energy (one leg) = `base × km / 1000 + climate_kw × hours + elevation_kwh`; a return leg swaps ascent/descent.
    Spread: distance-weighted P10/P90 of `actual / predicted` over drives ≥ 5 km (≥ 8 drives, clamped to
    [0.6, 1] and [1, 1.6]), else [0.9, 1.15]. SoC uses `Car.battery_capacity_kwh` (charging-history estimate), else the vehicle profile's nominal `usable_kwh`, else 75 kWh.
  - Verdict: `yes` when the pessimistic final SoC (P10; back at the origin when round trip) is ≥ `reserve_pct`;
    `tight` when only P50 is; `charge_first` when `min_departure_soc ≤ 100`; else `stop_needed`. Headlines:
    "Yes, with ~N% left", "Probably, with ~N% left", "Charge to M% first" (M = min_departure_soc rounded up to 5 %),
    "Needs a charging stop". `min_departure_soc = ceil(reserve + P90 energy / capacity × 100)`.
  - Chargers: DC sessions grouped by geofence (else 0.005° grid), within `clamp(35 % of the distance, 20, 80)` km of the straight line from
    origin to destination, ordered by `along_km`.
  - Ion tool `can_i_make_it(car_id, destination, start_soc, outside_temp_c, round_trip, reserve_pct)`: destination is
    a geofence name, part of a past address, or `"lat,lon"`; the result passes through the privacy scrubber.
- Parking history (`backend/src/parking/`):
  - Stays come from consecutive drives of the car (`drives` only, no `positions` scan): `start` = the drive's `end_date`,
    `end` = the next drive's `start_date` (the last stay is open: `end: null`, hours up to now). Stays shorter than
    `min_stay_minutes` are dropped. Location = the arriving drive's end position and `Place`.
  - `soc_lost` = arriving end SoC − next start SoC + Σ (end − start SoC) of charges that start inside the stay.
    `awake_pct` from `states` like Insights' vampire drain; `sentry_likely` is a heuristic only.
  - Heat map: hours per H3 cell of the stay location (open stays count up to now). Spots group by geofence, else by the
    H3 resolution-10 cell; label = geofence name, else the most common address.
  - Privacy: stays whose geofence (or position inside the fence's radius) is in `hidden_geofence_ids` are left out of
    the heat map and spots (`hidden_stays` counts them); the stay list still shows them.
- Insights (PLAN.md §5c):
  - Read-only, computed in Rust from `drives`, `charging_processes`, `charges` (last sample per session via the
    `(charging_process_id, date)` index), `states` and, for a trip path only, `positions` by `drive_id` (indexed, streamed,
    strided to ≤ 3000 points). No full scans of `positions`.
  - Drive energy is `(start − end rated range) × cars.efficiency`, like `DriveSummary.energy_kwh`.
  - Trip ids are the first drive's id; changing `trip_gap_hours` / `trip_min_km` can change which trips exist.
- Vehicle profile (PLAN.md §5f):
  - `backend/src/vehicle/`: `vin.rs` (offline decoder, check digit), `specs.rs` + `specs.json` (reviewed spec table,
    sources per row), `nhtsa.rs` (opt-in clients), `analysis.rs` (advice, charging curve, efficiency, warranty).
    Service API for other features: `vehicle::profile(pool, car_id) -> Option<VehicleProfile>` (offline: reads the
    cached NHTSA decode only, never the network).
  - Spec matching: `cars.model` or VIN position 4, and the model year (VIN position 10, else NHTSA) are required; VIN
    positions 7/8, `trim_badging` and `marketing_name` narrow the row. No year → no spec (battery health then falls back
    to the estimate).
  - NHTSA: only `egress::external(Purpose::NhtsaVpic | NhtsaRecalls)`. `egress::set_public_data_enabled` follows
    `VehicleSettings` at startup and on every change, so a disabled lookup is blocked by the guard. VIN decodes are cached
    in `aperture.vehicle_vin_decodes` (keyed by sha256 of the VIN; the VIN itself is not stored), recalls in
    `aperture.vehicle_recalls` for 24 h. The VIN is never logged, never sent to Ion/MCP (tools get the decoded model
    only) and never returned unmasked; recalls send `make=TESLA`, the model name and the year only.
- Fuel prices and exchange rates (opt-in egress, `backend/src/fuel/`):
  - Clients: only `egress::external(Purpose::EiaFuel)` and `egress::external(Purpose::EcbFx)`, built per fetch.
    `egress::set_public_data_enabled` is called with `eia_enabled` / `ecb_enabled` whenever InsightSettings load or
    change, so a disabled source can't be contacted. Both default to off.
  - EIA key: env `APERTURE_EIA_API_KEY` (source `env`) beats `secrets.age` (source `settings`), like the DCFC key;
    `[A-Za-z0-9_-]{8,128}`. EIA only accepts it in the URL (`api_key=`), so request errors are reported without the URL;
    the key is never stored in the DB, returned (not even `last4`) or logged.
  - EIA request: `GET https://api.eia.gov/v2/petroleum/pri/gnd/data/?api_key=…&frequency=weekly&data[0]=value&`
    `facets[product][]=EPMR|EPMP&facets[duoarea][]=<area>&start=YYYY-MM-DD&sort[0][column]=period&`
    `sort[0][direction]=asc&offset=N&length=5000` (pages until done). Rows: `period` (YYYY-MM-DD), `value` ($/gal, string or
    number). Cached in `aperture.fuel_prices (area, grade, week, usd_per_gal)`. Fetched at most once a day per area+grade
    (plus "Refresh now"); when the cache is empty the history is backfilled from the first drive's week.
  - ECB: `GET https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml` at most daily; `eurofxref-hist-90d.xml`
    when the cache lacks the last 90 days; `eurofxref-hist.xml` once when older drives need rates. The XML
    (`<Cube time=…>` / `<Cube currency=… rate=…/>`, EUR base) is parsed in Rust and cached in
    `aperture.fx_rates (day, currency, per_eur)`. 1 USD in C = per_eur(C) / per_eur(USD) (EUR: per_eur = 1). A day without
    a rate uses the newest earlier day, at most 7 days back.
  - FX is used only when the app currency is not USD. Without a usable rate an EIA week can't be used (fallback to
    "My price", counted in `fallback_km`).
  - Background job: hourly check, sequential; failures keep the cache and set `last_error`.
- Notifications (opt-in, **private network only**):
  - Owner rule: ntfy/webhook targets are services on the private Docker network, never the public internet. The only
    outbound internet traffic in the app is the DCFC API, the AI provider API and the opt-in EIA / ECB public data.
  - Target URL: env `APERTURE_NOTIFY_URL` (source `env`) beats `$APERTURE_STATE_DIR/secrets.age` key `APERTURE_NOTIFY_URL`
    (source `settings`); optional token `APERTURE_NOTIFY_TOKEN` likewise (sent as `Authorization: Bearer …`). Neither is ever
    stored in the database, returned (only the URL host and the token's last 4), or logged. URLs are `http://` or
    `https://`, ≤ 512 chars, no user-info, whitespace, quotes, `$`, `\` or backticks.
  - Save-time egress check: `egress::validate_internal_url(Purpose::Notifications, url)` — the URL must resolve from
    Aperture's container to a private Docker-network address (e.g. `http://ntfy/aperture`), else PUT → 400
    `egress_blocked`. Every send uses `egress::internal(Purpose::Notifications)`, which re-checks resolved addresses at
    connect time (so env / `secrets.age` values are covered too). While a URL is configured, `Health.egress.internal`
    lists `notifications`.
  - Only the backend calls the configured URL (the browser never does), only when `enabled` and a URL is set (the test
    button needs a URL, not `enabled`); no redirects, no proxy (5 s connect / 10 s total timeout). `ntfy`: `POST <url>` with the message
    as the body and `Title`, `Tags`, `Priority` headers. `webhook`: `POST <url>` with JSON
    `{event, car_id, car_name, title, message, at}`.
  - Events come from the MQTT live state machine (per car, each at most once per occurrence, 10 min cooldown):
    `charge_complete` (state leaves `charging` while still plugged in and SoC ≥ limit − 1),
    `plugged_not_charging` (plugged in, not charging, below limit − 1, no scheduled charge start ahead, for 10 min),
    `unplugged_below` (parked, unplugged, SoC < `unplugged_below_pct`, for 30 min), `sentry_triggered` (`sentry_mode`
    on and `center_display_state` turns 7; a heuristic, TeslaMate has no explicit alarm topic), `update_available`
    (`update_available` turns true; once per `update_version`).

## Smart charge scheduling

Computed in Rust (`backend/src/smart_charge/`) from the live state, the departure plan, the battery capacity
(`vehicle::profile` nominal capacity when the VIN matches the spec table, `capacity_source: "profile"`; else the
`Car.battery_capacity_kwh` estimate, `"estimate"`) and the rate schedule of the geofence the
car is in (`backend/src/tariff/`, `aperture.geofence_tariffs`). No egress.
- **Geofence:** the TeslaMate geofence containing the car's position (smallest radius wins), else the live `geofence`
  name. No schedule there → `not_at_scheduled_geofence` and no plan.
- **Power:** live `charger_power` while charging (> 0.5 kW), else the last finished AC session at that geofence
  (`energy_added / duration`, sessions ≥ 15 min), else `default_power_kw`.
- **Taper:** full power up to 90 % SoC, then falling linearly to 40 % of it at 100 %.
- **Cost:** grid kWh = battery kWh / 0.9 (charging losses). Window costs are energy × the span's effective per-kWh
  price (per-minute rates converted at the planned power, `Rate::per_kwh_at`); the plan's `cost` / `charge_now_cost`
  price the whole session with `tariff::price_session` (session fee once, per-minute time plugged in).
- **Plan:** the charging time needed (with taper) is selected with `RateSchedule::cheapest_windows` between now and
  departure (free first, ties → earliest; it may return several separate windows and excludes the session fee), then
  walked in time order with the taper model. `rates` is `RateSchedule::segments` for the same range. When the time left is too short, every span is used:
  `meets_target: false`, `soc_at_departure` and `earliest_ready_at` (charging continuously from now) tell the user.
- **Re-plan:** on every request and, with automation, on every live-state change and every minute.

**Automation** (car-control builds with `APERTURE_CAR_CONTROL=on` only; otherwise the scheduler is not compiled in or not
started, `automation.available` is false and the UI shows nothing of it). A Rust task per process:
- Acts only while `automation && !paused`, the car is plugged in, inside the plan's geofence, and the plan is computed.
  Inside a window it sends `set_charge_limit` (to the target, 50..100, only when the limit differs) and `charge_start`;
  outside a window while charging it sends `charge_stop`. It never acts when the state already matches.
- Every command goes through `CarControl::execute` (allowlist, 3 s rate limit, `aperture.command_log` with
  `via: "smart_charge"` and the user who confirmed automation). A sleeping car gets `wake_up` first (if allowlisted).
- After a command it waits up to 3 min for the live state to follow. A refusal, an error or no effect counts as a failure:
  retry after 1, 2, 4, 8 min; after 5 consecutive failures the state is `failed`, one `smart_charge_failed`
  notification is sent, and nothing more is sent until the situation changes (unplug/plug, geofence, departure or
  settings edited, resume).
- Unplugging, leaving the geofence, editing the departure plan, or pausing resets the state machine; pausing sends
  nothing (the car keeps doing what it does). Without car control the plan is advisory only.

## Aperture's database

Aperture keeps **its own** data (settings, time-of-use schedules, cost sources, DCFC/Tesla bill/AI/fuel/vehicle
caches, the command log, the mirror's bookkeeping: every table in schema `aperture`) in **its own** Postgres, not in
TeslaMate's. TeslaMate's official backup is a `pg_dump` of its whole database and its restore recreates only the
`public` and `private` schemas, so a schema of ours inside it trips the restore. TeslaMate's database only ever
receives the edits TeslaMate's own UI can make: `geofences`, `charging_processes.cost` / `geofence_id`,
`drives.start_geofence_id` / `end_geofence_id`.

- Env (Aperture's database): `APERTURE_DB_URL`, or `APERTURE_DB_HOST` + `APERTURE_DB_PORT` (5432) +
  `APERTURE_DB_NAME` (`aperture`) + `APERTURE_DB_USER` (`aperture`) + `APERTURE_DB_PASS`. `APERTURE_DB_URL` and
  `APERTURE_DB_PASS` are secrets (env or `_FILE`). `DATABASE_*` stays TeslaMate's database.
- Layouts (`backend/src/appdb/`):
  - **separate** (`APERTURE_SOURCE=teslamate` with `APERTURE_DB_*`; the default deployment): two databases, two pools
    (`AppState.db` = TeslaMate's, `AppState.app_db` = Aperture's). The schema name `aperture` is kept inside
    Aperture's database. Aperture needs no `CREATE` in TeslaMate's database, only what the schema check lists (plus,
    once, `SELECT` on the legacy schema for the copy below). Startup refuses an `APERTURE_DB_*` that points at a
    TeslaMate database (one with `public.schema_migrations`).
  - **legacy** (`teslamate` without `APERTURE_DB_*`): the `aperture` schema inside TeslaMate's database, as before
    (one pool). Deprecated: one warning line at startup; everything keeps working.
  - **mirror** (`APERTURE_SOURCE=teslamateapi`): one database, Aperture's, holding the TeslaMate-shaped mirror tables
    and the `aperture` schema. Configured with `APERTURE_DB_*`; the older `DATABASE_*` names are still accepted (one
    warning line at startup).
- No query joins the two databases. Code that needs both reads Aperture's rows first and passes them to TeslaMate's
  query as arrays (`= ANY($n)`, `UNNEST`), or the other way round, and merges in Rust. Writes that touch both use
  `appdb::Tx2`: one transaction when the database is shared (legacy, mirror; atomic as before), otherwise two
  transactions committed in a fixed order chosen so a crash between the commits leaves a state the readers and the
  background jobs tolerate:
  - Cost provenance (`aperture.cost_sources`, a suggestion's `applied_cost`, a bill's `applied_cost`) is only trusted
    while it equals TeslaMate's `charging_processes.cost` (`cost_source` is otherwise `null`), so a leftover row is
    ignored.
  - Time-of-use background pricing: the `schedule` source commits first, then the cost (`cost IS NULL` is re-checked;
    the next run prices a missed session again with the same result).
  - Tesla bill applied: `cost_sources = tesla` commits first, then the cost, then the bill's status; the next sync
    retries anything not yet `applied`.
  - Enabling a schedule (moving the geofence's flat price into `saved_flat`) and a geofence edit while a schedule is
    enabled: Aperture's side first. Disabling or deleting a schedule (restoring the flat price) and deleting a
    geofence: TeslaMate's side first.
  - DCFC: auto-apply and accept write the cost first (the suggestion then stays `pending`; accepting again answers
    `cost already set`); undo marks the suggestion `undone` first.
  - Geofence recalculation: the costs first (old sources no longer match the new costs and are ignored; removing
    sources first could drop the `manual` protection of costs not yet rewritten). A manual cost edit (`PATCH
    /charges/:id`): the `manual` source first, then the cost.
  - Ion proposals: TeslaMate's side first (the proposal stays `pending`; applying it again reports it stale), except
    the two "moves into Aperture" cases above.
  Row locks keep one order on every path, so the two transactions cannot deadlock each other: a proposal row first
  (Ion), then a suggestion row (DCFC), then TeslaMate's row (geofence, session), then a geofence's schedule row.
- **Move from the legacy layout** (automatic): at startup in `teslamate` mode with `APERTURE_DB_*`, when Aperture's
  database has no `aperture.app_meta` row `migrated_from_teslamate` and TeslaMate's database is reachable, every
  known `aperture.*` table is copied from TeslaMate's database (one read-only snapshot) into Aperture's (one
  transaction, dependency order, `ON CONFLICT DO NOTHING`, sequences moved past the copied ids). Values are copied
  as stored: encrypted fields keep their envelopes and need the same master key. The marker records each legacy
  table's row count; with no legacy schema it records that there was nothing to copy. A failed copy is logged and
  retried at the next start (Aperture runs on its own database meanwhile). Nothing in TeslaMate's database is
  changed or dropped by the copy. Tables a newer Aperture added and this one does not know are not copied (logged).
- CLI `aperture drop-legacy-schema --yes` (same env as the server, separate layout only): drops schema `aperture`
  from TeslaMate's database after the move. Refuses (exit 1, nothing dropped) without `--yes`, without the marker,
  when the legacy schema has a table the copy did not know, or when any legacy table's row count differs from the
  count recorded at the copy (e.g. an older Aperture kept writing there). Exit 0 also when there is nothing to drop.
  It needs to own the schema (the `aperture` role created by `deploy/sql/aperture-role.sql` does).
- `aperture rekey` re-encrypts the fields in Aperture's database (`APERTURE_DB_*`, else `DATABASE_*`).
- Backups: back up **both** databases (TeslaMate's as TeslaMate documents; Aperture's `aperture-db` volume, e.g.
  `pg_dump -Fc aperture`), plus `state/` and, separately, the master key.

## TeslaMate schema check

Aperture's SQL is checked at runtime, so a TeslaMate migration that drops or renames something Aperture uses must not
turn into silent 500s. `backend/src/db/schema_check.rs` lists every TeslaMate table and column Aperture reads or writes,
the enum labels it casts to (`billing_type`, `preferred_range`, `unit_of_length`, `unit_of_temperature`,
`states_status`), the extensions it calls (`cube`, `earthdistance`), and the table privileges it needs (`SELECT` on every
table; `INSERT/UPDATE/DELETE geofences`, `UPDATE drives`, `UPDATE charging_processes` unless View-only mode is on).
- When: at startup (in the background, never blocking startup), every 60 s until the database answers, then every
  30 min, and ~5 s after any query fails with an undefined table/column/function/type error.
- Result: `Settings.teslamate_schema` (full `SchemaReport`) and `Health.teslamate_schema` (status only; Health needs no
  auth). The server logs one line whenever the set of problems changes.
- Errors: a query that hits SQLSTATE `42P01`, `42703`, `42883` or `42704` returns **503 `schema_mismatch`**
  ("TeslaMate's database is missing something Aperture needs. See Settings → About."), not `db_error`.
- UI: when `status === "mismatch"`, a banner names the affected features and links to Settings → About, which lists
  every problem.
- With Aperture's own database (`APERTURE_DB_*`, see "Aperture's database") nothing else is needed in TeslaMate's
  database: no `CREATE` on it, no schema of Aperture's in it.
- CLI: `aperture schema-check` (same `DATABASE_*` env as the server) prints the report and exits 0 when it is `ok`,
  1 on a mismatch, 2 when the database is unreachable. CI runs it against a database migrated by the real TeslaMate image.
- There is no supported-version range: Aperture checks the shape it needs, not TeslaMate's version number.

## Data source: MyTeslaMate (TeslaMateApi mirror)

For people who don't run TeslaMate themselves (e.g. MyTeslaMate's hosted TeslaMate with the "TeslaMate API & MQTT"
add-on), Aperture can read from a **TeslaMateApi** instead of TeslaMate's database, and keeps its **own** copy of the
data so every screen (heat maps, Insights, stats) works. Aperture never signs in to a MyTeslaMate account; it only
talks to the user's own TeslaMateApi. User-facing name: **MyTeslaMate** whenever the host is `*.api.myteslamate.com`
(`MirrorProvider` `myteslamate`), **TeslaMateApi** for a self-hosted one.

MyTeslaMate has two tiers, and Aperture uses them separately:
1. **TeslaMate API** (part of the MyTeslaMate subscription; the "Connectivity: TeslaMate API & MQTT" add-on, served at
   `https://<instance>.api.myteslamate.com`, Basic Auth recommended): the **main data source**, mirrored as described
   here.
2. **API Access** (optional, pay as you go: Tesla Fleet API through `api.myteslamate.com`): Aperture's Tesla Fleet
   provider `myteslamate` (see "Tesla Fleet connection"), for billed Supercharger sessions today.
Aperture never uses `streaming.myteslamate.com` (it would take over the hosted TeslaMate's stream).

### Configuration: in the app (primary) or env (advanced)

- **First run** (`GET /setup` → `state: "unconfigured"`): neither TeslaMate's database (`DATABASE_*`) nor a mirror is
  configured. With Aperture's own database (`APERTURE_DB_*`, the default deployment) the UI shows the onboarding;
  `PUT /mirror/config` then switches the running process to mirror mode **without a restart**:
  1. the config is validated exactly like the env variables below (`config::TmapiConfig::parse`, shared), and the
     same dry run as `POST /mirror/test` must succeed;
  2. the token is written to `secrets.age` as `APERTURE_TMAPI_TOKEN` (needs the master key: 409
     `encryption_key_missing`, never plaintext), then `{url, auth, user}` to `aperture.settings` key `tmapi`;
  3. Aperture's database is prepared with the same safety checks as at startup (`mirror::store::prepare_database`:
     a database with TeslaMate's `schema_migrations` but no `aperture.mirror_meta` row is refused, 409
     `not_a_mirror_database`);
  4. a MyTeslaMate host is selected in the egress guard (`egress::select_tmapi_host`, a guarded setter that only
     accepts a validated `*.api.myteslamate.com` host; `egress::tmapi_mirror()` re-reads it on every client build);
  5. the sync and the live poller start (they run in every mode and idle while no mirror is configured).
  At startup a config saved this way is loaded the same way (env still wins).
- **Changing the instance**: allowed when the mirror is empty, or with `reset: true`, which first empties the
  mirrored TeslaMate tables (`cars`, `car_settings`, `settings`, `drives`, `positions`, `charging_processes`,
  `charges`, `addresses`, `states`, `updates`) and the mirror bookkeeping (`aperture.mirror_sync`,
  `aperture.mirror_details`), then records the new host in `aperture.mirror_meta`. Without it: 409
  `mirror_not_empty`. Aperture's own tables (the rest of schema `aperture`) and the Aperture-only `geofences` are
  never touched. Same host (e.g. a new password): no reset needed. 409 `busy` while a sync runs.
- **Disconnect** (`DELETE /mirror/config`): forgets the UI-saved config (settings row and token) and stops syncing; the
  mirrored data stays (saving the same instance again resumes). `GET /setup` is then `unconfigured` again.
- **Env wins**: with `APERTURE_SOURCE=teslamateapi` the config comes from `APERTURE_TMAPI_*` (`config_source` `env`,
  or `file` when the token came from `APERTURE_TMAPI_TOKEN_FILE`); the UI shows it read-only and `PUT`/`DELETE
  /mirror/config` answer 409 `set_via_env`.
- **Self-hosted TeslaMate** (`DATABASE_*` set, `state: "teslamate"`) cannot be switched from the UI (409
  `teslamate_mode`); the UI explains this and links the docs.
- All of `/mirror/test`, `PUT`/`DELETE /mirror/config` are mutating routes: authenticated, `X-Aperture` (CSRF) header,
  refused in View-only mode (403 `view_only`, or not registered with `APERTURE_VIEW_ONLY=on`). `test` and `PUT` use the
  strict per-client rate limit (like login and Ion chat). The test respects egress: a MyTeslaMate host is reached only
  after `validate_tmapi_host` (without selecting it), blocked while internet access is off (`ok: false`,
  `error_code: "blocked"`); any other host must be a private network address (`egress::validate_internal_url`, else
  400 `egress_blocked`).

### Env (advanced)

- Env (read only when `APERTURE_SOURCE=teslamateapi`; default `teslamate` = today's direct mode):
  - `APERTURE_TMAPI_URL` (required): `https://<instance>.api.myteslamate.com` (external, see Egress) or an `http(s)://`
    address on the private Docker network (a self-hosted TeslaMateApi; internal). No path, query or credentials in it.
  - `APERTURE_TMAPI_AUTH`: `basic` (default; recommended for MyTeslaMate: their gateway checks it on every endpoint)
    or `bearer` (TeslaMateApi's `API_TOKEN`; upstream TeslaMateApi does not protect its read endpoints with it).
  - `APERTURE_TMAPI_USER` (basic): default = the first DNS label of a `*.api.myteslamate.com` host; required otherwise.
  - `APERTURE_TMAPI_TOKEN` (required; secret: env or `_FILE`): the password/token. Sent only in the `Authorization`
    header (never `?token=`), never logged, never returned (`token_last4` is always null, #54).
  - `APERTURE_DB_*`: **Aperture's own** Postgres (the bundled `aperture-db` service: internal network only, no
    published port, password from a `_FILE` secret); see "Aperture's database". The older `DATABASE_*` names still
    work here (with a startup warning). `MQTT_*` is ignored in this mode.
- Safety: at startup Aperture refuses to run in this mode against a database that has TeslaMate's `schema_migrations`
  but no `aperture.mirror_meta` row (it never writes a mirror into a real TeslaMate database). On an empty database it
  creates TeslaMate's table layout in `public` (`backend/src/mirror/schema.sql`, same shape the TeslaMate schema check
  and CI verify) plus `aperture.mirror_meta(id = 1, created_at, tmapi_host)`,
  `aperture.mirror_sync(car_id, kind, synced_through, updated_at)` and
  `aperture.mirror_details(kind, id, car_id, fetched_at, points, attempts, last_error)` (one row per finished
  drive/charge: whether its detail was fetched). All existing queries then work unchanged.
- Egress: `Purpose::TeslaMateMirror`. External only for hosts matching `*.api.myteslamate.com` (allowlist key
  `tmapi_myteslamate`), HTTPS:443, certificates verified, no redirects; blocked while internet access is off (Ultra
  Secure Mode); `MirrorStatus.blocked_reason` says so. Any other host must be a private Docker-network address
  (`egress::internal` rules). Exactly one MyTeslaMate host is selected at a time (from `APERTURE_TMAPI_URL` at
  startup, or from the UI-saved config); no other `*.api.myteslamate.com` host is reachable by the sync, and only the
  dry run of `POST /mirror/test` may reach the validated host under test.
- TeslaMateApi quirks the client handles: errors arrive as HTTP 200 `{"error": "..."}`; empty lists are `null`;
  values are in TeslaMate's display units (each response has `units`) and are converted back to metric; timestamps
  carry the container's offset and are stored as UTC; a 404 without a JSON body means the add-on is off.
- Sync (`backend/src/mirror/`): every 5 min, at startup, and on `POST /api/v1/mirror/sync`. One run:
  `/globalsettings` → `settings`; `/cars` → `cars` (+ `car_settings`); per car, `/drives` and `/charges` with
  `startDate = synced_through − 1 day` (`show=500`, paged) → `drives` / `charging_processes` (finished ones only,
  TeslaMate's ids kept, upsert); then details for rows without them, at most 2 requests/s and 300 per run:
  `/drives/:id` → `positions` (+ `start/end_position_id`, `ascent`/`descent` from the elevations),
  `/charges/:id` → `charges` (the curve); `/updates` → `updates`. The first runs backfill all history.
  The `addresses` rows (one per distinct address string, `display_name` = the string) are written from the list
  rows already, so places show before the detail arrives. A charging process gets a position from the list's
  coordinates with id `−charge_id` (TeslaMateApi does not expose TeslaMate's; negative ids never collide).
  A finished drive/charge never changes upstream, so a fetched detail is never fetched again; a detail
  TeslaMateApi answers with `{"error"}` is retried on the next runs and given up after 3 attempts (it then
  counts as done for `backfill_complete`). The list's `cost` of `0` (TeslaMateApi's NULL) is stored as NULL.
- Live: `/status` is polled every 30 s while a client is connected to `/api/v1/stream` (else every 5 min) and fed into
  the same live hub as MQTT. State changes seen by the poller are appended to `states` (so sleep/vampire stats only
  cover the time Aperture has been running; the MyTeslaMate fork's `/parkings` is not used).
- Writes (costs, tariffs, Tesla bills) work on Aperture's copy only and are never sent to TeslaMateApi. Geofences are
  the exception when the TeslaMateApi supports them (see "Geofences" below). A later sync never overwrites `cost`, and
  changes a drive's/charge's `geofence_id` / `start/end_geofence_id` only by the geofence rules below.
- Not available in this mode: TPMS history, positions outside drives, car commands through this TeslaMateApi.
- Endpoints: `GET /api/v1/setup` → `SetupStatus`; `GET /api/v1/mirror` → `MirrorStatus`; `POST /api/v1/mirror/sync`
  → 202 `MirrorStatus` (409 `busy` while a run is active; 404 `not_found` while no mirror is configured);
  `POST /api/v1/mirror/test` → `MirrorTestResult`; `PUT /api/v1/mirror/config` → `MirrorStatus`;
  `DELETE /api/v1/mirror/config` → `MirrorStatus`.
- UI:
  - **Onboarding** (`SetupStatus.state === "unconfigured"`): a full page instead of empty screens, "Where is your
    TeslaMate?" → MyTeslaMate (URL, login prefilled from the instance name, password, Test → the cars found, Save →
    the import starts; then optional "API Access" for Supercharger bills, saved as Tesla Fleet provider
    `myteslamate` with `PUT /integrations/tesla`, skippable; then "Importing your history…" with the progress) or
    "I host TeslaMate myself" (set up on the server with `DATABASE_*`; links the docs).
  - **Settings → MyTeslaMate** (`MirrorStatus.provider === "myteslamate"`; replaces "Data source"): "TeslaMate API,
    included with your subscription" (status, host, sign-in, ••••last4, import progress, Sync now, Change /
    Disconnect for `config_source: "settings"`), and "API Access, optional, pay as you go" (what it unlocks,
    connect/disconnect through the Tesla Fleet endpoints, calls today). Tesla Connection then shows a one-line
    "Managed on the MyTeslaMate page" link when its provider is `myteslamate`.
  - **Settings → Data source** stays for self-hosted TeslaMate and a self-hosted TeslaMateApi.
  - While the backfill is incomplete, history screens show "Importing your history…" with the progress.
### Geofences (`MirrorStatus.geofences`)

Released TeslaMateApi versions (upstream 1.25 and the MyTeslaMate fork, checked 2026-12-01) have no geofence
endpoints. A **proposed, not yet released** TeslaMateApi change adds them: `GET`/`POST /api/v1/geofences` and
`GET`/`PUT`/`DELETE /api/v1/geofences/:id`. Geofence JSON `{geofence_id, name, latitude, longitude, radius (m,
1..4999), billing_type, cost_per_unit, session_fee, inserted_at, updated_at}`; list `{"data":{"geofences":[…]}}`, one /
create / update `{"data":{"geofence":{…}}}`, delete `{"data":{"geofence_id":1}}`; `PUT` fields are optional (omitted =
unchanged). Create answers 201 (Aperture accepts any 2xx); unknown/bad id → 404 `geofence not found`; invalid body →
400 (the message may name several fields), over 64 KiB → 413, database errors → 500; the list is ordered by
`name COLLATE "C"`, then id. Writes are off unless the TeslaMateApi runs with `ENABLE_GEOFENCE_WRITES=true` (else 403
`{"error":"geofence writes are disabled (set ENABLE_GEOFENCE_WRITES=true)"}`) and use the same auth as its command
endpoints; each write reassigns TeslaMate's drives and charges like TeslaMate's own `Locations.apply_geofence`.
Aperture uses them when present and keeps today's behaviour otherwise (`backend/src/mirror/geofences.rs`, the write
path in `backend/src/geofence_backend.rs`).

- **Detection** (every sync run, right after `/cars` succeeded): `GET /geofences` answering 404 (any body) =
  not supported (MyTeslaMate's ingress also answers 404 for a disabled add-on, so this only counts after `/cars`
  worked in the same run). A list = supported. Writes: a side-effect-free probe on every run, `PUT
  /geofences/2147483647` with `{}`: 403 with the message above = read-only, 404 = writes allowed, anything else keeps
  what was known. A real write answering that 403 switches to read-only at once. Other errors on `GET /geofences` keep
  the previous state and don't fail the run. Stored in `aperture.mirror_geofences(id = 1, supported, writes
  'unknown'|'allowed'|'denied', checked_at)`. `MirrorStatus.geofences`: not supported → `aperture_only`; writes
  denied → `synced_read_only`; else `synced` (unknown counts as allowed). Switching to another instance with
  `reset: true` forgets the state and makes every geofence Aperture-only.
- **Origin**: `aperture.geofence_origin(geofence_id PK, origin 'aperture'|'teslamate')`; no row = `aperture`.
  `Geofence.origin` reads it in mirror mode (always `teslamate` in "teslamate" mode).
- **Read sync** (when supported; one transaction holding the geofence sync lock `pg_advisory_xact_lock(74612027)`,
  which every synced write takes too). TeslaMate is the source of truth:
  1. **Id collisions**: each Aperture-only geofence whose id is also a TeslaMate id is **renumbered** to
     `max(local ids, TeslaMate ids) + 1, + 2, …`: the row is copied under the new id, every reference moves
     (`drives.start_geofence_id` / `end_geofence_id`, `charging_processes.geofence_id`, `aperture.geofence_tariffs`,
     `aperture.geofence_origin`, `hidden_geofence_ids` in the `parking` setting, the target and payload ids of
     pending Ion proposals and the undo ids of applied ones), then the old row is deleted. This runs on every sync, so a
     later collision (a new TeslaMate geofence taking an id Aperture used meanwhile) is handled the same way.
  2. **Upsert** each TeslaMate geofence under its own id (origin `teslamate`).
  3. **Delete** TeslaMate-origin geofences that disappeared upstream: their drives/charges are released as TeslaMate
     does (nearest other containing geofence, else NULL) and their `aperture.geofence_tariffs` row is deleted, like
     a local delete.
  4. **Reassign**: TeslaMateApi doesn't expose drives'/charges' geofence ids, so for every geofence that is new,
     moved/resized or deleted, each drive start/end and charge whose position is inside its old or new circle gets the
     nearest containing geofence, else NULL (TeslaMate's `apply_geofence`). Costs are never touched.
  5. The id sequence moves past `max(id)`, so a geofence created locally doesn't take a TeslaMate id.
  After every run (any mode), rows without a geofence get the nearest one containing their position
  (`db::geofences::assign_all_unassigned`, TeslaMate's rule).
- **Writes** (`synced`): creating a geofence `POST`s it upstream and adopts the returned row and id. Editing,
  deleting or a tariff change on a TeslaMate geofence first runs locally inside one transaction, with the usual tariff
  semantics (enabling a schedule clears `cost_per_unit`/`session_fee` and keeps them in `saved_flat`; disabling
  restores them; an edit while a schedule is enabled keeps the flat price in `saved_flat`). Then the resulting fields
  go upstream (`PUT` with every field; `null` clears a price) or the `DELETE` does; the returned row is applied, rows
  are reassigned as in step 4, and the transaction commits only when the TeslaMateApi succeeded. Otherwise 409
  `geofences_read_only` (its 403) or 502 `teslamate_api_error` (anything else), and nothing changes locally. A change
  that leaves the geofence's fields as they were (e.g. enabling a schedule on an unpriced geofence) sends nothing. A
  geofence already gone upstream (404 on `DELETE`) is deleted locally too.
- **Read-only** (`synced_read_only`): a write that would change a TeslaMate geofence is refused with 409
  `geofences_read_only`. Aperture-only geofences stay editable, and new geofences are created Aperture-only.
- **Copy to TeslaMate** (`POST /geofences/:id/copy-to-teslamate`, `synced` only): `POST`s the Aperture-only geofence
  upstream and adopts the returned id with the same renumbering (an Aperture-only geofence already holding that id is
  renumbered first); its schedule, assignments and parking setting follow it.
- **Caveat**: the TeslaMateApi can't notify TeslaMate itself, so TeslaMate's live "current geofence" of a parked car
  updates when the car next moves; new drives and charges use the new geofences at once.
- **UI** (Geofences page, by `MirrorStatus.geofences`): `aperture_only` → eyebrow "Aperture only" and today's
  subtitle; `synced` → a subtle "Synced with TeslaMate" note; `synced_read_only` → TeslaMate geofences open
  view-only with the hint "Turn on geofence editing in your TeslaMateApi (ENABLE_GEOFENCE_WRITES)". In both synced
  modes Aperture-only rows show a small "Aperture only" badge, and in `synced` a "Copy to TeslaMate" button.

## Vehicle connectivity

Where vehicle data comes from. TeslaMate stays the default and is read **directly** (its own tables). Other loggers
are **mirrored** read-only into Aperture's database in one source-neutral layout, **Aperture Vehicle Data (AVD) v1**,
so every make is described the same way. Not every source has every field; AVD columns are nullable.

AVD v1 (schema `aperture` in Aperture's own database, `AppDb`: `APERTURE_DB_*`, or the legacy/mirror layouts; km, km/h, kWh, kW, °C, metres, SoC 0–100, `timestamptz`):

| Table | Key | Columns |
|---|---|---|
| `veh_vehicles` | `id`; unique `(source, source_id)` | `vin, name, make, model, model_year` |
| `veh_drives` | `(vehicle_id, source_id)` | `started_at, ended_at, distance_km, start/end_odometer_km, start/end_soc, start/end_range_km, energy_kwh, max_speed_kmh, outside_temp_avg_c, elevation_gain_m, start/end_lat/lon, start/end_address` |
| `veh_positions` | `(vehicle_id, at)` | `lat, lon, speed_kmh, heading_deg, elevation_m, drive_source_id` |
| `veh_charges` | `(vehicle_id, source_id)` | `started_at, ended_at, energy_added_kwh, energy_used_kwh, start/end_soc, range_added_km, avg/max_power_kw, kind (ac/dc), lat, lon, address, network, is_home, cost, currency` |
| `veh_charge_points` | `(vehicle_id, charge_source_id, at)` | `power_kw, soc` |
| `veh_states` | `(vehicle_id, started_at)` | `ended_at, state (online/asleep/offline)` |
| `veh_battery` | `(vehicle_id, at)` | `soc, range_km, capacity_kwh, odometer_km` (each carried forward) |
| `veh_sync` | `source` | `last_sync_at, last_success_at, last_error` |

TeslaMate in AVD terms (for read paths that serve several makes, #55): `cars`→`veh_vehicles`, `drives`→`veh_drives`
(`start_km/end_km`→odometer, `start/end_rated_range_km`→range, `speed_max`, `outside_temp_avg`, SoC from the first/last
position), `positions`→`veh_positions` (+ `battery_level`→`veh_battery.soc`), `charging_processes`→`veh_charges`
(`charge_energy_added/used`; `kind` from `charges.fast_charger_present`), `charges`→`veh_charge_points`, `states`→`veh_states`.

**RivianMate** (github.com/blike/rivianmate, GPL-3.0; Aperture uses none of its code). No public API and no MQTT, so
Aperture reads its Postgres:
- Env `APERTURE_RIVIANMATE_DATABASE_URL` (or `_FILE`) = `postgres://user:password@host:5432/rivianmate`. Use a
  read-only role with `SELECT` on `vehicles, drives, location_points, charging_sessions, charging_curve_points,
  state_fields, state_changes` only (docs/RIVIANMATE.md). Never read: `rivian_account` (encrypted Rivian tokens),
  `app_settings`, `parallax_*`, `ota_release_notes`. The session is `default_transaction_read_only=on`.
- Internal network only: the host must resolve to a private or loopback address (tailnet only with
  `APERTURE_EGRESS_ALLOW_TAILNET=1`); any public address in the answer refuses it, and the connection goes to the checked
  address (`hostaddr`; the host name is kept for TLS, so `sslmode=require/verify-full` work and verify-full checks the
  certificate against the host name). No new internet host; allowed in Ultra Secure Mode. Not an `egress.rs` purpose (Postgres, not HTTP).
- Sync every 5 min (and on `POST …/rivianmate/sync`): first a check that every column read exists
  (`schema_missing`, status `error`, nothing written), then per vehicle: new drives/charges by id plus those started in
  the last 3 days again (RivianMate fills addresses/weather/end values later), GPS points and state changes from the last
  mirrored one (1 h overlap). Idempotent upserts.
- Mapping: `drives.*_mileage_m`/1000 → odometer km; `energy_kwh` = (start − end SoC) × `battery_capacity_kwh`;
  `max_speed_kmh` = max of the drive's `location_points.speed_kmh`; address = "place, address".
  `charging_sessions.energy_kwh` → `energy_used_kwh`, `pack_kwh` (else `energy_kwh`) → `energy_added_kwh`; `kind` = DC
  when peak (else average) power > 22.5 kW; `network` = `vendor`, or "Rivian" for `charger_type = rivian_charger`.
  Curve: one `charging_curve_points.source` per session, best first `observed, push_live, graph, push_chart, roamer,
  electrafi, legacy`; `forecast` never. `powerState` `sleep` → asleep, `standby/ready/go/vehicle_reset` → online
  (consecutive equal states merge). `batteryLevel, distanceToEmpty, batteryCapacity, vehicleMileage` → `veh_battery`.
- Mirrored data is not shown on the dashboard, drives or charging pages yet (multi-vehicle read paths, #55).

## Car control (TeslaMateApi, optional)

Aperture is **read-only by default**. Sending commands to the car needs both layers switched on:

1. **Compile time:** Cargo feature `car-control` (off by default). The default image has no command code at all.
   `docker build .` → read-only image; `docker build --build-arg APERTURE_FEATURES=car-control .` → control-capable image.
2. **Run time:** env `APERTURE_CAR_CONTROL=on` (default `off`; accepts `on|off|true|false|1|0`).

When either layer is off: the command routes are not registered (404 like any unknown `/api` path), no TeslaMateApi
client is built, `TESLAMATEAPI_URL` / `TESLAMATEAPI_TOKEN` / `APERTURE_CAR_COMMANDS` are never read, and `Health` /
`Settings` report `car_control: "disabled"` with `car_control_reason` `"disabled by environment"` or `"not compiled in"`
(`APERTURE_CAR_CONTROL=on` in a read-only image logs a warning and stays disabled). Startup logs one line either way.

When enabled:
- Env: `TESLAMATEAPI_URL` (e.g. `http://teslamateapi:8080`, required, `http(s)://`), `TESLAMATEAPI_TOKEN` (TeslaMateApi's
  `API_TOKEN`, required, sent as `Authorization: Bearer`; never logged or returned), optional `APERTURE_CAR_COMMANDS`
  (comma list of `CarCommandName`; narrows the allowlist, unknown names refuse startup; default = all of them),
  optional `APERTURE_CAR_COMMAND_TIMEOUT_SECS` (default 15, 1..120).
- Egress (docs/NETWORK.md): TeslaMateApi is an **internal** service. Calls go only through
  `egress::internal(Purpose::TeslaMateApi)` (private Docker-network addresses only, enforced in the DNS resolver at
  connect time; no redirects, no proxies). At startup `TESLAMATEAPI_URL` is validated with
  `egress::validate_internal_url`: if it does not resolve to an allowed private address, Aperture refuses to start
  ("car control refused"). The resolver re-checks every address again at connect time.
- Upstream (TeslaMateApi v1.25): `POST {TESLAMATEAPI_URL}/api/v1/cars/:id/command/:command` with the Tesla JSON body, and
  `POST /api/v1/cars/:id/wake_up`. TeslaMateApi itself must have `ENABLE_COMMANDS=true` and allow the commands
  (`COMMANDS_WAKE`, `COMMANDS_CHARGING`, `COMMANDS_CLIMATE`, `COMMANDS_DOORS`, `COMMANDS_ALERT`, or `COMMANDS_ALL`).
- Safety, enforced in order: `X-Aperture: 1` (403 `csrf`) → known command (404 `unknown_command`) → allowlist
  (403 `command_not_allowed`) → body `confirm: true` (400 `confirmation_required`) → typed params (400 `bad_request`)
  → car exists (404) → at most one command per car per 3 s (429 `rate_limited`, `Retry-After`) → audit row written
  (`aperture.command_log`, `pending`) → TeslaMateApi call → audit row updated.
- Results: 200 `CommandResult` when the request reached Tesla (`ok: false` + `reason` when the car refused, e.g. asleep);
  502 `teslamateapi_unauthorized` (TeslaMateApi 401: wrong token **or** the command is not in its `COMMANDS_*` allowlist),
  502 `teslamateapi_commands_disabled` (TeslaMateApi 403: `ENABLE_COMMANDS` is not true), 502 `teslamateapi_error`
  (other failures), 502 `egress_blocked` (address not allowed by the egress policy), 504 `teslamateapi_timeout`.
- Audit: `aperture.command_log(id, at, car_id, user_name, via, command, params, result, detail, duration_ms)`; in memory
  (last 500) when the database is not writable. Every attempt that passed validation is logged, including failures.
- UI: shows no controls at all unless `Settings.car_control === "enabled"`, and only allowlisted commands. Every command
  opens a confirmation sheet; `door_unlock` and `charge_port_door_open` need a second confirmation.
- Service API (for the AI agent, later): `CarControl::execute(car_id, CarCommand, ConfirmedBy)` in `backend/src/control`.
  An agent may only *propose* a command; it is executed when the user presses Apply, with `ConfirmedBy { user, via }`.

## Secrets & encryption

Full operator guide: docs/SECRETS.md.
- **Lookup order** for every secret: plain env var (source `env`), then `<VAR>_FILE` (source `file`; the Postgres/Docker
  secrets convention: the file's content with trailing CR/LF trimmed), then `$APERTURE_STATE_DIR/secrets.age` (source
  `settings`). `_FILE` is the preferred way to pass secrets. Covered: `APERTURE_SESSION_SECRET`, `APERTURE_PROXY_SECRET`,
  `APERTURE_PASSWORD_HASH`, `DATABASE_URL`, `DATABASE_PASS`, `APERTURE_DB_URL`, `APERTURE_DB_PASS`, `MQTT_PASSWORD`, `TESLAMATEAPI_TOKEN`, the AI keys
  (`APERTURE_{ANTHROPIC,OPENAI,GEMINI,LOCAL_AI}_API_KEY`), `APERTURE_DCFC_API_KEY`, `APERTURE_EIA_API_KEY`,
  `APERTURE_NOTIFY_URL`, `APERTURE_NOTIFY_TOKEN`, `APERTURE_{MYTESLAMATE,TESLEMETRY}_TOKEN`, `APERTURE_TESLA_REFRESH_TOKEN`,
  `APERTURE_TMAPI_TOKEN` (the MyTeslaMate / TeslaMateApi password saved by `PUT /mirror/config`).
  Setting both `VAR` and `VAR_FILE` uses `VAR`; an unreadable `_FILE` refuses to start.
- **Master key:** an age X25519 identity (`AGE-SECRET-KEY-1...`) read from `APERTURE_MASTER_KEY_FILE` (default
  `/run/secrets/aperture_master_key`, a Docker secret). Never an env var value, never inside the state dir (startup
  refuses that), never in the DB or logs. `aperture keygen` prints a new identity; `aperture rekey --new-key-file PATH`
  re-encrypts `secrets.age` and every encrypted DB field under the new key (resumable; then swap the key file and restart).
- **`secrets.age`:** the UI-entered secrets (same `KEY=VALUE` lines as the old `secrets.env`), age-encrypted to the
  master key's recipient. Writes are atomic (temp file + fsync + rename, mode 0600). At startup a plaintext `secrets.env`
  is migrated when the master key is present: merged into `secrets.age`, verified by decrypting, then overwritten with
  zeros, fsynced and deleted. Without a master key `secrets.env` is ignored (never read) and
  `EncryptionStatus.plaintext_pending` is true.
- **Without a master key:** env and `_FILE` secrets work; saving a secret in Settings returns 409
  `encryption_key_missing` (nothing is written, never plaintext). A rotated Tesla refresh token is kept in memory only
  (re-enter it after a restart). Ion conversations are kept in memory only (`ion_history: false`), and raw Tesla
  charging-history JSON is not stored (`tesla_raw_json: false`).
- **DB fields** (application-level encryption): `aperture.ai_conversations.title`, `aperture.ai_messages.content` /
  `display`, `aperture.tesla_charging_sessions.raw`. Envelope `v1:` + base64(24-byte random nonce || XChaCha20-Poly1305
  ciphertext), stored as a JSON string (jsonb) or text; key = HKDF-SHA256(master identity, salt `aperture/db/v1`,
  info `aperture db fields v1`); the associated data names the column, so values cannot be swapped between columns.
  Existing plaintext rows are encrypted at startup once the master key is present.
- **In memory:** secrets are `secrecy::SecretString`/`SecretBox` (zeroized on drop, redacted `Debug`), exposed only at the
  point of use; auth headers are marked sensitive; on Linux the process is non-dumpable (`PR_SET_DUMPABLE=0`) and core
  dumps are off (`RLIMIT_CORE=0`). The decrypted map is not `mlock`ed (see docs/SECRETS.md).
- **API:** secrets are never returned, only `{configured, source}` (`last4` is always null); `GET /api/v1/security`
  reports `encryption` (`EncryptionStatus`).

### API keys and security switches come from the environment (#54)

- **Default (`APERTURE_ALLOW_UI_SECRETS` unset/false):** no API writes a secret or a Privacy & Security switch.
  Any secret field in a PUT body (`api_key`, `clear_key`, `eia_api_key`, `clear_eia_key`, `url`, `clear_url`, `token`,
  `clear_token`) → 409 `env_only` before anything is changed (the message names the variable to set); the other fields
  of those PUTs keep working when sent without a secret field. `PUT /api/v1/security` → 409 `env_only`.
  `Settings.ui_secrets` / `SecuritySettings.ui_secrets` are false and the UI shows status only ("Configured via
  environment", "Configured by file", "Saved in an earlier version", "Not configured"), never a value, never an input.
- **UI (web):** `useUiSecrets()` reads `Settings.ui_secrets`; until the server answers (loading, or a server without the
  field) it is treated as false, so Settings never renders an input or switch that would answer 409 `env_only`
  (keys: `KeyStatus` badge; Privacy & Security: loading rows, then On/Off badges naming `APERTURE_VIEW_ONLY`,
  `APERTURE_ULTRA_SECURE`, `APERTURE_INTERNET_ACCESS`, `APERTURE_CAR_CONTROL`). `last4` is never rendered.
- **Opt-in (`APERTURE_ALLOW_UI_SECRETS=true`):** the pre-#54 behaviour: keys can be saved to / removed from
  `secrets.age` (env and `_FILE` still win) and the switches can be changed. `last4` stays null.
- **Machine writes are unaffected:** the rotated Tesla refresh token (and its chain seed) are still saved to
  `secrets.age`.
- **Not gated yet:** the data-source connection of the first-run onboarding, `PUT /api/v1/mirror/config` (the
  TeslaMateApi / MyTeslaMate password or token, or `APERTURE_TMAPI_*` env). It stays editable in the UI so a new install
  can be set up from the browser; `MirrorStatus.token_last4` is null like every other `last4`.
- **Upgrades never loosen anything:** keys already in `secrets.age` keep working read-only (source `settings`; startup
  logs the variable names to move, never values). Stored switches still apply on top of the environment:
  effective `ultra_secure = APERTURE_ULTRA_SECURE || stored`, `internet = APERTURE_INTERNET_ACCESS && stored && !ultra`,
  `view_only = APERTURE_VIEW_ONLY || stored`, vehicle controls need `APERTURE_CAR_CONTROL=on` and the stored switch.
  Undoing a stricter stored switch needs the opt-in once.

## Ultra Secure Mode

Settings → Privacy & Security. Stored in `aperture.settings` under `security` (`{ultra_secure, internet_access,
vehicle_controls}`), applied at startup and on every change:
- **Internet:** `egress::set_internet_access(!ultra_secure && internet_access)`. Off blocks every external purpose
  (DCFC Tracker, Ion's cloud providers, NHTSA, EIA, ECB, Tesla Fleet); Cloudflare Access signing keys stay reachable in
  `cloudflare_access` mode. Internal services (TeslaMate DB/MQTT, ntfy/webhook, a local AI model) keep working.
- **Vehicle controls:** a runtime gate in `backend/src/control` (not compile time): blocked while `ultra_secure` or
  `!vehicle_controls`. While blocked, `CarControl::execute` refuses before the audit row and before any TeslaMateApi call,
  so nothing is sent even in a car-control build with `APERTURE_CAR_CONTROL=on`:
  - `POST /cars/:id/commands/:command` → 409 `vehicle_controls_blocked`;
  - Ion: `propose_car_command` returns a tool error (no proposal is created); applying an older `car_command`
    proposal → 409 `vehicle_controls_blocked`;
  - smart charging: `automation.available` is false, turning automation on → 409 `vehicle_controls_blocked`, and the
    scheduler sends nothing (it resumes when the block is lifted; the task keeps running).
  `Health` / `Settings` report `car_control: "disabled"` with reason `"Ultra Secure Mode"` or `"turned off in Settings"`
  and `car_commands: []`, so the UI hides every control.
- **Env lock:** `APERTURE_ULTRA_SECURE=on` (docs/NETWORK.md) forces both off for the life of the process:
  `SecuritySettings.locked = true`, `ultra_secure = true`, and loosening anything returns 409 `ultra_secure_locked`.
  `APERTURE_INTERNET_ACCESS=off` forces only internet access off (`internet_locked = true`; turning it on → 409
  `internet_locked`).
- **Environment only by default (#54):** without `APERTURE_ALLOW_UI_SECRETS=true`, `PUT /security` answers 409
  `env_only` and Settings shows these switches as read-only status with the variable that sets each one.
- **UI:** turning Ultra Secure on is instant; turning it off opens a confirmation sheet (`confirm: true`). Sections whose
  feature is blocked show "Blocked by Ultra Secure Mode", and the top bar shows a shield while the mode is on.

## View-only mode

"The main page only displays data." Settings → Privacy & Security → View-only mode, or `APERTURE_VIEW_ONLY=on`.
- **Env lock (`APERTURE_VIEW_ONLY=on`):** no mutating route is registered at all (404/405), including
  `PUT /security`, car commands and every sync/test/apply. Only `POST /auth/login` and `/auth/logout` remain.
  `SecuritySettings.view_only_locked = true`; it can't be turned off without restarting with the variable unset.
- **From Settings:** stored in `security.view_only`. Every `POST/PUT/PATCH/DELETE` answers 403 `view_only` (checked
  before the handler), except login/logout and `PUT /security` with `{ "view_only": false, "confirm": true }`.
  Ion chat is a POST and is off too (it writes conversations and proposals).
- Vehicle controls are blocked at run time while on (`car_control_reason: "View-only mode"`), so smart-charging
  automation and applied proposals send nothing either.
- `Settings.view_only` tells the UI to hide every edit control and show a "View-only" pill.
- `tests/contract.rs` enumerates every route from `docs/openapi.json` and proves both behaviours.

## Auth & SSO proxies

| `auth_mode` | Who authenticates | How Aperture verifies | `logout_url` |
|---|---|---|---|
| `tailscale` | tailnet identity | `Tailscale-User-Login` from `tailscale serve`: loopback bind, or only from a socket peer in `APERTURE_TRUSTED_PROXIES` (sidecar on its own IP, `deploy/compose/`) | `null` |
| `password` | Aperture | argon2 password → signed cookie | `null` (use `POST /auth/logout`) |
| `none` | nobody (dev) | loopback bind only | `null` |
| `cloudflare_access` | Cloudflare Access SSO | RS256 JWT from `Cf-Access-Jwt-Assertion` (or the `CF_Authorization` cookie), verified on **every** request against the team JWKS: `aud` ∋ `APERTURE_CF_AUD`, `iss` = `https://$APERTURE_CF_TEAM_DOMAIN`, `exp`/`nbf` ±30 s, `type` = `app`, `email` required. `Cf-Access-Authenticated-User-Email` is ignored. | `/cdn-cgi/access/logout` |
| `pangolin` | Pangolin SSO | `Remote-Email` (else `Remote-User`) **only** if the TCP peer is in `APERTURE_TRUSTED_PROXIES` and/or the shared-secret header matches `APERTURE_PROXY_SECRET` (constant-time). At least one is required or Aperture refuses to start. | `APERTURE_LOGOUT_URL` or `null` |
| `proxy_header` | any SSO proxy | like `pangolin`, identity header from `APERTURE_PROXY_USER_HEADER` | `APERTURE_LOGOUT_URL` or `null` |

All modes honour `APERTURE_ALLOWED_USERS` (case-insensitive; a user outside it gets 401). Env reference:
`APERTURE_CF_TEAM_DOMAIN` (`your-team.cloudflareaccess.com`), `APERTURE_CF_AUD` (Application AUD tag),
`APERTURE_TRUSTED_PROXIES` (comma-separated CIDRs, matched against the socket peer, never `X-Forwarded-For`),
`APERTURE_PROXY_SECRET` (≥ 32 chars), `APERTURE_PROXY_SECRET_HEADER` (default `X-Aperture-Proxy-Secret`),
`APERTURE_PROXY_USER_HEADER` (comma-separated, first non-empty wins), `APERTURE_LOGOUT_URL` (path or `https://` URL).
Setup guides: [`docs/ACCESS.md`](ACCESS.md).

**UI behaviour (binding for `web/`):**
- Show the password form **only** when `auth_mode === "password"`. In `cloudflare_access` / `pangolin` /
  `proxy_header` there is no Aperture login: the user already signed in at the proxy.
- A 401 whose `error.auth_mode` is an SSO mode means the proxy session expired: show a non-blocking banner
  "Your session expired — Reload" (Cloudflare: "Your Cloudflare session expired"), where Reload does a full
  `location.reload()` so the proxy can run its sign-in redirect. Pause polling / SSE until then.
- Behind Cloudflare an expired session can also surface as a **network error** instead of a 401: Access answers
  the XHR with a cross-origin redirect to `<team>.cloudflareaccess.com`, which `fetch` reports as a `TypeError`
  (and `EventSource` as an error). When `auth_mode === "cloudflare_access"`, treat a same-origin `/api` fetch
  `TypeError` or a repeated SSE error followed by a failing `GET /auth/me` the same way (banner + reload).
- Sign out: `POST /api/v1/auth/logout` (with `X-Aperture: 1`), then, if `Me.logout_url` is non-null,
  `window.location.assign(logout_url)`. Hide "Sign out" when `auth_mode` is `tailscale`/`none`, or when it is
  `pangolin`/`proxy_header` with `logout_url === null`.
- Cloudflare logout ends the Access session for **all** apps of that team, not just Aperture; the UI may say so.
