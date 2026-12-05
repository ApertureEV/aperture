// Pure statistics over the mock drives and charges, shared by the per-car and the garage handlers.
import type { Bucket, CarSummary, ChargeStats, ChargeSummary, DriveStats, DriveSummary } from '@/api/types'
import { bucketStart } from './networks'

const round = (v: number, d = 2) => Math.round(v * 10 ** d) / 10 ** d

export function range(url: URL): { from: number; to: number } {
  const f = url.searchParams.get('from')
  const t = url.searchParams.get('to')
  return { from: f ? Date.parse(f) : -Infinity, to: t ? Date.parse(t) : Infinity }
}
export const inRange = (iso: string, r: { from: number; to: number }) => {
  const t = Date.parse(iso)
  return t >= r.from && t < r.to
}

export { bucketStart }
export const parseBucket = (v: string | null): Bucket => (v === 'day' || v === 'week' || v === 'year' ? v : 'month')
export const sumOrNull = (xs: (number | null)[]) => {
  const known = xs.filter((x): x is number => x != null)
  return known.length ? round(known.reduce((a, b) => a + b, 0)) : null
}


// ---------------------------------------------------------------- stats
export function driveStats(list: DriveSummary[], bucket: Bucket): DriveStats {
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

export function chargeStats(list: ChargeSummary[], bucket: Bucket): ChargeStats {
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

/** Lifetime and last-30-days totals of a set of drives and charges (one car, or several for the garage). */
export function summaryParts(ds: DriveSummary[], cs: ChargeSummary[]): Pick<CarSummary, 'lifetime' | 'last_30d'> {
  const since = Date.now() - 30 * 86_400_000
  const d30 = ds.filter((d) => Date.parse(d.start_date) >= since)
  const c30 = cs.filter((c) => Date.parse(c.start_date) >= since)
  const dist = ds.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const used = ds.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  const dist30 = d30.reduce((a, d) => a + (d.distance_km ?? 0), 0)
  const used30 = d30.reduce((a, d) => a + (d.energy_kwh ?? 0), 0)
  return {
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
  }
}
