// Exercises the Tesla Fleet MSW handlers through the real API client (msw/node intercepts fetch).
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { setupServer } from 'msw/node'
import { api } from '@/api/client'
import { charges } from './data'
import { makeFleetHandlers } from './fleet'
import { setMockUiSecrets } from './control'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeFleetHandlers(`${ORIGIN}/api/v1`))
const realFetch = globalThis.fetch

beforeAll(() => {
  setMockUiSecrets(true) // these tests save keys: the APERTURE_ALLOW_UI_SECRETS opt-in (#54)
  server.listen({ onUnhandledFrame: 'error' })
  const intercepted = globalThis.fetch
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) =>
    intercepted(typeof input === 'string' && input.startsWith('/') ? `${ORIGIN}${input}` : input, init)) as typeof fetch
})
afterAll(() => {
  setMockUiSecrets(null)
  globalThis.fetch = realFetch
  server.close()
})

describe('Tesla Fleet mocks', () => {
  it('starts on Teslemetry with a masked token and applies bills to Supercharger sessions', async () => {
    const s = await api.teslaFleet()
    expect(s.provider).toBe('teslemetry')
    expect(s.token).toEqual({ configured: true, source: 'env', last4: null })
    expect(s.providers.map((p) => p.id)).toEqual(['none', 'myteslamate', 'teslemetry', 'tesla_na', 'tesla_eu', 'tesla_cn'])
    const { items } = await api.teslaSessions({ limit: 10 })
    expect(items.length).toBeGreaterThanOrEqual(3)
    expect(items.length).toBeLessThanOrEqual(10)
    expect(new Set(items.map((x) => x.status))).toContain('applied')
    const applied = charges.find((c) => c.summary.cost_source === 'tesla')!.summary
    expect(applied.tesla_bill?.status).toBe('applied')
    expect(applied.cost).toBe(applied.tesla_bill?.total)
    expect(charges.some((c) => c.summary.tesla_bill?.status === 'skipped_manual' && c.summary.cost_source === 'manual')).toBe(true)
  })

  it('import off restores the previous costs; test and sync work', async () => {
    await api.updateTeslaFleet({ import_charging: false })
    expect(charges.some((c) => c.summary.cost_source === 'tesla')).toBe(false)
    await api.updateTeslaFleet({ import_charging: true })
    expect(charges.some((c) => c.summary.cost_source === 'tesla')).toBe(true)
    await expect(api.testTeslaFleet()).resolves.toMatchObject({ ok: true, vehicles: 1, matched_cars: 1 })
    await expect(api.syncTeslaFleet()).resolves.toMatchObject({ running: true })
    await expect(api.updateTeslaFleet({ daily_call_cap: 3 })).rejects.toMatchObject({ status: 400 })
    await expect(api.updateTeslaFleet({ provider: 'none', token: 'abcdefghijk' })).rejects.toMatchObject({ status: 400 })
  })

  it('FSD: segments lie inside the drive and add up to the FSD distance', async () => {
    const f = await api.fsdSummary(1)
    expect(f.available).toBe(true)
    expect(f.months.length).toBeGreaterThanOrEqual(2)
    const d = f.drives.find((x) => x.fsd_km > 0)!
    const fsd = await api.driveFsd(d.drive_id)
    expect(fsd.available).toBe(true)
    expect(fsd.fsd_km).toBeCloseTo(d.fsd_km)
    expect(fsd.segments.length).toBe(fsd.increments)
    const drive = (await (await import('./data')).driveDetail(d.drive_id))!
    const [t0, t1] = [drive.path[0][2], drive.path[drive.path.length - 1][2]]
    for (const s of fsd.segments) {
      expect(s.start_ms).toBeGreaterThanOrEqual(t0)
      expect(s.end_ms).toBeLessThanOrEqual(t1)
      expect(s.end_ms).toBeGreaterThan(s.start_ms)
    }
    const old = await api.driveFsd(1)
    expect(old.available).toBe(false)
  })
})
