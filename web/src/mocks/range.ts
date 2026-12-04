// MSW mocks for "Can I make it?" and parking history (dev / Pages demo only).
// Computed from the fake drive history with the TypeScript mirror of the backend model.
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type { ParkingSettings, ParkingStay, PlaceHit, RangePrediction } from '@/api/types'
import {
  DEFAULT_CAPACITY_KWH, DEFAULT_DETOUR, LONG_TRIP_KM, chargersNear, defaultSpeedKmh, energyBand, haversineKm, learnModel, legEnergy, massKg, matchRoute,
  baseWhKm, climateKw, socBand, verdict, type DcSession, type Endpoints, type LatLon,
} from '@/lib/range'
import { deriveStays, isHidden, parkingHeatmap, parkingSpots, stayHoursIn } from '@/lib/parking'
import { car, carById, charges, drives, geofences, homePlace, liveStateAt } from './data'

const latency = () => delay(120 + Math.random() * 200)
const r1 = (v: number) => Math.round(v * 10) / 10
const r2 = (v: number) => Math.round(v * 100) / 100

function err(status: number, code: string, message: string) {
  return HttpResponse.json({ error: { code, message } }, { status })
}
function carGuard(id: string | readonly string[] | undefined) {
  return carById(Number(id)) ? null : err(404, 'not_found', 'Car not found')
}

export const parkingSettings: ParkingSettings = { hidden_geofence_ids: [], min_stay_minutes: 5 }

// ---------------------------------------------------------------- places
interface AddressRec {
  id: number
  label: string
  latitude: number
  longitude: number
  visits: number
}
/** Past destinations outside geofences, numbered in order of first visit (stand-in for TeslaMate `addresses`). */
function addresses(): AddressRec[] {
  const byLabel = new Map<string, AddressRec>()
  for (const d of drives) {
    const e = d.summary.end
    if (e.geofence_id != null || !e.address || e.latitude == null || e.longitude == null) continue
    const a = byLabel.get(e.address) ?? { id: byLabel.size + 1, label: e.address, latitude: e.latitude, longitude: e.longitude, visits: 0 }
    a.visits++
    byLabel.set(e.address, a)
  }
  return [...byLabel.values()]
}

export function searchPlaces(q: string): PlaceHit[] {
  const t = q.trim().toLowerCase()
  const visits = (g: number) => drives.filter((d) => d.summary.end.geofence_id === g).length
  const g: PlaceHit[] = geofences
    .filter((f) => !t || f.name.toLowerCase().includes(t))
    .map((f) => ({ kind: 'geofence' as const, id: f.id, label: f.name, latitude: f.latitude, longitude: f.longitude, visits: visits(f.id) }))
    .sort((a, b) => b.visits - a.visits || a.label.localeCompare(b.label))
  const a: PlaceHit[] = addresses()
    .filter((x) => !t || x.label.toLowerCase().includes(t))
    .map((x) => ({ kind: 'address' as const, ...x }))
    .sort((x, y) => y.visits - x.visits || x.id - y.id)
  let out = [...g.slice(0, 10), ...a.slice(0, 10)]
  if (!t) out = out.filter((x) => x.visits > 0).sort((x, y) => y.visits - x.visits || x.label.localeCompare(y.label))
  return out.slice(0, 10)
}

// ---------------------------------------------------------------- range
function num(u: URLSearchParams, k: string): number | undefined {
  const v = u.get(k)
  if (v == null || v === '') return undefined
  const n = Number(v)
  return Number.isFinite(n) ? n : NaN
}

export function predict(u: URLSearchParams, now = Date.now()): RangePrediction | Response {
  const lat = num(u, 'lat')
  const lon = num(u, 'lon')
  const gid = num(u, 'geofence_id')
  const aid = num(u, 'address_id')
  const did = num(u, 'drive_id')
  const given = [lat != null || lon != null, gid != null, aid != null, did != null].filter(Boolean).length
  if (given !== 1) return err(400, 'bad_request', 'give exactly one destination: lat+lon, geofence_id, address_id or drive_id')
  const startIn = num(u, 'start_soc')
  const tempIn = num(u, 'temp_c')
  const reserve = num(u, 'reserve_pct') ?? 10
  const detour = num(u, 'detour') ?? DEFAULT_DETOUR
  const roundTrip = u.get('round_trip') === 'true'
  const climate = u.get('climate') !== 'false'
  if (startIn != null && !(startIn >= 1 && startIn <= 100)) return err(400, 'bad_request', 'start_soc must be 1..100')
  if (tempIn != null && !(tempIn >= -40 && tempIn <= 55)) return err(400, 'bad_request', 'temp_c must be -40..55')
  if (!(reserve >= 0 && reserve <= 50)) return err(400, 'bad_request', 'reserve_pct must be 0..50')

  let dest: { latitude: number; longitude: number; label: string | null } | null = null
  if (lat != null || lon != null) {
    if (lat == null || lon == null || !Number.isFinite(lat) || !Number.isFinite(lon)) return err(400, 'bad_request', 'lat and lon go together')
    dest = { latitude: lat, longitude: lon, label: u.get('label') || null }
  } else if (gid != null) {
    const g = geofences.find((f) => f.id === gid)
    if (g) dest = { latitude: g.latitude, longitude: g.longitude, label: g.name }
  } else if (aid != null) {
    const a = addresses().find((x) => x.id === aid)
    if (a) dest = { latitude: a.latitude, longitude: a.longitude, label: a.label }
  } else {
    const d = drives.find((x) => x.summary.id === did)?.summary
    if (d?.end.latitude != null && d.end.longitude != null) dest = { latitude: d.end.latitude, longitude: d.end.longitude, label: d.end.geofence_name ?? d.end.address }
  }
  if (!dest) return err(404, 'not_found', 'destination not found')

  const live = liveStateAt(now)
  const oLat = num(u, 'origin_lat')
  const oLon = num(u, 'origin_lon')
  const origin =
    oLat != null && oLon != null
      ? { latitude: oLat, longitude: oLon, label: null, source: 'input' as const }
      : { latitude: live.latitude ?? homePlace().lat, longitude: live.longitude ?? homePlace().lon, label: live.geofence, source: 'live' as const }
  const startSoc = startIn ?? live.battery_level ?? 80
  const done = drives.map((d) => d.summary).filter((d) => d.end_date && Date.parse(d.start_date) <= now)
  const temp = tempIn ?? live.outside_temp ?? null
  const mass = massKg(car.model)
  const model = learnModel(
    done.filter((d) => d.distance_km != null && d.energy_kwh != null && d.duration_min != null).map((d) => ({ km: d.distance_km!, kwh: d.energy_kwh!, minutes: d.duration_min!, temp: d.outside_temp_avg, ascent: d.ascent, descent: d.descent })),
    mass,
    car.efficiency ? car.efficiency * 1100 : null,
  )
  const capacity = car.battery_capacity_kwh ?? DEFAULT_CAPACITY_KWH
  const o: LatLon = { lat: origin.latitude, lon: origin.longitude }
  const d: LatLon = { lat: dest.latitude, lon: dest.longitude }
  const straight = haversineKm(o.lat, o.lon, d.lat, d.lon)
  const eps: Endpoints[] = done
    .filter((x) => x.start.latitude != null && x.end.latitude != null && x.distance_km != null)
    .map((x) => ({ driveId: x.id, startMs: Date.parse(x.start_date), start: { lat: x.start.latitude!, lon: x.start.longitude! }, end: { lat: x.end.latitude!, lon: x.end.longitude! }, km: x.distance_km!, minutes: x.duration_min, ascent: x.ascent, descent: x.descent }))
  const m = matchRoute(o, d, eps)
  const notes: string[] = []
  const km = m ? m.distanceKm : straight * detour
  if (m) notes.push(`Distance from ${m.matched} past drive${m.matched === 1 ? '' : 's'} between these places.`)
  else notes.push(`No past drive between these places: distance estimated as straight line × ${detour.toFixed(2)}.`)
  const speed = m?.speed ?? defaultSpeedKmh(km)
  const leg = { km, speed, temp, ascent: m?.ascent ?? 0, descent: m?.descent ?? 0 }
  const out = legEnergy(model, leg, climate)
  const back = roundTrip ? legEnergy(model, { ...leg, ascent: leg.descent, descent: leg.ascent }, climate) : null
  const total = out.total + (back?.total ?? 0)
  const arrival = socBand(startSoc, energyBand(model, out.total), capacity)
  const totalBand = energyBand(model, total)
  const ret = roundTrip ? socBand(startSoc, totalBand, capacity) : null
  const v = verdict(ret ?? arrival, totalBand[2], capacity, reserve)
  const ckw = climate ? climateKw(temp) : 0
  if (ckw > 0) notes.push(`Climate at ${Math.round(temp ?? 0)} °C adds about ${ckw.toFixed(1)} kW while driving.`)
  notes.push(model.source === 'history' ? `Consumption learned from ${model.samples} of your drives.` : 'Too few drives yet: using the car\'s rated efficiency.')
  let chargers: RangePrediction['chargers'] = []
  if (km * (roundTrip ? 2 : 1) >= LONG_TRIP_KM || v.verdict !== 'yes') {
    const sessions: DcSession[] = charges
      .map((c) => c.summary)
      .filter((c) => c.kind === 'dc' && c.place.latitude != null && c.place.longitude != null && Date.parse(c.start_date) <= now)
      .map((c) => ({ name: c.place.geofence_name ?? c.place.address ?? 'DC charger', geofenceId: c.place.geofence_id, at: { lat: c.place.latitude!, lon: c.place.longitude! }, startIso: c.start_date, powerKw: c.power_max_kw }))
    chargers = chargersNear(o, d, sessions, 5)
    if (chargers.length) notes.push(`You have used ${chargers.length} DC charger${chargers.length === 1 ? '' : 's'} along this way before.`)
  }
  const b = baseWhKm(model, speed, temp)
  return {
    car_id: car.id,
    origin,
    destination: dest,
    route: {
      source: m ? 'past_drive' : 'estimate',
      distance_km: r1(km),
      straight_km: r1(straight),
      detour_factor: m ? null : detour,
      drive_id: m?.driveId ?? null,
      matched_drives: m?.matched ?? 0,
      reversed: m?.reversed ?? false,
      ascent_m: m?.ascent != null ? Math.round(m.ascent) : null,
      descent_m: m?.descent != null ? Math.round(m.descent) : null,
      elevation_source: m?.ascent != null ? 'past_drive' : null,
      speed_kmh: r1(speed),
      duration_min: Math.round((km / speed) * 60),
    },
    round_trip: roundTrip,
    start_soc: r1(startSoc),
    start_soc_source: startIn != null ? 'input' : 'live',
    outside_temp_c: temp != null ? r1(temp) : null,
    temp_source: tempIn != null ? 'input' : temp != null ? 'live' : null,
    reserve_pct: reserve,
    model: {
      base_wh_km: r1(b.wh),
      speed_band_kmh: b.speedBand,
      temp_band_c: b.tempBand,
      base_source: model.source,
      climate_kw: r2(ckw),
      climate_kwh: r2(out.climate + (back?.climate ?? 0)),
      elevation_kwh: r2(out.elevation + (back?.elevation ?? 0)),
      regen_fraction: model.regen,
      regen_source: model.regenLearned ? 'learned' : 'default',
      mass_kg: mass,
      capacity_kwh: r1(capacity),
      capacity_source: car.battery_capacity_kwh ? 'estimate' : 'default',
      spread: model.spread,
      samples: model.samples,
    },
    energy_kwh: { p10: r2(totalBand[0]), p50: r2(totalBand[1]), p90: r2(totalBand[2]) },
    arrival,
    return: ret,
    verdict: v.verdict,
    headline: v.headline,
    min_departure_soc: v.min,
    chargers,
    notes,
  }
}

// ---------------------------------------------------------------- parking
function window(u: URLSearchParams): [number, number] {
  const f = u.get('from')
  const t = u.get('to')
  return [f ? Date.parse(f) : -Infinity, t ? Date.parse(t) : Infinity]
}
function allStays(now: number): ParkingStay[] {
  const past = drives.map((d) => d.summary).filter((d) => Date.parse(d.start_date) <= now)
  const cs = charges.map((c) => c.summary).filter((c) => Date.parse(c.start_date) <= now)
  return deriveStays(past, cs, now, parkingSettings.min_stay_minutes).map((s) => {
    // Fake but plausible sleep share: long unplugged stays mostly asleep, a few kept awake (Sentry).
    const awake = s.hours < 1 ? 100 : s.drive_id % 7 === 0 ? 70 : s.hours > 6 ? 8 : 35
    return { ...s, awake_pct: awake, sentry_likely: s.hours >= 2 && !s.charged && awake >= 50 }
  })
}
const overlaps = (s: ParkingStay, [from, to]: [number, number], now: number) => Date.parse(s.start) < to && (s.end ? Date.parse(s.end) : now) > from

function visible(u: URLSearchParams, now: number): { stays: [ParkingStay, number][]; hidden: number } {
  const w = window(u)
  const fences = geofences.filter((g) => parkingSettings.hidden_geofence_ids.includes(g.id))
  let hidden = 0
  const stays: [ParkingStay, number][] = []
  for (const s of allStays(now)) {
    if (!overlaps(s, w, now)) continue
    if (isHidden(s, fences)) {
      hidden++
      continue
    }
    stays.push([s, stayHoursIn(s, w[0], w[1], now)])
  }
  return { stays, hidden }
}

export const makeRangeHandlers = (API = API_BASE) => [
  http.get(`${API}/cars/:id/places/search`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    const q = new URL(request.url).searchParams.get('q') ?? ''
    if (q.length > 100) return err(400, 'bad_request', 'q must be ≤ 100 characters')
    await latency()
    return HttpResponse.json(searchPlaces(q))
  }),
  http.get(`${API}/cars/:id/range`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const r = predict(new URL(request.url).searchParams)
    return r instanceof Response ? r : HttpResponse.json(r)
  }),
  http.get(`${API}/cars/:id/parking/stays`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const u = new URL(request.url).searchParams
    const now = Date.now()
    const w = window(u)
    const limit = Math.min(500, Math.max(1, Number(u.get('limit') ?? 100) || 100))
    return HttpResponse.json({ items: allStays(now).reverse().filter((s) => overlaps(s, w, now)).slice(0, limit) })
  }),
  http.get(`${API}/cars/:id/parking/heatmap`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const u = new URL(request.url).searchParams
    const res = Number(u.get('resolution') ?? 9)
    if (!(res >= 6 && res <= 11)) return err(400, 'bad_request', 'resolution must be 6..11')
    const v = visible(u, Date.now())
    return HttpResponse.json(parkingHeatmap(v.stays, res, v.hidden))
  }),
  http.get(`${API}/cars/:id/parking/spots`, async ({ params, request }) => {
    const g = carGuard(params.id)
    if (g) return g
    await latency()
    const u = new URL(request.url).searchParams
    const limit = Math.min(50, Math.max(1, Number(u.get('limit') ?? 10) || 10))
    return HttpResponse.json({ items: parkingSpots(visible(u, Date.now()).stays, limit) })
  }),
  http.get(`${API}/parking/settings`, async () => {
    await latency()
    return HttpResponse.json(parkingSettings)
  }),
  http.put(`${API}/parking/settings`, async ({ request }) => {
    if (request.headers.get('X-Aperture') !== '1') return err(403, 'csrf', 'Missing X-Aperture header')
    let b: Partial<ParkingSettings>
    try {
      b = (await request.json()) as Partial<ParkingSettings>
    } catch {
      return err(400, 'bad_request', 'invalid JSON')
    }
    for (const k of Object.keys(b)) if (k !== 'hidden_geofence_ids' && k !== 'min_stay_minutes') return err(422, 'bad_request', `unknown field ${k}`)
    if (b.hidden_geofence_ids && (b.hidden_geofence_ids.length > 50 || b.hidden_geofence_ids.some((i) => !(i > 0)))) return err(400, 'bad_request', 'hidden_geofence_ids must be ≤ 50 positive ids')
    if (b.min_stay_minutes != null && !(b.min_stay_minutes >= 0 && b.min_stay_minutes <= 240)) return err(400, 'bad_request', 'min_stay_minutes must be 0..240')
    if (b.hidden_geofence_ids) parkingSettings.hidden_geofence_ids = [...new Set(b.hidden_geofence_ids)].sort((x, y) => x - y)
    if (b.min_stay_minutes != null) parkingSettings.min_stay_minutes = b.min_stay_minutes
    await latency()
    return HttpResponse.json(parkingSettings)
  }),
]

export const rangeHandlers = makeRangeHandlers()
