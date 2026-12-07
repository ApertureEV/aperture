// MSW mocks for the Tesla Fleet connection and FSD miles (dev/demo only; never contacts Tesla or any provider).
// The demo starts with Teslemetry configured (token "••••demo") so every part of the UI has data.
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type {
  ChargeSummary, DriveFsd, EgressStatus, FleetProviderId, FleetProviderInfo, FleetSecretView, FsdDrive, FsdMonth, FsdSegment, FsdSummary, PathPoint,
  TeslaBillBrief, TeslaChargingSession, TeslaFleetSettings, TeslaFleetSettingsInput, TeslaFleetStatus, TeslaSessionStatus, TeslaSyncResult,
} from '@/api/types'
import { car, carById, charges, drivePath, drives, DS, haversineKm, mulberry32, NOW } from './data'
import { mockEnvOnly, mockInternet, mockUltraLocked } from './control'
import { tokenEnvVar } from '@/lib/fleet'

const API_PATH = API_BASE
const latency = () => delay(120 + Math.random() * 200)
const DAY = 86_400_000
const MI = 1.609
const r2 = (v: number) => Math.round(v * 100) / 100
const r3 = (v: number) => Math.round(v * 1000) / 1000

function err(status: number, code: string, message: string) {
  return HttpResponse.json({ error: { code, message } }, { status })
}
function csrf(request: Request) {
  return request.headers.get('X-Aperture') === '1' ? null : err(403, 'csrf', 'Missing X-Aperture header')
}
async function json<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T
  } catch {
    return null
  }
}

// ---------------------------------------------------------------- providers (official hosts only)
export const FLEET_PROVIDERS: FleetProviderInfo[] = [
  { id: 'none', label: 'Off', kind: 'none', host: null, auth_host: null, charging_history: false, fsd_miles: false, token_kind: null, pricing_url: null, token_url: null },
  {
    id: 'myteslamate', label: 'MyTeslaMate', kind: 'proxy', host: 'api.myteslamate.com', auth_host: null, charging_history: true, fsd_miles: false,
    token_kind: 'api_token', pricing_url: 'https://www.myteslamate.com/pricing/', token_url: 'https://app.myteslamate.com/fleet',
  },
  {
    id: 'teslemetry', label: 'Teslemetry', kind: 'proxy', host: 'api.teslemetry.com', auth_host: null, charging_history: true, fsd_miles: true,
    token_kind: 'api_token', pricing_url: 'https://teslemetry.com/pricing', token_url: 'https://teslemetry.com',
  },
  {
    id: 'tesla_na', label: 'Tesla Fleet API (North America / Asia-Pacific)', kind: 'direct', host: 'fleet-api.prd.na.vn.cloud.tesla.com',
    auth_host: 'fleet-auth.prd.vn.cloud.tesla.com', charging_history: true, fsd_miles: false, token_kind: 'refresh_token',
    pricing_url: 'https://developer.tesla.com/docs/fleet-api/billing-and-limits', token_url: 'https://developer.tesla.com',
  },
  {
    id: 'tesla_eu', label: 'Tesla Fleet API (Europe, Middle East, Africa)', kind: 'direct', host: 'fleet-api.prd.eu.vn.cloud.tesla.com',
    auth_host: 'fleet-auth.prd.vn.cloud.tesla.com', charging_history: true, fsd_miles: false, token_kind: 'refresh_token',
    pricing_url: 'https://developer.tesla.com/docs/fleet-api/billing-and-limits', token_url: 'https://developer.tesla.com',
  },
  {
    id: 'tesla_cn', label: 'Tesla Fleet API (China)', kind: 'direct', host: 'fleet-api.prd.cn.vn.cloud.tesla.cn', auth_host: 'auth.tesla.cn',
    charging_history: true, fsd_miles: false, token_kind: 'refresh_token',
    pricing_url: 'https://developer.tesla.com/docs/fleet-api/billing-and-limits', token_url: 'https://developer.tesla.com',
  },
]

// ---------------------------------------------------------------- state
const tokenKey = (id: FleetProviderId) => (id === 'tesla_na' || id === 'tesla_eu' || id === 'tesla_cn' ? 'tesla' : id)
const tokens = new Map<string, FleetSecretView>([['teslemetry', { configured: true, source: 'env', last4: null }]])
const NO_TOKEN: FleetSecretView = { configured: false, source: null, last4: null }

export const fleetSettings: Omit<TeslaFleetSettings, 'providers' | 'token' | 'writable' | 'state_dir' | 'internet_access' | 'ultra_secure_locked'> = {
  provider: 'teslemetry',
  client_id: null,
  import_charging: true,
  overwrite_manual: false,
  fsd_enabled: true,
  daily_call_cap: 200,
  backfill_from: null,
}

/**
 * Internet access follows the mock Settings → Privacy & Security state (./control.ts). The older demo switch,
 * sessionStorage `aperture.mockUltraSecure` = "1" (internet off) or "locked" (forced by env), still works.
 */
function ultraSecure(): 'off' | 'on' | 'locked' {
  if (mockUltraLocked()) return 'locked'
  try {
    const v = window.sessionStorage.getItem('aperture.mockUltraSecure')
    if (v === 'locked' || v === '1') return v === 'locked' ? 'locked' : 'on'
  } catch {
    /* no storage (tests) */
  }
  return mockInternet() ? 'off' : 'on'
}

const providerInfo = (id: FleetProviderId) => FLEET_PROVIDERS.find((p) => p.id === id)!
const tokenOf = (id: FleetProviderId) => (id === 'none' ? NO_TOKEN : (tokens.get(tokenKey(id)) ?? NO_TOKEN))

export function mockEgress(): EgressStatus {
  const u = ultraSecure()
  const p = providerInfo(fleetSettings.provider)
  const internet = u === 'off'
  return {
    external: internet ? ['dcfctracker.com', ...[p.host, p.auth_host].filter((h): h is string => !!h)] : [],
    internal_allowed: true,
    internal: [],
    tailnet: false,
    ai_provider: null,
    ai_host: null,
    fingerprint: 'sha256:0000000000000000000000000000000000000000000000000000000000000000',
    internet_access: internet,
    ultra_secure_locked: u === 'locked',
  }
}

export function fleetView(): TeslaFleetSettings {
  const e = mockEgress()
  return {
    ...fleetSettings,
    providers: FLEET_PROVIDERS,
    token: tokenOf(fleetSettings.provider),
    writable: true,
    state_dir: '/data/state',
    internet_access: e.internet_access,
    ultra_secure_locked: e.ultra_secure_locked,
  }
}

const configured = () => {
  const p = fleetSettings.provider
  if (p === 'none' || !tokenOf(p).configured) return false
  return providerInfo(p).kind !== 'direct' || !!fleetSettings.client_id
}
const blocked = () => (mockEgress().internet_access ? null : 'internet access is off (Ultra Secure Mode)')

// ---------------------------------------------------------------- billed Supercharger sessions
interface Orig {
  cost: number | null
  source: ChargeSummary['cost_source']
}
const orig = new Map<number, Orig>()
export const teslaSessions: TeslaChargingSession[] = []

function city(address: string | null): string {
  const parts = (address ?? '').split(',').map((s) => s.trim())
  return parts.length >= 3 ? parts[parts.length - 2] : 'Demo'
}

function buildSessions() {
  const tesla = charges.filter((c) => c.summary.fast_charger_brand === 'Tesla' && c.summary.kind === 'dc' && (c.summary.energy_added_kwh ?? 0) >= 5).reverse() // newest first
  tesla.forEach((rec, i) => {
    const c = rec.summary
    const energy = r3(Math.max(c.energy_used_kwh ?? 0, c.energy_added_kwh ?? 0))
    // Billed at the price the dataset charged (the site's time-of-use rate), else a typical Texas rate.
    const rate = c.cost != null && energy > 0 ? r3(c.cost / energy) : i % 4 === 1 ? 0.44 : 0.4
    const fees = [{ type: 'CHARGING', currency: 'USD', uom: 'kWh', usage: energy, rate, total: r2(energy * rate) }]
    if (i === 4) fees.push({ type: 'PARKING', currency: 'USD', uom: 'min', usage: 7, rate: 0.5, total: 3.5 })
    const total = r2(fees.reduce((a, f) => a + f.total, 0))
    // The third-newest session had a cost typed in by hand (from the receipt) before the connection existed.
    if (i === 2 && c.cost != null) {
      c.cost_source = 'manual'
    }
    orig.set(c.id, { cost: c.cost, source: c.cost_source })
    teslaSessions.push({
      id: `demo-${String(c.id).padStart(6, '0')}`,
      car_id: car.id,
      start: new Date(Date.parse(c.start_date) - 60_000).toISOString(),
      end: c.end_date,
      site_name: c.place.geofence_name ?? `${city(c.place.address)}, TX Supercharger`,
      location: 'TX, US',
      total,
      currency: 'USD',
      energy_kwh: energy,
      minutes: null,
      fees,
      charge_id: c.id,
      score: r2(0.86 + ((i * 7) % 13) / 100),
      status: 'matched',
      applied_cost: null,
      fx: null,
      has_invoice: true,
      fetched_at: new Date(NOW - 35 * 60_000).toISOString(),
    })
  })
  // Two bills that do not fit one TeslaMate session: on a day the car was offline, and two candidates.
  const extra = (days: number, site: string, status: TeslaSessionStatus, score: number | null) =>
    teslaSessions.push({
      id: `demo-x${days}`, car_id: car.id, start: new Date(NOW - days * DAY).toISOString(), end: new Date(NOW - days * DAY + 24 * 60_000).toISOString(),
      site_name: site, location: 'TX, US', total: 11.73, currency: 'USD', energy_kwh: 25.5, minutes: null,
      fees: [{ type: 'CHARGING', currency: 'USD', uom: 'kWh', usage: 25.5, rate: 0.46, total: 11.73 }],
      charge_id: null, score, status, applied_cost: null, fx: null, has_invoice: true, fetched_at: new Date(NOW - 35 * 60_000).toISOString(),
    })
  extra(9, 'Round Rock, TX Supercharger', 'unmatched', null)
  extra(41, 'Buda, TX Supercharger', 'ambiguous', 0.61)
  teslaSessions.sort((a, b) => Date.parse(b.start) - Date.parse(a.start))
}

const brief = (s: TeslaChargingSession): TeslaBillBrief => ({
  session_id: s.id, site_name: s.site_name, total: s.total, currency: s.currency, energy_kwh: s.energy_kwh, fx: s.fx, applied_cost: s.applied_cost, status: s.status,
})

/** Matching and applying, like the backend: the bill replaces every cost but a manual one (unless overwrite_manual). */
export function applyBills() {
  for (const s of teslaSessions) {
    if (s.charge_id == null) continue
    const rec = charges[s.charge_id - 1]
    const o = orig.get(s.charge_id)
    if (!rec || !o) continue
    const c = rec.summary
    const restore = () => {
      if (c.cost_source === 'tesla') {
        c.cost = o.cost
        c.cost_source = o.source
        c.cost_per_kwh = o.cost != null && c.energy_added_kwh ? r3(o.cost / c.energy_added_kwh) : null
      }
      s.applied_cost = null
    }
    if (!fleetSettings.import_charging) {
      s.status = 'matched'
      restore()
    } else if (o.source === 'manual' && !fleetSettings.overwrite_manual) {
      s.status = 'skipped_manual'
      restore()
    } else {
      s.status = 'applied'
      s.applied_cost = s.total
      c.cost = s.total
      c.cost_source = 'tesla'
      c.cost_per_kwh = s.total != null && c.energy_added_kwh ? r3(s.total / c.energy_added_kwh) : null
    }
    c.tesla_bill = brief(s)
  }
}

buildSessions()
applyBills()

// ---------------------------------------------------------------- status / sync
let lastSync: string | null = new Date(NOW - 35 * 60_000).toISOString()
let syncStarted: number | null = null
let callsToday = 37
let lastResult: TeslaSyncResult = { fetched: 3, new: 1, matched: 1, applied: 1, unmatched: 0, skipped_manual: 0, needs_fx: 0 }

function count(st: TeslaSessionStatus) {
  return teslaSessions.filter((s) => s.status === st).length
}

export function fleetStatus(now = Date.now()): TeslaFleetStatus {
  if (syncStarted != null && now - syncStarted >= 4000) {
    syncStarted = null
    lastSync = new Date(now).toISOString()
    callsToday += 2
    lastResult = { fetched: 2, new: 0, matched: 0, applied: 0, unmatched: 0, skipped_manual: 0, needs_fx: 0 }
  }
  const ok = configured()
  const fsdOn = fleetSettings.provider === 'teslemetry' && fleetSettings.fsd_enabled
  return {
    provider: fleetSettings.provider,
    configured: ok,
    blocked: fleetSettings.provider === 'none' ? null : blocked(),
    running: syncStarted != null,
    last_sync: ok ? lastSync : null,
    last_result: ok ? lastResult : null,
    last_error: null,
    backfill_done: true,
    synced_through: ok ? lastSync : null,
    calls_today: ok ? callsToday : 0,
    daily_call_cap: fleetSettings.daily_call_cap,
    retry_after: null,
    sessions: {
      total: teslaSessions.length,
      applied: count('applied'),
      matched: count('matched'),
      unmatched: count('unmatched') + count('ambiguous'),
      needs_fx: count('needs_fx'),
      skipped_manual: count('skipped_manual'),
    },
    fsd: {
      available: fsdOn,
      stream: !fsdOn ? 'off' : blocked() ? 'error' : 'idle',
      last_sample_at: fsdOn ? new Date(NOW - 3 * 3_600_000).toISOString() : null,
      samples: fsdOn ? 1_284 : 0,
      history_synced_at: fsdOn ? new Date(NOW - 20 * 60_000).toISOString() : null,
      last_error: fsdOn && blocked() ? 'internet access is off (Ultra Secure Mode)' : null,
    },
  }
}

// ---------------------------------------------------------------- FSD miles (an approximation, like the backend)
/** The counter's first sample: drives before it are not covered. */
export const FSD_FIRST_SAMPLE = Math.round(Date.parse(DS.meta.span.start) + (Date.parse(DS.meta.span.end) - Date.parse(DS.meta.span.start)) * 0.2)

interface FsdPlan {
  steps: number
  /** where the FSD stretch starts, as a fraction of the path */
  at: number
  frac: number
}

function fsdPlan(id: number): FsdPlan | null {
  const rec = drives[id - 1]
  if (!rec || Date.parse(rec.summary.start_date) < FSD_FIRST_SAMPLE) return null
  const r = mulberry32(id * 4421 + 17)
  const frac = rec.highway ? 0.55 + r() * 0.37 : r() < 0.45 ? 0.25 + r() * 0.45 : 0
  const dist = rec.summary.distance_km ?? 0
  const steps = Math.floor((dist * frac) / MI)
  const at = r() * Math.max(0, 1 - frac - 0.04) + 0.02
  return { steps, at, frac }
}

function pathCum(path: PathPoint[]): number[] {
  const cum = [0]
  for (let i = 1; i < path.length; i++) cum.push(cum[i - 1] + haversineKm(path[i - 1][0], path[i - 1][1], path[i][0], path[i][1]))
  return cum
}

/** unix ms at a distance (km) along the path */
function timeAt(path: PathPoint[], cum: number[], d: number): number {
  let j = 0
  while (j < cum.length - 2 && cum[j + 1] < d) j++
  const seg = cum[j + 1] - cum[j] || 1
  const f = Math.min(1, Math.max(0, (d - cum[j]) / seg))
  return Math.round(path[j][2] + (path[j + 1][2] - path[j][2]) * f)
}

export async function driveFsd(id: number): Promise<DriveFsd | null> {
  const rec = drives[id - 1]
  if (!rec) return null
  const plan = fsdPlan(id)
  if (!plan) return { drive_id: id, available: false, fsd_km: null, driven_km: null, pct: null, denominator: null, increments: 0, segments: [] }
  const dist = rec.summary.distance_km ?? 0
  const fsdKm = r3(plan.steps * MI)
  const segments: FsdSegment[] = []
  const path = await drivePath(id)
  if (plan.steps && path.length > 1) {
    const cum = pathCum(path)
    const total = cum[cum.length - 1]
    // a counter step every ~1 mile of FSD driving, scaled to the path's own length
    const stepLen = dist > 0 ? (MI * total) / dist : 0
    const start = plan.at * total
    for (let k = 0; k < plan.steps; k++) {
      const a = start + k * stepLen
      const b = Math.min(total, a + stepLen)
      if (b <= a) break
      segments.push({ start_ms: timeAt(path, cum, a), end_ms: timeAt(path, cum, b), km: MI })
    }
  }
  return {
    drive_id: id,
    available: true,
    fsd_km: fsdKm,
    driven_km: dist,
    pct: dist > 0 ? Math.min(100, r2((fsdKm / dist) * 100)) : null,
    denominator: 'telemetry',
    increments: plan.steps,
    segments,
  }
}

export function fsdSummary(from: number, to: number): FsdSummary {
  const covered: FsdDrive[] = []
  for (const rec of drives) {
    const s = rec.summary
    const t = Date.parse(s.start_date)
    if (t < from || t >= to) continue
    const plan = fsdPlan(s.id)
    if (!plan) continue
    const fsdKm = r3(plan.steps * MI)
    const dist = s.distance_km ?? 0
    covered.push({ drive_id: s.id, start_date: s.start_date, distance_km: s.distance_km, fsd_km: fsdKm, pct: dist > 0 ? Math.min(100, r2((fsdKm / dist) * 100)) : null })
  }
  const byMonth = new Map<string, { fsd: number; driven: number }>()
  for (const d of covered) {
    const dt = new Date(d.start_date)
    const key = new Date(Date.UTC(dt.getUTCFullYear(), dt.getUTCMonth(), 1)).toISOString()
    const m = byMonth.get(key) ?? { fsd: 0, driven: 0 }
    m.fsd += d.fsd_km
    m.driven += d.distance_km ?? 0
    byMonth.set(key, m)
  }
  const months: FsdMonth[] = [...byMonth.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([month, m]) => ({ month, fsd_km: r3(m.fsd), driven_km: r3(m.driven), pct: m.driven > 0 ? r2((m.fsd / m.driven) * 100) : null }))
  const fsd = covered.reduce((a, d) => a + d.fsd_km, 0)
  const driven = covered.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  return {
    car_id: car.id,
    from: Number.isFinite(from) ? new Date(from).toISOString() : null,
    to: Number.isFinite(to) ? new Date(to).toISOString() : null,
    available: true,
    first_sample: new Date(FSD_FIRST_SAMPLE).toISOString(),
    last_sample: new Date(NOW - 3 * 3_600_000).toISOString(),
    fsd_km: r3(fsd),
    driven_km: r3(driven),
    pct: driven > 0 ? r2((fsd / driven) * 100) : null,
    months,
    covered_drives: covered.length,
    drives: covered.reverse().slice(0, 100),
  }
}

// ---------------------------------------------------------------- handlers
const DATE = /^\d{4}-\d{2}-\d{2}$/

export const makeFleetHandlers = (API = API_PATH) => [
  http.get(`${API}/integrations/tesla`, async () => {
    await latency()
    return HttpResponse.json(fleetView())
  }),
  http.put(`${API}/integrations/tesla`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await json<TeslaFleetSettingsInput>(request)) ?? {}
    if (b.provider !== undefined && !FLEET_PROVIDERS.some((p) => p.id === b.provider)) return err(400, 'bad_request', 'unknown provider')
    if (b.daily_call_cap != null && !(Number.isInteger(b.daily_call_cap) && b.daily_call_cap >= 10 && b.daily_call_cap <= 5000))
      return err(400, 'bad_request', 'daily_call_cap must be 10..5000')
    if (b.backfill_from != null && b.backfill_from !== '' && !(DATE.test(b.backfill_from) && Date.parse(b.backfill_from) <= Date.now()))
      return err(400, 'bad_request', 'backfill_from must be a past date (YYYY-MM-DD)')
    const provider = b.provider ?? fleetSettings.provider
    if (b.token !== undefined || b.clear_token) {
      if (provider === 'none') return err(400, 'bad_request', 'select a provider before saving a token')
      const envOnly = mockEnvOnly(tokenEnvVar(provider) ?? 'the provider token variable')
      if (envOnly) return err(...envOnly)
      if (tokenOf(provider).source === 'env') return err(409, 'key_set_via_env', 'The token is set via an environment variable')
      if (b.clear_token) tokens.delete(tokenKey(provider))
      else {
        const t = String(b.token).trim()
        if (t.length < 8 || /\s/.test(t)) return err(400, 'bad_request', 'that token does not look right')
        tokens.set(tokenKey(provider), { configured: true, source: 'settings', last4: null })
      }
    }
    fleetSettings.provider = provider
    if (b.client_id != null) fleetSettings.client_id = b.client_id.trim() || null
    if (b.import_charging != null) fleetSettings.import_charging = b.import_charging
    if (b.overwrite_manual != null) fleetSettings.overwrite_manual = b.overwrite_manual
    if (b.fsd_enabled != null) fleetSettings.fsd_enabled = b.fsd_enabled
    if (b.daily_call_cap != null) fleetSettings.daily_call_cap = b.daily_call_cap
    if (b.backfill_from !== undefined) fleetSettings.backfill_from = b.backfill_from || null
    applyBills()
    await latency()
    return HttpResponse.json(fleetView())
  }),
  http.post(`${API}/integrations/tesla/test`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await delay(600)
    if (!configured()) return err(400, 'tesla_not_configured', 'The Tesla connection is not configured')
    if (blocked()) return err(400, 'egress_blocked', 'Internet access is off (Ultra Secure Mode)')
    callsToday += 1
    return HttpResponse.json({ ok: true, provider: fleetSettings.provider, vehicles: 1, matched_cars: 1 })
  }),
  http.get(`${API}/integrations/tesla/status`, async () => {
    await latency()
    return HttpResponse.json(fleetStatus())
  }),
  http.post(`${API}/integrations/tesla/sync`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    if (!configured()) return err(400, 'tesla_not_configured', 'The Tesla connection is not configured')
    if (blocked()) return err(400, 'egress_blocked', 'Internet access is off (Ultra Secure Mode)')
    syncStarted ??= Date.now()
    await latency()
    return HttpResponse.json(fleetStatus(), { status: 202 })
  }),
  http.post(`${API}/integrations/tesla/rematch`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    applyBills()
    await latency()
    return HttpResponse.json({
      sessions: teslaSessions.length,
      matched: teslaSessions.filter((s) => s.charge_id != null).length,
      applied: count('applied'),
      unmatched: count('unmatched') + count('ambiguous'),
    })
  }),
  http.get(`${API}/integrations/tesla/sessions`, async ({ request }) => {
    await latency()
    const url = new URL(request.url)
    const status = url.searchParams.get('status')
    const limit = Math.min(500, Math.max(1, Number(url.searchParams.get('limit') ?? 50) || 50))
    return HttpResponse.json({ items: teslaSessions.filter((s) => !status || s.status === status).slice(0, limit) })
  }),
  http.get(`${API}/drives/:id/fsd`, async ({ params }) => {
    await latency()
    const d = await driveFsd(Number(params.id))
    return d ? HttpResponse.json(d) : err(404, 'not_found', 'Drive not found')
  }),
  http.get(`${API}/cars/:id/insights/fsd`, async ({ params, request }) => {
    await latency()
    if (!carById(Number(params.id))) return err(404, 'not_found', 'Car not found')
    const url = new URL(request.url)
    const f = url.searchParams.get('from')
    const t = url.searchParams.get('to')
    return HttpResponse.json(fsdSummary(f ? Date.parse(f) : -Infinity, t ? Date.parse(t) : Infinity))
  }),
]

export const fleetHandlers = makeFleetHandlers()
