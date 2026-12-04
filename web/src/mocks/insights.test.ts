// Exercises the MSW handlers through the real API client (msw/node intercepts fetch).
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { setupServer } from 'msw/node'
import { api, ApiError } from '@/api/client'
import { insightSettings, makeInsightHandlers } from './insights'
import { setMockUiSecrets } from './control'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeInsightHandlers(`${ORIGIN}/api/v1`)) // the full set includes an SSE handler Node can't construct
const realFetch = globalThis.fetch

beforeAll(() => {
  setMockUiSecrets(true) // these tests save keys: the APERTURE_ALLOW_UI_SECRETS opt-in (#54)
  server.listen({ onUnhandledFrame: 'error' })
  // The client uses same-origin relative URLs; give Node an origin.
  const intercepted = globalThis.fetch
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) =>
    intercepted(typeof input === 'string' && input.startsWith('/') ? `${ORIGIN}${input}` : input, init)) as typeof fetch
})
afterAll(() => {
  setMockUiSecrets(null)
  globalThis.fetch = realFetch
  server.close()
})

describe('insights mocks', () => {
  it('trips are newest first, qualify by the rules and expand into a detail', async () => {
    const { items } = await api.trips(1, {})
    expect(items.length).toBeGreaterThan(0)
    for (let i = 1; i < items.length; i++) expect(Date.parse(items[i - 1].start_date)).toBeGreaterThanOrEqual(Date.parse(items[i].start_date))
    for (const t of items) expect(t.dc_stops > 0 || t.distance_km > insightSettings.trip_min_km).toBe(true)
    const d = await api.trip(items[0].id)
    expect(d.legs.filter((l) => l.kind === 'drive')).toHaveLength(items[0].drives)
    expect(d.path.length).toBeGreaterThan(1)
    expect(d.path.length).toBeLessThanOrEqual(3000)
    await expect(api.trip(999_999)).rejects.toMatchObject({ status: 404 })
  })

  it('battery, energy, savings and recap have the contract shape', async () => {
    const b = await api.battery(1)
    expect(b.health_pct).toBeGreaterThan(90)
    expect(b.health_pct).toBeLessThanOrEqual(100)
    const e = await api.energyBreakdown(1, {})
    expect(e.charging_loss_kwh).toBeCloseTo(e.charged_kwh - e.added_kwh, 1)
    expect(e.idle_awake_kwh + e.idle_asleep_kwh).toBeCloseTo(e.idle_kwh, 1)
    const s = await api.savings(1, {})
    expect(s.saved).toBeCloseTo(s.petrol_cost - (s.ev_cost ?? 0), 1)
    const r = await api.recap(1, { year: new Date().getUTCFullYear() })
    expect(r.buckets).toHaveLength(12)
    await expect(api.recap(1, { month: '2026-13' })).rejects.toBeInstanceOf(ApiError)
  })

  it('validates insight settings', async () => {
    await expect(api.updateInsightSettings({ trip_gap_hours: 100 })).rejects.toMatchObject({ status: 400 })
    const s = await api.updateInsightSettings({ trip_gap_hours: 6 })
    expect(s.trip_gap_hours).toBe(6)
    await api.updateInsightSettings({ trip_gap_hours: 4 })
    await expect(api.updateInsightSettings({ eia_area: 'MARS' as never })).rejects.toMatchObject({ status: 400 })
    await expect(api.updateInsightSettings({ vehicle_mode: 'class', vehicle_class: null })).rejects.toMatchObject({ status: 400 })
  })

  it('fuel: comparison vehicle, write-only EIA key and EIA-priced savings', async () => {
    const f0 = await api.fuel(1)
    expect(f0.vehicle?.class_id).toBe('midsize_sedan_v6')
    expect(f0.eia.enabled).toBe(false)
    expect(f0.ecb.enabled).toBe(false)
    expect(f0.price.source).toBe('manual')
    await expect(api.updateFuel({ eia_api_key: 'no' })).rejects.toMatchObject({ status: 400 })
    const f1 = await api.updateFuel({ eia_api_key: 'eia_test_xxxxxxxxxxxx' })
    expect(JSON.stringify(f1)).not.toContain('eia_test')
    expect(f1.eia.key).toMatchObject({ configured: true, last4: null })
    const manual = await api.savings(1, {})
    expect(manual.fuel.price_source).toBe('manual')
    expect(manual.fuel.avg_price_per_l).toBeCloseTo(insightSettings.petrol_price_per_l, 6)
    await api.updateInsightSettings({ eia_enabled: true, fuel_price_source: 'eia' })
    const eia = await api.savings(1, {})
    expect(eia.fuel.price_source).toBe('eia')
    expect(eia.fuel.eia_km).toBeCloseTo(eia.distance_km, 1)
    expect(eia.saved).toBeCloseTo(eia.petrol_cost - (eia.ev_cost ?? 0), 1)
    expect((await api.fuel(1)).eia.latest).not.toBeNull()
    await api.updateInsightSettings({ eia_enabled: false, fuel_price_source: 'manual' })
    await api.updateFuel({ clear_eia_key: true })
  })
})

describe('notifications mocks', () => {
  it('never return the URL or token, only the host (no last4, #54)', async () => {
    const before = await api.notifications()
    expect(before.target.configured).toBe(false)
    await expect(api.testNotifications()).rejects.toMatchObject({ code: 'notify_not_configured' })
    const url = 'http://ntfy/very-secret-topic-123'
    const after = await api.updateNotifications({ url, token: 'tk_xxxxxxxxxxxx' })
    const text = JSON.stringify(after)
    expect(text).not.toContain('very-secret-topic')
    expect(text).not.toContain('tk_xxxxxxxx')
    expect(after.target).toMatchObject({ configured: true, host: 'ntfy', source: 'settings' })
    expect(after.token.last4).toBeNull()
    expect(after.enabled).toBe(true)
    expect((await api.testNotifications()).ok).toBe(true)
  })

  it('rejects bad URLs without echoing them', async () => {
    const err = await api.updateNotifications({ url: 'http://u:p@ntfy/leak-me' }).catch((e: ApiError) => e)
    expect(err).toBeInstanceOf(ApiError)
    expect((err as ApiError).status).toBe(400)
    expect((err as ApiError).message).not.toContain('leak-me')
  })

  it('blocks public internet targets with egress_blocked', async () => {
    const err = await api.updateNotifications({ url: 'https://ntfy.sh/leak-me' }).catch((e: ApiError) => e)
    expect(err).toMatchObject({ status: 400, code: 'egress_blocked' })
    expect((err as ApiError).message).not.toContain('leak-me')
    expect((await api.notifications()).target.host).toBe('ntfy')
  })
})
