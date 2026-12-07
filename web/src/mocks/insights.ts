// MSW mocks for the Insights pack and notifications (dev/demo only; never contacts any external URL).
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type {
  BatteryHealth, ChargeSummary, DriveSummary, EnergyBreakdown, FuelInput, IdlePeriod, InsightSettings, NotificationSettings,
  NotificationSettingsInput, NotifyEvent, PathPoint, Place, Recap, Savings, TripDetail, TripLeg, TripSummary, VampireDrain,
} from '@/api/types'
import {
  DEFAULT_INSIGHT_SETTINGS, INSIGHT_BOUNDS, INSIGHT_CHOICES, type NumericInsightKey, batteryFromPoints, groupTrips, median, monthRange,
  validateInsightSetting, yearRange,
} from '@/lib/insights'
import { co2KgPerL, computeFuelSavings, resolveVehicle } from '@/lib/fuel'
import { isInternalNotifyUrl } from '@/lib/notify'
import { withNominal } from '@/lib/vehicle'
import { car, carById, charges, drivePath, drives, haversineKm, mulberry32, settings as appSettings } from './data'
import { applyFuelSwitches, fuelMock, fuelStatus, mockPriceFor } from './fuel'
import { MOCK_SPEC } from './vehicle'
import { mockEnvOnly } from './control'

const API_PATH = API_BASE
const latency = () => delay(120 + Math.random() * 200)
const r1 = (v: number) => Math.round(v * 10) / 10
const r2 = (v: number) => Math.round(v * 100) / 100
const H = 3_600_000

function err(status: number, code: string, message: string) {
  return HttpResponse.json({ error: { code, message } }, { status })
}
function csrf(request: Request) {
  return request.headers.get('X-Aperture') === '1' ? null : err(403, 'csrf', 'Missing X-Aperture header')
}
function carGuard(id: string | readonly string[] | undefined) {
  return carById(Number(id)) ? null : err(404, 'not_found', 'Car not found')
}
async function body<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T
  } catch {
    return null
  }
}
function window(url: URL): { from: number; to: number; fromIso: string | null; toIso: string | null } {
  const f = url.searchParams.get('from')
  const t = url.searchParams.get('to')
  return { from: f ? Date.parse(f) : -Infinity, to: t ? Date.parse(t) : Infinity, fromIso: f, toIso: t }
}
const within = (iso: string, w: { from: number; to: number }) => {
  const t = Date.parse(iso)
  return t >= w.from && t < w.to
}

// ---------------------------------------------------------------- state
export const insightSettings: InsightSettings = { ...DEFAULT_INSIGHT_SETTINGS }
applyFuelSwitches(insightSettings)

const ALL_EVENTS: NotifyEvent[] = ['charge_complete', 'plugged_not_charging', 'unplugged_below', 'sentry_triggered', 'update_available', 'smart_charge_failed']
export const notifyState: NotificationSettings = {
  enabled: false,
  provider: 'ntfy',
  events: Object.fromEntries(ALL_EVENTS.map((e) => [e, true])) as Record<NotifyEvent, boolean>,
  unplugged_below_pct: 50,
  target: { configured: false, source: null, host: null, writable: true, state_dir: '/data/state' },
  token: { configured: false, source: null, last4: null },
  last_sent: null,
  last_error: null,
}

/** Same rules as the backend: http(s), ≤ 512 chars, no user-info, whitespace, quotes, `$`, `\` or backticks. */
export function validNotifyUrl(u: string): string | null {
  if (u.length > 512) return 'the URL is too long'
  if (!/^https?:\/\/[^\s'"`$\\]+$/.test(u)) return 'the URL must start with https:// (or http://) and contain no spaces, quotes or $'
  let parsed: URL
  try {
    parsed = new URL(u)
  } catch {
    return 'the URL is not valid'
  }
  if (parsed.username || parsed.password) return 'the URL must not contain a user name or password'
  if (!parsed.hostname) return 'the URL has no host'
  return null
}

// ---------------------------------------------------------------- battery
export function batteryHealth(): BatteryHealth {
  const eff = car.efficiency ?? 0.153
  const r = mulberry32(4242)
  const t0 = charges.length ? Date.parse(charges[0].summary.start_date) : Date.now()
  const span = Math.max(1, Date.now() - t0)
  const points: [number, number][] = []
  for (const c of charges) {
    const s = c.summary
    if ((s.end_battery_level ?? 0) < 50 || !s.end_date) continue
    const t = Date.parse(s.end_date)
    const age = (t - t0) / span
    const kwh = 75.6 * (1 - 0.042 * Math.pow(age, 0.75)) + (r() - 0.5) * 1.6
    points.push([t, r2(kwh)])
  }
  const b = batteryFromPoints(points, 1 / eff)
  const toRange = (k: number | null) => (k == null ? null : r1(k / eff))
  return withNominal(
    {
      car_id: car.id,
      samples: points.length,
      baseline_capacity_kwh: b.baseline_capacity_kwh,
      baseline_range_at_100_km: toRange(b.baseline_capacity_kwh),
      current_capacity_kwh: b.current_capacity_kwh,
      current_range_at_100_km: toRange(b.current_capacity_kwh),
      nominal_capacity_kwh: null,
      basis: 'estimate',
      health_pct: b.health_pct,
      degradation_pct: b.degradation_pct,
      months: b.months,
      points,
    },
    MOCK_SPEC.usable_kwh,
  )
}

// ---------------------------------------------------------------- vampire
const ASLEEP_W = 32
const AWAKE_W = 240

function idlePeriods(): IdlePeriod[] {
  const eff = car.efficiency ?? 0.153
  const acts: { start: number; end: number; s: DriveSummary | ChargeSummary; drive: boolean }[] = [
    ...drives.map((d) => ({ start: Date.parse(d.summary.start_date), end: Date.parse(d.summary.end_date ?? d.summary.start_date), s: d.summary, drive: true })),
    ...charges.map((c) => ({ start: Date.parse(c.summary.start_date), end: Date.parse(c.summary.end_date ?? c.summary.start_date), s: c.summary, drive: false })),
  ].sort((a, b) => a.start - b.start)
  const out: IdlePeriod[] = []
  const r = mulberry32(777)
  for (let i = 0; i + 1 < acts.length; i++) {
    const a = acts[i]
    const b = acts[i + 1]
    const hours = (b.start - a.end) / H
    if (hours < 1) continue
    const place = a.drive ? (a.s as DriveSummary).end : (a.s as ChargeSummary).place
    const sentryish = place.geofence_name !== 'Home' && r() < 0.35
    const asleep = sentryish ? 40 + r() * 35 : 86 + r() * 13
    const w = (asleep / 100) * ASLEEP_W + (1 - asleep / 100) * AWAKE_W
    const kwh = (hours * w) / 1000
    const startSoc = a.s.end_battery_level
    const startRange = a.s.end_range_km
    const socLost = kwh / 0.75
    const rangeLost = kwh / eff
    out.push({
      start: new Date(a.end).toISOString(),
      end: new Date(b.start).toISOString(),
      hours: r2(hours),
      start_soc: startSoc,
      end_soc: startSoc != null ? r1(Math.max(0, startSoc - socLost)) : null,
      soc_lost: r2(socLost),
      start_range_km: startRange,
      end_range_km: startRange != null ? r1(startRange - rangeLost) : null,
      range_lost_km: r2(rangeLost),
      energy_kwh: r2(kwh),
      asleep_pct: r1(asleep),
      per_day_km: r2((rangeLost / hours) * 24),
      per_day_pct: r2((socLost / hours) * 24),
      per_day_kwh: r2((kwh / hours) * 24),
    })
  }
  return out
}

function vampire(url: URL): VampireDrain {
  const w = window(url)
  const ps = idlePeriods().filter((p) => within(p.start, w))
  const sum = (f: (p: IdlePeriod) => number | null) => ps.reduce((a, p) => a + (f(p) ?? 0), 0)
  const hours = sum((p) => p.hours)
  const km = sum((p) => p.range_lost_km)
  const soc = sum((p) => p.soc_lost)
  const kwh = sum((p) => p.energy_kwh)
  const asleepH = sum((p) => (p.asleep_pct ?? 0) * p.hours) / 100
  return {
    car_id: car.id,
    min_hours: 1,
    totals: {
      periods: ps.length,
      hours: r1(hours),
      range_lost_km: r1(km),
      soc_lost: r1(soc),
      energy_kwh: r2(kwh),
      per_day_km: hours > 0 ? r2((km / hours) * 24) : null,
      per_day_pct: hours > 0 ? r2((soc / hours) * 24) : null,
      per_day_kwh: hours > 0 ? r2((kwh / hours) * 24) : null,
      asleep_pct: hours > 0 ? r1((asleepH / hours) * 100) : null,
    },
    rates: ps.length ? { asleep_w: ASLEEP_W + 1.4, awake_w: AWAKE_W - 6 } : { asleep_w: null, awake_w: null },
    periods: [...ps].reverse().slice(0, 200),
  }
}

// ---------------------------------------------------------------- energy + savings
function chargesIn(w: { from: number; to: number }) {
  return charges.map((c) => c.summary).filter((c) => within(c.start_date, w))
}
function drivesIn(w: { from: number; to: number }) {
  return drives.map((d) => d.summary).filter((d) => within(d.start_date, w))
}

function energy(url: URL): EnergyBreakdown {
  const w = window(url)
  const cs = chargesIn(w)
  const charged = cs.reduce((a, c) => a + (c.energy_used_kwh ?? c.energy_added_kwh ?? 0), 0)
  const added = cs.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
  const driving = drivesIn(w).reduce((a, d) => a + Math.max(0, d.energy_kwh ?? 0), 0)
  const ps = idlePeriods().filter((p) => within(p.start, w))
  const idle = ps.reduce((a, p) => a + Math.max(0, p.energy_kwh ?? 0), 0)
  const awakeRaw = ps.reduce((a, p) => a + (p.hours * (1 - (p.asleep_pct ?? 100) / 100) * AWAKE_W) / 1000, 0)
  const asleepRaw = ps.reduce((a, p) => a + (p.hours * ((p.asleep_pct ?? 100) / 100) * ASLEEP_W) / 1000, 0)
  const scale = awakeRaw + asleepRaw > 0 ? idle / (awakeRaw + asleepRaw) : 0
  return {
    car_id: car.id,
    from: w.fromIso,
    to: w.toIso,
    charged_kwh: r2(charged),
    added_kwh: r2(added),
    charging_loss_kwh: r2(Math.max(0, charged - added)),
    driving_kwh: r2(driving),
    idle_kwh: r2(idle),
    idle_awake_kwh: r2(awakeRaw * scale),
    idle_asleep_kwh: r2(asleepRaw * scale),
    other_kwh: r2(added - driving - idle),
  }
}

function savingsFor(w: { from: number; to: number; fromIso: string | null; toIso: string | null }): Savings {
  const s = insightSettings
  const vehicle = resolveVehicle(s, car.model)
  const eia = s.fuel_price_source === 'eia' && s.eia_enabled
  const units = appSettings.teslamate.unit_of_length
  const r = computeFuelSavings(
    drivesIn(w).map((d) => ({ day: d.start_date, km: d.distance_km ?? 0 })),
    chargesIn(w).map((c) => ({ kwh: c.energy_used_kwh ?? c.energy_added_kwh ?? 0, cost: c.cost })),
    { l100: vehicle.l_per_100km, gridCo2: s.grid_co2_g_per_kwh, co2PerL: co2KgPerL(units), price: (day) => mockPriceFor(s, vehicle.grade, day), eia },
  )
  const cur = appSettings.app.currency.toUpperCase()
  const { avg_price_per_l, eia_km, fallback_km, ...rest } = r
  return {
    car_id: car.id,
    from: w.fromIso,
    to: w.toIso,
    ...rest,
    petrol_co2_kg_per_l: Math.round(co2KgPerL(units) * 1000) / 1000,
    fuel: {
      vehicle,
      price_source: s.fuel_price_source,
      grade: vehicle.grade,
      area: eia ? s.eia_area : null,
      avg_price_per_l,
      eia_km,
      fallback_km,
      fx: eia && cur !== 'USD' && s.ecb_enabled && eia_km > 0 ? { source: 'ecb', currency: cur, date: new Date(Date.now() - 86_400_000).toISOString().slice(0, 10) } : null,
    },
    settings: { ...s },
  }
}

// ---------------------------------------------------------------- trips
function placeKm(a: Place, b: Place): number {
  if (a.latitude == null || a.longitude == null || b.latitude == null || b.longitude == null) return 0
  return haversineKm(a.latitude, a.longitude, b.latitude, b.longitude)
}

export function allTrips(): TripSummary[] {
  const ds = drives.map((d) => d.summary)
  const cs = charges.map((c) => c.summary)
  const groups = groupTrips(
    ds.map((d) => ({ id: d.id, start_date: d.start_date, end_date: d.end_date, distance_km: d.distance_km })),
    cs.map((c) => ({ id: c.id, start_date: c.start_date, end_date: c.end_date, kind: c.kind })),
    insightSettings,
  )
  return groups.map((g) => {
    const gd = g.driveIds.map((id) => ds[id - 1])
    const gc = g.chargeIds.map((id) => cs[id - 1])
    const first = gd[0]
    const last = gd[gd.length - 1]
    const startMs = Date.parse(first.start_date)
    const endMs = Date.parse(last.end_date ?? last.start_date)
    const energyKwh = gd.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
    const farthest = gd.reduce((best, d) => (placeKm(first.start, d.end) > placeKm(first.start, best) ? d.end : best), first.end)
    const costed = gc.filter((c) => c.cost != null)
    return {
      id: first.id,
      car_id: car.id,
      start_date: first.start_date,
      end_date: last.end_date ?? last.start_date,
      duration_min: Math.round((endMs - startMs) / 60_000),
      driving_min: gd.reduce((a, d) => a + (d.duration_min ?? 0), 0),
      charging_min: gc.reduce((a, c) => a + (c.duration_min ?? 0), 0),
      start: first.start,
      end: last.end,
      farthest,
      distance_km: r2(g.distanceKm),
      energy_kwh: r2(energyKwh),
      efficiency_wh_km: g.distanceKm > 0.1 ? r1((energyKwh * 1000) / g.distanceKm) : null,
      charged_kwh: r2(gc.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
      cost: costed.length ? r2(costed.reduce((a, c) => a + (c.cost ?? 0), 0)) : null,
      drives: gd.length,
      charging_stops: gc.length,
      dc_stops: g.dcStops,
      start_battery_level: first.start_battery_level,
      end_battery_level: last.end_battery_level,
      drive_ids: g.driveIds,
      charge_ids: g.chargeIds,
    }
  })
}

async function tripDetail(id: number): Promise<TripDetail | null> {
  const t = allTrips().find((x) => x.id === id)
  if (!t) return null
  const legs: TripLeg[] = [
    ...t.drive_ids.map((d): TripLeg => ({ kind: 'drive', drive: drives[d - 1].summary })),
    ...t.charge_ids.map((c): TripLeg => ({ kind: 'charge', charge: charges[c - 1].summary })),
  ].sort((a, b) => Date.parse(a.kind === 'drive' ? a.drive.start_date : a.charge.start_date) - Date.parse(b.kind === 'drive' ? b.drive.start_date : b.charge.start_date))
  const all: PathPoint[] = (await Promise.all(t.drive_ids.map((d) => drivePath(d)))).flat()
  const stride = Math.max(1, Math.ceil(all.length / 3000))
  const path = all.filter((_, i) => i % stride === 0 || i === all.length - 1)
  return { ...t, legs, path }
}

// ---------------------------------------------------------------- recap
function recap(url: URL): Recap | Response {
  const y = url.searchParams.get('year')
  const m = url.searchParams.get('month')
  if ((y == null) === (m == null)) return err(400, 'bad_request', 'pass exactly one of year=YYYY or month=YYYY-MM')
  let range: { from: string; to: string } | null
  let period: 'year' | 'month'
  if (y != null) {
    if (!/^\d{4}$/.test(y)) return err(400, 'bad_request', 'year must be YYYY')
    range = yearRange(Number(y))
    period = 'year'
  } else {
    range = monthRange(m!)
    if (!range) return err(400, 'bad_request', 'month must be YYYY-MM')
    period = 'month'
  }
  const w = { from: Date.parse(range.from), to: Date.parse(range.to), fromIso: range.from, toIso: range.to }
  const ds = drivesIn(w)
  const cs = chargesIn(w)
  const distance = ds.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const energyKwh = ds.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  const costed = cs.filter((c) => c.cost != null)
  const cost = costed.length ? costed.reduce((a, c) => a + (c.cost ?? 0), 0) : null
  const visits = new Map<string, { name: string; geofence_id: number | null; visits: number }>()
  for (const d of ds) {
    const name = d.end.geofence_name ?? d.end.address ?? 'Unknown'
    const v = visits.get(name) ?? { name, geofence_id: d.end.geofence_id, visits: 0 }
    v.visits++
    visits.set(name, v)
  }
  const trips = allTrips().filter((t) => within(t.start_date, w))
  const longestTrip = trips.reduce<TripSummary | null>((b, t) => (!b || t.distance_km > b.distance_km ? t : b), null)
  const longestDrive = ds.reduce<DriveSummary | null>((b, d) => (!b || (d.distance_km ?? 0) > (b.distance_km ?? 0) ? d : b), null)
  const mostEff = ds
    .filter((d) => (d.distance_km ?? 0) >= 10 && d.efficiency_wh_km != null)
    .reduce<DriveSummary | null>((b, d) => (!b || d.efficiency_wh_km! < b.efficiency_wh_km! ? d : b), null)
  const buckets: Recap['buckets'] = []
  const start = new Date(range.from)
  const n = period === 'year' ? 12 : Math.round((w.to - w.from) / 86_400_000)
  for (let i = 0; i < n; i++) {
    const b0 = period === 'year' ? Date.UTC(start.getUTCFullYear(), i, 1) : w.from + i * 86_400_000
    const b1 = period === 'year' ? Date.UTC(start.getUTCFullYear(), i + 1, 1) : b0 + 86_400_000
    const bw = { from: b0, to: b1 }
    const bd = drivesIn(bw)
    const bc = chargesIn(bw).filter((c) => c.cost != null)
    buckets.push({
      start: new Date(b0).toISOString(),
      distance_km: r2(bd.reduce((a, d) => a + (d.distance_km ?? 0), 0)),
      energy_kwh: r2(bd.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)),
      cost: bc.length ? r2(bc.reduce((a, c) => a + (c.cost ?? 0), 0)) : null,
    })
  }
  const idle = idlePeriods()
    .filter((p) => within(p.start, w))
    .reduce((a, p) => a + Math.max(0, p.energy_kwh ?? 0), 0)
  return {
    car_id: car.id,
    period,
    label: y ?? m!,
    from: range.from,
    to: range.to,
    distance_km: r2(distance),
    drives: ds.length,
    driving_min: ds.reduce((a, d) => a + (d.duration_min ?? 0), 0),
    days_driven: new Set(ds.map((d) => d.start_date.slice(0, 10))).size,
    energy_kwh: r2(energyKwh),
    efficiency_wh_km: distance > 0.1 ? r1((energyKwh * 1000) / distance) : null,
    charged_kwh: r2(cs.reduce((a, c) => a + (c.energy_used_kwh ?? c.energy_added_kwh ?? 0), 0)),
    added_kwh: r2(cs.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
    charging_sessions: cs.length,
    ac_kwh: r2(cs.filter((c) => c.kind === 'ac').reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
    dc_kwh: r2(cs.filter((c) => c.kind === 'dc').reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)),
    cost: cost != null ? r2(cost) : null,
    cost_per_100km: cost != null && distance > 0 ? r2((cost / distance) * 100) : null,
    idle_kwh: r2(idle),
    savings: savingsFor(w),
    top_places: [...visits.values()].sort((a, b) => b.visits - a.visits).slice(0, 5),
    longest_trip: longestTrip,
    longest_drive: longestDrive,
    most_efficient_drive: mostEff,
    buckets,
  }
}

// ---------------------------------------------------------------- handlers
/** Handlers under `base` (the browser uses the same-origin path; Node tests pass an absolute origin). */
export const makeInsightHandlers = (API = API_PATH) => [
  http.get(`${API}/insights/settings`, async () => {
    await latency()
    return HttpResponse.json(insightSettings)
  }),
  http.put(`${API}/insights/settings`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await body<Partial<InsightSettings>>(request)) ?? {}
    for (const [k, v] of Object.entries(b)) {
      if (k in INSIGHT_BOUNDS) {
        const e = validateInsightSetting(k as NumericInsightKey, Number(v))
        if (e) return err(400, 'bad_request', `${k}: ${e}`)
      } else if (k in INSIGHT_CHOICES) {
        if (!INSIGHT_CHOICES[k as keyof typeof INSIGHT_CHOICES].includes(v)) return err(400, 'bad_request', `${k}: invalid value`)
      } else return err(400, 'bad_request', `unknown field ${k}`)
    }
    const next = { ...insightSettings, ...b }
    if (next.vehicle_mode === 'class' && !next.vehicle_class) return err(400, 'bad_request', 'pick a vehicle_class for vehicle_mode "class"')
    Object.assign(insightSettings, b)
    await latency()
    return HttpResponse.json(insightSettings)
  }),
  http.get(`${API}/insights/fuel`, async ({ request }) => {
    applyFuelSwitches(insightSettings)
    await latency()
    return HttpResponse.json(fuelStatus(insightSettings, new URL(request.url).searchParams.has('car_id')))
  }),
  http.put(`${API}/insights/fuel`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await body<FuelInput>(request)) ?? {}
    if (b.eia_api_key != null && b.clear_eia_key) return err(400, 'bad_request', 'send either eia_api_key or clear_eia_key, not both')
    const envOnly = b.eia_api_key != null || b.clear_eia_key ? mockEnvOnly('APERTURE_EIA_API_KEY') : null
    if (envOnly) return err(...envOnly)
    if (b.eia_api_key != null) {
      const k = b.eia_api_key.trim()
      if (!/^[A-Za-z0-9_-]{8,128}$/.test(k)) return err(400, 'bad_request', 'the API key has an unexpected length or characters')
      fuelMock.key = { ...fuelMock.key, configured: true, source: 'settings', last4: null }
      fuelMock.eiaLastSync = new Date().toISOString()
    }
    if (b.clear_eia_key) fuelMock.key = { ...fuelMock.key, configured: false, source: null, last4: null }
    await latency()
    return HttpResponse.json(fuelStatus(insightSettings, false))
  }),
  http.post(`${API}/insights/fuel/sync`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    if (insightSettings.eia_enabled && fuelMock.key.configured) fuelMock.eiaLastSync = new Date().toISOString()
    if (insightSettings.ecb_enabled) fuelMock.ecbLastSync = new Date().toISOString()
    await latency()
    return HttpResponse.json(fuelStatus(insightSettings, false), { status: 202 })
  }),
  http.get(`${API}/cars/:id/insights/battery`, async ({ params }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    return HttpResponse.json(batteryHealth())
  }),
  http.get(`${API}/cars/:id/insights/vampire`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    return HttpResponse.json(vampire(new URL(request.url)))
  }),
  http.get(`${API}/cars/:id/insights/energy`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    return HttpResponse.json(energy(new URL(request.url)))
  }),
  http.get(`${API}/cars/:id/insights/savings`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    return HttpResponse.json(savingsFor(window(new URL(request.url))))
  }),
  http.get(`${API}/cars/:id/insights/recap`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const res = recap(new URL(request.url))
    return res instanceof Response ? res : HttpResponse.json(res)
  }),
  http.get(`${API}/cars/:id/trips`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    const w = window(new URL(request.url))
    await latency()
    return HttpResponse.json({ items: allTrips().filter((t) => within(t.start_date, w)).reverse() })
  }),
  http.get(`${API}/trips/:id`, async ({ params }) => {
    await latency()
    const t = await tripDetail(Number(params.id))
    return t ? HttpResponse.json(t) : err(404, 'not_found', 'no trip starts with this drive')
  }),

  // ---- Notifications (mock: never sends anything; the URL is never stored or echoed, only its host)
  http.get(`${API}/integrations/notifications`, async () => {
    await latency()
    return HttpResponse.json(notifyState)
  }),
  http.put(`${API}/integrations/notifications`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    const b = (await body<NotificationSettingsInput>(request)) ?? {}
    if (b.url !== undefined && b.clear_url) return err(400, 'bad_request', 'send either url or clear_url, not both')
    if (b.token !== undefined && b.clear_token) return err(400, 'bad_request', 'send either token or clear_token, not both')
    const envOnly =
      (b.url !== undefined || b.clear_url ? mockEnvOnly('APERTURE_NOTIFY_URL') : null) ??
      (b.token !== undefined || b.clear_token ? mockEnvOnly('APERTURE_NOTIFY_TOKEN') : null)
    if (envOnly) return err(...envOnly)
    if (b.provider !== undefined && b.provider !== 'ntfy' && b.provider !== 'webhook') return err(400, 'bad_request', 'provider must be ntfy or webhook')
    if (b.unplugged_below_pct != null && !(b.unplugged_below_pct >= 5 && b.unplugged_below_pct <= 95)) {
      return err(400, 'bad_request', 'unplugged_below_pct must be 5..95')
    }
    if (b.url !== undefined) {
      const u = String(b.url).trim()
      const e = validNotifyUrl(u)
      if (e) return err(400, 'bad_request', e)
      if (!isInternalNotifyUrl(u)) {
        return err(400, 'egress_blocked', 'Notifications can only go to services on the private Docker network (e.g. http://ntfy/topic); public internet addresses are blocked')
      }
      if (!notifyState.target.configured && b.enabled === undefined) notifyState.enabled = true
      notifyState.target = { ...notifyState.target, configured: true, source: 'settings', host: new URL(u).host }
    }
    if (b.clear_url) notifyState.target = { ...notifyState.target, configured: false, source: null, host: null }
    if (b.token !== undefined) {
      const t = String(b.token).trim()
      if (!/^[A-Za-z0-9._~+/=-]{4,512}$/.test(t)) return err(400, 'bad_request', 'the token contains characters that are not allowed')
      notifyState.token = { configured: true, source: 'settings', last4: null }
    }
    if (b.clear_token) notifyState.token = { configured: false, source: null, last4: null }
    if (b.enabled != null) notifyState.enabled = b.enabled
    if (b.provider !== undefined) notifyState.provider = b.provider
    if (b.unplugged_below_pct != null) notifyState.unplugged_below_pct = b.unplugged_below_pct
    if (b.events) {
      for (const [k, v] of Object.entries(b.events)) if (ALL_EVENTS.includes(k as NotifyEvent)) notifyState.events[k as NotifyEvent] = !!v
    }
    await latency()
    return HttpResponse.json(notifyState)
  }),
  http.post(`${API}/integrations/notifications/test`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await latency()
    if (!notifyState.target.configured) return err(400, 'notify_not_configured', 'no notification URL is configured')
    notifyState.last_sent = new Date().toISOString()
    notifyState.last_error = null
    return HttpResponse.json({ ok: true, status: 200 })
  }),
]
export const insightHandlers = makeInsightHandlers()

/** Exposed for tests. */
export const _internals = { allTrips, tripDetail, idlePeriods, batteryHealth, median }
