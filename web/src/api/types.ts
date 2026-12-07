import type { components, operations } from './schema'

/** Generated from docs/openapi.json (`pnpm gen:api`); the types below alias it. */
export type Schemas = components['schemas']

// ---- Request bodies: always the generated contract types (the backend rejects anything else).
export type AppSettingsPatch = Schemas['AppSettingsPatch']
export type InsightSettingsPatch = Schemas['InsightSettingsPatch']
export type ParkingSettingsPatch = Schemas['ParkingSettingsPatch']
export type VehicleSettingsPatch = Schemas['VehicleSettingsPatch']
export type ProviderId = Schemas['ProviderId']
export type VehicleProfileInput = Schemas['VehicleProfileInput']
export type GarageSummary = Schemas['GarageSummary']
export type GarageDriveStats = Schemas['GarageDriveStats']
export type GarageChargeStats = Schemas['GarageChargeStats']
export type ChargeCostPatch = Schemas['ChargeCostPatch']
export type RecalcInput = Schemas['RecalcInput']
export type GeofenceTariffInput = Schemas['GeofenceTariffInput']
export type TariffPreviewInput = Schemas['TariffPreviewInput']
export type McpClientInput = Schemas['McpClientInput']
export type LoginBody = Schemas['LoginBody']
export type VehicleInput = Schemas['VehicleInput']
export type TeslaSyncInput = Schemas['TeslaSyncInput']
export type ChatInput = Schemas['ChatInput']
/** Query of `GET /cars/{id}/range`. */
export type RangeRequestQuery = NonNullable<operations['range_predict']['parameters']['query']>

// Mirrors docs/API.md exactly. Do not diverge — change the contract first.
export type ISO = string

/** docs/API.md `DataSource`: TeslaMate's Postgres + MQTT (default) or a mirror of a TeslaMateApi (e.g. MyTeslaMate). */
export type DataSource = 'teslamate' | 'teslamateapi'

/**
 * `source` is optional here until `pnpm gen:api` picks it up from the backend; read it as
 * `health.source ?? 'teslamate'` (an older backend has no mirror mode).
 */
export type Health = Schemas['Health'] & { source?: DataSource }

/** GET /api/v1/mirror (docs/API.md "Data source: TeslaMateApi mirror"). In "teslamate" mode only `source` is meaningful. */
export interface MirrorStatus {
  source: DataSource
  /** TeslaMateApi host, e.g. "demo.api.myteslamate.com"; never the token */
  host: string | null
  auth: 'basic' | 'bearer' | null
  token_last4: string | null
  /** result of the last request; null before the first */
  reachable: boolean | null
  /** e.g. Ultra Secure Mode blocks an external host */
  blocked_reason: string | null
  syncing: boolean
  last_sync_at: ISO | null
  last_success_at: ISO | null
  last_error: string | null
  /** last successful /status poll */
  live_polled_at: ISO | null
  counts: { cars: number; drives: number; drives_with_path: number; charges: number; charges_with_curve: number; updates: number }
  /** every finished drive/charge has its detail */
  backfill_complete: boolean
  /** where the mirror config came from: env / _FILE (read-only in the UI) or saved in Settings; null = none */
  config_source: MirrorConfigSource | null
  /** "myteslamate" for a *.api.myteslamate.com host, else "teslamateapi"; null = no mirror */
  provider: MirrorProvider | null
  /** Basic-auth user name (not a secret); null for bearer */
  user: string | null
  /** how geofences relate to the user's TeslaMate; null in "teslamate" mode */
  geofences: GeofenceSync | null
}

/**
 * docs/API.md `GeofenceSync`: "aperture_only" (the TeslaMateApi has no geofence endpoints), "synced" (mirrored, edits
 * go to TeslaMate first), "synced_read_only" (mirrored, but the TeslaMateApi refuses writes: ENABLE_GEOFENCE_WRITES).
 */
export type GeofenceSync = 'aperture_only' | 'synced' | 'synced_read_only'
/** docs/API.md `GeofenceOrigin`: TeslaMate's geofence, or one that exists in Aperture only. */
export type GeofenceOrigin = 'teslamate' | 'aperture'

/** docs/API.md `MirrorProvider`: MyTeslaMate's hosted "TeslaMate API" add-on, or a self-hosted TeslaMateApi. */
export type MirrorProvider = 'myteslamate' | 'teslamateapi'
export type MirrorConfigSource = 'env' | 'file' | 'settings'
export type MirrorAuth = 'basic' | 'bearer'

/** docs/API.md `SetupState` (GET /setup). */
export type SetupState = 'unconfigured' | 'teslamate' | 'myteslamate' | 'teslamateapi'
export interface SetupStatus {
  state: SetupState
  /** PUT /mirror/config can work (no DATABASE_*, Aperture's own database, not set via env) */
  can_configure_mirror: boolean
  /** master key loaded: the password/token can be saved */
  encryption: boolean
  view_only: boolean
}

/** Body of POST /mirror/test and PUT /mirror/config (`reset` is PUT only). */
export type MirrorConfigInput = Schemas['MirrorConfigInput']
export interface MirrorTestCar {
  id: number
  name: string | null
}
export interface MirrorUnits {
  length: 'km' | 'mi'
  temperature: 'C' | 'F'
}
export type MirrorTestErrorCode = 'blocked' | 'unauthorized' | 'addon_off' | 'unreachable' | 'upstream'
export interface MirrorTestResult {
  ok: boolean
  provider: MirrorProvider
  cars: MirrorTestCar[]
  units: MirrorUnits | null
  /** safe, user-facing; never the token */
  error: string | null
  error_code: MirrorTestErrorCode | null
}

/** docs/NETWORK.md: what Aperture may contact right now. */
export interface EgressStatus {
  /** public hosts Aperture may contact right now (e.g. "dcfctracker.com"; the selected Tesla Fleet provider's hosts) */
  external: string[]
  internal_allowed: boolean
  internal: string[]
  tailnet: boolean
  ai_provider: 'anthropic' | 'openai' | 'gemini' | 'local' | null
  ai_host: string | null
  /** false while Ultra Secure Mode (or the Internet Access switch) has external purposes off */
  internet_access: boolean
  /** APERTURE_ULTRA_SECURE=on forces the mode for the life of the process */
  ultra_secure_locked: boolean
  fingerprint: string
}

/** Settings → Privacy & Security (GET/PUT /security). */
export interface SecuritySettings {
  /** effective: the stored switch, or forced by APERTURE_ULTRA_SECURE */
  ultra_secure: boolean
  /** the Internet Access switch as stored; ignored while ultra_secure */
  internet_access: boolean
  /** the Vehicle Controls switch as stored; ignored while ultra_secure */
  vehicle_controls: boolean
  /** APERTURE_ULTRA_SECURE=on: nothing can be loosened */
  locked: boolean
  effective: { internet: boolean; vehicle_controls: boolean }
  /** as configured at startup (compile time + env), ignoring the runtime block */
  car_control: CarControlStatus
  car_control_reason: CarControlReason | null
  /** effective View-only mode: the stored switch, or forced by APERTURE_VIEW_ONLY */
  view_only: boolean
  /** APERTURE_VIEW_ONLY=on: View-only can't be turned off (PUT /security is not registered) */
  view_only_locked: boolean
  /** read-only; docs/API.md "Secrets & encryption" */
  encryption: EncryptionStatus
  /** APERTURE_INTERNET_ACCESS=off: internet access is forced off */
  internet_locked: boolean
  /** APERTURE_ALLOW_UI_SECRETS=true: these switches can be changed here; else PUT → 409 env_only (#54) */
  ui_secrets: boolean
}
/** Where a secret comes from: env var, `<VAR>_FILE`, or saved in Settings (secrets.age). */
export type SecretSource = 'env' | 'file' | 'settings' | null
export interface EncryptionStatus {
  /** true when the master key is loaded: secrets.age, Ion history and raw Tesla JSON are encrypted */
  at_rest: boolean
  master_key: 'present' | 'missing'
  scheme: 'age'
  /** a legacy plaintext secrets.env exists and is ignored until a master key is configured */
  plaintext_pending: boolean
  /** Ion conversations are stored (encrypted); false without a master key (memory only) */
  ion_history: boolean
  /** raw Tesla charging-history JSON is stored (encrypted); false without a master key */
  tesla_raw_json: boolean
}
export type SecurityPatch = Schemas['SecurityPatch']

export type AuthMode = 'tailscale' | 'password' | 'none' | 'cloudflare_access' | 'pangolin' | 'proxy_header'

export interface Me {
  /** email (cloudflare_access), Remote-Email/Remote-User (pangolin), "admin" (password) */
  user: string | null
  auth_mode: AuthMode
  /** navigate here after POST /auth/logout to end the SSO session; null when there is none */
  logout_url: string | null
}

export interface Settings {
  teslamate: {
    unit_of_length: 'km' | 'mi'
    unit_of_temperature: 'C' | 'F'
    preferred_range: 'ideal' | 'rated'
    language: string
  }
  car_control: CarControlStatus
  car_control_reason: CarControlReason | null
  /** allowlisted commands; [] when disabled */
  car_commands: CarCommandName[]
  /** View-only mode (Settings or APERTURE_VIEW_ONLY): every mutating endpoint answers 403 view_only */
  view_only: boolean
  /** APERTURE_ALLOW_UI_SECRETS=true: API keys and Privacy & Security can be changed in Settings.
   *  false (default): they come only from the environment and Settings shows status only (#54). */
  ui_secrets: boolean
  app: AppSettings
  /** TeslaMate schema check (docs/API.md "TeslaMate schema check") */
  teslamate_schema: Schemas['SchemaReport']
}
export interface AppSettings {
  currency: string
  heatmap_default_resolution: number
  theme: 'system' | 'dark' | 'light'
}

export interface Car {
  id: number
  name: string | null
  model: string | null
  trim_badging: string | null
  /** masked: "***********" + the last 6 characters */
  vin: string | null
  efficiency: number | null
  exterior_color: string | null
  wheel_type: string | null
  free_supercharging: boolean
  /** estimate from recent charges; null when unknown */
  battery_capacity_kwh: number | null
  /** which data provider records this car */
  source: ProviderId
  /** Aperture-owned nickname (never written to TeslaMate) */
  nickname: string | null
  /** Aperture-owned free-text note */
  note: string | null
  /** what the UI shows: nickname ?? name ?? "Car {id}" */
  label: string
}

/** Departure planner ("Time to go"). */
export interface DeparturePlan {
  car_id: number
  enabled: boolean
  /** "HH:MM" local to `timezone` */
  time: string
  /** 0=Sun..6=Sat; empty = next occurrence only */
  days: number[]
  /** IANA zone, sent by the browser */
  timezone: string
  /** null = use charge_limit_soc */
  target_soc: number | null
  /** "Precondition before departure" (sent to the car only via a confirmed command) */
  precondition: boolean
  /** "Start charging so it's ready" (off-peak charging finished by departure) */
  charge_ready: boolean
}
export type DeparturePlanInput = Schemas['DeparturePlanInput']

// ---- Smart charge scheduling (docs/API.md "Smart charge scheduling")
export interface SmartChargeSettings {
  car_id: number
  enabled: boolean
  default_power_kw: number
  automation: boolean
  paused: boolean
  automation_enabled_by: string | null
  automation_enabled_at: ISO | null
}
export type SmartChargePatch = Schemas['SmartChargePatch']
export type RateKind = 'free' | 'cheap' | 'regular'
export interface RateSpan {
  start: ISO
  end: ISO
  price_per_kwh: number
  kind: RateKind
}
export interface ChargeWindow extends RateSpan {
  energy_kwh: number
  cost: number
  soc_from: number
  soc_to: number
}
export interface SmartChargePlan {
  computed_at: ISO
  departure: ISO
  timezone: string
  geofence: { id: number; name: string }
  current_soc: number
  target_soc: number
  capacity_kwh: number
  capacity_source: 'profile' | 'estimate'
  power_kw: number
  power_source: 'live' | 'last_session' | 'default'
  energy_needed_kwh: number
  charge_hours: number
  windows: ChargeWindow[]
  rates: RateSpan[]
  cost: number
  session_fee: number | null
  charge_now_cost: number
  savings: number
  start_at: ISO | null
  ready_at: ISO | null
  meets_target: boolean
  soc_at_departure: number
  earliest_ready_at: ISO
  advice: string
}
export type SmartChargeStatus = 'off' | 'planner_off' | 'not_at_scheduled_geofence' | 'no_data' | 'ready' | 'planned'
export type AutomationState = 'inactive' | 'paused' | 'waiting' | 'charging' | 'done' | 'blocked' | 'backoff' | 'failed'
export interface SmartChargeAutomation {
  available: boolean
  active: boolean
  state: AutomationState
  message: string | null
  last_command: { command: 'charge_start' | 'charge_stop' | 'set_charge_limit' | 'wake_up'; at: ISO; ok: boolean; detail: string | null } | null
  failures: number
  retry_at: ISO | null
}
export interface SmartCharge {
  car_id: number
  settings: SmartChargeSettings
  status: SmartChargeStatus
  reason: string | null
  plan: SmartChargePlan | null
  automation: SmartChargeAutomation
}

// ---- Car control (optional TeslaMateApi; off by default)
export type CarControlStatus = 'enabled' | 'disabled'
export type CarControlReason = 'disabled by environment' | 'not compiled in' | 'Ultra Secure Mode' | 'turned off in Settings'
export type CarCommandName =
  | 'wake_up'
  | 'charge_start'
  | 'charge_stop'
  | 'set_charge_limit'
  | 'set_charging_amps'
  | 'charge_port_door_open'
  | 'charge_port_door_close'
  | 'auto_conditioning_start'
  | 'auto_conditioning_stop'
  | 'set_temps'
  | 'door_lock'
  | 'door_unlock'
  | 'honk_horn'
  | 'flash_lights'
  | 'set_scheduled_departure'
export type CommandParams = Record<string, number | boolean>
export type CarCommandRequest = Schemas['CarCommandRequest']
export type CommandResult = Schemas['CommandResult']
export type CommandLogEntry = Schemas['CommandLogEntry']

export interface LiveState {
  car_id: number
  updated_at: ISO | null
  display_name: string | null
  state: 'online' | 'asleep' | 'offline' | 'driving' | 'charging' | 'updating' | 'suspended' | (string & {}) | null
  since: ISO | null
  healthy: boolean | null
  version: string | null
  update_available: boolean | null
  update_version: string | null
  latitude: number | null
  longitude: number | null
  heading: number | null
  elevation: number | null
  geofence: string | null
  shift_state: string | null
  speed: number | null
  power: number | null
  odometer: number | null
  battery_level: number | null
  usable_battery_level: number | null
  est_battery_range_km: number | null
  rated_battery_range_km: number | null
  ideal_battery_range_km: number | null
  plugged_in: boolean | null
  charge_port_door_open: boolean | null
  charge_energy_added: number | null
  charge_limit_soc: number | null
  charger_power: number | null
  charger_voltage: number | null
  charger_actual_current: number | null
  charger_phases: number | null
  charge_current_request: number | null
  charge_current_request_max: number | null
  time_to_full_charge: number | null
  scheduled_charging_start_time: ISO | null
  locked: boolean | null
  sentry_mode: boolean | null
  windows_open: boolean | null
  doors_open: boolean | null
  trunk_open: boolean | null
  frunk_open: boolean | null
  is_user_present: boolean | null
  is_climate_on: boolean | null
  is_preconditioning: boolean | null
  inside_temp: number | null
  outside_temp: number | null
  tpms_pressure_fl: number | null
  tpms_pressure_fr: number | null
  tpms_pressure_rl: number | null
  tpms_pressure_rr: number | null
  active_route_destination: string | null
  active_route_minutes_to_arrival: number | null
  active_route_miles_to_arrival: number | null
  active_route_km_to_arrival: number | null
  active_route_energy_at_arrival: number | null
  active_route_traffic_minutes_delay: number | null
  /** TeslaMate `center_display_state`; 7 = Sentry Mode alert shown */
  center_display_state: number | null
}

export interface CarSummary {
  car_id: number
  odometer_km: number | null
  lifetime: {
    distance_km: number
    drives: number
    energy_used_kwh: number
    charges: number
    energy_added_kwh: number
    cost: number | null
    efficiency_wh_km: number | null
  }
  last_30d: {
    distance_km: number
    drives: number
    energy_added_kwh: number
    cost: number | null
    efficiency_wh_km: number | null
  }
  last_drive: DriveSummary | null
  last_charge: ChargeSummary | null
}

export interface Place {
  address: string | null
  geofence_id: number | null
  geofence_name: string | null
  latitude: number | null
  longitude: number | null
}

export interface DriveSummary {
  id: number
  car_id: number
  start_date: ISO
  end_date: ISO | null
  duration_min: number | null
  start: Place
  end: Place
  distance_km: number | null
  speed_max: number | null
  power_max: number | null
  power_min: number | null
  start_battery_level: number | null
  end_battery_level: number | null
  start_range_km: number | null
  end_range_km: number | null
  energy_kwh: number | null
  efficiency_wh_km: number | null
  outside_temp_avg: number | null
  inside_temp_avg: number | null
  ascent: number | null
  descent: number | null
}
/** [lat, lon, unix_ms, speed_kmh|null, power_kw|null, elevation_m|null, battery_level|null] */
export type PathPoint = [number, number, number, number | null, number | null, number | null, number | null]
export interface DriveDetail extends DriveSummary {
  path: PathPoint[]
}

export interface ChargeSummary {
  id: number
  car_id: number
  start_date: ISO
  end_date: ISO | null
  duration_min: number | null
  place: Place
  kind: 'ac' | 'dc' | null
  fast_charger_brand: string | null
  energy_added_kwh: number | null
  energy_used_kwh: number | null
  charger_efficiency: number | null
  start_battery_level: number | null
  end_battery_level: number | null
  start_range_km: number | null
  end_range_km: number | null
  power_max_kw: number | null
  outside_temp_avg: number | null
  cost: number | null
  cost_per_kwh: number | null
  /** where `cost` came from; null when there is no cost */
  cost_source: CostSource | null
  /** DCFC Tracker price suggestion (any status), if one exists */
  price_suggestion: PriceSuggestionBrief | null
  /** the Tesla-billed session matched to this charge (Tesla Fleet connection), any status */
  tesla_bill: TeslaBillBrief | null
  /** charging network (see "Charging networks"); null only when kind is null and nothing identifies it */
  network: NetworkRef | null
}
/** "tesla": the amount Tesla billed for this Supercharger session (Tesla Fleet connection). */
export type CostSource = 'teslamate' | 'geofence' | 'manual' | 'dcfc' | 'schedule' | 'tesla'
/** [unix_ms, battery_level, charger_power_kw, charger_voltage, charger_actual_current, outside_temp] */
export type ChargePoint = [number, number | null, number | null, number | null, number | null, number | null]
export interface ChargeDetail extends ChargeSummary {
  samples: ChargePoint[]
  /** only when the session's geofence has an enabled schedule; computed live */
  cost_breakdown: CostBreakdown | null
}

export type Bucket = 'day' | 'week' | 'month' | 'year'

export type DriveStats = Schemas['DriveStats']

export interface ChargeStats {
  totals: {
    sessions: number
    energy_added_kwh: number
    energy_used_kwh: number
    cost: number | null
    avg_cost_per_kwh: number | null
    charger_efficiency: number | null
    duration_min: number
    ac_kwh: number
    dc_kwh: number
    free_kwh: number
  }
  buckets: { start: ISO; sessions: number; energy_added_kwh: number; cost: number | null; ac_kwh: number; dc_kwh: number }[]
  by_location: {
    geofence_id: number | null
    name: string
    sessions: number
    energy_added_kwh: number
    cost: number | null
    cost_per_kwh: number | null
  }[]
  soc_start_histogram: { soc: number; count: number }[]
  soc_end_histogram: { soc: number; count: number }[]
}

// ---------------------------------------------------------------- charging networks
/** A known key ("tesla", "evgo", "electrify_america", …, "other_dc", "home", "other_ac") or a slug: ^[a-z0-9_]{1,40}$ */
export type NetworkKey = string
export type NetworkSource = 'tesla_bill' | 'teslamate' | 'dcfc' | 'name' | 'kind'
export interface NetworkRef {
  key: NetworkKey
  name: string
  source: NetworkSource
}
export interface StationStats {
  /** DCFC station name, else the Tesla bill's site name, else geofence name, else address, else "Unknown" */
  name: string
  geofence_id: number | null
  /** of the most recent session */
  latitude: number | null
  longitude: number | null
  sessions: number
  energy_added_kwh: number
  cost: number | null
  /** priced sessions only */
  cost_per_kwh: number | null
  duration_min: number
  /** Σ added / Σ hours */
  avg_power_kw: number | null
  power_max_kw: number | null
  last_date: ISO
}
export interface NetworkStats {
  key: NetworkKey
  name: string
  /** the kind of most of its sessions; ties → dc */
  kind: 'ac' | 'dc'
  sessions: number
  /** cost known */
  priced_sessions: number
  /** cost = 0 */
  free_sessions: number
  energy_added_kwh: number
  energy_used_kwh: number
  /** Σ known costs */
  cost: number | null
  /** Σ cost / Σ added over priced sessions */
  cost_per_kwh: number | null
  /** Σ cost / priced_sessions */
  cost_per_session: number | null
  duration_min: number
  avg_duration_min: number | null
  avg_energy_kwh: number | null
  /** Σ added / Σ hours (sessions with duration > 0) */
  avg_power_kw: number | null
  /** max of sessions */
  power_max_kw: number | null
  avg_soc_start: number | null
  avg_soc_end: number | null
  /** 0..1 of the window's Σ cost */
  share_cost: number | null
  /** 0..1 of the window's Σ added */
  share_energy: number
  first_date: ISO
  last_date: ISO
  /** ≤ 20, most sessions first, then energy */
  stations: StationStats[]
}
export interface ChargingNetworks {
  totals: { sessions: number; energy_added_kwh: number; cost: number | null; duration_min: number; networks: number }
  /** most cost first (null = 0), then energy, then name */
  networks: NetworkStats[]
  /** chronological; only buckets with sessions; per bucket only networks with sessions */
  buckets: { start: ISO; networks: { key: NetworkKey; sessions: number; energy_added_kwh: number; cost: number | null }[] }[]
}
export interface NetworkCurveSession {
  charge_id: number
  start_date: ISO
  /** as StationStats.name */
  station: string
  soc_start: number | null
  soc_end: number | null
  power_max_kw: number | null
  energy_added_kwh: number | null
  outside_temp_avg: number | null
  /** [soc bin, kW], ascending soc */
  points: [number, number][]
}
export interface NetworkCurve {
  key: NetworkKey
  name: string
  /** bins with ≥ 1 session; power_kw = median of the sessions' bin values */
  typical: { soc: number; power_kw: number; sessions: number }[]
  /** newest first, ≤ 40 */
  sessions: NetworkCurveSession[]
  trend: { start: ISO; sessions: number; avg_power_kw: number | null; power_max_kw: number | null; cost_per_kwh: number | null }[]
}

export type BillingType = 'per_kwh' | 'per_minute'

export interface Geofence {
  id: number
  name: string
  latitude: number
  longitude: number
  radius: number
  billing_type: BillingType
  cost_per_unit: number | null
  session_fee: number | null
  inserted_at: ISO
  updated_at: ISO
  stats: { charges: number; drives_start: number; drives_end: number }
  /** time-of-use schedule, if one was ever saved */
  tariff: GeofenceTariff | null
  origin: GeofenceOrigin
}
export type GeofenceInput = Schemas['GeofenceInput']
export type GeofenceImpact = Schemas['GeofenceImpact']
export type RecalcResult = Schemas['RecalcResult']

// ---- Time-of-use pricing. Rule times are local wall-clock in `timezone`.
export type Weekday = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat' | 'sun'
export interface WeekTime {
  day: Weekday
  /** "HH:MM", 00:00..23:59 */
  time: string
}
export type Rate = { type: 'free' } | { type: 'per_kwh'; price: number } | { type: 'per_minute'; price: number }
export interface RateRule {
  name: string
  /** half-open [start, end) on the weekly clock; end ≤ start wraps; end == start = all week */
  start: WeekTime
  end: WeekTime
  /** 1..12; null = every month */
  months: number[] | null
  rate: Rate
  /** highest matching wins; ties → earlier rule */
  priority: number
}
export interface RateSchedule {
  timezone: string
  default: Rate
  rules: RateRule[]
  session_fee: number | null
}
export interface FlatTariff {
  billing_type: BillingType
  cost_per_unit: number | null
  session_fee: number | null
}
export interface GeofenceTariff {
  geofence_id: number
  enabled: boolean
  schedule: RateSchedule
  updated_at: ISO
  enabled_at: ISO | null
  /** TeslaMate's flat tariff, recorded on enable and restored on disable */
  saved_flat: FlatTariff | null
}
export interface CostSegment {
  start: ISO
  end: ISO
  rate: Rate
  /** null = the default rate */
  rule: string | null
  energy_kwh: number
  minutes: number
  cost: number
}
export interface CostBreakdown {
  total: number | null
  session_fee: number | null
  free_supercharging: boolean
  energy_kwh: number | null
  segments: CostSegment[]
}
export type TariffPreview = Schemas['TariffPreview']

export interface HeatCell {
  h3: string
  kwh: number
  regen_kwh: number
  km: number
  wh_per_km: number | null
  samples: number
}
export type HeatMetric = 'energy' | 'efficiency'
export interface Heatmap {
  resolution: number
  metric: HeatMetric
  cells: HeatCell[]
  max_kwh: number
  max_wh_per_km: number | null
  drives: number
  /** [minLon, minLat, maxLon, maxLat] */
  bounds: [number, number, number, number] | null
}

export type MapConfig = Schemas['MapConfig']

export type LiveEvent = { type: 'state'; car_id: number; state: LiveState }

export interface Page<T> {
  items: T[]
  next_cursor: string | null
}

export interface ApiErrorBody {
  /** `auth_mode` is present on every 401 */
  error: { code: string; message: string; auth_mode?: AuthMode }
}

// ---------------------------------------------------------------- DCFC Tracker (prices are USD)
export type SuggestionStatus = 'pending' | 'accepted' | 'rejected' | 'auto' | 'undone'
export type PriceUnit = 'kWh' | 'minute'
export interface PriceSuggestionBrief {
  cost: number
  rate: number
  unit: PriceUnit
  station_name: string
  network: string | null
  status: SuggestionStatus
  converted: FxConverted | null
}
/** USD → app currency at the ECB reference rate of the session day (only with ECB conversion on). */
export interface FxConverted {
  currency: string
  cost: number
  /** 1 USD in `currency` */
  rate: number
  /** YYYY-MM-DD */
  date: string
  source: 'ecb'
}
export interface PriceSuggestion {
  charge_id: number
  station_id: string
  station_name: string
  network: string | null
  /** https://dcfctracker.com/… only */
  station_url: string | null
  distance_m: number
  unit: PriceUnit
  rate: number
  session_fee: number | null
  cost: number
  currency: 'USD'
  member_rate: boolean
  price_basis: 'history' | 'current'
  price_captured_at: ISO | null
  applied_cost: number | null
  converted: FxConverted | null
  status: SuggestionStatus
  created_at: ISO
  updated_at: ISO
}
export type DcfcMode = 'suggest' | 'auto'
export interface DcfcSettings {
  enabled: boolean
  mode: DcfcMode
  /** auto only applies when auto_available */
  effective_mode: DcfcMode
  use_member_rate: boolean
  currency: string
  /** currency is USD, or ECB conversion is on */
  auto_available: boolean
  /** USD prices are converted with ECB rates (InsightSettings.ecb_enabled) */
  fx_enabled: boolean
  key: {
    configured: boolean
    source: SecretSource
    /** never the key itself */
    last4: string | null
    /** whether a key entered here can be saved (state dir writable) */
    writable: boolean
    state_dir: string
  }
}
export type DcfcSettingsInput = Schemas['DcfcSettingsInput']
export type DcfcTestResult = Schemas['DcfcTestResult']
export interface DcfcRunResult {
  processed: number
  suggested: number
  auto_applied: number
  unmatched: number
  errors: number
}
export type DcfcStatus = Schemas['DcfcStatus']

// ---------------------------------------------------------------- Insights pack (PLAN.md §5c)
export type VehicleMode = 'auto' | 'class' | 'custom'
export type VehicleClassId = 'midsize_sedan_v6' | 'large_luxury_sedan_v8' | 'midsize_suv_v6' | 'large_suv_v8' | 'fullsize_pickup_v8'
export type FuelGrade = 'regular' | 'premium'
export type FuelPriceSource = 'manual' | 'eia'
export type EiaArea = 'NUS' | 'R10' | 'R20' | 'R30' | 'R40' | 'R50' | 'SCA'
export type InsightSettings = Schemas['InsightSettings']
export interface VehicleClass {
  id: VehicleClassId
  label: string
  mpg: number
  l_per_100km: number
  grade: FuelGrade
  examples: string
  tesla_models: string[]
}
export interface ComparisonVehicle {
  mode: VehicleMode
  class_id: VehicleClassId | null
  label: string
  mpg: number
  l_per_100km: number
  grade: FuelGrade
  car_model: string | null
}
export type FuelFallbackReason = 'eia_disabled' | 'no_key' | 'no_data' | 'no_fx'
export interface FuelStatus {
  vehicle: ComparisonVehicle | null
  classes: VehicleClass[]
  areas: { id: EiaArea; label: string }[]
  units: 'km' | 'mi'
  currency: string
  eia: {
    enabled: boolean
    area: EiaArea
    grade: FuelGrade
    key: { configured: boolean; source: SecretSource; last4: string | null; writable: boolean; state_dir: string }
    last_sync: ISO | null
    last_error: string | null
    running: boolean
    weeks: number
    history_from: string | null
    latest: { week: string; usd_per_gal: number } | null
  }
  ecb: {
    enabled: boolean
    needed: boolean
    last_sync: ISO | null
    last_error: string | null
    history_from: string | null
    latest: { date: string; rate: number } | null
  }
  price: {
    source: FuelPriceSource
    per_l: number
    per_gal: number
    week: string | null
    fx_date: string | null
    fallback_reason: FuelFallbackReason | null
  }
}
export type FuelInput = Schemas['FuelInput']

export interface BatteryMonth {
  month: ISO
  capacity_kwh: number
  range_at_100_km: number
  samples: number
}
export type BatteryHealth = Schemas['BatteryHealth']

export interface IdlePeriod {
  start: ISO
  end: ISO
  hours: number
  start_soc: number | null
  end_soc: number | null
  soc_lost: number | null
  start_range_km: number | null
  end_range_km: number | null
  range_lost_km: number | null
  energy_kwh: number | null
  asleep_pct: number | null
  per_day_km: number | null
  per_day_pct: number | null
  per_day_kwh: number | null
}
export interface VampireDrain {
  car_id: number
  min_hours: number
  totals: {
    periods: number
    hours: number
    range_lost_km: number
    soc_lost: number
    energy_kwh: number
    per_day_km: number | null
    per_day_pct: number | null
    per_day_kwh: number | null
    asleep_pct: number | null
  }
  rates: { asleep_w: number | null; awake_w: number | null }
  periods: IdlePeriod[]
}
export type EnergyBreakdown = Schemas['EnergyBreakdown']
export interface Savings {
  car_id: number
  from: ISO | null
  to: ISO | null
  distance_km: number
  ev_kwh: number
  ev_cost: number | null
  uncosted_kwh: number
  /** false when some sessions have no cost: show savings as "incomplete" */
  ev_cost_complete: boolean
  petrol_litres: number
  petrol_cost: number
  saved: number | null
  ev_co2_kg: number
  petrol_co2_kg: number
  co2_saved_kg: number
  petrol_co2_kg_per_l: number
  fuel: {
    vehicle: ComparisonVehicle
    price_source: FuelPriceSource
    grade: FuelGrade
    area: EiaArea | null
    avg_price_per_l: number | null
    eia_km: number
    fallback_km: number
    fx: { source: 'ecb'; currency: string; date: string } | null
  }
  settings: InsightSettings
}

export interface TripSummary {
  /** first drive's id */
  id: number
  car_id: number
  start_date: ISO
  end_date: ISO
  duration_min: number
  driving_min: number
  charging_min: number
  start: Place
  end: Place
  farthest: Place
  distance_km: number
  energy_kwh: number
  efficiency_wh_km: number | null
  charged_kwh: number
  cost: number | null
  drives: number
  charging_stops: number
  dc_stops: number
  start_battery_level: number | null
  end_battery_level: number | null
  drive_ids: number[]
  charge_ids: number[]
}
export type TripLeg = { kind: 'drive'; drive: DriveSummary } | { kind: 'charge'; charge: ChargeSummary }
export interface TripDetail extends TripSummary {
  legs: TripLeg[]
  path: PathPoint[]
}

export interface Recap {
  car_id: number
  period: 'month' | 'year'
  label: string
  from: ISO
  to: ISO
  distance_km: number
  drives: number
  driving_min: number
  days_driven: number
  energy_kwh: number
  efficiency_wh_km: number | null
  charged_kwh: number
  added_kwh: number
  charging_sessions: number
  ac_kwh: number
  dc_kwh: number
  cost: number | null
  cost_per_100km: number | null
  idle_kwh: number
  savings: Savings
  top_places: { name: string; geofence_id: number | null; visits: number }[]
  longest_trip: TripSummary | null
  longest_drive: DriveSummary | null
  most_efficient_drive: DriveSummary | null
  buckets: { start: ISO; distance_km: number; energy_kwh: number; cost: number | null }[]
}

// ---------------------------------------------------------------- Notifications (opt-in egress)
export type NotifyEvent = 'charge_complete' | 'plugged_not_charging' | 'unplugged_below' | 'sentry_triggered' | 'update_available' | 'smart_charge_failed'
export type NotifyProvider = 'ntfy' | 'webhook'
export interface NotificationSettings {
  enabled: boolean
  provider: NotifyProvider
  events: Record<NotifyEvent, boolean>
  unplugged_below_pct: number
  target: {
    configured: boolean
    source: SecretSource
    /** host only; never the path (ntfy topic) or query */
    host: string | null
    writable: boolean
    state_dir: string
  }
  token: { configured: boolean; source: SecretSource; last4: string | null }
  last_sent: ISO | null
  last_error: string | null
}
export type NotificationSettingsInput = Schemas['NotificationSettingsInput']
export type NotificationTestResult = Schemas['NotificationTestResult']

// ---- Ion: the AI assistant + MCP server (docs/API.md). Money in USD.
export type AiProvider = 'anthropic' | 'openai' | 'gemini' | 'local'
export type AiEffort = 'low' | 'medium' | 'high'
export interface AiModelInfo {
  id: string
  label: string
  input_usd_per_mtok: number
  output_usd_per_mtok: number
  cache_read_usd_per_mtok: number | null
}
export interface AiUsage {
  /** "2026-11" (UTC) */
  month: string
  spent_usd: number
  cap_usd: number
  remaining_usd: number
  requests: number
  input_tokens: number
  output_tokens: number
  cache_read_tokens: number
  cache_write_tokens: number
  /** calls to models without a known price (not counted in spent_usd) */
  unpriced_requests: number
}
export interface AiProviderView {
  id: AiProvider
  label: string
  /** fixed host; null for local */
  host: string | null
  key_required: boolean
  key: { configured: boolean; source: SecretSource; last4: string | null }
  model: string
  models: AiModelInfo[]
  priced: boolean
}
export interface AiSettings {
  enabled: boolean
  provider: AiProvider
  model: string
  local_url: string | null
  effort: AiEffort
  monthly_cap_usd: number
  share_precise_locations: boolean
  mcp_enabled: boolean
  providers: AiProviderView[]
  keys_writable: boolean
  state_dir: string
  usage: AiUsage
}
export type AiSettingsInput = Schemas['AiSettingsInput']

export type AiConversation = Schemas['AiConversation']
export interface AiToolActivity {
  id: string
  name: string
  label: string
  /** null while running */
  ok: boolean | null
}
export type AiStopReason = 'end_turn' | 'max_tokens' | 'iteration_limit' | 'spend_cap' | null
export interface AiMessage {
  id: string
  role: 'user' | 'assistant'
  text: string
  tools: AiToolActivity[]
  proposals: AiProposal[]
  created_at: ISO
  stop_reason: AiStopReason
}
export type AiConversationDetail = Schemas['AiConversationDetail']

export type AiProposalKind = 'charge_cost' | 'geofence_create' | 'geofence_update' | 'geofence_delete' | 'geofence_schedule' | 'dcfc_accept' | 'departure_plan' | 'smart_charge_plan' | 'car_command'
export type AiProposalStatus = 'pending' | 'applied' | 'dismissed' | 'undone' | 'expired'
export interface AiProposal {
  id: string
  kind: AiProposalKind
  status: AiProposalStatus
  title: string
  summary: string
  reason: string | null
  before: Record<string, unknown> | null
  after: Record<string, unknown> | null
  target: { type: 'charge' | 'geofence' | 'car'; id: number | null }
  undoable: boolean
  source: 'chat' | 'mcp'
  source_label: string
  conversation_id: string | null
  error: string | null
  created_at: ISO
  applied_at: ISO | null
  expires_at: ISO
}
export type AiAuditEntry = Schemas['AiAuditEntry']

export type McpClient = Schemas['McpClient']
export type McpClientCreated = Schemas['McpClientCreated']

export type AiChatRequest = Schemas['ChatInput']
export type AiChatEvent =
  | { type: 'conversation'; conversation_id: string; turn_id: string }
  | { type: 'text'; delta: string }
  | { type: 'tool'; id: string; name: string; label: string; status: 'running' | 'ok' | 'error' }
  | { type: 'proposal'; proposal: AiProposal }
  | { type: 'notice'; code: 'fallback' | 'max_tokens' | 'iteration_limit'; message: string }
  | {
      type: 'done'
      stop_reason: AiStopReason
      cost_usd: number
      month_spent_usd: number
      usage: { input_tokens: number; output_tokens: number; cache_read_input_tokens: number; cache_creation_input_tokens: number }
    }
  | { type: 'error'; code: string; message: string }

// ---- Vehicle profile (offline VIN decode + spec table; NHTSA opt-in)
export type Chemistry = 'lfp' | 'nca' | 'nmc' | 'unknown'
export type Confidence = 'exact' | 'approx'
export interface VinCode {
  code: string
  /** "unknown" when not in the reviewed table */
  label: string
  known: boolean
}
export interface VinDecode {
  valid_format: boolean
  check_digit_ok: boolean
  manufacturer: VinCode
  region: string | null
  model: VinCode
  body: VinCode
  restraints: VinCode
  battery: VinCode
  chemistry_hint: Chemistry
  drive_unit: VinCode
  motors: number | null
  model_year: number | null
  plant: VinCode
}
export interface Warranty {
  years: number
  /** null = unlimited */
  km: number | null
  min_retention_pct: number | null
}
export interface WheelSpec {
  wheel_type: string
  diameter_in: number | null
  tyre_front: string | null
  tyre_rear: string | null
  confidence: Confidence
}
export interface VehicleSpec {
  id: string
  label: string
  usable_kwh: number
  chemistry: Chemistry
  epa_range_km: number | null
  rated_wh_km: number | null
  peak_dc_kw: number | null
  battery_warranty: Warranty
  drive_unit_warranty: Warranty
  confidence: Confidence
  sources: string[]
  matched_on: string[]
}
export interface NhtsaCheck {
  field: 'model' | 'model_year' | 'plant'
  offline: string | null
  nhtsa: string | null
  agree: boolean | null
}
export interface NhtsaDecode {
  fetched_at: ISO
  make: string | null
  model: string | null
  model_year: number | null
  series: string | null
  trim: string | null
  body_class: string | null
  drive_type: string | null
  plant_city: string | null
  plant_country: string | null
  electrification_level: string | null
  battery_type: string | null
  battery_kwh: number | null
  error_code: string | null
  cross_check: NhtsaCheck[]
  filled: string[]
}
export interface VehicleProfile {
  car_id: number
  name: string | null
  vin_masked: string | null
  model_name: string | null
  model_year: number | null
  factory: string | null
  drive_unit: string | null
  battery: string | null
  chemistry: Chemistry
  chemistry_source: 'vin' | 'spec' | 'nhtsa' | null
  vehicle_class: 'sedan' | 'suv' | 'pickup' | 'roadster' | 'truck' | null
  trim_badging: string | null
  marketing_name: string | null
  wheel_type: string | null
  decode: VinDecode | null
  spec: VehicleSpec | null
  wheels: WheelSpec | null
  nhtsa: NhtsaDecode | null
}
export interface ChargeAdvice {
  chemistry: Chemistry
  daily_limit_pct: number
  weekly_full: boolean
  headline: string
  detail: string
}
export interface SlowSession {
  charge_id: number
  start_date: ISO
  place_name: string | null
  geofence_id: number | null
  fast_charger_brand: string | null
  start_battery_level: number | null
  power_max_kw: number
  ratio_pct: number
}
export interface ChargingCurveCheck {
  rated_peak_kw: number | null
  threshold_pct: number
  min_start_soc: number
  sessions: number
  median_peak_kw: number | null
  median_ratio_pct: number | null
  slow: SlowSession[]
  slow_count: number
}
export interface EfficiencyCheck {
  rated_wh_km: number | null
  real_wh_km: number | null
  ratio_pct: number | null
  distance_km: number
}
export interface WarrantyItem {
  years: number
  km: number | null
  /** YYYY-MM-DD */
  ends_on: string
  days_left: number
  km_left: number | null
  active: boolean
}
export interface WarrantyStatus {
  delivery_date: string
  delivery_source: 'override' | 'teslamate'
  odometer_km: number | null
  battery: WarrantyItem
  drive_unit: WarrantyItem
}
export interface VehicleSettings {
  /** sends the VIN to vpic.nhtsa.dot.gov */
  nhtsa_vin_decode: boolean
  /** sends make + model + year to api.nhtsa.gov */
  nhtsa_recalls: boolean
}
export interface VehicleReport {
  profile: VehicleProfile
  advice: ChargeAdvice
  charging_curve: ChargingCurveCheck
  efficiency: EfficiencyCheck
  warranty: WarrantyStatus | null
  battery: {
    nominal_capacity_kwh: number | null
    current_capacity_kwh: number | null
    health_pct: number | null
    degradation_pct: number | null
    basis: 'nominal' | 'estimate'
  }
  delivery_override: string | null
  settings: VehicleSettings
  nhtsa_error: string | null
}
export interface Recall {
  campaign: string
  report_date: string | null
  component: string | null
  summary: string | null
  consequence: string | null
  remedy: string | null
  park_it: boolean
  park_outside: boolean
  ota: boolean | null
}
export interface RecallList {
  enabled: boolean
  make: 'TESLA'
  model: string | null
  model_year: number | null
  fetched_at: ISO | null
  items: Recall[]
  error: string | null
}

// ---- "Can I make it?" range predictor (offline, from the user's own TeslaMate data)
export type PlaceHitKind = 'geofence' | 'address'
export interface PlaceHit {
  kind: PlaceHitKind
  id: number
  label: string
  latitude: number
  longitude: number
  visits: number
}
/** % SoC; p10 = pessimistic (high consumption), p90 = optimistic */
export interface SocBand {
  p10: number
  p50: number
  p90: number
}
export type RangeVerdict = 'yes' | 'tight' | 'charge_first' | 'stop_needed'
export interface PastCharger {
  name: string
  geofence_id: number | null
  latitude: number
  longitude: number
  sessions: number
  last_used: ISO
  max_power_kw: number | null
  along_km: number
  off_route_km: number
}
export type RangePrediction = Schemas['RangePrediction']
/** Destination: exactly one of lat+lon, geofence_id, address_id, drive_id. */
// ---- Parking history
export interface ParkingStay {
  start: ISO
  end: ISO | null
  hours: number
  drive_id: number
  next_drive_id: number | null
  place: Place
  latitude: number
  longitude: number
  start_soc: number | null
  end_soc: number | null
  soc_lost: number | null
  charged: boolean
  charged_kwh: number | null
  outside_temp: number | null
  awake_pct: number | null
  sentry_likely: boolean | null
}
export interface ParkingCell {
  h3: string
  hours: number
  stays: number
}
export interface ParkingHeatmap {
  resolution: number
  cells: ParkingCell[]
  max_hours: number
  total_hours: number
  stays: number
  hidden_stays: number
  bounds: [number, number, number, number] | null
}
export type ParkingSpot = Schemas['ParkingSpot']
export type ParkingSettings = Schemas['ParkingSettings']

// ---------------------------------------------------------------- Tesla Fleet connection (optional, off by default)
// Aperture's own connection for two extras: billed Supercharger sessions and FSD miles (Teslemetry only).
// TeslaMate's own connection to Tesla is separate and unaffected.
export type FleetProviderId = 'none' | 'myteslamate' | 'teslemetry' | 'tesla_na' | 'tesla_eu' | 'tesla_cn'
export interface FleetProviderInfo {
  id: FleetProviderId
  label: string
  kind: 'none' | 'proxy' | 'direct'
  /** API host, e.g. "api.teslemetry.com"; null for none */
  host: string | null
  /** token refresh host (Tesla direct only) */
  auth_host: string | null
  charging_history: boolean
  fsd_miles: boolean
  /** proxies: static API token; Tesla direct: OAuth refresh token */
  token_kind: 'api_token' | 'refresh_token' | null
  pricing_url: string | null
  /** where the user creates the token */
  token_url: string | null
}
export interface FleetSecretView {
  configured: boolean
  source: SecretSource
  /** never the token */
  last4: string | null
}
export interface TeslaFleetSettings {
  provider: FleetProviderId
  /** Tesla direct: the client id of your developer.tesla.com app (not a secret) */
  client_id: string | null
  import_charging: boolean
  overwrite_manual: boolean
  /** only acted on with provider "teslemetry" */
  fsd_enabled: boolean
  /** 10..5000 */
  daily_call_cap: number
  /** YYYY-MM-DD; null = 2 years before today */
  backfill_from: string | null
  providers: FleetProviderInfo[]
  token: FleetSecretView
  writable: boolean
  state_dir: string
  internet_access: boolean
  ultra_secure_locked: boolean
}
export type TeslaFleetSettingsInput = Schemas['TeslaFleetSettingsInput']
export type TeslaFleetTestResult = Schemas['TeslaFleetTestResult']
export interface TeslaSyncResult {
  fetched: number
  new: number
  matched: number
  applied: number
  unmatched: number
  skipped_manual: number
  needs_fx: number
}
export type TeslaFleetStatus = Schemas['TeslaFleetStatus']
export type TeslaSessionStatus = 'applied' | 'matched' | 'unmatched' | 'ambiguous' | 'skipped_manual' | 'needs_fx' | 'no_car'
/** 1 `from` in `to`, ECB reference rates of the session day */
export interface TeslaFx {
  from: string
  to: string
  rate: number
  /** YYYY-MM-DD */
  date: string
  source: 'ecb'
}
export interface TeslaFee {
  type: string | null
  currency: string | null
  uom: string | null
  usage: number | null
  rate: number | null
  total: number | null
}
export interface TeslaChargingSession {
  id: string
  car_id: number | null
  start: ISO
  end: ISO | null
  site_name: string | null
  location: string | null
  /** Σ fees, in `currency` */
  total: number | null
  currency: string | null
  energy_kwh: number | null
  minutes: number | null
  fees: TeslaFee[]
  charge_id: number | null
  score: number | null
  status: TeslaSessionStatus
  /** written to the session, app currency */
  applied_cost: number | null
  fx: TeslaFx | null
  has_invoice: boolean
  fetched_at: ISO
}
export interface TeslaBillBrief {
  session_id: string
  site_name: string | null
  total: number | null
  currency: string | null
  energy_kwh: number | null
  fx: TeslaFx | null
  applied_cost: number | null
  status: TeslaSessionStatus
}
export type TeslaRematchResult = Schemas['TeslaRematchResult']

// ---------------------------------------------------------------- FSD miles (Teslemetry only; an approximation)
export interface FsdSegment {
  start_ms: number
  end_ms: number
  /** counter steps × 1.609 */
  km: number
}
export type DriveFsd = Schemas['DriveFsd']
export interface FsdMonth {
  month: ISO
  fsd_km: number
  driven_km: number
  pct: number | null
}
export interface FsdDrive {
  drive_id: number
  start_date: ISO
  distance_km: number | null
  fsd_km: number
  pct: number | null
}
export type FsdSummary = Schemas['FsdSummary']

// ---- Vehicle connectivity (docs/API.md "Vehicle connectivity")
export type Connectivity = Schemas['Connectivity']
export type ConnectivityProvider = Schemas['ConnectivityProvider']
export type ConnectedVehicle = Schemas['ConnectedVehicle']
// ProviderId is exported at the top (shared with vehicle profiles, #71).
export type ProviderStatus = Schemas['ProviderStatus']

// Drivers (groundwork for clock-in/out; no UI yet)
export type Driver = Schemas['Driver']
export type DriverInput = Schemas['DriverInput']
export type DriverAssignment = Schemas['DriverAssignment']
export type CarDriver = Schemas['CarDriver']
export type ClockInInput = Schemas['ClockInInput']
export type ClockOutInput = Schemas['ClockOutInput']
export type AssignmentInput = Schemas['AssignmentInput']
