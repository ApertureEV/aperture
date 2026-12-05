import { describe, expect, it } from 'vitest'
import type { ChargePoint, ChargeSummary, NetworkRef } from '@/api/types'
import { chargeSamples, charges } from './data'
import { chargingNetworks, classifyNetwork, curvePoints, datasetNetwork, median, networkCurve, networkSlug, stationName, type ClassifyInput } from './networks'

const input = (o: Partial<ClassifyInput> & { geofence?: string | null } = {}): ClassifyInput => ({
  kind: 'dc',
  fast_charger_brand: null,
  fast_charger_type: null,
  tesla_bill: null,
  price_suggestion: null,
  place: { geofence_name: o.geofence ?? null },
  ...o,
})
const brief = (network: string | null, station_name = 'Demo Fast Plaza'): ClassifyInput['price_suggestion'] => ({
  cost: 10, rate: 0.5, unit: 'kWh', station_name, network, status: 'pending', converted: null,
})
const bill = { session_id: 'x', site_name: 'Demo site', total: 1, currency: 'USD', energy_kwh: 1, fx: null, applied_cost: null, status: 'matched' } as unknown as ClassifyInput['tesla_bill']

describe('network classification (API.md rules, first match wins)', () => {
  it('1. a Tesla bill wins over everything', () => {
    expect(classifyNetwork(input({ kind: 'ac', tesla_bill: bill, price_suggestion: brief('EVgo') }))).toEqual({ key: 'tesla', name: 'Tesla Supercharger', source: 'tesla_bill' })
  })
  it('2. TeslaMate brand / type for DC sessions only', () => {
    expect(classifyNetwork(input({ fast_charger_brand: 'TESLA' }))?.source).toBe('teslamate')
    expect(classifyNetwork(input({ fast_charger_type: 'Tesla CCS' }))?.key).toBe('tesla')
    expect(classifyNetwork(input({ kind: 'ac', fast_charger_brand: 'Tesla' }))?.key).toBe('other_ac')
  })
  it('3. a DCFC suggestion network: known key, else a slug with its own name', () => {
    expect(classifyNetwork(input({ price_suggestion: brief('Electrify America') }))).toEqual({ key: 'electrify_america', name: 'Electrify America', source: 'dcfc' })
    expect(classifyNetwork(input({ price_suggestion: brief('bpPulse') }))?.key).toBe('bp_pulse')
    expect(classifyNetwork(input({ price_suggestion: brief('Joe’s Volts & Co.') }))).toEqual({ key: 'joe_s_volts_co', name: 'Joe’s Volts & Co.', source: 'dcfc' })
  })
  it('4. a known name in the geofence name, else the station name; tesla/supercharger only for DC', () => {
    expect(classifyNetwork(input({ geofence: 'EVgo Riverside' }))).toEqual({ key: 'evgo', name: 'EVgo', source: 'name' })
    expect(classifyNetwork(input({ geofence: 'Supercharger Waco' }))?.key).toBe('tesla')
    expect(classifyNetwork(input({ kind: 'ac', geofence: 'Tesla destination charger' }))?.key).toBe('other_ac')
    expect(classifyNetwork(input({ price_suggestion: brief(null, 'Walmart Supercenter 123') }))).toEqual({ key: 'walmart', name: 'Walmart', source: 'name' })
    expect(classifyNetwork(input({ geofence: 'Gas station', price_suggestion: brief(null, 'Flying J Travel Center') }))?.key).toBe('pilot_flying_j')
    // fast_charger_brand is the last name source, DC sessions only
    expect(classifyNetwork(input({ geofence: 'Mall garage', fast_charger_brand: 'EVgo' }))).toEqual({ key: 'evgo', name: 'EVgo', source: 'name' })
    expect(classifyNetwork(input({ geofence: 'Blink lot', fast_charger_brand: 'EVgo' }))?.key).toBe('blink')
    expect(classifyNetwork(input({ kind: 'ac', geofence: 'Mall garage', fast_charger_brand: 'ChargePoint' }))?.key).toBe('other_ac')
  })
  it('5. by kind: other DC, Home (the word), other AC; null only without a kind', () => {
    expect(classifyNetwork(input({ geofence: 'Somewhere' }))).toEqual({ key: 'other_dc', name: 'Other DC fast charging', source: 'kind' })
    expect(classifyNetwork(input({ kind: 'ac', geofence: 'My Home' }))?.key).toBe('home')
    expect(classifyNetwork(input({ kind: 'ac', geofence: 'Homestead mall' }))?.key).toBe('other_ac')
    expect(classifyNetwork(input({ kind: null }))).toBeNull()
  })
  it('slugs and dataset networks', () => {
    expect(networkSlug('  Électro--Net 2000!! ')).toBe('lectro_net_2000')
    expect(networkSlug('x'.repeat(60))).toHaveLength(40)
    expect(datasetNetwork('evgo')).toEqual({ key: 'evgo', name: 'EVgo', source: 'kind' })
    expect(datasetNetwork({ key: 'ionna', name: 'IONNA', source: 'dcfc' })).toEqual({ key: 'ionna', name: 'IONNA', source: 'dcfc' })
    expect(datasetNetwork(null)).toBeNull()
  })
  it('the demo dataset sessions are all classified', () => {
    const keys = new Set(charges.map((c) => c.summary.network?.key))
    expect(keys.has(undefined)).toBe(false)
    expect(keys).toContain('tesla')
    expect(keys).toContain('home')
  })
})

let nextId = 1
function charge(network: NetworkRef, o: Partial<ChargeSummary> = {}): ChargeSummary {
  return {
    id: nextId++, car_id: 1, start_date: '2026-03-01T10:00:00Z', end_date: null, duration_min: 30,
    place: { geofence_id: null, geofence_name: null, address: 'Main St, Austin', latitude: 30.27, longitude: -97.74 } as ChargeSummary['place'],
    kind: 'dc', fast_charger_brand: null, energy_added_kwh: 30, energy_used_kwh: 32, charger_efficiency: null,
    start_battery_level: 20, end_battery_level: 70, start_range_km: null, end_range_km: null, power_max_kw: 150, outside_temp_avg: 20,
    cost: 15, cost_per_kwh: 0.5, cost_source: 'manual', price_suggestion: null, tesla_bill: null, network, ...o,
  }
}
const SC: NetworkRef = { key: 'tesla', name: 'Tesla Supercharger', source: 'teslamate' }
const EV: NetworkRef = { key: 'evgo', name: 'EVgo', source: 'dcfc' }
const HOME: NetworkRef = { key: 'home', name: 'Home', source: 'kind' }

describe('chargingNetworks aggregation', () => {
  const list = [
    charge(SC, { start_date: '2026-01-10T10:00:00Z', cost: 10, energy_added_kwh: 40, duration_min: 20, power_max_kw: 250 }),
    charge(SC, { start_date: '2026-02-10T10:00:00Z', cost: null, energy_added_kwh: 20, duration_min: 10 }),
    charge(EV, { start_date: '2026-02-11T10:00:00Z', cost: 30, energy_added_kwh: 50, duration_min: 60, price_suggestion: { cost: 30, rate: 0.6, unit: 'kWh', station_name: 'EVgo Demo Plaza', network: 'EVgo', status: 'accepted', converted: null } }),
    charge(HOME, { start_date: '2026-02-12T03:00:00Z', kind: 'ac', cost: 0, energy_added_kwh: 10, duration_min: 120 }),
    charge(HOME, { start_date: '2026-02-13T03:00:00Z', kind: 'ac', cost: 2, energy_added_kwh: 10, duration_min: 120 }),
  ]
  const r = chargingNetworks(list, 'month')

  it('orders networks by cost, then energy, then name; totals add up', () => {
    expect(r.networks.map((n) => n.key)).toEqual(['evgo', 'tesla', 'home'])
    expect(r.totals).toEqual({ sessions: 5, energy_added_kwh: 130, cost: 42, duration_min: 330, networks: 3 })
  })
  it('per-network stats follow the contract', () => {
    const sc = r.networks.find((n) => n.key === 'tesla')!
    expect(sc).toMatchObject({ kind: 'dc', sessions: 2, priced_sessions: 1, free_sessions: 0, energy_added_kwh: 60, cost: 10, cost_per_kwh: 0.25, cost_per_session: 10, duration_min: 30, power_max_kw: 250 })
    expect(sc.avg_power_kw).toBe(120) // 60 kWh / 0.5 h
    expect(sc.share_cost).toBeCloseTo(10 / 42, 3)
    expect(sc.share_energy).toBeCloseTo(60 / 130, 3)
    const home = r.networks.find((n) => n.key === 'home')!
    expect(home).toMatchObject({ kind: 'ac', free_sessions: 1, priced_sessions: 2, cost_per_kwh: 0.1, avg_soc_start: 20, avg_soc_end: 70 })
    expect(r.networks.find((n) => n.key === 'evgo')!.stations[0].name).toBe('EVgo Demo Plaza')
  })
  it('buckets are chronological with only the networks that charged', () => {
    expect(r.buckets.map((b) => b.start)).toEqual(['2026-01-01T00:00:00.000Z', '2026-02-01T00:00:00.000Z'])
    expect(r.buckets[0].networks).toEqual([{ key: 'tesla', sessions: 1, energy_added_kwh: 40, cost: 10 }])
    expect(r.buckets[1].networks.map((n) => n.key)).toEqual(['evgo', 'tesla', 'home'])
    expect(r.buckets[1].networks.find((n) => n.key === 'tesla')!.cost).toBeNull()
  })
  it('stations: most sessions first, ≤ 20, named from the DCFC station, Tesla bill, geofence, address', () => {
    const many = Array.from({ length: 25 }, (_, i) => charge(SC, { place: { geofence_id: i, geofence_name: `SC ${i}`, address: null, latitude: 30, longitude: -97 } as ChargeSummary['place'] }))
    many.push(charge(SC, { place: many[3].place }))
    const st = chargingNetworks(many, 'month').networks[0].stations
    expect(st).toHaveLength(20)
    expect(st[0]).toMatchObject({ name: 'SC 3', sessions: 2 })
    expect(stationName(charge(SC, { tesla_bill: bill }))).toBe('Demo site')
    expect(stationName(charge(SC))).toBe('Main St, Austin')
  })
})

describe('network curve', () => {
  const pts = (rows: [number, number][]): ChargePoint[] => rows.map(([soc, kw], i) => [i * 60_000, soc, kw, 400, 300, 20])
  it('bins by floor(soc / 2) × 2 and averages samples with power > 0', () => {
    expect(curvePoints(pts([[10, 100], [11, 200], [12, 0], [13, 120], [15.5, 90]]))).toEqual([[10, 150], [12, 120], [14, 90]])
    expect(median([3, 1, 2])).toBe(2)
    expect(median([4, 1, 2, 3])).toBe(2.5)
  })
  it('typical = per-bin median; sessions newest first, ≤ 40; monthly trend', () => {
    const list = Array.from({ length: 45 }, (_, i) => charge(SC, { start_date: new Date(Date.UTC(2026, 0, 1 + i * 2)).toISOString(), energy_added_kwh: 30, duration_min: 30, cost: 9 }))
    const samples = new Map(list.map((c, i) => [c.id, pts([[20, 100 + i], [40, 50]])]))
    const other = charge(EV)
    const r = networkCurve('tesla', [...list, other], samples)
    expect(r.name).toBe('Tesla Supercharger')
    expect(r.sessions).toHaveLength(40)
    expect(r.sessions[0].charge_id).toBe(list.at(-1)!.id)
    expect(r.typical).toEqual([
      { soc: 20, power_kw: 122, sessions: 45 },
      { soc: 40, power_kw: 50, sessions: 45 },
    ])
    expect(r.trend.map((t) => t.start.slice(0, 7))).toEqual(['2026-01', '2026-02', '2026-03'])
    expect(r.trend[0]).toMatchObject({ sessions: 16, avg_power_kw: 60, power_max_kw: 150, cost_per_kwh: 0.3 })
  })
  it('a key without sessions → empty arrays', () => {
    expect(networkCurve('ionna', [], new Map())).toEqual({ key: 'ionna', name: 'IONNA', typical: [], sessions: [], trend: [] })
  })
  it('the demo dataset has Supercharger curves', async () => {
    const sc = charges.filter((c) => c.summary.network?.key === 'tesla').map((c) => c.summary)
    const samples = new Map(await Promise.all(sc.map(async (c) => [c.id, await chargeSamples(c.id)] as const)))
    const r = networkCurve('tesla', sc, samples)
    expect(r.sessions.length).toBe(sc.length)
    expect(r.typical.length).toBeGreaterThan(5)
    for (const s of r.sessions) for (let i = 1; i < s.points.length; i++) expect(s.points[i][0]).toBeGreaterThan(s.points[i - 1][0])
  })
})
