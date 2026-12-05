// Garage mocks (#55): PUT /cars/:id/profile and the combined GET /garage/* endpoints. Kept apart from
// handlers.ts so it can be tested in node (handlers.ts also registers the SSE stream).
import { delay, http, HttpResponse } from 'msw'
import type { Bucket, GarageChargeStats, GarageDriveStats, GarageSummary } from '@/api/types'
import { cars, carById, chargesOf, drivesOf, odometerOf } from './data'
import { chargeStats, driveStats, inRange, parseBucket, range, summaryParts } from './stats'

const latency = () => delay(150 + Math.random() * 250)
function err(status: number, code: string, message: string) {
  return HttpResponse.json({ error: { code, message } }, { status })
}
function csrf(request: Request) {
  return request.headers.get('X-Aperture') === '1' ? null : err(403, 'csrf', 'Missing X-Aperture header')
}
function carGuard(id: string | readonly string[] | undefined) {
  return carById(Number(id)) ? null : err(404, 'not_found', 'Car not found')
}
async function json<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T
  } catch {
    return null
  }
}

// ---------------------------------------------------------------- garage (#55): combined stats over several cars
/** The cars a `car_ids` query selects: absent = every car; bad token → 400; unknown id → 404. In Car[] order. */
export function garageCarIds(url: URL): number[] | Response {
  const raw = url.searchParams.get('car_ids')
  if (raw == null || raw === '') return cars.map((c) => c.id)
  const parts = raw.split(',')
  if (parts.length > 100 || parts.some((p) => !/^[1-9]\d*$/.test(p))) return err(400, 'bad_request', 'car_ids must be up to 100 positive ids, comma-separated')
  const ids = new Set(parts.map(Number))
  if ([...ids].some((id) => !carById(id))) return err(404, 'not_found', 'Car not found')
  return cars.map((c) => c.id).filter((id) => ids.has(id))
}

export function garageSummary(ids: number[]): GarageSummary {
  const ds = ids.flatMap((id) => drivesOf(id).map((d) => d.summary))
  const cs = ids.flatMap((id) => chargesOf(id).map((c) => c.summary))
  return {
    car_ids: ids,
    ...summaryParts(ds, cs),
    cars: ids.map((id) => ({ car_id: id, odometer_km: odometerOf(id), ...summaryParts(drivesOf(id).map((d) => d.summary), chargesOf(id).map((c) => c.summary)) })),
  }
}

export function garageDriveStats(ids: number[], r: { from: number; to: number }, bucket: Bucket): GarageDriveStats {
  const of = (id: number) => drivesOf(id).map((d) => d.summary).filter((d) => inRange(d.start_date, r))
  return {
    ...driveStats(ids.flatMap(of), bucket),
    car_ids: ids,
    by_car: ids.map((id) => {
      const t = driveStats(of(id), bucket).totals
      return { car_id: id, drives: t.drives, distance_km: t.distance_km, duration_min: t.duration_min, energy_kwh: t.energy_kwh, efficiency_wh_km: t.efficiency_wh_km ?? null }
    }),
  }
}

export function garageChargeStats(ids: number[], r: { from: number; to: number }, bucket: Bucket): GarageChargeStats {
  const of = (id: number) => chargesOf(id).map((c) => c.summary).filter((c) => inRange(c.start_date, r))
  return {
    ...chargeStats(ids.flatMap(of), bucket),
    car_ids: ids,
    by_car: ids.map((id) => {
      const t = chargeStats(of(id), bucket).totals
      return { car_id: id, sessions: t.sessions, energy_added_kwh: t.energy_added_kwh, cost: t.cost, avg_cost_per_kwh: t.avg_cost_per_kwh }
    }),
  }
}

// eslint-disable-next-line no-control-regex
const CONTROL = /[\u0000-\u0009\u000b-\u001f\u007f]/
// eslint-disable-next-line no-control-regex
const CONTROL_NO_NEWLINE = /[\u0000-\u001f\u007f]/

/** Trim; empty → null; the contract's length and control-character rules. Returns an error message or the clean value. */
export function cleanProfileField(v: unknown, field: 'nickname' | 'note'): { value: string | null } | { error: string } {
  if (v === null || v === undefined) return { value: null }
  if (typeof v !== 'string') return { error: `${field} must be a string or null` }
  const s = v.trim()
  const max = field === 'nickname' ? 40 : 500
  if (s.length > max) return { error: `${field} must be at most ${max} characters` }
  if ((field === 'nickname' ? CONTROL_NO_NEWLINE : CONTROL).test(s)) return { error: `${field} must not contain control characters` }
  return { value: s === '' ? null : s }
}

export function makeGarageHandlers(api: string) {
  return [
    http.put(`${api}/cars/:id/profile`, async ({ params, request }) => {
      const bad = csrf(request) ?? carGuard(params.id)
      if (bad) return bad
      const b = await json<{ nickname?: unknown; note?: unknown }>(request)
      if (!b || typeof b !== 'object') return err(400, 'bad_request', 'invalid JSON body')
      const nick = cleanProfileField(b.nickname, 'nickname')
      if ('error' in nick) return err(400, 'validation', nick.error)
      const note = cleanProfileField(b.note, 'note')
      if ('error' in note) return err(400, 'validation', note.error)
      const c = carById(Number(params.id))!
      c.nickname = nick.value
      c.note = note.value
      c.label = c.nickname ?? c.name ?? `Car ${c.id}`
      await latency()
      return HttpResponse.json(c)
    }),
    http.get(`${api}/garage/summary`, async ({ request }) => {
      await latency()
      const ids = garageCarIds(new URL(request.url))
      return Array.isArray(ids) ? HttpResponse.json(garageSummary(ids)) : ids
    }),
    http.get(`${api}/garage/drives/stats`, async ({ request }) => {
      await latency()
      const url = new URL(request.url)
      const ids = garageCarIds(url)
      return Array.isArray(ids) ? HttpResponse.json(garageDriveStats(ids, range(url), parseBucket(url.searchParams.get('bucket')))) : ids
    }),
    http.get(`${api}/garage/charges/stats`, async ({ request }) => {
      await latency()
      const url = new URL(request.url)
      const ids = garageCarIds(url)
      return Array.isArray(ids) ? HttpResponse.json(garageChargeStats(ids, range(url), parseBucket(url.searchParams.get('bucket')))) : ids
    }),
  ]
}
