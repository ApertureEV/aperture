// Charging networks (demo mock): the classification and aggregation of docs/API.md "Charging networks",
// ported from the backend's rules so the demo answers exactly like a real instance. Pure functions only;
// the MSW handlers (handlers.ts) feed them the dataset's charges and charge samples.
import type {
  Bucket, ChargePoint, ChargeSummary, ChargingNetworks, NetworkCurve, NetworkCurveSession, NetworkKey, NetworkRef, NetworkSource, NetworkStats, StationStats,
} from '@/api/types'

const round = (v: number, d = 2) => Math.round(v * 10 ** d) / 10 ** d

// ---------------------------------------------------------------- classification

interface Known {
  key: NetworkKey
  name: string
  /** lowercase substrings; empty for the kind fallbacks */
  patterns: string[]
}
/** Known networks, in matching order (API.md). */
export const KNOWN_NETWORKS: Known[] = [
  { key: 'tesla', name: 'Tesla Supercharger', patterns: ['tesla', 'supercharger'] },
  { key: 'evgo', name: 'EVgo', patterns: ['evgo'] },
  { key: 'electrify_america', name: 'Electrify America', patterns: ['electrify america'] },
  { key: 'rivian', name: 'Rivian Adventure Network', patterns: ['rivian'] },
  { key: 'chargepoint', name: 'ChargePoint', patterns: ['chargepoint'] },
  { key: 'blink', name: 'Blink', patterns: ['blink'] },
  { key: 'ionna', name: 'IONNA', patterns: ['ionna'] },
  { key: 'mercedes', name: 'Mercedes-Benz HPC', patterns: ['mercedes'] },
  { key: 'bp_pulse', name: 'bp pulse', patterns: ['bp pulse', 'bppulse'] },
  { key: 'shell_recharge', name: 'Shell Recharge', patterns: ['shell recharge'] },
  { key: 'evcs', name: 'EVCS', patterns: ['evcs'] },
  { key: 'francis', name: 'Francis Energy', patterns: ['francis energy'] },
  { key: 'walmart', name: 'Walmart', patterns: ['walmart'] },
  { key: 'pilot_flying_j', name: 'Pilot Flying J', patterns: ['flying j', 'pilot'] },
  { key: 'circle_k', name: 'Circle K', patterns: ['circle k'] },
]
const FALLBACKS: Record<'other_dc' | 'home' | 'other_ac', string> = {
  other_dc: 'Other DC fast charging',
  home: 'Home',
  other_ac: 'Other AC (Level 2)',
}

/** The display name of a known key (incl. the kind fallbacks), else null. */
export function knownNetworkName(key: string): string | null {
  return KNOWN_NETWORKS.find((k) => k.key === key)?.name ?? FALLBACKS[key as keyof typeof FALLBACKS] ?? null
}

/** Lowercase ASCII letters/digits; runs of anything else → "_" (edges trimmed); ≤ 40 chars. */
export function networkSlug(s: string): string {
  return s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 40)
    .replace(/_+$/, '')
}

/** The first known network whose pattern is in `text`; "tesla"/"supercharger" only when `allowTesla`. */
function matchKnown(text: string | null | undefined, allowTesla: boolean): Known | null {
  if (!text) return null
  const t = text.toLowerCase()
  return KNOWN_NETWORKS.find((k) => (allowTesla || k.key !== 'tesla') && k.patterns.some((p) => t.includes(p))) ?? null
}

/** What classification looks at: a ChargeSummary plus TeslaMate's fast_charger_type (not in the summary). */
export type ClassifyInput = Pick<ChargeSummary, 'kind' | 'fast_charger_brand' | 'tesla_bill' | 'price_suggestion'> & {
  place: { geofence_name: string | null }
  fast_charger_type?: string | null
}

const ref = (key: NetworkKey, name: string, source: NetworkSource): NetworkRef => ({ key, name, source })

/** The network of one session: API.md's rules, first match wins. */
export function classifyNetwork(c: ClassifyInput): NetworkRef | null {
  const tesla = KNOWN_NETWORKS[0]
  // 1. a matched Tesla bill
  if (c.tesla_bill) return ref(tesla.key, tesla.name, 'tesla_bill')
  // 2. TeslaMate saw a Tesla fast charger
  if (c.kind === 'dc' && (c.fast_charger_brand?.toLowerCase() === 'tesla' || (c.fast_charger_type ?? '').startsWith('Tesla')))
    return ref(tesla.key, tesla.name, 'teslamate')
  // 3. a DCFC Tracker suggestion with a network
  const sn = c.price_suggestion?.network?.trim()
  if (sn) {
    const k = matchKnown(sn, true)
    if (k) return ref(k.key, k.name, 'dcfc')
    const slug = networkSlug(sn)
    if (slug) return ref(slug, sn, 'dcfc')
  }
  // 4. a known name in the geofence name, else the DCFC station name, else (DC only) TeslaMate's
  //    fast_charger_brand; never the street address
  const dc = c.kind === 'dc'
  const byName = matchKnown(c.place.geofence_name, dc) ?? matchKnown(c.price_suggestion?.station_name, dc) ?? (dc ? matchKnown(c.fast_charger_brand, true) : null)
  if (byName) return ref(byName.key, byName.name, 'name')
  // 5. by kind
  if (c.kind === 'dc') return ref('other_dc', FALLBACKS.other_dc, 'kind')
  if (c.kind === 'ac') {
    return /\bhome\b/i.test(c.place.geofence_name ?? '') ? ref('home', FALLBACKS.home, 'kind') : ref('other_ac', FALLBACKS.other_ac, 'kind')
  }
  return null
}

/** A dataset's own `network` field (a NetworkRef, or just a key / name), if it has one. */
export function datasetNetwork(v: unknown): NetworkRef | null {
  if (v == null) return null
  if (typeof v === 'string') {
    const key = /^[a-z0-9_]{1,40}$/.test(v) ? v : networkSlug(v)
    return key ? ref(key, knownNetworkName(key) ?? v, 'kind') : null
  }
  if (typeof v === 'object' && typeof (v as NetworkRef).key === 'string') {
    const r = v as Partial<NetworkRef> & { key: string }
    return ref(r.key, r.name ?? knownNetworkName(r.key) ?? r.key, r.source ?? 'kind')
  }
  return null
}

/** StationStats.name: DCFC station name, else the Tesla bill's site name, else geofence name, else address, else "Unknown". */
export function stationName(c: Pick<ChargeSummary, 'price_suggestion' | 'tesla_bill' | 'place'>): string {
  return c.price_suggestion?.station_name || c.tesla_bill?.site_name || c.place.geofence_name || c.place.address || 'Unknown'
}

// ---------------------------------------------------------------- aggregation

export function bucketStart(iso: string, b: Bucket): string {
  const d = new Date(iso)
  const y = d.getUTCFullYear()
  const m = d.getUTCMonth()
  switch (b) {
    case 'day':
      return new Date(Date.UTC(y, m, d.getUTCDate())).toISOString()
    case 'week': {
      const day = (d.getUTCDay() + 6) % 7 // Monday = 0
      return new Date(Date.UTC(y, m, d.getUTCDate() - day)).toISOString()
    }
    case 'month':
      return new Date(Date.UTC(y, m, 1)).toISOString()
    case 'year':
      return new Date(Date.UTC(y, 0, 1)).toISOString()
  }
}

const mean = (xs: (number | null)[]) => {
  const k = xs.filter((x): x is number => x != null)
  return k.length ? k.reduce((a, b) => a + b, 0) / k.length : null
}
const maxOrNull = (xs: (number | null)[]) => {
  const k = xs.filter((x): x is number => x != null)
  return k.length ? Math.max(...k) : null
}
/** Σ added / Σ hours over sessions with a duration > 0. */
function avgPower(list: ChargeSummary[]): number | null {
  let kwh = 0
  let h = 0
  for (const c of list) {
    if (!c.duration_min || c.duration_min <= 0) continue
    kwh += c.energy_added_kwh ?? 0
    h += c.duration_min / 60
  }
  return h > 0 ? round(kwh / h, 1) : null
}
/** Σ cost / Σ added over priced sessions. */
function costPerKwh(list: ChargeSummary[]): number | null {
  const priced = list.filter((c) => c.cost != null)
  const kwh = priced.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
  return priced.length && kwh > 0 ? round(priced.reduce((a, c) => a + c.cost!, 0) / kwh, 3) : null
}
const sumCost = (list: ChargeSummary[]) => {
  const priced = list.filter((c) => c.cost != null)
  return priced.length ? round(priced.reduce((a, c) => a + c.cost!, 0)) : null
}
const sumKwh = (list: ChargeSummary[]) => list.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
const byDate = (a: ChargeSummary, b: ChargeSummary) => a.start_date.localeCompare(b.start_date)

function stationStats(list: ChargeSummary[]): StationStats[] {
  const groups = new Map<string, ChargeSummary[]>()
  for (const c of list) {
    const name = stationName(c)
    const k = `${c.place.geofence_id ?? ''}|${name}`
    groups.set(k, [...(groups.get(k) ?? []), c])
  }
  return [...groups.values()]
    .map((g): StationStats => {
      const last = [...g].sort(byDate).at(-1)!
      return {
        name: stationName(last),
        geofence_id: last.place.geofence_id,
        latitude: last.place.latitude ?? null,
        longitude: last.place.longitude ?? null,
        sessions: g.length,
        energy_added_kwh: round(sumKwh(g)),
        cost: sumCost(g),
        cost_per_kwh: costPerKwh(g),
        duration_min: g.reduce((a, c) => a + (c.duration_min ?? 0), 0),
        avg_power_kw: avgPower(g),
        power_max_kw: maxOrNull(g.map((c) => c.power_max_kw)),
        last_date: last.start_date,
      }
    })
    .sort((a, b) => b.sessions - a.sessions || b.energy_added_kwh - a.energy_added_kwh || a.name.localeCompare(b.name))
    .slice(0, 20)
}

/** GET /cars/:id/charges/networks: `list` = the window's sessions (each with its `network`). */
export function chargingNetworks(list: ChargeSummary[], bucket: Bucket): ChargingNetworks {
  const sessions = list.filter((c) => c.network != null).sort(byDate)
  const groups = new Map<NetworkKey, { ref: NetworkRef; list: ChargeSummary[] }>()
  for (const c of sessions) {
    const g = groups.get(c.network!.key) ?? { ref: c.network!, list: [] }
    g.list.push(c)
    groups.set(c.network!.key, g)
  }
  const totalCost = sumCost(sessions)
  const totalKwh = sumKwh(sessions)
  const networks = [...groups.values()]
    .map(({ ref: r, list: g }): NetworkStats => {
      const ac = g.filter((c) => c.kind === 'ac').length
      const dc = g.filter((c) => c.kind === 'dc').length
      const priced = g.filter((c) => c.cost != null)
      const cost = sumCost(g)
      const kwh = sumKwh(g)
      const durations = g.map((c) => c.duration_min)
      return {
        key: r.key,
        name: r.name,
        kind: ac > dc ? 'ac' : 'dc',
        sessions: g.length,
        priced_sessions: priced.length,
        free_sessions: g.filter((c) => c.cost === 0).length,
        energy_added_kwh: round(kwh),
        energy_used_kwh: round(g.reduce((a, c) => a + (c.energy_used_kwh ?? 0), 0)),
        cost,
        cost_per_kwh: costPerKwh(g),
        cost_per_session: cost != null && priced.length ? round(cost / priced.length) : null,
        duration_min: durations.reduce<number>((a, d) => a + (d ?? 0), 0),
        avg_duration_min: mean(durations) != null ? round(mean(durations)!, 1) : null,
        avg_energy_kwh: mean(g.map((c) => c.energy_added_kwh)) != null ? round(mean(g.map((c) => c.energy_added_kwh))!) : null,
        avg_power_kw: avgPower(g),
        power_max_kw: maxOrNull(g.map((c) => c.power_max_kw)),
        avg_soc_start: mean(g.map((c) => c.start_battery_level)) != null ? round(mean(g.map((c) => c.start_battery_level))!, 1) : null,
        avg_soc_end: mean(g.map((c) => c.end_battery_level)) != null ? round(mean(g.map((c) => c.end_battery_level))!, 1) : null,
        share_cost: cost != null && totalCost != null && totalCost > 0 ? round(cost / totalCost, 4) : null,
        share_energy: totalKwh > 0 ? round(kwh / totalKwh, 4) : 0,
        first_date: g[0].start_date,
        last_date: g.at(-1)!.start_date,
        stations: stationStats(g),
      }
    })
    .sort((a, b) => (b.cost ?? 0) - (a.cost ?? 0) || b.energy_added_kwh - a.energy_added_kwh || a.name.localeCompare(b.name))
  const order = new Map(networks.map((n, i) => [n.key, i]))
  const buckets = new Map<string, Map<NetworkKey, { key: NetworkKey; sessions: number; energy_added_kwh: number; cost: number | null }>>()
  for (const c of sessions) {
    const k = bucketStart(c.start_date, bucket)
    const b = buckets.get(k) ?? new Map()
    const n = b.get(c.network!.key) ?? { key: c.network!.key, sessions: 0, energy_added_kwh: 0, cost: null }
    n.sessions++
    n.energy_added_kwh = round(n.energy_added_kwh + (c.energy_added_kwh ?? 0))
    if (c.cost != null) n.cost = round((n.cost ?? 0) + c.cost)
    b.set(n.key, n)
    buckets.set(k, b)
  }
  return {
    totals: {
      sessions: sessions.length,
      energy_added_kwh: round(totalKwh),
      cost: totalCost,
      duration_min: sessions.reduce((a, c) => a + (c.duration_min ?? 0), 0),
      networks: networks.length,
    },
    networks,
    buckets: [...buckets.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([start, m]) => ({ start, networks: [...m.values()].sort((a, b) => order.get(a.key)! - order.get(b.key)!) })),
  }
}

// ---------------------------------------------------------------- charging curve

/** A session's curve: per 2 % SoC bin (floor(soc / 2) × 2) the mean charger power of samples with power > 0. */
export function curvePoints(samples: ChargePoint[]): [number, number][] {
  const bins = new Map<number, { sum: number; n: number }>()
  for (const s of samples) {
    const soc = s[1]
    const kw = s[2]
    if (soc == null || kw == null || !(kw > 0)) continue
    const bin = Math.floor(soc / 2) * 2
    const b = bins.get(bin) ?? { sum: 0, n: 0 }
    b.sum += kw
    b.n++
    bins.set(bin, b)
  }
  return [...bins.entries()].sort((a, b) => a[0] - b[0]).map(([soc, b]) => [soc, round(b.sum / b.n, 1)])
}

export function median(xs: number[]): number {
  const s = [...xs].sort((a, b) => a - b)
  const m = s.length >> 1
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2
}

/** GET /cars/:id/charges/networks/:key/curve: `list` = the window's sessions, `samples` by charge id. */
export function networkCurve(key: NetworkKey, list: ChargeSummary[], samples: Map<number, ChargePoint[]>): NetworkCurve {
  const mine = list.filter((c) => c.network?.key === key).sort(byDate)
  const curves = mine.map((c) => ({ c, points: curvePoints(samples.get(c.id) ?? []) }))
  // typical: per bin, the median of the sessions' bin values
  const bins = new Map<number, number[]>()
  for (const { points } of curves) for (const [soc, kw] of points) bins.set(soc, [...(bins.get(soc) ?? []), kw])
  const typical = [...bins.entries()].sort((a, b) => a[0] - b[0]).map(([soc, v]) => ({ soc, power_kw: round(median(v), 1), sessions: v.length }))
  const sessions: NetworkCurveSession[] = curves
    .slice(-40)
    .reverse()
    .map(({ c, points }) => ({
      charge_id: c.id,
      start_date: c.start_date,
      station: stationName(c),
      soc_start: c.start_battery_level,
      soc_end: c.end_battery_level,
      power_max_kw: c.power_max_kw,
      energy_added_kwh: c.energy_added_kwh,
      outside_temp_avg: c.outside_temp_avg,
      points,
    }))
  const months = new Map<string, ChargeSummary[]>()
  for (const c of mine) {
    const k = bucketStart(c.start_date, 'month')
    months.set(k, [...(months.get(k) ?? []), c])
  }
  const trend = [...months.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([start, g]) => ({ start, sessions: g.length, avg_power_kw: avgPower(g), power_max_kw: maxOrNull(g.map((c) => c.power_max_kw)), cost_per_kwh: costPerKwh(g) }))
  const name = mine.at(-1)?.network?.name ?? knownNetworkName(key) ?? key
  return { key, name, typical, sessions, trend }
}
