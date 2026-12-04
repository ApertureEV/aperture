// MSW mock state for "Cost savings vs. gas" (dev/demo only; never contacts EIA or the ECB).
// Switches, remembered for the tab session:
//   ?mockUnits=mi        → TeslaMate unit_of_length = mi (MPG, $/gal)
//   ?mockModel=Y         → the demo car's model (3 | S | X | Y | Cybertruck)
//   ?mockFuel=eia        → EIA on with a (fake) key and cached weeks, "Average price (EIA)" selected
import type { EiaArea, FuelGrade, FuelStatus, InsightSettings } from '@/api/types'
import { EIA_AREAS, VEHICLE_CLASSES, perGalToPerL, perLToPerGal, resolveVehicle } from '@/lib/fuel'
import { param } from './auth'
import { car, settings } from './data'

const DAY = 86_400_000
const WEEK = 7 * DAY

/** Applies the URL switches to the shared mock data (call once at module load and per request). */
export function applyFuelSwitches(s: InsightSettings) {
  const units = param('mockUnits', 'aperture.mockUnits')
  if (units === 'mi' || units === 'km') settings.teslamate.unit_of_length = units
  // A U.S.-style "My price" for the demo in miles ($3.22/gal instead of the per-litre default).
  if (units === 'mi' && s.petrol_price_per_l === 1.8) s.petrol_price_per_l = 0.85
  const model = param('mockModel', 'aperture.mockModel')
  if (model) car.model = model
  if (param('mockFuel', 'aperture.mockFuel') === 'eia' && !fuelMock.presetApplied) {
    fuelMock.presetApplied = true
    fuelMock.key = { configured: true, source: 'env', last4: null, writable: true, state_dir: '/data/state' }
    s.eia_enabled = true
    s.fuel_price_source = 'eia'
  }
}

export const fuelMock = {
  presetApplied: false,
  key: { configured: false, source: null, last4: null, writable: true, state_dir: '/data/state' } as FuelStatus['eia']['key'],
  eiaLastSync: new Date(Date.now() - 3 * 3_600_000).toISOString() as string | null,
  ecbLastSync: null as string | null,
}

/** Monday 00:00 UTC of the week containing `t`. */
function weekStart(t: number): number {
  const d = new Date(t)
  const dow = (d.getUTCDay() + 6) % 7
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()) - dow * DAY
}

/** Deterministic, plausible weekly U.S. retail price (USD/gal) for the demo. */
export function mockWeekPrice(t: number, grade: FuelGrade, area: EiaArea): number {
  const w = Math.floor(weekStart(t) / WEEK)
  const base = 3.12 + 0.22 * Math.sin(w / 9) + 0.06 * Math.sin(w / 2.3)
  const areaAdj = area === 'SCA' ? 1.25 : area === 'R50' ? 0.85 : area === 'R30' ? -0.35 : area === 'R20' ? -0.12 : 0
  return Math.round((base + areaAdj + (grade === 'premium' ? 0.82 : 0)) * 1000) / 1000
}

/** 1 USD in `currency` (demo rates, slowly varying), or null when unknown. */
export function mockUsdRate(t: number, currency: string): number | null {
  const base: Record<string, number> = { USD: 1, EUR: 0.93, GBP: 0.79, CAD: 1.39, AUD: 1.52, CHF: 0.88, NOK: 10.9, SEK: 10.7 }
  const b = base[currency.toUpperCase()]
  if (b == null) return null
  if (currency.toUpperCase() === 'USD') return 1
  return Math.round(b * (1 + 0.02 * Math.sin(t / (40 * DAY))) * 10_000) / 10_000
}

const isoDay = (t: number) => new Date(t).toISOString().slice(0, 10)

/** Gas price per litre (app currency) for a day, the way the backend picks it. */
export function mockPriceFor(s: InsightSettings, grade: FuelGrade, dayIso: string): { perL: number; eia: boolean } {
  const manual = { perL: s.petrol_price_per_l, eia: false }
  if (s.fuel_price_source !== 'eia' || !s.eia_enabled || !fuelMock.key.configured) return manual
  const t = Date.parse(dayIso)
  const usdL = perGalToPerL(mockWeekPrice(t, grade, s.eia_area))
  const cur = settings.app.currency.toUpperCase()
  if (cur === 'USD') return { perL: usdL, eia: true }
  const rate = s.ecb_enabled ? mockUsdRate(t, cur) : null
  return rate == null ? manual : { perL: usdL * rate, eia: true }
}

export function fuelStatus(s: InsightSettings, withCar: boolean): FuelStatus {
  const vehicle = resolveVehicle(s, car.model)
  const now = Date.now()
  const cur = settings.app.currency.toUpperCase()
  const eiaOn = s.eia_enabled && fuelMock.key.configured
  const today = mockPriceFor(s, vehicle.grade, new Date(now).toISOString())
  const rate = s.ecb_enabled && cur !== 'USD' ? mockUsdRate(now, cur) : null
  const reason: FuelStatus['price']['fallback_reason'] =
    s.fuel_price_source !== 'eia' || today.eia
      ? null
      : !s.eia_enabled
        ? 'eia_disabled'
        : !fuelMock.key.configured
          ? 'no_key'
          : cur !== 'USD'
            ? 'no_fx'
            : 'no_data'
  const lastWeek = weekStart(now)
  return {
    vehicle: withCar ? vehicle : null,
    classes: VEHICLE_CLASSES,
    areas: EIA_AREAS,
    units: settings.teslamate.unit_of_length,
    currency: cur,
    eia: {
      enabled: s.eia_enabled,
      area: s.eia_area,
      grade: vehicle.grade,
      key: { ...fuelMock.key },
      last_sync: eiaOn ? fuelMock.eiaLastSync : null,
      last_error: null,
      running: false,
      weeks: eiaOn ? 104 : 0,
      history_from: eiaOn ? isoDay(lastWeek - 103 * WEEK) : null,
      latest: eiaOn ? { week: isoDay(lastWeek), usd_per_gal: mockWeekPrice(now, vehicle.grade, s.eia_area) } : null,
    },
    ecb: {
      enabled: s.ecb_enabled,
      needed: cur !== 'USD',
      last_sync: s.ecb_enabled && cur !== 'USD' ? (fuelMock.ecbLastSync ?? new Date(now - 2 * 3_600_000).toISOString()) : null,
      last_error: null,
      history_from: s.ecb_enabled && cur !== 'USD' ? isoDay(now - 730 * DAY) : null,
      latest: rate != null ? { date: isoDay(now - DAY), rate } : null,
    },
    price: {
      source: s.fuel_price_source,
      per_l: Math.round(today.perL * 1000) / 1000,
      per_gal: Math.round(perLToPerGal(today.perL) * 1000) / 1000,
      week: today.eia ? isoDay(lastWeek) : null,
      fx_date: today.eia && rate != null ? isoDay(now - DAY) : null,
      fallback_reason: reason,
    },
  }
}
