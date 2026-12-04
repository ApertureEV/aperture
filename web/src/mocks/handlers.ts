import { bypass, delay, http, HttpResponse, sse } from 'msw'
import { withBase } from '@/lib/base'
import { API_BASE } from '@/api/client'
import { aiEgress, aiHandlers } from './ai'
import { cellToLatLng, latLngToCell } from 'h3-js'
import type {
  AppSettings, Bucket, EgressStatus, CarCommandName, CarSummary, CommandLogEntry, CommandParams, CommandResult, LiveState, ChargeStats, ChargeSummary, DcfcSettingsInput, DcfcStatus, DeparturePlan, DriveStats,
  DriveSummary, Geofence, GeofenceImpact, GeofenceInput, GeofenceTariff, HeatCell, Heatmap, LiveEvent, Page, RateSchedule, RecalcResult, SecurityPatch, TariffPreview,
} from '@/api/types'
import { hoursByRate, validateSchedule } from '@/lib/tariff'
import { priceSession } from './tariff'
import { mockAuthMode, mockExpire, mockMe, passwordSession } from './auth'
import {
  mockCarControl,
  mockCarControlConfigured,
  mockControlsBlock,
  mockEnvOnly,
  mockSecurity,
  mockUiSecrets,
  mockUpdateSecurity,
  mockViewOnly,
  mockViewOnlyBlock,
} from './control'
import { defaultSmartSettings, mockSmartCharge, smartSettings } from './smartCharge'
import { insightHandlers, insightSettings, notifyState } from './insights'
import { vehicleHandlers, vehicleSettings } from './vehicle'
import { rangeHandlers } from './range'
import { fleetHandlers, mockEgress } from './fleet'
import { MOCK_TMAPI_HOST, mirrorHandlers, mockSource } from './mirror'
import { mockCopyToTeslaMate, noteCreated, refuseTeslaMateWrite, withOrigin } from './geofenceSync'
import {
  car, charges, chargeDetail, chargeSamples, commandLog, controlOverride, computeCost, dcfcSettings, departurePlans, driveDetail, drivePath, drives, DS, ensureReplay, geofences, allocGeofenceId,
  haversineKm, liveStateAt, mockPhase, odometerKm, priceSuggestions, refreshGeofenceStats, settings, TICK_MS,
} from './data'
import { monthHeat, monthSpan } from './dataset'
import { bucketStart, chargingNetworks, networkCurve } from './networks'

const API = API_BASE

// ---------------------------------------------------------------- helpers
let basemapProbe: Promise<string | null> | null = null
/** Demo: the static basemap's URL under the base path, or null when the file isn't deployed. */
function demoBasemap(): Promise<string | null> {
  const url = withBase('/tiles/basemap.pmtiles')
  basemapProbe ??= fetch(bypass(url, { method: 'HEAD' }))
    .then((r) => (r.ok ? url : null))
    .catch(() => null)
  return basemapProbe
}
const latency = () => delay(150 + Math.random() * 250)
const round = (v: number, d = 2) => Math.round(v * 10 ** d) / 10 ** d

function err(status: number, code: string, message: string) {
  if (status === 401) return HttpResponse.json({ error: { code, message, auth_mode: mockAuthMode() } }, { status })
  return HttpResponse.json({ error: { code, message } }, { status })
}
function csrf(request: Request) {
  return request.headers.get('X-Aperture') === '1' ? null : err(403, 'csrf', 'Missing X-Aperture header')
}
function carGuard(id: string | readonly string[] | undefined) {
  return Number(id) === car.id ? null : err(404, 'not_found', 'Car not found')
}

function range(url: URL): { from: number; to: number } {
  const f = url.searchParams.get('from')
  const t = url.searchParams.get('to')
  return { from: f ? Date.parse(f) : -Infinity, to: t ? Date.parse(t) : Infinity }
}
const inRange = (iso: string, r: { from: number; to: number }) => {
  const t = Date.parse(iso)
  return t >= r.from && t < r.to
}

function paginate<T>(items: T[], url: URL): Page<T> {
  const limit = Math.min(500, Math.max(1, Number(url.searchParams.get('limit') ?? 50) || 50))
  const cursor = url.searchParams.get('cursor')
  let offset = 0
  if (cursor) {
    try {
      offset = Number(atob(cursor).replace('o:', '')) || 0
    } catch {
      offset = 0
    }
  }
  const slice = items.slice(offset, offset + limit)
  const next = offset + limit < items.length ? btoa(`o:${offset + limit}`) : null
  return { items: slice, next_cursor: next }
}

const parseBucket = (v: string | null): Bucket => (v === 'day' || v === 'week' || v === 'year' ? v : 'month')
const sumOrNull = (xs: (number | null)[]) => {
  const known = xs.filter((x): x is number => x != null)
  return known.length ? round(known.reduce((a, b) => a + b, 0)) : null
}

const driveList = () => [...drives].reverse().map((d) => d.summary)
const chargeList = () => [...charges].reverse().map((c) => c.summary)

// ---------------------------------------------------------------- stats
function driveStats(list: DriveSummary[], bucket: Bucket): DriveStats {
  const dist = list.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const energy = list.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  const dur = list.reduce((a, d) => a + (d.duration_min ?? 0), 0)
  const buckets = new Map<string, DriveStats['buckets'][number]>()
  for (const d of [...list].sort((a, b) => a.start_date.localeCompare(b.start_date))) {
    const k = bucketStart(d.start_date, bucket)
    const b = buckets.get(k) ?? { start: k, drives: 0, distance_km: 0, duration_min: 0, energy_kwh: 0, efficiency_wh_km: null }
    b.drives++
    b.distance_km += d.distance_km ?? 0
    b.duration_min += d.duration_min ?? 0
    b.energy_kwh += d.energy_kwh ?? 0
    buckets.set(k, b)
  }
  for (const b of buckets.values()) {
    b.efficiency_wh_km = b.distance_km > 0 ? round((b.energy_kwh * 1000) / b.distance_km, 1) : null
    b.distance_km = round(b.distance_km, 1)
    b.energy_kwh = round(b.energy_kwh, 2)
  }
  const group = (key: (d: DriveSummary) => number | null) => {
    const m = new Map<number, { e: number; km: number }>()
    for (const d of list) {
      const k = key(d)
      if (k == null || !d.distance_km) continue
      const g = m.get(k) ?? { e: 0, km: 0 }
      g.e += d.energy_kwh ?? 0
      g.km += d.distance_km
      m.set(k, g)
    }
    return [...m.entries()].sort((a, b) => a[0] - b[0]).filter(([, g]) => g.km > 0)
  }
  return {
    totals: {
      drives: list.length,
      distance_km: round(dist, 1),
      duration_min: dur,
      energy_kwh: round(energy, 2),
      efficiency_wh_km: dist > 0 ? round((energy * 1000) / dist, 1) : null,
      speed_max: list.length ? Math.max(...list.map((d) => d.speed_max ?? 0)) : null,
      avg_speed_kmh: dur > 0 ? round(dist / (dur / 60), 1) : null,
    },
    buckets: [...buckets.values()],
    efficiency_by_temp: group((d) => (d.outside_temp_avg == null ? null : Math.floor(d.outside_temp_avg / 5) * 5)).map(([k, g]) => ({
      temp_c: k, efficiency_wh_km: round((g.e * 1000) / g.km, 1), distance_km: round(g.km, 1),
    })),
    efficiency_by_speed: group((d) => (d.duration_min ? Math.floor((d.distance_km ?? 0) / (d.duration_min / 60) / 10) * 10 : null)).map(([k, g]) => ({
      speed_kmh: k, efficiency_wh_km: round((g.e * 1000) / g.km, 1), distance_km: round(g.km, 1),
    })),
  }
}

function chargeStats(list: ChargeSummary[], bucket: Bucket): ChargeStats {
  const added = list.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
  const used = list.reduce((a, c) => a + (c.energy_used_kwh ?? 0), 0)
  const cost = sumOrNull(list.map((c) => c.cost))
  const costedKwh = list.filter((c) => c.cost != null).reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
  const buckets = new Map<string, ChargeStats['buckets'][number]>()
  for (const c of [...list].sort((a, b) => a.start_date.localeCompare(b.start_date))) {
    const k = bucketStart(c.start_date, bucket)
    const b = buckets.get(k) ?? { start: k, sessions: 0, energy_added_kwh: 0, cost: null, ac_kwh: 0, dc_kwh: 0 }
    b.sessions++
    b.energy_added_kwh = round(b.energy_added_kwh + (c.energy_added_kwh ?? 0))
    if (c.cost != null) b.cost = round((b.cost ?? 0) + c.cost)
    if (c.kind === 'dc') b.dc_kwh = round(b.dc_kwh + (c.energy_added_kwh ?? 0))
    else b.ac_kwh = round(b.ac_kwh + (c.energy_added_kwh ?? 0))
    buckets.set(k, b)
  }
  const locs = new Map<string, ChargeStats['by_location'][number]>()
  for (const c of list) {
    const name = c.place.geofence_name ?? c.place.address ?? 'Unknown'
    const k = c.place.geofence_id != null ? `g${c.place.geofence_id}` : `a${name}`
    const l = locs.get(k) ?? { geofence_id: c.place.geofence_id, name, sessions: 0, energy_added_kwh: 0, cost: null, cost_per_kwh: null }
    l.sessions++
    l.energy_added_kwh = round(l.energy_added_kwh + (c.energy_added_kwh ?? 0))
    if (c.cost != null) l.cost = round((l.cost ?? 0) + c.cost)
    locs.set(k, l)
  }
  for (const l of locs.values()) l.cost_per_kwh = l.cost != null && l.energy_added_kwh > 0 ? round(l.cost / l.energy_added_kwh, 3) : null
  const hist = (key: (c: ChargeSummary) => number | null) => {
    const counts = new Map<number, number>()
    for (let s = 0; s <= 100; s += 10) counts.set(s, 0)
    for (const c of list) {
      const v = key(c)
      if (v == null) continue
      const b = Math.min(100, Math.floor(v / 10) * 10)
      counts.set(b, (counts.get(b) ?? 0) + 1)
    }
    return [...counts.entries()].map(([soc, count]) => ({ soc, count }))
  }
  return {
    totals: {
      sessions: list.length,
      energy_added_kwh: round(added),
      energy_used_kwh: round(used),
      cost,
      avg_cost_per_kwh: cost != null && costedKwh > 0 ? round(cost / costedKwh, 3) : null,
      charger_efficiency: used > 0 ? round(added / used, 3) : null,
      duration_min: list.reduce((a, c) => a + (c.duration_min ?? 0), 0),
      ac_kwh: round(list.filter((c) => c.kind !== 'dc').reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
      dc_kwh: round(list.filter((c) => c.kind === 'dc').reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
      free_kwh: round(list.filter((c) => c.cost === 0).reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
    },
    buckets: [...buckets.values()],
    by_location: [...locs.values()].sort((a, b) => b.energy_added_kwh - a.energy_added_kwh).slice(0, 15),
    soc_start_histogram: hist((c) => c.start_battery_level),
    soc_end_histogram: hist((c) => c.end_battery_level),
  }
}

function summary(): CarSummary {
  const ds = drives.map((d) => d.summary)
  const cs = charges.map((c) => c.summary)
  const since = Date.now() - 30 * 86_400_000
  const d30 = ds.filter((d) => Date.parse(d.start_date) >= since)
  const c30 = cs.filter((c) => Date.parse(c.start_date) >= since)
  const dist = ds.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const used = ds.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  const dist30 = d30.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const used30 = d30.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  return {
    car_id: car.id,
    odometer_km: odometerKm(),
    lifetime: {
      distance_km: round(dist, 1),
      drives: ds.length,
      energy_used_kwh: round(used, 1),
      charges: cs.length,
      energy_added_kwh: round(cs.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0), 1),
      cost: sumOrNull(cs.map((c) => c.cost)),
      efficiency_wh_km: dist > 0 ? round((used * 1000) / dist, 1) : null,
    },
    last_30d: {
      distance_km: round(dist30, 1),
      drives: d30.length,
      energy_added_kwh: round(c30.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0), 1),
      cost: sumOrNull(c30.map((c) => c.cost)),
      efficiency_wh_km: dist30 > 0 ? round((used30 * 1000) / dist30, 1) : null,
    },
    last_drive: ds.at(-1) ?? null,
    last_charge: cs.at(-1) ?? null,
  }
}

// ---------------------------------------------------------------- heatmap
// Whole dataset months inside the range come from the precomputed monthly H3 aggregates; partly
// covered months (and `drive_ids`) are computed from the drives' recorded paths (one month file each).
const heatCache = new Map<string, Heatmap>()
async function heatmap(url: URL): Promise<Heatmap | Response> {
  const resolution = Number(url.searchParams.get('resolution') ?? settings.app.heatmap_default_resolution)
  if (!Number.isInteger(resolution) || resolution < 6 || resolution > 11) return err(400, 'bad_request', 'resolution must be 6..11')
  const metric = url.searchParams.get('metric') === 'efficiency' ? 'efficiency' : 'energy'
  const key = url.search
  const hit = heatCache.get(key)
  if (hit) return hit
  const r = range(url)
  const idsParam = url.searchParams.get('drive_ids')
  const ids = idsParam ? new Set(idsParam.split(',').map(Number).filter(Number.isFinite)) : null
  const selected = drives.filter((d) => (ids ? ids.has(d.summary.id) : inRange(d.summary.start_date, r)))
  const cells = new Map<string, HeatCell>()
  const add = (h: string, kwh: number, regen: number, km: number, n: number) => {
    const c = cells.get(h) ?? { h3: h, kwh: 0, regen_kwh: 0, km: 0, wh_per_km: null, samples: 0 }
    c.kwh += kwh
    c.regen_kwh += regen
    c.km += km
    c.samples += n
    cells.set(h, c)
  }
  const fromPaths = async (list: typeof drives) => {
    for (const d of list) {
      const path = await drivePath(d.summary.id)
      for (let i = 1; i < path.length; i++) {
        const a = path[i - 1]
        const b = path[i]
        const dtS = (b[2] - a[2]) / 1000
        const km = haversineKm(a[0], a[1], b[0], b[1])
        if (dtS <= 0 || dtS > 60 || km > 2) continue
        const kwh = ((((a[4] ?? 0) + (b[4] ?? 0)) / 2) * dtS) / 3600
        add(latLngToCell((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, resolution), Math.max(0, kwh), Math.max(0, -kwh), km, 1)
      }
    }
  }
  if (ids) await fromPaths(selected)
  else {
    for (const month of DS.months) {
      const span = monthSpan(DS, month)
      if (span.end <= r.from || span.start >= r.to) continue
      if (span.start >= r.from && span.end <= r.to) {
        for (const [h, kwh, regen, km, n] of await monthHeat(DS, resolution, month)) add(h, kwh, regen, km, n)
      } else await fromPaths(selected.filter((d) => d.month === month))
    }
  }
  let maxKwh = 0
  let maxWh: number | null = null
  let minLon = Infinity, minLat = Infinity, maxLon = -Infinity, maxLat = -Infinity
  const out: HeatCell[] = []
  for (const c of cells.values()) {
    c.wh_per_km = c.km > 0.05 ? round(((c.kwh - c.regen_kwh) * 1000) / c.km, 1) : null
    c.kwh = round(c.kwh, 4)
    c.regen_kwh = round(c.regen_kwh, 4)
    c.km = round(c.km, 3)
    if (c.kwh > maxKwh) maxKwh = c.kwh
    if (c.wh_per_km != null && (maxWh == null || c.wh_per_km > maxWh)) maxWh = c.wh_per_km
    const [lat, lon] = cellToLatLng(c.h3)
    minLon = Math.min(minLon, lon)
    maxLon = Math.max(maxLon, lon)
    minLat = Math.min(minLat, lat)
    maxLat = Math.max(maxLat, lat)
    out.push(c)
  }
  const result: Heatmap = {
    resolution,
    metric,
    cells: out,
    max_kwh: maxKwh,
    max_wh_per_km: maxWh,
    drives: selected.length,
    bounds: out.length ? [round(minLon, 6), round(minLat, 6), round(maxLon, 6), round(maxLat, 6)] : null,
  }
  heatCache.set(key, result)
  return result
}

// ---------------------------------------------------------------- geofence helpers
function validateGeofence(b: Partial<GeofenceInput> | null): GeofenceInput | Response {
  if (!b || typeof b.name !== 'string' || !b.name.trim()) return err(400, 'validation', 'name is required')
  if (typeof b.latitude !== 'number' || typeof b.longitude !== 'number' || Math.abs(b.latitude) > 90 || Math.abs(b.longitude) > 180)
    return err(400, 'validation', 'invalid coordinates')
  if (typeof b.radius !== 'number' || b.radius < 10 || b.radius > 5000) return err(400, 'validation', 'radius must be 10..5000 m')
  if (b.billing_type !== 'per_kwh' && b.billing_type !== 'per_minute') return err(400, 'validation', 'invalid billing_type')
  return {
    name: b.name.trim(),
    latitude: b.latitude,
    longitude: b.longitude,
    radius: b.radius,
    billing_type: b.billing_type,
    cost_per_unit: typeof b.cost_per_unit === 'number' ? b.cost_per_unit : null,
    session_fee: typeof b.session_fee === 'number' ? b.session_fee : null,
  }
}
const inside = (g: { latitude: number; longitude: number; radius: number }, lat: number | null, lon: number | null) =>
  lat != null && lon != null && haversineKm(g.latitude, g.longitude, lat, lon) * 1000 <= g.radius

/** Mirror backend membership rules: clear rows no longer inside, set unassigned rows now inside. */
function reassign(g: Geofence, mode: 'create' | 'update' | 'delete') {
  const apply = (p: DriveSummary['start']) => {
    if (mode === 'delete') {
      if (p.geofence_id === g.id) Object.assign(p, { geofence_id: null, geofence_name: null })
      return
    }
    const isIn = inside(g, p.latitude, p.longitude)
    if (p.geofence_id === g.id && !isIn) Object.assign(p, { geofence_id: null, geofence_name: null })
    else if (p.geofence_id === g.id) p.geofence_name = g.name
    else if (p.geofence_id == null && isIn) Object.assign(p, { geofence_id: g.id, geofence_name: g.name })
  }
  for (const d of drives) {
    apply(d.summary.start)
    apply(d.summary.end)
  }
  for (const c of charges) apply(c.summary.place)
  refreshGeofenceStats()
  heatCache.clear()
}

function impact(b: GeofenceInput & { id?: number }): GeofenceImpact {
  const ch = charges.filter((c) => inside(b, c.summary.place.latitude, c.summary.place.longitude)).length
  return {
    charges_matched: ch,
    drives_start_matched: drives.filter((d) => inside(b, d.summary.start.latitude, d.summary.start.longitude)).length,
    drives_end_matched: drives.filter((d) => inside(b, d.summary.end.latitude, d.summary.end.longitude)).length,
    overlaps: geofences
      .filter((g) => g.id !== b.id && haversineKm(g.latitude, g.longitude, b.latitude, b.longitude) * 1000 < g.radius + b.radius)
      .map((g) => ({ id: g.id, name: g.name })),
    charges_cost_recalculable: ch,
  }
}

// ---------------------------------------------------------------- departure
function defaultPlan(): DeparturePlan {
  let tz = 'UTC'
  try {
    tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  } catch {
    /* ignore */
  }
  // Demo: enabled weekday plan so the planner has something to show.
  return { car_id: car.id, enabled: true, time: '07:30', days: [1, 2, 3, 4, 5], timezone: tz, target_soc: 90, precondition: true, charge_ready: false }
}

// ---------------------------------------------------------------- car control mock state
const ALL_KNOWN = new Set<string>([
  'wake_up', 'charge_start', 'charge_stop', 'set_charge_limit', 'set_charging_amps', 'charge_port_door_open', 'charge_port_door_close',
  'auto_conditioning_start', 'auto_conditioning_stop', 'set_temps', 'door_lock', 'door_unlock', 'honk_horn', 'flash_lights', 'set_scheduled_departure',
])
const lastCommandAt = new Map<number, number>()
const COMMAND_EFFECT: Partial<Record<CarCommandName, (p: CommandParams) => Partial<LiveState>>> = {
  door_lock: () => ({ locked: true }),
  door_unlock: () => ({ locked: false }),
  auto_conditioning_start: () => ({ is_climate_on: true }),
  auto_conditioning_stop: () => ({ is_climate_on: false, is_preconditioning: false }),
  charge_port_door_open: () => ({ charge_port_door_open: true }),
  charge_port_door_close: () => ({ charge_port_door_open: false }),
  set_charge_limit: (p) => ({ charge_limit_soc: Number(p.percent) }),
  set_charging_amps: (p) => ({ charge_current_request: Number(p.charging_amps) }),
  wake_up: () => ({ state: 'online' }),
}

// ---------------------------------------------------------------- DCFC mock state
const dcfcQuota: NonNullable<DcfcStatus['quota']> = {
  limit: 3000,
  remaining: 2958,
  reset_at: new Date(Math.ceil(Date.now() / 86_400_000) * 86_400_000).toISOString(),
  plan: 'pro',
  updated_at: new Date(Date.now() - 12 * 60_000).toISOString(),
}
let dcfcLastSync: string | null = new Date(Date.now() - 12 * 60_000).toISOString()
function dcfcView() {
  const usd = settings.app.currency.toUpperCase() === 'USD'
  const fx = insightSettings.ecb_enabled
  return {
    ...dcfcSettings,
    currency: settings.app.currency,
    auto_available: usd || fx,
    fx_enabled: fx,
    effective_mode: dcfcSettings.mode === 'auto' && (usd || fx) ? 'auto' : 'suggest',
  }
}
function dcfcStatus(): DcfcStatus {
  const pending = [...priceSuggestions.values()].filter((s) => s.status === 'pending').length
  return {
    enabled: dcfcSettings.enabled,
    configured: dcfcSettings.key.configured,
    running: false,
    last_sync: dcfcSettings.key.configured ? dcfcLastSync : null,
    last_result: dcfcSettings.key.configured ? { processed: 1, suggested: 1, auto_applied: 0, unmatched: 0, errors: 0 } : null,
    last_error: null,
    pending,
    quota: dcfcSettings.key.configured ? dcfcQuota : null,
  }
}

/**
 * `Health.egress`, following the opt-ins switched on in this tab (same rules as backend/src/egress.rs).
 * Internet access, Ultra Secure Mode and the Tesla Fleet provider's hosts come from the fleet mock.
 */
function egressStatus(carControl: boolean): EgressStatus {
  const base = mockEgress()
  const net = base.internet_access
  const external: string[] = []
  if (net && dcfcSettings.key.configured) external.push('dcfctracker.com')
  if (net && vehicleSettings.nhtsa_vin_decode) external.push('vpic.nhtsa.dot.gov')
  if (net && vehicleSettings.nhtsa_recalls) external.push('api.nhtsa.gov')
  if (net && insightSettings.eia_enabled) external.push('api.eia.gov')
  if (net && insightSettings.ecb_enabled) external.push('www.ecb.europa.eu')
  for (const h of base.external) if (h !== 'dcfctracker.com' && !external.includes(h)) external.push(h)
  const ai = aiEgress()
  if (net && ai && ai.host !== 'local') external.push(ai.host)
  const internal: string[] = []
  if (notifyState.target.configured) internal.push('notifications')
  if (carControl) internal.push('teslamate_api')
  if (ai?.host === 'local') internal.push('ai_local')
  if (mockAuthMode() === 'cloudflare_access') external.push('your-team.cloudflareaccess.com')
  return { ...base, external, internal, ai_provider: ai?.provider ?? null, ai_host: ai?.host ?? null }
}

// ---------------------------------------------------------------- handlers
async function json<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T
  } catch {
    return null
  }
}

export const handlers = [
  // Auth gate (runs first; returning nothing falls through to the real handler).
  http.all(`${API}/*`, ({ request }) => {
    const path = new URL(request.url).pathname
    if (path === `${API}/health` || path === `${API}/auth/login`) return
    const exp = mockExpire()
    if (exp === 'network') return HttpResponse.error()
    if (exp === '401') return err(401, 'unauthorized', 'Session expired')
    if (mockAuthMode() === 'password' && !passwordSession.signedIn() && path !== `${API}/auth/logout`) return err(401, 'unauthorized', 'Sign in required')
    // View-only mode: mutating requests are refused before any handler runs (as the backend's router guard).
    const vo = mockViewOnlyBlock(request.method, path, API)
    if (vo) return err(...vo)
  }),
  http.get(`${API}/health`, async () => {
    await latency()
    const cc = mockCarControl()
    const source = mockSource()
    const egress = egressStatus(cc.car_control === 'enabled')
    // Mirror mode: the TeslaMateApi host is external (while internet access is on) and there is no MQTT.
    if (source === 'teslamateapi' && egress.internet_access) egress.external.push(MOCK_TMAPI_HOST)
    return HttpResponse.json({ status: 'ok', db: true, mqtt: source === 'teslamate', teslamate_schema_version: '20260101000000', teslamate_schema: 'ok', version: '0.1.0-mock', source, egress, car_control: cc.car_control, car_control_reason: cc.car_control_reason })
  }),
  http.get(`${API}/auth/me`, () => HttpResponse.json(mockMe())),
  http.post(`${API}/auth/login`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    if (mockAuthMode() !== 'password') return err(400, 'bad_request', 'Password sign-in is not enabled')
    const b = await json<{ password?: string }>(request)
    if (!b?.password) return err(401, 'unauthorized', 'Wrong password')
    passwordSession.set(true)
    return HttpResponse.json(mockMe())
  }),
  http.post(`${API}/auth/logout`, ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    passwordSession.set(false)
    return new HttpResponse(null, { status: 204 })
  }),

  http.get(`${API}/security`, async () => {
    await latency()
    return HttpResponse.json(mockSecurity())
  }),
  http.put(`${API}/security`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const r = mockUpdateSecurity((await json<SecurityPatch>(request)) ?? {})
    await latency()
    return 'error' in r ? err(...r.error) : HttpResponse.json(r.ok)
  }),
  http.get(`${API}/settings`, async () => {
    await latency()
    return HttpResponse.json({ ...settings, ...mockCarControl(), view_only: mockViewOnly(), ui_secrets: mockUiSecrets() })
  }),
  http.put(`${API}/settings`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await json<Partial<AppSettings>>(request)) ?? {}
    if (b.currency !== undefined && !/^[A-Z]{3}$/.test(b.currency)) return err(400, 'validation', 'currency must be ISO 4217')
    if (b.heatmap_default_resolution !== undefined && !(Number.isInteger(b.heatmap_default_resolution) && b.heatmap_default_resolution >= 6 && b.heatmap_default_resolution <= 11))
      return err(400, 'validation', 'heatmap_default_resolution must be 6..11')
    if (b.theme !== undefined && !['system', 'dark', 'light'].includes(b.theme)) return err(400, 'validation', 'invalid theme')
    Object.assign(settings.app, b)
    await latency()
    return HttpResponse.json({ ...settings, ...mockCarControl(), view_only: mockViewOnly(), ui_secrets: mockUiSecrets() })
  }),
  http.get(`${API}/map/config`, async () => {
    // Pages demo: static Austin + central Texas extracts next to the app (added by the demo workflow).
    // Dev: the basemap served by the Vite middleware when APERTURE_DEV_PMTILES is set.
    const url = import.meta.env.VITE_DEMO === '1' ? await demoBasemap() : import.meta.env.VITE_DEV_PMTILES || null
    return HttpResponse.json({ pmtiles_url: url, attribution: url ? '© OpenStreetMap contributors · Protomaps' : null })
  }),

  http.get(`${API}/cars`, async () => {
    await latency()
    return HttpResponse.json([car])
  }),
  http.get(`${API}/cars/:id/state`, async ({ params }) => {
    await latency()
    if (mockPhase() === 'driving' || mockPhase() === 'navigating') await ensureReplay()
    return carGuard(params.id) ?? HttpResponse.json(liveStateAt())
  }),
  http.get(`${API}/cars/:id/summary`, async ({ params }) => {
    await latency()
    return carGuard(params.id) ?? HttpResponse.json(summary())
  }),
  http.get(`${API}/cars/:id/departure`, async ({ params }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    if (!departurePlans.has(car.id)) departurePlans.set(car.id, defaultPlan())
    return HttpResponse.json(departurePlans.get(car.id))
  }),
  http.put(`${API}/cars/:id/departure`, async ({ params, request }) => {
    const bad = csrf(request) ?? carGuard(params.id)
    if (bad) return bad
    const b = await json<Partial<DeparturePlan>>(request)
    if (!b) return err(400, 'validation', 'invalid body')
    if (typeof b.enabled !== 'boolean') return err(400, 'validation', 'enabled must be boolean')
    if (typeof b.time !== 'string' || !/^([01]\d|2[0-3]):[0-5]\d$/.test(b.time)) return err(400, 'validation', 'time must be HH:MM')
    if (!Array.isArray(b.days) || b.days.some((d) => !Number.isInteger(d) || d < 0 || d > 6)) return err(400, 'validation', 'days must be 0..6')
    if (b.target_soc != null && !(Number.isInteger(b.target_soc) && b.target_soc >= 1 && b.target_soc <= 100))
      return err(400, 'validation', 'target_soc must be 1..100')
    const plan: DeparturePlan = {
      car_id: car.id,
      enabled: b.enabled,
      time: b.time,
      days: [...new Set(b.days)].sort(),
      timezone: typeof b.timezone === 'string' && b.timezone ? b.timezone : 'UTC',
      target_soc: b.target_soc ?? null,
      precondition: b.precondition === true,
      charge_ready: b.charge_ready === true,
    }
    departurePlans.set(car.id, plan)
    await latency()
    return HttpResponse.json(plan)
  }),

  // ---- Smart charging (fake "Home" schedule; see mocks/smartCharge.ts)
  http.get(`${API}/cars/:id/smart-charge`, async ({ params }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    if (!departurePlans.has(car.id)) departurePlans.set(car.id, defaultPlan())
    const cc = mockCarControl()
    return HttpResponse.json(mockSmartCharge(car.id, departurePlans.get(car.id)!, { enabled: cc.car_control === 'enabled', commands: cc.car_commands }))
  }),
  http.put(`${API}/cars/:id/smart-charge`, async ({ params, request }) => {
    const bad = csrf(request) ?? carGuard(params.id)
    if (bad) return bad
    const b = await json<Record<string, unknown>>(request)
    if (!b) return err(400, 'bad_request', 'invalid body')
    const cc = mockCarControl()
    const s = { ...(smartSettings.get(car.id) ?? defaultSmartSettings(car.id)) }
    if (typeof b.default_power_kw === 'number') {
      if (b.default_power_kw < 1 || b.default_power_kw > 250) return err(400, 'bad_request', 'default_power_kw must be 1..250')
      s.default_power_kw = b.default_power_kw
    }
    if (b.automation === true && !s.automation) {
      if (cc.car_control !== 'enabled') return err(409, 'car_control_disabled', 'car control is not enabled, so charging can only be advised')
      if (b.confirm !== true) return err(400, 'confirmation_required', 'turning on automatic charging needs an explicit "confirm": true')
      Object.assign(s, { automation: true, paused: false, automation_enabled_by: 'demo@example.com', automation_enabled_at: new Date().toISOString() })
    } else if (b.automation === false) Object.assign(s, { automation: false, automation_enabled_by: null, automation_enabled_at: null })
    if (typeof b.enabled === 'boolean') {
      s.enabled = b.enabled
      if (!b.enabled) s.automation = false
    }
    if (typeof b.paused === 'boolean') s.paused = b.paused
    smartSettings.set(car.id, s)
    if (!departurePlans.has(car.id)) departurePlans.set(car.id, defaultPlan())
    await latency()
    return HttpResponse.json(mockSmartCharge(car.id, departurePlans.get(car.id)!, { enabled: cc.car_control === 'enabled', commands: cc.car_commands }))
  }),

  // ---- Car control: same rules as the backend (404 when disabled, X-Aperture, allowlist, confirm, 3 s/car).
  http.post(`${API}/cars/:id/commands/:command`, async ({ params, request }) => {
    const cc = mockCarControlConfigured()
    if (cc.car_control !== 'enabled') return err(404, 'not_found', 'no such endpoint')
    const block = mockControlsBlock()
    if (block)
      return err(409, 'vehicle_controls_blocked', block === 'Ultra Secure Mode' ? 'Vehicle controls are blocked by Ultra Secure Mode; nothing was sent to the car' : 'Vehicle controls are turned off in Settings → Privacy & Security; nothing was sent to the car')
    const bad = csrf(request) ?? carGuard(params.id)
    if (bad) return bad
    const command = String(params.command) as CarCommandName
    if (!ALL_KNOWN.has(command)) return err(404, 'unknown_command', `unknown command ${command}`)
    if (!cc.car_commands.includes(command)) return err(403, 'command_not_allowed', `${command} is not in APERTURE_CAR_COMMANDS`)
    const b = await json<{ confirm?: unknown; params?: CommandParams }>(request)
    if (b?.confirm !== true) return err(400, 'confirmation_required', 'car commands need an explicit "confirm": true')
    const p = b.params ?? {}
    if (command === 'set_charge_limit' && !(Number.isInteger(p.percent) && Number(p.percent) >= 50 && Number(p.percent) <= 100)) return err(400, 'bad_request', 'percent must be an integer 50..100')
    if (command === 'set_charging_amps' && !(Number.isInteger(p.charging_amps) && Number(p.charging_amps) >= 1 && Number(p.charging_amps) <= 48)) return err(400, 'bad_request', 'charging_amps must be an integer 1..48')
    const now = Date.now()
    const last = lastCommandAt.get(car.id) ?? 0
    if (now - last < 3000) return HttpResponse.json({ error: { code: 'rate_limited', message: 'one command per car every 3 s' } }, { status: 429, headers: { 'Retry-After': '3' } })
    lastCommandAt.set(car.id, now)
    await delay(700)
    const patch = COMMAND_EFFECT[command]?.(p) ?? {}
    controlOverride.until = Date.now() + 90_000
    Object.assign(controlOverride.patch, patch)
    const id = (commandLog[0]?.id ?? 0) + 1
    const at = new Date().toISOString()
    const entry: CommandLogEntry = { id, at, car_id: car.id, user: mockMe().user, via: 'ui', command, params: p, result: 'ok', detail: null, duration_ms: 700 }
    commandLog.unshift(entry)
    const result: CommandResult = { id, car_id: car.id, command, ok: true, reason: null, at }
    return HttpResponse.json(result)
  }),
  http.get(`${API}/commands/log`, async () => {
    if (mockCarControlConfigured().car_control !== 'enabled') return err(404, 'not_found', 'no such endpoint')
    await latency()
    return HttpResponse.json(commandLog.slice(0, 50))
  }),

  sse<{ state: LiveEvent }>(`${API}/stream`, ({ client, request }) => {
    // One timer per connection, stopped as soon as the page closes it. In the browser worker the
    // request signal does not always abort: msw then cancels the response stream and calls
    // `client.close()`, which can leave the client thinking it is still open, so a later send logs
    // "enqueue into a closed stream". Hook close() so every way the stream ends stops the timer.
    let open = true
    const stop = () => {
      open = false
      clearInterval(timer)
      clearTimeout(first)
    }
    const close = client.close.bind(client)
    client.close = () => {
      stop()
      close()
    }
    const send = () => {
      if (!open || request.signal.aborted) return stop()
      if (mockPhase() === 'driving' || mockPhase() === 'navigating') void ensureReplay()
      try {
        client.send({ event: 'state', data: { type: 'state', car_id: car.id, state: liveStateAt() } })
      } catch {
        stop()
      }
    }
    request.signal.addEventListener('abort', stop, { once: true })
    const timer = setInterval(send, TICK_MS)
    const first = setTimeout(send, 50)
  }),

  http.get(`${API}/cars/:id/drives/stats`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const url = new URL(request.url)
    const r = range(url)
    return HttpResponse.json(driveStats(drives.map((d) => d.summary).filter((d) => inRange(d.start_date, r)), parseBucket(url.searchParams.get('bucket'))))
  }),
  http.get(`${API}/cars/:id/drives`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const url = new URL(request.url)
    const r = range(url)
    const gid = url.searchParams.get('geofence_id')
    const list = driveList().filter(
      (d) => inRange(d.start_date, r) && (gid == null || d.start.geofence_id === Number(gid) || d.end.geofence_id === Number(gid)),
    )
    return HttpResponse.json(paginate(list, url))
  }),
  http.get(`${API}/drives/:id`, async ({ params }) => {
    await latency()
    const d = await driveDetail(Number(params.id))
    return d ? HttpResponse.json(d) : err(404, 'not_found', 'Drive not found')
  }),

  http.get(`${API}/cars/:id/charges/stats`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const url = new URL(request.url)
    const r = range(url)
    return HttpResponse.json(chargeStats(charges.map((c) => c.summary).filter((c) => inRange(c.start_date, r)), parseBucket(url.searchParams.get('bucket'))))
  }),
  http.get(`${API}/cars/:id/charges/networks`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const url = new URL(request.url)
    const r = range(url)
    return HttpResponse.json(chargingNetworks(charges.map((c) => c.summary).filter((c) => inRange(c.start_date, r)), parseBucket(url.searchParams.get('bucket'))))
  }),
  http.get(`${API}/cars/:id/charges/networks/:key/curve`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const key = String(params.key)
    if (!/^[a-z0-9_]{1,40}$/.test(key)) return err(400, 'bad_request', 'invalid network key')
    const r = range(new URL(request.url))
    const list = charges.map((c) => c.summary).filter((c) => c.network?.key === key && inRange(c.start_date, r))
    const samples = new Map(await Promise.all(list.map(async (c) => [c.id, await chargeSamples(c.id)] as const)))
    return HttpResponse.json(networkCurve(key, list, samples))
  }),
  http.get(`${API}/cars/:id/charges`, async ({ params, request }) => {
    await latency()
    const g = carGuard(params.id)
    if (g) return g
    const url = new URL(request.url)
    const r = range(url)
    const gid = url.searchParams.get('geofence_id')
    const kind = url.searchParams.get('kind')
    const network = url.searchParams.get('network')
    const list = chargeList().filter(
      (c) =>
        inRange(c.start_date, r) && (gid == null || c.place.geofence_id === Number(gid)) && (kind == null || c.kind === kind) && (network == null || c.network?.key === network),
    )
    return HttpResponse.json(paginate(list, url))
  }),
  http.get(`${API}/charges/:id`, async ({ params }) => {
    await latency()
    const c = await chargeDetail(Number(params.id))
    return c ? HttpResponse.json(c) : err(404, 'not_found', 'Charge not found')
  }),
  http.patch(`${API}/charges/:id`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const rec = charges[Number(params.id) - 1]
    if (!rec) return err(404, 'not_found', 'Charge not found')
    const b = await json<{ cost?: unknown }>(request)
    if (!b || !('cost' in b) || (b.cost !== null && (typeof b.cost !== 'number' || b.cost < 0 || !Number.isFinite(b.cost))))
      return err(400, 'validation', 'cost must be a non-negative number or null')
    const cost = b.cost === null ? null : round(b.cost as number, 2)
    rec.summary.cost = cost
    rec.summary.cost_source = cost == null ? null : 'manual'
    rec.summary.cost_per_kwh = cost != null && rec.summary.energy_added_kwh ? round(cost / rec.summary.energy_added_kwh, 3) : null
    await latency()
    return HttpResponse.json(rec.summary)
  }),

  // ---- DCFC Tracker (mock: never contacts dcfctracker.com)
  http.get(`${API}/integrations/dcfc`, async () => {
    await latency()
    return HttpResponse.json(dcfcView())
  }),
  http.put(`${API}/integrations/dcfc`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await json<DcfcSettingsInput>(request)) ?? {}
    if (b.api_key !== undefined && b.clear_key) return err(400, 'bad_request', 'send either api_key or clear_key, not both')
    if (b.mode !== undefined && b.mode !== 'suggest' && b.mode !== 'auto') return err(422, 'bad_request', 'mode must be suggest or auto')
    if (b.api_key !== undefined || b.clear_key) {
      const envOnly = mockEnvOnly('APERTURE_DCFC_API_KEY')
      if (envOnly) return err(...envOnly)
      if (dcfcSettings.key.source === 'env') return err(409, 'key_set_via_env', 'The API key is set via the APERTURE_DCFC_API_KEY environment variable')
      if (!dcfcSettings.key.writable) return err(409, 'state_not_writable', 'Mount a volume at /data/state to save keys from Settings, or set APERTURE_DCFC_API_KEY')
      if (b.clear_key) dcfcSettings.key = { ...dcfcSettings.key, configured: false, source: null, last4: null }
      else {
        const k = String(b.api_key).trim()
        if (!/^dcfc_[A-Za-z0-9_-]{7,195}$/.test(k)) return err(400, 'bad_request', 'a DCFC Tracker API key starts with dcfc_')
        if (!dcfcSettings.key.configured && b.enabled === undefined) dcfcSettings.enabled = true
        dcfcSettings.key = { ...dcfcSettings.key, configured: true, source: 'settings', last4: null }
      }
    }
    if (b.enabled != null) dcfcSettings.enabled = b.enabled
    if (b.mode !== undefined) dcfcSettings.mode = b.mode
    if (b.use_member_rate != null) dcfcSettings.use_member_rate = b.use_member_rate
    await latency()
    return HttpResponse.json(dcfcView())
  }),
  http.post(`${API}/integrations/dcfc/test`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await latency()
    if (!dcfcSettings.key.configured) return err(400, 'dcfc_not_configured', 'no DCFC Tracker API key is configured')
    dcfcQuota.updated_at = new Date().toISOString()
    return HttpResponse.json({ ok: true, plan: 'pro', limit: 3000, used: 3000 - (dcfcQuota.remaining ?? 0), remaining: dcfcQuota.remaining, resets_at: dcfcQuota.reset_at })
  }),
  http.get(`${API}/integrations/dcfc/status`, async () => {
    await latency()
    return HttpResponse.json(dcfcStatus())
  }),
  http.post(`${API}/integrations/dcfc/sync`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    if (!dcfcSettings.key.configured) return err(400, 'dcfc_not_configured', 'no DCFC Tracker API key is configured')
    dcfcLastSync = new Date().toISOString()
    await latency()
    return HttpResponse.json(dcfcStatus(), { status: 202 })
  }),
  http.get(`${API}/charges/:id/price-suggestion`, async ({ params }) => {
    await latency()
    const s = priceSuggestions.get(Number(params.id))
    return s ? HttpResponse.json(s) : err(404, 'not_found', 'no price suggestion for this charge')
  }),
  http.post(`${API}/charges/:id/price-suggestion/:action`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const id = Number(params.id)
    const s = priceSuggestions.get(id)
    const rec = charges[id - 1]
    if (!s || !rec) return err(404, 'not_found', 'no price suggestion for this charge')
    const c = rec.summary
    const setCost = (v: number | null, source: ChargeSummary['cost_source']) => {
      c.cost = v
      c.cost_source = v == null ? null : source
      c.cost_per_kwh = v != null && c.energy_added_kwh ? round(v / c.energy_added_kwh, 3) : null
    }
    switch (params.action) {
      case 'accept':
        if (!['pending', 'rejected', 'undone'].includes(s.status)) return err(409, 'invalid_status', `the suggestion is ${s.status}`)
        if (c.cost != null) return err(409, 'cost_already_set', 'this session already has a cost; clear it first')
        setCost(s.cost, 'dcfc')
        Object.assign(s, { status: 'accepted', applied_cost: s.cost })
        break
      case 'reject':
        if (!['pending', 'undone'].includes(s.status)) return err(409, 'invalid_status', `the suggestion is ${s.status}`)
        s.status = 'rejected'
        break
      case 'undo':
        if (!(s.status === 'accepted' || s.status === 'auto')) return err(409, 'invalid_status', `the suggestion is ${s.status}`)
        if (c.cost !== s.applied_cost) return err(409, 'cost_changed', 'the cost was changed after it was applied; edit it manually instead')
        setCost(null, null)
        Object.assign(s, { status: 'undone', applied_cost: null })
        break
      default:
        return err(404, 'not_found', 'unknown action')
    }
    s.updated_at = new Date().toISOString()
    c.price_suggestion = { cost: s.cost, rate: s.rate, unit: s.unit, station_name: s.station_name, network: s.network, status: s.status, converted: s.converted }
    await latency()
    return HttpResponse.json(s)
  }),

  http.get(`${API}/geofences`, async () => {
    await latency()
    return HttpResponse.json(geofences.map(withOrigin))
  }),
  http.post(`${API}/geofences/impact`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = await json<GeofenceInput & { id?: number }>(request)
    const v = validateGeofence(b)
    if (v instanceof Response) return v
    await latency()
    return HttpResponse.json(impact({ ...v, id: b?.id }))
  }),
  http.post(`${API}/geofences/:id/recalculate-costs`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const g = geofences.find((f) => f.id === Number(params.id))
    if (!g) return err(404, 'not_found', 'Geofence not found')
    const b = (await json<{ dry_run?: boolean; only_empty?: boolean; overwrite_manual?: boolean }>(request)) ?? {}
    const dry = b.dry_run !== false
    const onlyEmpty = !!b.only_empty
    const schedule = g.tariff?.enabled ? g.tariff.schedule : null
    const targets = charges.filter((c) => c.summary.place.geofence_id === g.id && (!onlyEmpty || c.summary.cost == null))
    const sample: RecalcResult['sample'] = []
    let before = 0, after = 0, anyBefore = false, anyAfter = false, updated = 0, skipped = 0
    for (const c of targets) {
      if (c.summary.cost_source === 'manual' && !b.overwrite_manual) {
        skipped++
        continue
      }
      const prev = c.summary.cost
      const priced = schedule ? priceSession(schedule, c.summary, car.free_supercharging) : null
      const next = priced ? priced.total : computeCost(c.summary, g)
      if (prev != null) { before += prev; anyBefore = true }
      if (next != null) { after += next; anyAfter = true }
      if (prev !== next) {
        updated++
        if (sample.length < 20) sample.push({ charge_id: c.summary.id, start_date: c.summary.start_date, before: prev, after: next, segments: priced?.segments ?? null })
        if (!dry) {
          c.summary.cost = next
          c.summary.cost_source = next == null ? null : schedule ? 'schedule' : 'geofence'
          c.summary.cost_per_kwh = next != null && c.summary.energy_added_kwh ? round(next / c.summary.energy_added_kwh, 3) : null
        }
      }
    }
    await delay(400 + Math.random() * 300)
    const res: RecalcResult = {
      dry_run: dry,
      mode: schedule ? 'schedule' : 'flat',
      charges_updated: updated,
      skipped_manual: skipped,
      total_cost_before: anyBefore ? round(before) : null,
      total_cost_after: anyAfter ? round(after) : null,
      sample,
    }
    return HttpResponse.json(res)
  }),
  http.post(`${API}/geofences`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const v = validateGeofence(await json<GeofenceInput>(request))
    if (v instanceof Response) return v
    const now = new Date().toISOString()
    const g: Geofence = { ...v, cost_per_unit: v.cost_per_unit ?? null, session_fee: v.session_fee ?? null, id: allocGeofenceId(), inserted_at: now, updated_at: now, stats: { charges: 0, drives_start: 0, drives_end: 0 }, tariff: null, origin: 'teslamate' }
    geofences.push(g)
    noteCreated(g.id)
    reassign(g, 'create')
    await latency()
    return HttpResponse.json(withOrigin(g), { status: 201 })
  }),
  http.put(`${API}/geofences/:id`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const g = geofences.find((f) => f.id === Number(params.id))
    if (!g) return err(404, 'not_found', 'Geofence not found')
    const ro = refuseTeslaMateWrite(g.id)
    if (ro) return HttpResponse.json(ro, { status: 409 })
    const v = validateGeofence(await json<GeofenceInput>(request))
    if (v instanceof Response) return v
    Object.assign(g, v, { updated_at: new Date().toISOString() })
    // While a schedule is enabled, flat prices are kept aside (like the backend).
    if (g.tariff?.enabled && (g.cost_per_unit != null || g.session_fee != null)) {
      g.tariff.saved_flat = { billing_type: g.billing_type, cost_per_unit: g.cost_per_unit, session_fee: g.session_fee }
      g.cost_per_unit = null
      g.session_fee = null
    }
    reassign(g, 'update')
    await latency()
    return HttpResponse.json(withOrigin(g))
  }),
  http.delete(`${API}/geofences/:id`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const i = geofences.findIndex((f) => f.id === Number(params.id))
    if (i < 0) return err(404, 'not_found', 'Geofence not found')
    const ro = refuseTeslaMateWrite(geofences[i].id)
    if (ro) return HttpResponse.json(ro, { status: 409 })
    const [g] = geofences.splice(i, 1)
    reassign(g, 'delete')
    await latency()
    return new HttpResponse(null, { status: 204 })
  }),
  http.post(`${API}/geofences/:id/copy-to-teslamate`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const [code, body] = mockCopyToTeslaMate(Number(params.id))
    if (code === 200) heatCache.clear()
    await latency()
    return HttpResponse.json(body, { status: code })
  }),

  http.get(`${API}/geofences/:id/tariff`, async ({ params }) => {
    const g = geofences.find((f) => f.id === Number(params.id))
    if (!g?.tariff) return err(404, 'not_found', 'No schedule for this geofence')
    await latency()
    return HttpResponse.json(g.tariff)
  }),
  http.put(`${API}/geofences/:id/tariff`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const g = geofences.find((f) => f.id === Number(params.id))
    if (!g) return err(404, 'not_found', 'Geofence not found')
    const b = await json<{ enabled: boolean; schedule: RateSchedule }>(request)
    if (!b || typeof b.enabled !== 'boolean' || !b.schedule) return err(400, 'bad_request', 'enabled and schedule are required')
    const invalid = validateSchedule(b.schedule)
    if (invalid) return err(400, 'bad_request', invalid)
    // Like the backend: refused only when the geofence's own price fields would change (they live in TeslaMate).
    const pricedNow = g.cost_per_unit != null || g.session_fee != null
    const restores = !b.enabled && !!g.tariff?.enabled && !!g.tariff.saved_flat && !pricedNow
    const ro = (b.enabled && pricedNow) || restores ? refuseTeslaMateWrite(g.id) : null
    if (ro) return HttpResponse.json(ro, { status: 409 })
    const now = new Date().toISOString()
    const was = g.tariff
    let saved = null as GeofenceTariff['saved_flat']
    if (b.enabled) {
      const priced = g.cost_per_unit != null || g.session_fee != null
      saved = was?.enabled && !priced && was.saved_flat ? was.saved_flat : { billing_type: g.billing_type, cost_per_unit: g.cost_per_unit, session_fee: g.session_fee }
      g.cost_per_unit = null
      g.session_fee = null
    } else if (was?.enabled && was.saved_flat && g.cost_per_unit == null && g.session_fee == null) {
      Object.assign(g, was.saved_flat)
    }
    g.tariff = { geofence_id: g.id, enabled: b.enabled, schedule: b.schedule, updated_at: now, enabled_at: b.enabled && !was?.enabled ? now : (was?.enabled_at ?? null), saved_flat: saved }
    await latency()
    return HttpResponse.json(g.tariff)
  }),
  http.delete(`${API}/geofences/:id/tariff`, async ({ params, request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const g = geofences.find((f) => f.id === Number(params.id))
    if (!g?.tariff) return err(404, 'not_found', 'No schedule for this geofence')
    const restores = g.tariff.enabled && !!g.tariff.saved_flat && g.cost_per_unit == null && g.session_fee == null
    const ro = restores ? refuseTeslaMateWrite(g.id) : null
    if (ro) return HttpResponse.json(ro, { status: 409 })
    if (g.tariff.enabled && g.tariff.saved_flat && g.cost_per_unit == null && g.session_fee == null) Object.assign(g, g.tariff.saved_flat)
    g.tariff = null
    await latency()
    return new HttpResponse(null, { status: 204 })
  }),
  http.post(`${API}/tariffs/preview`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = await json<{ schedule: RateSchedule }>(request)
    if (!b?.schedule) return err(400, 'bad_request', 'schedule is required')
    const invalid = validateSchedule(b.schedule)
    if (invalid) return err(400, 'bad_request', invalid)
    const res: TariffPreview = { from: new Date().toISOString(), to: new Date(Date.now() + 7 * 86_400_000).toISOString(), segments: [], hours: hoursByRate(b.schedule) }
    return HttpResponse.json(res)
  }),

  http.get(`${API}/cars/:id/heatmap`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const res = await heatmap(new URL(request.url))
    return res instanceof Response ? res : HttpResponse.json(res)
  }),

  ...insightHandlers,
  ...vehicleHandlers,
  ...rangeHandlers,
  ...fleetHandlers,
  ...mirrorHandlers,
  ...aiHandlers,
]
