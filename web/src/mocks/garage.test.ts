// Garage mocks (#55): the second demo car and the combined stats, through the real API client.
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { setupServer } from 'msw/node'
import { api, ApiError } from '@/api/client'
import { car, car2, cars, charges, charges2, drives, drives2 } from './data'
import { makeGarageHandlers } from './garage'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeGarageHandlers(`${ORIGIN}/api/v1`))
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

describe('second demo car', () => {
  it('is fake, deterministic and derived from car 1', () => {
    expect(cars.map((c) => c.id)).toEqual([1, 2])
    expect(car2).toMatchObject({ name: 'Juniper', model: 'Y', vin: '***********000001', nickname: "Jim's", label: "Jim's" })
    expect(car).toMatchObject({ nickname: null, label: car.name })
    expect(drives2.length).toBeGreaterThan(0)
    expect(drives2.length).toBeLessThan(drives.length)
    expect(charges2.length).toBeLessThan(charges.length)
    const d = drives2[0].summary
    const base = drives.find((x) => x.summary.id === d.id - 100_000)!.summary
    expect(d.car_id).toBe(2)
    expect(d.distance_km).toBeCloseTo((base.distance_km ?? 0) * 0.85, 1)
  })
})

describe('garage endpoints', () => {
  it('combined summary equals the sum of the per-car summaries', async () => {
    const g = await api.garageSummary()
    expect(g.car_ids).toEqual([1, 2])
    expect(g.cars.map((c) => c.car_id)).toEqual([1, 2])
    const sum = (f: (c: (typeof g.cars)[number]) => number) => g.cars.reduce((a, c) => a + f(c), 0)
    expect(g.lifetime.drives).toBe(sum((c) => c.lifetime.drives))
    expect(g.lifetime.distance_km).toBeCloseTo(sum((c) => c.lifetime.distance_km), 0)
    expect(g.last_30d.drives).toBe(sum((c) => c.last_30d.drives))
    expect(g.last_30d.distance_km).toBeCloseTo(sum((c) => c.last_30d.distance_km), 0)
    // the per-car numbers match the per-car endpoint's lists
    expect(g.cars[1].lifetime.drives).toBe(drives2.length)
    expect(g.cars[0].lifetime.charges).toBe(charges.length)
  })

  it('respects car_ids and rejects unknown or malformed ones', async () => {
    const only2 = await api.garageSummary([2])
    expect(only2.car_ids).toEqual([2])
    expect(only2.lifetime.drives).toBe(drives2.length)
    await expect(api.garageSummary([99])).rejects.toMatchObject({ status: 404 })
    await expect(api.garageDriveStats({ car_ids: [1, 99] })).rejects.toBeInstanceOf(ApiError)
  })

  it('combined drive and charge stats equal the sum of by_car', async () => {
    const d = await api.garageDriveStats({ bucket: 'month' })
    expect(d.by_car.map((c) => c.car_id)).toEqual([1, 2])
    expect(d.totals.drives).toBe(d.by_car.reduce((a, c) => a + c.drives, 0))
    expect(d.totals.distance_km).toBeCloseTo(d.by_car.reduce((a, c) => a + c.distance_km, 0), 0)
    expect(d.buckets.reduce((a, b) => a + b.drives, 0)).toBe(d.totals.drives)
    const c = await api.garageChargeStats({ bucket: 'month' })
    expect(c.totals.sessions).toBe(c.by_car.reduce((a, x) => a + x.sessions, 0))
    expect(c.totals.energy_added_kwh).toBeCloseTo(c.by_car.reduce((a, x) => a + x.energy_added_kwh, 0), 0)
  })
})

describe('PUT /cars/:id/profile', () => {
  it('updates nickname, note and label; empty strings clear them', async () => {
    const r = await api.putCarProfile(1, { nickname: '  Gizmo ', note: 'Weekend car' })
    expect(r).toMatchObject({ nickname: 'Gizmo', note: 'Weekend car', label: 'Gizmo' })
    expect(car.label).toBe('Gizmo')
    const back = await api.putCarProfile(1, { nickname: '', note: '' })
    expect(back).toMatchObject({ nickname: null, note: null, label: car.name })
  })

  it('validates lengths and control characters', async () => {
    await expect(api.putCarProfile(1, { nickname: 'x'.repeat(41), note: null })).rejects.toMatchObject({ status: 400 })
    await expect(api.putCarProfile(1, { nickname: null, note: 'x'.repeat(501) })).rejects.toMatchObject({ status: 400 })
    await expect(api.putCarProfile(1, { nickname: 'a\nb', note: null })).rejects.toMatchObject({ status: 400 })
    await expect(api.putCarProfile(1, { nickname: null, note: 'line one\nline two' })).resolves.toMatchObject({ note: 'line one\nline two' })
    await api.putCarProfile(1, { nickname: null, note: null })
    await expect(api.putCarProfile(9, { nickname: null, note: null })).rejects.toMatchObject({ status: 404 })
  })
})
