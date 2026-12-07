// Demo data for VITE_MOCK=1 and the Pages demo, from a recorded-style dataset (src/mocks/datasets/):
// a fictional driver in Austin, TX (car "Demo", zeroed VIN, Home is not a real address). `initData()`
// loads the small files once, before the mock worker starts (and in the test setup); drive paths and
// charge samples load per month on demand. Every timestamp is shifted by whole weeks (dataset.ts).
import type {
  Car, ChargeDetail, ChargePoint, ChargeSummary, DcfcSettings, DeparturePlan, DriveDetail, DriveSummary, Geofence, LiveState,
  PathPoint, PriceSuggestion, RateSchedule, Settings, CommandLogEntry,
} from '@/api/types'
import { daily } from '@/lib/tariff'
import { priceSession } from './tariff'
import { loadDataset, monthPaths, monthSamples, type Dataset, type RawPlace, type ScPrice } from './dataset'
import { classifyNetwork, datasetNetwork } from './networks'

// ---------------------------------------------------------------- utils
export function mulberry32(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
const between = (r: () => number, lo: number, hi: number) => lo + r() * (hi - lo)
const round = (v: number, d = 2) => Math.round(v * 10 ** d) / 10 ** d

export function haversineKm(lat1: number, lon1: number, lat2: number, lon2: number): number {
  const R = 6371.0088
  const toRad = Math.PI / 180
  const dLat = (lat2 - lat1) * toRad
  const dLon = (lon2 - lon1) * toRad
  const a = Math.sin(dLat / 2) ** 2 + Math.cos(lat1 * toRad) * Math.cos(lat2 * toRad) * Math.sin(dLon / 2) ** 2
  return 2 * R * Math.asin(Math.min(1, Math.sqrt(a)))
}

// ---------------------------------------------------------------- state filled by initData()
export const NOW = Date.now()
const DAY = 86_400_000

/** The loaded dataset (set by initData()). */
export let DS: Dataset = null as unknown as Dataset

export const car: Car = {
  id: 1,
  name: 'Demo',
  model: '3',
  trim_badging: null,
  // The API only ever returns the masked VIN (fake demo car).
  vin: '***********000000',
  efficiency: 0.153,
  exterior_color: null,
  wheel_type: null,
  free_supercharging: false,
  battery_capacity_kwh: 75,
  source: 'teslamate',
  nickname: null,
  note: null,
  label: 'Demo',
}

/**
 * Second demo car (multi-vehicle / garage, #55): "Juniper", a Model Y nicknamed "Jim's". Its drives and
 * charges are a seeded ~50% subset of car 1's, scaled x0.85, with ids offset by CAR2_OFFSET (see fill()).
 * Only the core per-car endpoints (state, summary, drives, charges, stats, details) are car-aware; the
 * other per-car mock endpoints (insights, heatmap, parking, range, ...) answer car 2 with car 1's data.
 */
export const CAR2_OFFSET = 100_000
export const CAR2_SCALE = 0.85
export const car2: Car = {
  id: 2,
  name: 'Juniper',
  model: 'Y',
  trim_badging: null,
  vin: '***********000001',
  efficiency: 0.153,
  exterior_color: null,
  wheel_type: null,
  free_supercharging: false,
  battery_capacity_kwh: 75,
  source: 'teslamate',
  nickname: "Jim's",
  note: 'Weekday commuter, shared with the team',
  label: "Jim's",
}
/** The cars GET /cars returns (mutable: PUT /cars/:id/profile edits them in place). */
export const cars: Car[] = [car, car2]
export const carById = (id: number): Car | undefined => cars.find((c) => c.id === id)

export const settings: Settings = {
  teslamate: { unit_of_length: 'mi', unit_of_temperature: 'F', preferred_range: 'rated', language: 'en' },
  app: { currency: 'USD', heatmap_default_resolution: 9, theme: 'light' },
  // Overridden per request by the mock car-control switch (?mockControl=on|off|notcompiled).
  car_control: 'disabled',
  car_control_reason: 'disabled by environment',
  car_commands: [],
  // Overridden per request by the mock View-only switch (mockViewOnly()).
  view_only: false,
  teslamate_schema: { status: 'ok', checked_at: '2026-01-01T00:00:00Z', teslamate_schema_version: '20260101000000', problems: [], affected: [] },
  ui_secrets: false,
}

export const geofences: Geofence[] = []
let nextGeofenceId = 1
export const allocGeofenceId = () => nextGeofenceId++

interface DriveRec {
  summary: DriveSummary
  /** out-of-town drive (either end more than 60 km from Home) */
  highway: boolean
  startOdometerKm: number
  endOdometerKm: number
  /** dataset month file */
  month: string
}
interface ChargeRec {
  summary: ChargeSummary
  /** the dataset's TeslaMate fast_charger_type and own network / price suggestion (network classification only) */
  raw: { fast_charger_type: string | null; network: unknown; price_suggestion: ChargeSummary['price_suggestion'] }
  powerKw: number
  month: string
  limitSoc: number | null
}
export const drives: DriveRec[] = []
export const charges: ChargeRec[] = []
/** Car 2's records (ids offset by CAR2_OFFSET). */
export const drives2: DriveRec[] = []
export const charges2: ChargeRec[] = []
export const drivesOf = (carId: number): DriveRec[] => (carId === 2 ? drives2 : drives)
export const chargesOf = (carId: number): ChargeRec[] => (carId === 2 ? charges2 : charges)
/** Car 2's odometer: the same trips scaled down. */
export const odometerOf = (carId: number): number => (carId === 2 ? round(lastState.odometer_km * CAR2_SCALE, 1) : round(lastState.odometer_km, 1))
/** Dataset places by id ("home", UT, businesses, Superchargers, trip destinations). */
export const places = new Map<string, RawPlace>()

let RATED_KM_PER_PCT = 5
export const ratedKmPerPct = () => RATED_KM_PER_PCT
export const capacityKwh = () => car.battery_capacity_kwh ?? 75

/** The car's state at the end of the dataset (where the live simulation starts). */
export const lastState = { at: NOW, battery_level: 60, odometer_km: 0, place_id: 'home', charge_limit_soc: 80 }

/** Home: the dataset's `home` place, at its geofence centre (where the car parks). */
export function homePlace(): { lat: number; lon: number; geofence: Geofence | null } {
  const p = [...places.values()].find((x) => x.kind === 'home')
  const g = geofences.find((f) => f.id === p?.geofence_id) ?? geofences.find((f) => f.name === 'Home') ?? null
  return { lat: g?.latitude ?? p?.latitude ?? 30.27, lon: g?.longitude ?? p?.longitude ?? -97.74, geofence: g }
}

export function computeCost(c: Pick<ChargeSummary, 'energy_used_kwh' | 'energy_added_kwh' | 'duration_min' | 'fast_charger_brand'>, g: Geofence | undefined): number | null {
  if (c.fast_charger_brand === 'Tesla' && car.free_supercharging) return 0
  if (!g || g.cost_per_unit == null) return null
  const fee = g.session_fee ?? 0
  if (g.billing_type === 'per_kwh') return round(fee + g.cost_per_unit * Math.max(c.energy_used_kwh ?? 0, c.energy_added_kwh ?? 0), 2)
  return round(fee + g.cost_per_unit * (c.duration_min ?? 0), 2)
}

const hhmm = (m: number) => `${String(Math.floor((m % 1440) / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`

/** A Supercharger's time-of-use price as a weekly schedule (the dearest window is the default rate). */
export function scSchedule(p: ScPrice, tz: string): RateSchedule | null {
  if (!p.tou?.length) return null
  const peak = p.tou.reduce((a, w) => (w[2] > a[2] ? w : a))
  const rules = p.tou
    .filter((w) => w !== peak)
    .flatMap(([a, b, rate]) => daily(rate < peak[2] * 0.6 ? 'Off-peak' : 'Mid-peak', hhmm(a), hhmm(b), { type: 'per_kwh', price: rate }))
  return { timezone: tz, default: { type: 'per_kwh', price: peak[2] }, rules, session_fee: null }
}

/** Load the dataset and fill the in-memory tables (idempotent). */
let ready: Promise<void> | null = null
export function initData(name?: string, now = Date.now()): Promise<void> {
  ready ??= loadDataset(name, now).then(fill)
  return ready
}

function fill(ds: Dataset) {
  DS = ds
  const m = ds.meta
  Object.assign(car, {
    name: m.car.name,
    model: m.car.model,
    trim_badging: m.car.trim_badging,
    efficiency: m.car.efficiency,
    exterior_color: m.car.exterior_color,
    wheel_type: m.car.wheel_type,
    free_supercharging: m.car.free_supercharging,
    battery_capacity_kwh: m.car.battery_capacity_kwh,
    label: car.nickname ?? m.car.name ?? `Car ${car.id}`,
  })
  if (m.settings?.unit_of_length) settings.teslamate.unit_of_length = m.settings.unit_of_length
  if (m.settings?.unit_of_temperature) settings.teslamate.unit_of_temperature = m.settings.unit_of_temperature
  if (m.settings?.preferred_range) settings.teslamate.preferred_range = m.settings.preferred_range
  if (m.settings?.currency) settings.app.currency = m.settings.currency
  for (const p of ds.places) places.set(p.id, p)

  // Geofences: TeslaMate's flat prices; Superchargers with time-of-use prices get an enabled schedule.
  const since = (days: number) => new Date(Date.parse(m.span.start) - days * DAY).toISOString()
  for (const g of ds.geofences) {
    const tou = m.rates?.superchargers?.[g.place_id]
    const schedule = tou ? scSchedule(tou, m.timezone) : null
    geofences.push({
      id: g.id,
      name: g.name,
      latitude: g.latitude,
      longitude: g.longitude,
      radius: g.radius,
      billing_type: g.billing_type,
      cost_per_unit: schedule ? null : g.cost_per_unit,
      session_fee: schedule ? null : g.session_fee,
      inserted_at: since(30 + g.id),
      updated_at: since(10 + (g.id % 7)),
      stats: { charges: 0, drives_start: 0, drives_end: 0 },
      tariff: schedule
        ? { geofence_id: g.id, enabled: true, schedule, updated_at: since(5), enabled_at: since(5), saved_flat: { billing_type: g.billing_type, cost_per_unit: g.cost_per_unit, session_fee: g.session_fee } }
        : null,
      // Rewritten per response by the geofence-sync mock (./geofenceSync.ts).
      origin: 'teslamate',
    })
    nextGeofenceId = Math.max(nextGeofenceId, g.id + 1)
  }

  const home = homePlace()
  const away = (id: string) => {
    const p = places.get(id)
    return !!p && haversineKm(p.latitude, p.longitude, home.lat, home.lon) > 60
  }
  const ratios: number[] = []
  for (const d of ds.drives) {
    const rest = d
    const summary: DriveSummary = {
      id: rest.id, car_id: car.id, start_date: rest.start_date, end_date: rest.end_date, duration_min: rest.duration_min,
      start: rest.start, end: rest.end, distance_km: rest.distance_km, speed_max: rest.speed_max, power_max: rest.power_max, power_min: rest.power_min,
      start_battery_level: rest.start_battery_level, end_battery_level: rest.end_battery_level, start_range_km: rest.start_range_km, end_range_km: rest.end_range_km,
      energy_kwh: rest.energy_kwh, efficiency_wh_km: rest.efficiency_wh_km, outside_temp_avg: rest.outside_temp_avg, inside_temp_avg: rest.inside_temp_avg,
      ascent: rest.ascent, descent: rest.descent,
    }
    drives.push({ summary, highway: away(d.from) || away(d.to), startOdometerKm: d.start_km, endOdometerKm: d.end_km, month: d.month })
    if (rest.start_battery_level && rest.start_range_km) ratios.push(rest.start_range_km / rest.start_battery_level)
  }
  ratios.sort((a, b) => a - b)
  if (ratios.length) RATED_KM_PER_PCT = ratios[Math.floor(ratios.length / 2)]
  for (const c of ds.charges) {
    const summary: ChargeSummary = {
      id: c.id, car_id: car.id, start_date: c.start_date, end_date: c.end_date, duration_min: c.duration_min, place: c.place, kind: c.kind,
      fast_charger_brand: c.fast_charger_brand, energy_added_kwh: c.energy_added_kwh, energy_used_kwh: c.energy_used_kwh, charger_efficiency: c.charger_efficiency,
      start_battery_level: c.start_battery_level, end_battery_level: c.end_battery_level, start_range_km: c.start_range_km, end_range_km: c.end_range_km,
      power_max_kw: c.power_max_kw, outside_temp_avg: c.outside_temp_avg, cost: c.cost, cost_per_kwh: c.cost_per_kwh,
      cost_source: c.cost == null ? null : (c.cost_source ?? 'geofence'), price_suggestion: c.price_suggestion ?? null, tesla_bill: null, network: null,
    }
    if (geofences.find((g) => g.id === summary.place.geofence_id)?.tariff?.enabled && summary.cost != null) summary.cost_source = 'schedule'
    const raw = { fast_charger_type: c.fast_charger_type ?? null, network: c.network ?? null, price_suggestion: c.price_suggestion ?? null }
    charges.push({ summary, raw, powerKw: c.power_max_kw ?? 0, month: c.month, limitSoc: c.charge_limit_soc ?? null })
  }
  drives.sort((a, b) => a.summary.id - b.summary.id)
  charges.sort((a, b) => a.summary.id - b.summary.id)

  // Car 2: a deterministic ~50% subset of car 1's records, scaled down (see CAR2_OFFSET).
  const pick = mulberry32(55)
  const scale = (v: number | null) => (v == null ? null : round(v * CAR2_SCALE))
  drives2.length = 0
  charges2.length = 0
  for (const d of drives) {
    if (pick() >= 0.5) continue
    const s = d.summary
    drives2.push({
      ...d,
      summary: { ...s, id: s.id + CAR2_OFFSET, car_id: car2.id, distance_km: scale(s.distance_km), energy_kwh: scale(s.energy_kwh) },
      startOdometerKm: round(d.startOdometerKm * CAR2_SCALE, 1),
      endOdometerKm: round(d.endOdometerKm * CAR2_SCALE, 1),
    })
  }
  for (const c of charges) {
    if (pick() >= 0.5) continue
    const s = c.summary
    charges2.push({
      ...c,
      summary: {
        ...s, id: s.id + CAR2_OFFSET, car_id: car2.id,
        energy_added_kwh: scale(s.energy_added_kwh), energy_used_kwh: scale(s.energy_used_kwh), cost: scale(s.cost),
        price_suggestion: null, tesla_bill: null,
      },
    })
  }

  // Where the live simulation starts: after the last drive or charge.
  const ld = drives.at(-1)
  const lc = charges.at(-1)
  const ldEnd = ld ? Date.parse(ld.summary.end_date ?? ld.summary.start_date) : 0
  const lcEnd = lc ? Date.parse(lc.summary.end_date ?? lc.summary.start_date) : 0
  Object.assign(lastState, {
    at: Math.max(ldEnd, lcEnd),
    battery_level: (lcEnd > ldEnd ? lc?.summary.end_battery_level : ld?.summary.end_battery_level) ?? 60,
    odometer_km: ld?.endOdometerKm ?? 0,
    place_id: ld ? ds.drives.find((d) => d.id === ld.summary.id)?.to ?? 'home' : 'home',
    charge_limit_soc: [...charges].reverse().find((c) => c.limitSoc != null)?.limitSoc ?? 80,
  })

  buildSuggestions()
  // Charging network: the dataset's own when it has one, else API.md's classification.
  for (const c of charges) {
    const s = c.summary
    s.network =
      datasetNetwork(c.raw.network) ??
      classifyNetwork({ ...s, fast_charger_type: c.raw.fast_charger_type, price_suggestion: s.price_suggestion ?? c.raw.price_suggestion })
  }
  refreshGeofenceStats()
  pickReplay()
}

// ---------------------------------------------------------------- DCFC Tracker (mock)
export const dcfcSettings: DcfcSettings = {
  enabled: true,
  mode: 'suggest',
  effective_mode: 'suggest',
  use_member_rate: false,
  currency: 'USD',
  auto_available: true,
  fx_enabled: false,
  key: { configured: true, source: 'env', last4: null, writable: true, state_dir: '/data/state' },
}
export const priceSuggestions = new Map<number, PriceSuggestion>()

function cityOf(address: string | null): string {
  const parts = (address ?? '').split(',').map((s) => s.trim())
  return parts.length >= 3 ? parts[parts.length - 2] : 'Austin'
}

/** Fake suggestions for uncosted DC sessions: newest pending, then one auto-applied and one accepted. */
function buildSuggestions() {
  // the dataset's own non-Tesla DC sessions were priced by DCFC Tracker (auto-applied)
  for (const c of charges) {
    const b = c.summary.price_suggestion
    if (!b) continue
    const s = c.summary
    priceSuggestions.set(s.id, {
      charge_id: s.id, station_id: `demo-${s.place.geofence_id ?? s.id}`, station_name: b.station_name, network: b.network, station_url: null,
      distance_m: 12, unit: b.unit, rate: b.rate, session_fee: null, cost: b.cost, currency: 'USD', member_rate: false,
      price_basis: 'history', price_captured_at: s.start_date, applied_cost: b.cost, converted: b.converted, status: b.status,
      created_at: s.end_date ?? s.start_date, updated_at: s.end_date ?? s.start_date,
    })
  }
  const open = charges.filter((c) => c.summary.kind === 'dc' && c.summary.cost == null).reverse()
  open.forEach((c, i) => {
    const s = c.summary
    const city = cityOf(s.place.address)
    const network = s.fast_charger_brand && s.fast_charger_brand !== 'Tesla' ? s.fast_charger_brand : 'Electrify America'
    const rate = i % 3 === 2 ? 0.48 : 0.52
    const fee = 1
    const cost = round(fee + rate * Math.max(s.energy_used_kwh ?? 0, s.energy_added_kwh ?? 0), 2)
    const status = i === 1 ? 'auto' : i === 2 ? 'accepted' : 'pending'
    const captured = new Date(Date.parse(s.start_date) - (9 + (i % 5)) * DAY).toISOString()
    const station = `Demo Fast Plaza ${city}`
    priceSuggestions.set(s.id, {
      charge_id: s.id,
      station_id: String(4100 + i),
      station_name: station,
      network,
      station_url: null,
      distance_m: round(18 + ((i * 17) % 40), 1),
      unit: 'kWh',
      rate,
      session_fee: fee,
      cost,
      currency: 'USD',
      member_rate: false,
      price_basis: 'history',
      price_captured_at: captured,
      applied_cost: status === 'pending' ? null : cost,
      converted: null,
      status,
      created_at: s.end_date ?? s.start_date,
      updated_at: s.end_date ?? s.start_date,
    })
    if (status !== 'pending') {
      s.cost = cost
      s.cost_source = 'dcfc'
      s.cost_per_kwh = s.energy_added_kwh ? round(cost / s.energy_added_kwh, 3) : null
    }
    s.price_suggestion = { cost, rate, unit: 'kWh', station_name: station, network, status, converted: null }
  })
}

export const odometerKm = () => round(lastState.odometer_km, 1)

/** Recompute geofence.stats from current membership. */
export function refreshGeofenceStats() {
  for (const g of geofences) {
    g.stats = {
      charges: charges.filter((c) => c.summary.place.geofence_id === g.id).length,
      drives_start: drives.filter((d) => d.summary.start.geofence_id === g.id).length,
      drives_end: drives.filter((d) => d.summary.end.geofence_id === g.id).length,
    }
  }
}

// ---------------------------------------------------------------- drive paths and charge samples (per month, on demand)
const driveById = (id: number) => (id > CAR2_OFFSET ? drives2.find((d) => d.summary.id === id) : drives[id - 1]?.summary.id === id ? drives[id - 1] : drives.find((d) => d.summary.id === id))
const chargeById = (id: number) => (id > CAR2_OFFSET ? charges2.find((c) => c.summary.id === id) : charges[id - 1]?.summary.id === id ? charges[id - 1] : charges.find((c) => c.summary.id === id))
/** Dataset (car 1) id behind a record id: car 2 reuses car 1's paths and samples. */
const baseId = (id: number) => (id > CAR2_OFFSET ? id - CAR2_OFFSET : id)

/** A drive's recorded path (loads its month file once). */
export async function drivePath(id: number): Promise<PathPoint[]> {
  const rec = driveById(id)
  if (!rec) return []
  const paths = await monthPaths(DS, rec.month)
  return paths.get(baseId(id)) ?? []
}

export async function driveDetail(id: number): Promise<DriveDetail | null> {
  const rec = driveById(id)
  if (!rec) return null
  return { ...rec.summary, path: await drivePath(id) }
}

export async function chargeSamples(id: number): Promise<ChargePoint[]> {
  const rec = chargeById(id)
  if (!rec) return []
  const all = await monthSamples(DS, rec.month)
  return all.get(baseId(id)) ?? []
}

export async function chargeDetail(id: number): Promise<ChargeDetail | null> {
  const rec = chargeById(id)
  if (!rec) return null
  const s = rec.summary
  const samples = await chargeSamples(id)
  const g = geofences.find((f) => f.id === s.place.geofence_id)
  const cost_breakdown = g?.tariff?.enabled ? priceSession(g.tariff.schedule, s, car.free_supercharging) : null
  return { ...s, samples, cost_breakdown }
}

// ---------------------------------------------------------------- departure
export const departurePlans = new Map<number, DeparturePlan>()

// ---------------------------------------------------------------- car control (mock only; nothing leaves the browser)
/** Applied on top of the simulation for a while after a mock command, so toggles visibly react. */
export const controlOverride: { until: number; patch: Partial<LiveState> } = { until: 0, patch: {} }
const minsAgo = (m: number) => new Date(NOW - m * 60_000).toISOString()
export const commandLog: CommandLogEntry[] = [
  { id: 4, at: minsAgo(18), car_id: 1, user: 'demo@example.com', via: 'ui', command: 'auto_conditioning_start', params: {}, result: 'ok', detail: null, duration_ms: 1240 },
  { id: 3, at: minsAgo(95), car_id: 1, user: 'demo@example.com', via: 'ui', command: 'set_charge_limit', params: { percent: 80 }, result: 'ok', detail: null, duration_ms: 980 },
  { id: 2, at: minsAgo(60 * 9), car_id: 1, user: 'demo@example.com', via: 'ui', command: 'charge_start', params: {}, result: 'failed', detail: 'vehicle unavailable', duration_ms: 2110 },
  { id: 1, at: minsAgo(60 * 26), car_id: 1, user: 'demo@example.com', via: 'ui', command: 'door_lock', params: {}, result: 'ok', detail: null, duration_ms: 1530 },
]

// ---------------------------------------------------------------- live state simulation
// Driven by the wall clock (ticks of 2 s), so GET /state and SSE agree. The default scenario is the
// car PARKED at Home, plugged in and charging on Level 2 at ~11.5 kW from the dataset's last state of
// charge: SoC rises in real time at the true rate (about 1 % every 4–5 minutes) and time-to-full
// counts down; at the limit it stays plugged in, complete. Nothing moves unless the demo controls (or
// `?mockPhase=`) pick another phase:
//   charging (default) | done | driving | navigating | asleep
// driving / navigating replay a real dataset drive along its recorded path, in real time.
export const TICK_MS = 2000
const T0 = NOW
const P_PARK_WAKE = 13 // minutes parked before the car falls asleep

/** Level 2 at Home: wall power (kW) and the share that reaches the battery. */
const HOME_KW = 11.5
const HOME_EFF = 0.92

export type MockPhase = 'charging' | 'done' | 'driving' | 'navigating' | 'asleep'
const PHASES: MockPhase[] = ['charging', 'done', 'driving', 'navigating', 'asleep']

/**
 * Mock-only: the simulated car's phase, from the demo controls or
 * `?mockPhase=charging|done|driving|navigating|asleep` (remembered for the tab session).
 * `driving` is a drive without a route in the nav; `navigating` has a destination and ETA.
 */
export function mockPhase(): MockPhase {
  try {
    const q = new URL(window.location.href).searchParams.get('mockPhase')
    if (q !== null) window.sessionStorage.setItem('aperture.mockPhase', q)
    const v = window.sessionStorage.getItem('aperture.mockPhase')
    return PHASES.includes(v as MockPhase) ? (v as MockPhase) : 'charging'
  } catch {
    return 'charging'
  }
}

/** The default home session at `now` (also used by the smart-charge mock). */
export function homeCharge(now = Date.now()): { soc: number; kw: number; done: boolean; startSoc: number; limit: number; startedAt: number; doneAt: number } {
  const ls = lastState
  const startSoc = ls.battery_level
  // Plugged in on arrival: the session is already under way when the page opens.
  const limit = Math.max(ls.charge_limit_soc, Math.min(100, Math.ceil(startSoc) + 20))
  const startedAt = NOW - 25 * 60_000
  const pctPerHour = ((HOME_KW * HOME_EFF) / capacityKwh()) * 100
  const hours = Math.max(0, now - startedAt) / 3_600_000
  const soc = Math.min(limit, startSoc + hours * pctPerHour)
  const doneAt = startedAt + ((limit - startSoc) / pctPerHour) * 3_600_000
  return { soc, kw: HOME_KW, done: soc >= limit, startSoc, limit, startedAt, doneAt }
}

/** The drive the driving / navigating phases replay: a recent one from Home, 12–45 minutes long. */
let replay: { rec: DriveRec; path: PathPoint[]; cum: number[] } | null = null
let replayId: number | null = null
function pickReplay() {
  const hid = homePlace().geofence?.id
  const ok = (d: DriveRec) => (d.summary.duration_min ?? 0) >= 12 && (d.summary.duration_min ?? 0) <= 45 && (d.summary.distance_km ?? 0) >= 8
  const fromHome = drives.filter((d) => ok(d) && d.summary.start.geofence_id === hid)
  const pool = fromHome.length ? fromHome : drives.filter(ok)
  replayId = (pool.at(-1) ?? drives.at(-1))?.summary.id ?? null
}
/** Load the replayed drive's path (one month file); the live state falls back to its endpoints until then. */
export async function ensureReplay(): Promise<void> {
  if (replay || replayId == null) return
  const rec = driveById(replayId)
  if (!rec) return
  const path = await drivePath(replayId)
  const cum = [0]
  for (let i = 1; i < path.length; i++) cum.push(cum[i - 1] + haversineKm(path[i - 1][0], path[i - 1][1], path[i][0], path[i][1]))
  replay = { rec, path, cum }
}
export const replayDrive = () => (replayId != null ? (driveById(replayId)?.summary ?? null) : null)

function headingOf(a: PathPoint, b: PathPoint): number {
  const dy = b[0] - a[0]
  const dx = (b[1] - a[1]) * Math.cos((a[0] * Math.PI) / 180)
  return (Math.round((Math.atan2(dx, dy) * 180) / Math.PI) + 360) % 360
}

/** Recent outside temperature with a day/night swing, from the dataset's last two weeks. */
function outsideTempAt(t: number): number {
  const recent = drives.slice(-40).map((d) => d.summary.outside_temp_avg).filter((x): x is number => x != null)
  const base = recent.length ? recent.reduce((a, b) => a + b, 0) / recent.length : 18
  const hour = Number(new Intl.DateTimeFormat('en-US', { timeZone: DS.meta.timezone, hour: 'numeric', hourCycle: 'h23' }).format(new Date(t))) % 24
  return round(base + 4 * Math.sin(((hour - 9) / 24) * 2 * Math.PI), 1)
}

export function liveStateAt(now = Date.now()): LiveState {
  const phase = mockPhase()
  const clock = Math.max(0, Math.floor((now - T0) / TICK_MS))
  const r = mulberry32(clock * 31 + 7)
  const home = homePlace()
  const homeName = home.geofence?.name ?? null
  const tempOut = outsideTempAt(now)
  const ls = lastState
  const st: LiveState = {
    car_id: 1, updated_at: new Date(now).toISOString(), display_name: car.name,
    state: 'online', since: null, healthy: true, version: '2026.44.3', update_available: true, update_version: '2026.44.7',
    latitude: home.lat, longitude: home.lon, heading: 92, elevation: null,
    geofence: homeName, shift_state: 'P', speed: 0, power: 0, odometer: odometerKm(),
    battery_level: 80, usable_battery_level: 79,
    est_battery_range_km: null, rated_battery_range_km: null, ideal_battery_range_km: null,
    plugged_in: false, charge_port_door_open: false,
    charge_energy_added: null, charge_limit_soc: ls.charge_limit_soc, charger_power: 0, charger_voltage: 0, charger_actual_current: 0, charger_phases: null,
    charge_current_request: 48, charge_current_request_max: 48, time_to_full_charge: null, scheduled_charging_start_time: null,
    locked: true, sentry_mode: false, windows_open: false, doors_open: false, trunk_open: false, frunk_open: false, is_user_present: false,
    is_climate_on: false, is_preconditioning: false, inside_temp: round(tempOut + 3, 1), outside_temp: tempOut,
    tpms_pressure_fl: 2.9, tpms_pressure_fr: 2.9, tpms_pressure_rl: 2.95, tpms_pressure_rr: 2.925,
    active_route_destination: null, active_route_minutes_to_arrival: null, active_route_miles_to_arrival: null,
    active_route_km_to_arrival: null, active_route_energy_at_arrival: null, active_route_traffic_minutes_delay: null, center_display_state: null,
  }
  let soc: number
  const hc = homeCharge(now)
  const added = (to: number) => round(((to - hc.startSoc) / 100) * capacityKwh(), 2)
  if (phase === 'charging' && !hc.done) {
    soc = hc.soc
    const power = round(hc.kw + between(r, -0.3, 0.2), 2)
    Object.assign(st, {
      state: 'charging', since: new Date(hc.startedAt).toISOString(), plugged_in: true, charge_port_door_open: true, charge_limit_soc: hc.limit,
      charge_energy_added: added(soc), charger_power: power, charger_voltage: Math.round(240 + between(r, -2, 2)),
      charger_actual_current: 48, charger_phases: 1,
      time_to_full_charge: round(Math.max(0, hc.doneAt - now) / 3_600_000, 2),
    })
  } else if (phase === 'charging' || phase === 'done') {
    soc = hc.limit
    Object.assign(st, {
      state: 'online', since: new Date(phase === 'done' ? now - 9 * 60_000 : hc.doneAt).toISOString(), plugged_in: true, charge_port_door_open: true,
      charge_limit_soc: hc.limit, charge_energy_added: added(hc.limit), time_to_full_charge: 0,
    })
  } else if ((phase === 'driving' || phase === 'navigating') && replay && replay.path.length > 1) {
    // Replay the recorded drive in real time, starting a little way in, then start over.
    const { rec, path, cum } = replay
    const t0 = path[0][2]
    const dur = path[path.length - 1][2] - t0
    const elapsed = (now - T0 + dur * 0.15) % dur
    const t = t0 + elapsed
    let j = 0
    while (j < path.length - 2 && path[j + 1][2] < t) j++
    const a = path[j]
    const b = path[j + 1]
    const f = Math.min(1, Math.max(0, (t - a[2]) / (b[2] - a[2] || 1)))
    const lerp = (x: number | null, y: number | null) => (x == null || y == null ? (x ?? y) : x + (y - x) * f)
    soc = lerp(a[6], b[6]) ?? rec.summary.start_battery_level ?? 70
    const km = cum[j] + (cum[j + 1] - cum[j]) * f
    const total = cum[cum.length - 1]
    const dist = rec.summary.distance_km ?? total
    const leftKm = Math.max(0, (dist * (total - km)) / (total || 1))
    const leftMin = Math.max(1, Math.round((path[path.length - 1][2] - t) / 60_000))
    Object.assign(st, {
      state: 'driving', since: new Date(now - elapsed).toISOString(), shift_state: 'D',
      speed: Math.round(lerp(a[3], b[3]) ?? 0), power: Math.round(lerp(a[4], b[4]) ?? 0),
      latitude: round(lerp(a[0], b[0])!, 6), longitude: round(lerp(a[1], b[1])!, 6), heading: headingOf(a, b), elevation: a[5] != null ? Math.round(lerp(a[5], b[5])!) : null,
      geofence: null, is_user_present: true, locked: true, is_climate_on: true, inside_temp: 21,
      odometer: round(rec.startOdometerKm + (dist * km) / (total || 1), 1),
    })
    if (phase === 'navigating') {
      const traffic = Math.round(2 * (1 - km / (total || 1)))
      Object.assign(st, {
        active_route_destination: rec.summary.end.geofence_name ?? rec.summary.end.address?.split(',')[0] ?? 'Destination',
        active_route_minutes_to_arrival: leftMin + traffic,
        active_route_km_to_arrival: round(leftKm, 1),
        active_route_miles_to_arrival: round(leftKm / 1.609344, 1),
        active_route_energy_at_arrival: rec.summary.end_battery_level,
        active_route_traffic_minutes_delay: traffic,
      })
    }
  } else if (phase === 'driving' || phase === 'navigating') {
    // Path not loaded yet (first tick): at the start of the replayed drive.
    const d = replayDrive()
    soc = d?.start_battery_level ?? ls.battery_level
    Object.assign(st, { state: 'driving', since: new Date(now).toISOString(), shift_state: 'D', speed: 0, geofence: null, is_user_present: true, latitude: d?.start.latitude ?? home.lat, longitude: d?.start.longitude ?? home.lon })
  } else {
    // Asleep: parked where the replayed drive ends.
    const d = replayDrive()
    soc = d?.end_battery_level ?? ls.battery_level
    const rec = replayId != null ? driveById(replayId) : undefined
    Object.assign(st, {
      state: 'asleep', since: new Date(now - (20 + P_PARK_WAKE) * 60_000).toISOString(), latitude: d?.end.latitude ?? home.lat, longitude: d?.end.longitude ?? home.lon, heading: 210,
      geofence: d?.end.geofence_name ?? null, sentry_mode: false,
      odometer: round(rec?.endOdometerKm ?? odometerKm(), 1), inside_temp: round(tempOut + 2, 1),
      scheduled_charging_start_time: (() => {
        const x = new Date(now)
        x.setHours(23, 0, 0, 0)
        return x.toISOString()
      })(),
    })
  }
  st.battery_level = Math.round(soc)
  st.usable_battery_level = Math.max(0, Math.round(soc) - 1)
  st.rated_battery_range_km = round(soc * RATED_KM_PER_PCT, 1)
  st.ideal_battery_range_km = round(soc * RATED_KM_PER_PCT * 1.04, 1)
  st.est_battery_range_km = round(soc * RATED_KM_PER_PCT * 0.86, 1)
  if (now < controlOverride.until) Object.assign(st, controlOverride.patch)
  return st
}

/** Live state of any mock car. Car 2 ("Juniper") is parked at Home, asleep, ~72% charged, not plugged in. */
export function liveStateOf(carId: number, now = Date.now()): LiveState {
  const base = liveStateAt(now)
  if (carId !== car2.id) return base
  const soc = 72
  const home = homePlace()
  return {
    ...base,
    car_id: car2.id,
    display_name: car2.name,
    state: 'asleep',
    since: new Date(T0 - 3 * 3_600_000).toISOString(),
    latitude: home.lat,
    longitude: home.lon,
    geofence: home.geofence?.name ?? null,
    shift_state: 'P',
    speed: 0,
    power: 0,
    odometer: odometerOf(car2.id),
    battery_level: soc,
    usable_battery_level: soc - 1,
    rated_battery_range_km: round(soc * RATED_KM_PER_PCT, 1),
    ideal_battery_range_km: round(soc * RATED_KM_PER_PCT * 1.04, 1),
    est_battery_range_km: round(soc * RATED_KM_PER_PCT * 0.86, 1),
    plugged_in: false,
    charge_port_door_open: false,
    charge_energy_added: null,
    charger_power: 0,
    charger_voltage: 0,
    charger_actual_current: 0,
    charger_phases: null,
    time_to_full_charge: null,
    scheduled_charging_start_time: null,
    is_user_present: false,
    is_climate_on: false,
    is_preconditioning: false,
    active_route_destination: null,
    active_route_minutes_to_arrival: null,
    active_route_miles_to_arrival: null,
    active_route_km_to_arrival: null,
    active_route_energy_at_arrival: null,
    active_route_traffic_minutes_delay: null,
  }
}
