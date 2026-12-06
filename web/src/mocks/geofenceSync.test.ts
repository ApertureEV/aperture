// Geofence sync in the mocks (docs/API.md "Data source: MyTeslaMate" → Geofences), through the real API client
// against the full MSW handler set (msw/node intercepts fetch). Fake data only.
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { setupServer } from 'msw/node'
import { api } from '@/api/client'
import type { Geofence, GeofenceSync } from '@/api/types'
import { isLocked, showApertureOnlyBadge } from '@/lib/geofenceSync'
import { handlers } from './handlers'
import { charges } from './data'
import { resetMockGeofenceOrigins } from './geofenceSync'
import { setMockGeofenceSync, setMockSource } from './mirror'

// The handler set includes the live SSE stream, which msw only builds where EventSource exists (never used here);
// its paths are relative, which msw resolves against `location` (the fake origin below).
vi.hoisted(() => {
  const g = globalThis as { EventSource?: unknown; location?: unknown }
  g.EventSource ??= class {}
  g.location ??= new URL('http://aperture.test/')
})

const ORIGIN = 'http://aperture.test'
const server = setupServer(...handlers)
const realFetch = globalThis.fetch

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
  const intercepted = globalThis.fetch
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) =>
    intercepted(typeof input === 'string' && input.startsWith('/') ? `${ORIGIN}${input}` : input, init)) as typeof fetch
})
afterEach(() => {
  setMockSource(null)
  setMockGeofenceSync(null)
  resetMockGeofenceOrigins()
})
afterAll(() => {
  globalThis.fetch = realFetch
  server.close()
})

function mode(sync: GeofenceSync | null) {
  setMockSource(sync == null ? 'teslamate' : 'mirror')
  setMockGeofenceSync(sync)
}
const byOrigin = (list: Geofence[], origin: Geofence['origin']) => list.filter((g) => g.origin === origin)
const input = (g: Geofence) => ({
  name: g.name, latitude: g.latitude, longitude: g.longitude, radius: g.radius,
  billing_type: g.billing_type, cost_per_unit: g.cost_per_unit, session_fee: g.session_fee,
})

describe('geofence sync mocks', () => {
  it('MirrorStatus.geofences: null for TeslaMate, aperture_only by default in a mirror, else the switch', async () => {
    mode(null)
    expect((await api.mirror()).geofences).toBeNull()
    setMockSource('mirror')
    expect((await api.mirror()).geofences).toBe('aperture_only')
    setMockGeofenceSync('synced_read_only')
    expect((await api.mirror()).geofences).toBe('synced_read_only')
  })

  it('origins: all TeslaMate in teslamate mode, all Aperture-only in aperture_only, mixed when synced', async () => {
    mode(null)
    const tm = await api.geofences()
    expect(tm.length).toBeGreaterThan(1)
    expect(byOrigin(tm, 'teslamate')).toHaveLength(tm.length)
    mode('aperture_only')
    expect(byOrigin(await api.geofences(), 'aperture')).toHaveLength(tm.length)
    mode('synced')
    const synced = await api.geofences()
    expect(byOrigin(synced, 'aperture').length).toBeGreaterThanOrEqual(1)
    expect(byOrigin(synced, 'teslamate').length).toBeGreaterThanOrEqual(1)
  })

  it('synced_read_only: TeslaMate geofences refuse edits (409), Aperture-only ones stay editable, new ones are Aperture-only', async () => {
    mode('synced_read_only')
    const list = await api.geofences()
    const tm = byOrigin(list, 'teslamate')[0]
    const ap = byOrigin(list, 'aperture')[0]
    await expect(api.updateGeofence(tm.id, { ...input(tm), name: 'Renamed' })).rejects.toMatchObject({ status: 409, code: 'geofences_read_only' })
    await expect(api.deleteGeofence(tm.id)).rejects.toMatchObject({ status: 409, code: 'geofences_read_only' })
    expect((await api.geofences()).find((g) => g.id === tm.id)?.name).toBe(tm.name)
    const edited = await api.updateGeofence(ap.id, { ...input(ap), name: `${ap.name} (edited)` })
    expect(edited).toMatchObject({ id: ap.id, origin: 'aperture', name: `${ap.name} (edited)` })
    await api.updateGeofence(ap.id, input(ap))
    const created = await api.createGeofence({ name: 'Demo Gym', latitude: 37.7801, longitude: -122.4101, radius: 80, billing_type: 'per_kwh', cost_per_unit: null, session_fee: null })
    expect(created.origin).toBe('aperture')
    await api.deleteGeofence(created.id)
  })

  it('copy to TeslaMate: refused unless synced; adopts a new id and moves its sessions', async () => {
    mode('aperture_only')
    const first = (await api.geofences())[0]
    await expect(api.copyGeofenceToTeslaMate(first.id)).rejects.toMatchObject({ status: 409, code: 'geofence_sync_unavailable' })
    mode('synced_read_only')
    const ro = byOrigin(await api.geofences(), 'aperture')[0]
    await expect(api.copyGeofenceToTeslaMate(ro.id)).rejects.toMatchObject({ status: 409, code: 'geofences_read_only' })

    mode('synced')
    const list = await api.geofences()
    await expect(api.copyGeofenceToTeslaMate(byOrigin(list, 'teslamate')[0].id)).rejects.toMatchObject({ status: 409, code: 'already_in_teslamate' })
    const ap = byOrigin(list, 'aperture')[0]
    const sessions = charges.filter((c) => c.summary.place.geofence_id === ap.id).length
    const copied = await api.copyGeofenceToTeslaMate(ap.id)
    expect(copied.origin).toBe('teslamate')
    expect(copied.name).toBe(ap.name)
    expect(copied.id).not.toBe(ap.id)
    expect(charges.filter((c) => c.summary.place.geofence_id === copied.id)).toHaveLength(sessions)
    expect(charges.some((c) => c.summary.place.geofence_id === ap.id)).toBe(false)
    expect((await api.geofences()).some((g) => g.id === ap.id)).toBe(false)
  })

  it('page rules: locked only for saved TeslaMate geofences in synced_read_only; the badge only in synced modes', () => {
    expect(isLocked('synced_read_only', { id: 1, origin: 'teslamate' })).toBe(true)
    expect(isLocked('synced_read_only', { id: 1, origin: 'aperture' })).toBe(false)
    expect(isLocked('synced_read_only', { origin: undefined })).toBe(false)
    expect(isLocked('synced', { id: 1, origin: 'teslamate' })).toBe(false)
    expect(showApertureOnlyBadge('synced', { origin: 'aperture' })).toBe(true)
    expect(showApertureOnlyBadge('synced_read_only', { origin: 'aperture' })).toBe(true)
    expect(showApertureOnlyBadge('aperture_only', { origin: 'aperture' })).toBe(false)
    expect(showApertureOnlyBadge(null, { origin: 'teslamate' })).toBe(false)
  })
})
