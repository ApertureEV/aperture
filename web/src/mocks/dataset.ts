// Demo dataset loader (dev mock / Pages demo / tests only). Reads the JSON files of a dataset under
// src/mocks/datasets/<name>/ (written by tools/demo-gen; layout in its SCHEMA.md) through lazy dynamic
// imports, so each file is its own chunk: meta, places, drives and charges load at start (~160 KB
// gzipped for the Austin year); the per-month positions, charge samples and heatmap aggregates only when a page needs them.
// Everything is cached in memory.
//
// Time shift: every timestamp moves by a whole number of weeks so the dataset's last day lands on
// "yesterday" (or up to six days before) in the dataset's time zone, keeping the day of the week (and
// so the weekly routine and time-of-use prices) intact.
import type { ChargePoint, ChargeSummary, DriveSummary, PathPoint } from '@/api/types'

// ---------------------------------------------------------------- schema (raw files, tools/demo-gen web.rs)
export interface ScPrice {
  flat: number | null
  /** [from minute, to minute, USD/kWh] local wall-clock; `to` <= `from` wraps midnight */
  tou: [number, number, number][]
}
export interface RawMeta {
  schema_version: number
  timezone: string
  span: { start: string; end: string }
  car: {
    name: string
    model: string
    trim_badging: string | null
    marketing_name?: string | null
    year?: number
    efficiency: number
    exterior_color: string | null
    wheel_type: string | null
    free_supercharging: boolean
    battery_capacity_kwh: number
    usable_capacity_new_kwh?: number
    rated_range_new_km?: number
  }
  persona?: string
  settings?: { unit_of_length?: 'km' | 'mi'; unit_of_temperature?: 'C' | 'F'; preferred_range?: 'rated' | 'ideal'; currency?: string }
  rates?: { home_per_kwh?: number; home_name?: string; campus_per_kwh?: number; campus_name?: string; superchargers?: Record<string, ScPrice> }
  attribution?: string[]
  months: ({ month: string } | string)[]
}
export interface RawPlace {
  id: string
  name: string
  kind: string
  address: string
  latitude: number
  longitude: number
  geofence_id: number | null
}
export interface RawGeofence {
  id: number
  name: string
  place_id: string
  latitude: number
  longitude: number
  radius: number
  billing_type: 'per_kwh' | 'per_minute'
  cost_per_unit: number | null
  session_fee: number | null
}
export type RawDrive = DriveSummary & {
  /** odometer at the start / end (km) */
  start_km: number
  end_km: number
  from: string
  to: string
  route_id?: string
  purpose?: string
  /** dataset month file (local time) */
  month: string
}
export type RawCharge = Omit<ChargeSummary, 'network'> & {
  /** set by newer datasets (a NetworkRef or a key); classified when absent */
  network?: unknown
  place_id: string
  geofence_id: number | null
  /** dcfc: non-Tesla DC fast charging (CCS adapter), priced from DCFC Tracker */
  site?: 'home' | 'campus' | 'supercharger' | 'dcfc'
  fast_charger_type?: string | null
  charge_limit_soc?: number
  month: string
}
interface RawColumns {
  columns: string[]
  /** stored integer = value × scale */
  scale: number[]
}
interface RawPositions extends RawColumns {
  drives: { id: number; n: number; c: number[][] }[]
}
interface RawSamples extends RawColumns {
  charges: { id: number; n: number; c: number[][] }[]
}
interface RawHeatmap {
  drives: number
  bounds: [number, number, number, number] | null
  /** ["h3", "consumed_wh", "regen_wh", "meters", "samples"] */
  columns: string[]
  resolutions: Record<string, { max_wh: number; cells: [string, number, number, number, number][] }>
}
/** One heatmap cell: h3, kWh used, kWh regenerated, km, samples. */
export type HeatRow = [string, number, number, number, number]

// ---------------------------------------------------------------- files
type Loader = () => Promise<unknown>
const GLOBS: Record<string, Record<string, Loader>> = {
  austin: import.meta.glob('./datasets/austin/*.json', { import: 'default' }),
  sample: import.meta.glob('./datasets/sample/*.json', { import: 'default' }),
}
const fileCache = new Map<string, Promise<unknown>>()

function load<T>(name: string, file: string): Promise<T | null> {
  const loader = GLOBS[name]?.[`./datasets/${name}/${file}`]
  if (!loader) return Promise.resolve(null)
  const key = `${name}/${file}`
  let p = fileCache.get(key)
  if (!p) {
    p = loader()
    fileCache.set(key, p)
  }
  return p as Promise<T>
}

/** The dataset the demo uses: the full Austin one when it is present, else the small sample. */
export function defaultDatasetName(): string {
  return GLOBS.austin['./datasets/austin/meta.json'] ? 'austin' : 'sample'
}

// ---------------------------------------------------------------- time
const DAY = 86_400_000
const WEEK = 7 * DAY

function parts(t: number, tz: string): Record<string, string> {
  return Object.fromEntries(
    new Intl.DateTimeFormat('en-CA', { timeZone: tz, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
      .formatToParts(new Date(t))
      .map((x) => [x.type, x.value]),
  )
}
function localDayNumber(t: number, tz: string): number {
  const p = parts(t, tz)
  return Math.floor(Date.UTC(Number(p.year), Number(p.month) - 1, Number(p.day)) / DAY)
}
/** "YYYY-MM" of `t` in `tz`. */
export function localMonth(t: number, tz: string): string {
  const p = parts(t, tz)
  return `${p.year}-${p.month}`
}
/** Unix ms of local midnight starting the month `y-m` (m 1..12, may overflow) in `tz`. */
function localMonthStart(y: number, m: number, tz: string): number {
  const guess = Date.UTC(y, m - 1, 1)
  // offset of tz at that instant (minutes), applied once and re-checked across a DST change
  let t = guess
  for (let i = 0; i < 2; i++) {
    const p = parts(t, tz)
    const asUtc = Date.UTC(Number(p.year), Number(p.month) - 1, Number(p.day), Number(p.hour), Number(p.minute))
    t = guess - (asUtc - t)
  }
  return t
}

/** Whole weeks (ms) that move the dataset's last local day to yesterday or up to six days before. */
export function weekShift(lastIso: string, tz: string, now = Date.now()): number {
  const days = localDayNumber(now, tz) - 1 - localDayNumber(Date.parse(lastIso), tz)
  return Math.floor(days / 7) * WEEK
}

// ---------------------------------------------------------------- dataset
export interface Dataset {
  name: string
  meta: RawMeta
  /** dataset month keys ("YYYY-MM", local time, before the shift) */
  months: string[]
  places: RawPlace[]
  geofences: RawGeofence[]
  drives: RawDrive[]
  charges: RawCharge[]
  /** added to every dataset timestamp */
  shiftMs: number
}

const shiftIso = (iso: string, ms: number) => new Date(Date.parse(iso) + ms).toISOString().replace('.000Z', 'Z')
const listOf = <T>(v: unknown, key: string): T[] => (Array.isArray(v) ? (v as T[]) : (((v as Record<string, unknown> | null)?.[key] as T[]) ?? []))

/** Load the small files and shift their timestamps (call once at start). */
export async function loadDataset(name = defaultDatasetName(), now = Date.now()): Promise<Dataset> {
  // states.json (~200 KB) is not needed by any page, so it is not loaded.
  const [meta, places, drives, charges] = await Promise.all([
    load<RawMeta>(name, 'meta.json'),
    load<{ places: RawPlace[]; geofences: RawGeofence[] }>(name, 'places.json'),
    load<{ drives: RawDrive[] }>(name, 'drives.json'),
    load<{ charges: RawCharge[] }>(name, 'charges.json'),
  ])
  if (!meta || !places || !drives || !charges) throw new Error(`demo dataset "${name}" is missing files`)
  const ds = listOf<RawDrive>(drives, 'drives')
  const cs = listOf<RawCharge>(charges, 'charges')
  // The last recorded moment: the end of the last drive or charge (the span may run a little past it).
  const last = [...ds.map((d) => d.end_date ?? d.start_date), ...cs.map((c) => c.end_date ?? c.start_date)].sort().at(-1) ?? meta.span.end
  const shiftMs = weekShift(last, meta.timezone, now)
  const s = (iso: string | null) => (iso == null ? null : shiftIso(iso, shiftMs))
  return {
    name,
    meta: { ...meta, span: { start: s(meta.span.start)!, end: s(meta.span.end)! } },
    months: meta.months.map((m) => (typeof m === 'string' ? m : m.month)).sort(),
    places: places.places,
    geofences: places.geofences,
    drives: ds.map((d) => ({ ...d, start_date: s(d.start_date)!, end_date: s(d.end_date) })),
    charges: cs.map((c) => ({ ...c, start_date: s(c.start_date)!, end_date: s(c.end_date) })),
    shiftMs,
  }
}

/** Dataset month [start, end) in shifted unix ms (months are local time in the dataset's zone). */
export function monthSpan(ds: Dataset, month: string): { start: number; end: number } {
  const [y, m] = month.split('-').map(Number)
  const tz = ds.meta.timezone
  return { start: localMonthStart(y, m, tz) + ds.shiftMs, end: localMonthStart(y, m + 1, tz) + ds.shiftMs }
}

/** Decode delta-encoded integer columns into rows of values (÷ scale). */
function decodeColumns(cols: number[][], scale: number[]): number[][] {
  const n = cols[0]?.length ?? 0
  const out: number[][] = Array.from({ length: n }, () => new Array<number>(cols.length).fill(0))
  cols.forEach((col, c) => {
    let acc = 0
    const k = scale[c] || 1
    for (let i = 0; i < n; i++) {
      acc += col[i] ?? 0
      out[i][c] = acc / k
    }
  })
  return out
}

const pathCache = new Map<string, Promise<Map<number, PathPoint[]>>>()
/** All drive paths of one dataset month (shifted), keyed by drive id. */
export function monthPaths(ds: Dataset, month: string): Promise<Map<number, PathPoint[]>> {
  const key = `${ds.name}/${month}`
  let p = pathCache.get(key)
  if (!p) {
    p = load<RawPositions>(ds.name, `positions-${month}.json`).then((f) => {
      const out = new Map<number, PathPoint[]>()
      if (!f) return out
      const ix = ['t', 'lat', 'lon', 'speed', 'power', 'elevation', 'battery_level'].map((n) => f.columns.indexOf(n))
      for (const d of f.drives) {
        const rows = decodeColumns(d.c, f.scale)
        const at = (row: number[], c: number) => (c < 0 ? null : row[c])
        out.set(
          d.id,
          rows.map((row) => [
            Math.round(row[ix[1]] * 1e6) / 1e6,
            Math.round(row[ix[2]] * 1e6) / 1e6,
            Math.round(row[ix[0]] * 1000 + ds.shiftMs),
            at(row, ix[3]),
            at(row, ix[4]),
            at(row, ix[5]),
            at(row, ix[6]),
          ]),
        )
      }
      return out
    })
    pathCache.set(key, p)
  }
  return p
}

const sampleCache = new Map<string, Promise<Map<number, ChargePoint[]>>>()
/** All charge samples of one dataset month (shifted), keyed by charge id. */
export function monthSamples(ds: Dataset, month: string): Promise<Map<number, ChargePoint[]>> {
  const key = `${ds.name}/${month}`
  let p = sampleCache.get(key)
  if (!p) {
    p = load<RawSamples>(ds.name, `charge-samples-${month}.json`).then((f) => {
      const out = new Map<number, ChargePoint[]>()
      if (!f) return out
      const ix = ['t', 'battery_level', 'charger_power', 'charger_voltage', 'charger_actual_current', 'outside_temp'].map((n) => f.columns.indexOf(n))
      for (const c of f.charges) {
        const rows = decodeColumns(c.c, f.scale)
        out.set(
          c.id,
          rows.map((row) => {
            const v = ix.map((i) => (i < 0 ? null : row[i]))
            return [Math.round(v[0]! * 1000 + ds.shiftMs), v[1], v[2], v[3], v[4], v[5]] as ChargePoint
          }),
        )
      }
      return out
    })
    sampleCache.set(key, p)
  }
  return p
}

/** Precomputed heatmap cells of one dataset month at one H3 resolution (6..11), in kWh and km. */
export async function monthHeat(ds: Dataset, resolution: number, month: string): Promise<HeatRow[]> {
  const f = await load<RawHeatmap>(ds.name, `heatmap-${month}.json`)
  const r = f?.resolutions[String(resolution)]
  if (!f || !r) return []
  const ix = ['h3', 'consumed_wh', 'regen_wh', 'meters', 'samples'].map((n) => f.columns.indexOf(n))
  return r.cells.map((c) => [String(c[ix[0]]), Number(c[ix[1]]) / 1000, Number(c[ix[2]]) / 1000, Number(c[ix[3]]) / 1000, Number(c[ix[4]])])
}
