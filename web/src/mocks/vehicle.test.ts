// Exercises the vehicle MSW handlers through the real API client (msw/node intercepts fetch).
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { setupServer } from 'msw/node'
import { api } from '@/api/client'
import { makeVehicleHandlers, vehicleSettings } from './vehicle'
import { makeInsightHandlers } from './insights'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeVehicleHandlers(`${ORIGIN}/api/v1`), ...makeInsightHandlers(`${ORIGIN}/api/v1`))
const realFetch = globalThis.fetch

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
  const intercepted = globalThis.fetch
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) =>
    intercepted(typeof input === 'string' && input.startsWith('/') ? `${ORIGIN}${input}` : input, init)) as typeof fetch
})
afterAll(() => {
  globalThis.fetch = realFetch
  server.close()
})

describe('vehicle mocks', () => {
  it('report has the contract shape and only the masked VIN', async () => {
    const r = await api.vehicle(1)
    expect(r.profile.vin_masked).toBe('***********000000')
    expect(JSON.stringify(r)).not.toMatch(/5YJ3E1E[AB]\d/)
    expect(r.profile.spec?.usable_kwh).toBeGreaterThan(0)
    expect(r.battery.basis).toBe('nominal')
    expect(r.advice.daily_limit_pct).toBe(80)
    expect(r.warranty?.battery.years).toBe(8)
    expect(r.charging_curve.slow.length).toBeLessThanOrEqual(20)
    expect(r.profile.nhtsa).toBeNull()
    await expect(api.vehicle(99)).rejects.toMatchObject({ status: 404 })
  })

  it('battery health uses the nominal capacity', async () => {
    const b = await api.battery(1)
    expect(b.basis).toBe('nominal')
    expect(b.nominal_capacity_kwh).toBe(77)
    expect(b.health_pct).toBeLessThanOrEqual(100)
  })

  it('NHTSA toggles are off by default and gate recalls', async () => {
    expect(await api.vehicleSettings()).toEqual({ nhtsa_vin_decode: false, nhtsa_recalls: false })
    const off = await api.recalls(1)
    expect(off.enabled).toBe(false)
    expect(off.items).toEqual([])
    await api.updateVehicleSettings({ nhtsa_recalls: true, nhtsa_vin_decode: true })
    const on = await api.recalls(1)
    expect(on.items.length).toBeGreaterThan(0)
    for (let i = 1; i < on.items.length; i++) expect(on.items[i - 1].report_date! >= on.items[i].report_date!).toBe(true)
    expect((await api.vehicle(1)).profile.nhtsa?.cross_check.every((c) => c.agree)).toBe(true)
    Object.assign(vehicleSettings, { nhtsa_recalls: false, nhtsa_vin_decode: false })
  })

  it('delivery date override', async () => {
    await expect(api.updateVehicle(1, { delivery_date: '2021-02-30' })).rejects.toMatchObject({ status: 400 })
    const r = await api.updateVehicle(1, { delivery_date: '2021-03-15' })
    expect(r.warranty?.delivery_source).toBe('override')
    expect(r.warranty?.battery.ends_on).toBe('2029-03-15')
    const back = await api.updateVehicle(1, { delivery_date: null })
    expect(back.warranty?.delivery_source).toBe('teslamate')
  })
})
