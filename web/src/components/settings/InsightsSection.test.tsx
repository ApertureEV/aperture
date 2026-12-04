import { describe, expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { Car, FuelStatus, InsightSettings, Savings, Settings } from '@/api/types'
import { qk } from '@/api/queries'
import { AppProvider } from '@/hooks/app'
import { DEFAULT_INSIGHT_SETTINGS } from '@/lib/insights'
import { EIA_AREAS, VEHICLE_CLASSES, resolveVehicle } from '@/lib/fuel'
import { DEFAULT_UNITS } from '@/lib/units'
import { SavingsTiles } from '@/components/insights/SavingsTiles'
import { InsightsSection } from './InsightsSection'

const car = { id: 1, name: 'Demo', model: 'Y', vin: '5YJ3E1EA0XF000000' } as Car
const settings = (unit: 'km' | 'mi', currency = 'USD'): Settings => ({
  teslamate: { unit_of_length: unit, unit_of_temperature: 'C', preferred_range: 'rated', language: 'en' },
  app: { currency, heatmap_default_resolution: 9, theme: 'light' },
  car_control: 'disabled',
  car_control_reason: 'disabled by environment',
  car_commands: [],
  view_only: false,
  teslamate_schema: { status: 'ok', checked_at: null, teslamate_schema_version: null, problems: [], affected: [] },
  ui_secrets: true, // these tests cover the APERTURE_ALLOW_UI_SECRETS editing UI (#54)
})

function fuel(s: InsightSettings, over: Partial<FuelStatus['eia']['key']> = {}): FuelStatus {
  return {
    vehicle: resolveVehicle(s, 'Y'),
    classes: VEHICLE_CLASSES,
    areas: EIA_AREAS,
    units: 'mi',
    currency: 'USD',
    eia: {
      enabled: s.eia_enabled,
      area: s.eia_area,
      grade: 'regular',
      key: { configured: false, source: null, last4: null, writable: true, state_dir: '/data/state', ...over },
      last_sync: null,
      last_error: null,
      running: false,
      weeks: 0,
      history_from: null,
      latest: null,
    },
    ecb: { enabled: s.ecb_enabled, needed: false, last_sync: null, last_error: null, history_from: null, latest: null },
    price: { source: s.fuel_price_source, per_l: 0.8, per_gal: 3.028, week: null, fx_date: null, fallback_reason: null },
  }
}

function render(s: InsightSettings, unit: 'km' | 'mi', key: Partial<FuelStatus['eia']['key']> = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData(qk.settings, settings(unit))
  qc.setQueryData(qk.cars, [car])
  qc.setQueryData(qk.insightSettings, s)
  qc.setQueryData(qk.fuel(1), fuel(s, key))
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(AppProvider, null, createElement(InsightsSection))))
}

describe('Settings → Savings vs. gas', () => {
  it('shows the auto comparison in MPG and both price sources; online data is off by default', () => {
    const html = render(DEFAULT_INSIGHT_SETTINGS, 'mi')
    expect(html).toContain('Savings vs. gas')
    expect(html).toContain('Compared with')
    expect(html).toContain('Midsize SUV (V6) · 20 MPG (auto)')
    expect(html).toContain('Average price (EIA)')
    expect(html).toContain('My price')
    expect(html).toContain('$/gal')
    expect(html).toContain('Fetch average fuel prices from EIA (api.eia.gov)')
    expect(html).toContain('Fetch exchange rates from the ECB (www.ecb.europa.eu)')
    // both switches unchecked, no key field while EIA is off
    expect(html.match(/role="switch"[^>]*aria-checked="false"/g)?.length ?? html.match(/aria-checked="false"[^>]*role="switch"/g)?.length).toBe(2)
    expect(html).not.toContain('EIA API key')
  })

  it('uses L/100 km with kilometres', () => {
    const html = render(DEFAULT_INSIGHT_SETTINGS, 'km')
    expect(html).toContain('Midsize SUV (V6) · 11.8 L/100 km (auto)')
    expect(html).toContain('$/L')
  })

  it('custom MPG shows an MPG input', () => {
    const html = render({ ...DEFAULT_INSIGHT_SETTINGS, vehicle_mode: 'custom', petrol_l_per_100km: 9.4 }, 'mi')
    expect(html).toContain('Custom · 25 MPG (custom)')
    expect(html).toContain('aria-label="Custom MPG"')
  })

  it('EIA on: key shown only as •••• (opt-in), region picker and refresh', () => {
    const s: InsightSettings = { ...DEFAULT_INSIGHT_SETTINGS, eia_enabled: true, fuel_price_source: 'eia' }
    const html = render(s, 'mi', { configured: true, source: 'settings', last4: null })
    expect(html).toContain('EIA API key')
    expect(html).toContain('••••')
    expect(html).toContain('Region')
    expect(html).toContain('Refresh now')
    expect(html).not.toContain('eia_test')
    const noKey = render(s, 'mi')
    expect(noKey).toContain('aria-label="EIA API key"')
    expect(noKey).toContain('eia.gov/opendata')
  })
})

describe('Savings tiles', () => {
  const vehicle = resolveVehicle(DEFAULT_INSIGHT_SETTINGS, 'Y')
  const s = {
    car_id: 1, from: null, to: null, distance_km: 1609.344, ev_kwh: 300, ev_cost: 40, uncosted_kwh: 12, ev_cost_complete: false,
    petrol_litres: 4 * 3.785411784 * 20, petrol_cost: 240, saved: 200, ev_co2_kg: 120, petrol_co2_kg: 711, co2_saved_kg: 591,
    petrol_co2_kg_per_l: 2.348,
    fuel: { vehicle, price_source: 'eia', grade: 'regular', area: 'NUS', avg_price_per_l: 0.8, eia_km: 1609.344, fallback_km: 0, fx: null },
    settings: DEFAULT_INSIGHT_SETTINGS,
  } as Savings
  it('marks incomplete costs and shows gallons with miles', () => {
    const qc = new QueryClient()
    const html = renderToStaticMarkup(
      createElement(QueryClientProvider, { client: qc }, createElement(SavingsTiles, { s, units: { ...DEFAULT_UNITS, length: 'mi' } })),
    )
    expect(html).toContain('Saved vs. gas')
    expect(html).toContain('Incomplete')
    expect(html).toContain('12 kWh charged without a price')
    expect(html).toContain('>gal<')
    expect(html).toContain('Avg gas price (EIA)')
    expect(html).toContain('/gal')
    expect(html).toContain('Midsize SUV (V6)')
    const complete = renderToStaticMarkup(
      createElement(QueryClientProvider, { client: qc }, createElement(SavingsTiles, { s: { ...s, ev_cost_complete: true }, units: DEFAULT_UNITS })),
    )
    expect(complete).not.toContain('Incomplete')
    expect(complete).toContain('>L<')
  })
})
