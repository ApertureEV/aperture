// MSW mocks for the mirror data source (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)").
// Dev/demo only: nothing here contacts MyTeslaMate or any TeslaMateApi. Fake host only.
//
// Mock switch, remembered for the tab session (like ?mockControl / ?mockViewOnlyLocked):
//   ?mockSource=teslamate     → TeslaMate's own database (default)
//   ?mockSource=unconfigured  → first run: GET /setup says "unconfigured", the onboarding shows; saving a
//                               MyTeslaMate connection switches to "importing"
//   ?mockSource=mirror        → MyTeslaMate mirror, history fully imported (saved in Settings)
//   ?mockSource=importing     → MyTeslaMate mirror, first import still running (the banner shows)
// Geofence sync in mirror modes (docs/API.md "Data source: MyTeslaMate" → Geofences), also remembered:
//   ?mockGeofences=aperture_only     → the TeslaMateApi has no geofence endpoints (default; today's TeslaMateApi)
//   ?mockGeofences=synced            → geofences synced with TeslaMate, writes allowed
//   ?mockGeofences=synced_read_only  → synced, but writes are off upstream (ENABLE_GEOFENCE_WRITES)
// The connection test accepts any password except "wrong-password" (401).
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type { DataSource, GeofenceSync, MirrorConfigInput, MirrorProvider, MirrorStatus, MirrorTestResult, SetupStatus } from '@/api/types'
import { checkMirrorUrl } from '@/lib/mirror'
import { param } from './auth'
import { mockEncryption, mockInternet, mockViewOnly } from './control'
import { charges, drives } from './data'

export type MockSourceMode = 'teslamate' | 'unconfigured' | 'mirror' | 'importing'
export const MOCK_SOURCE_KEY = 'aperture.mockSource'
export const MOCK_TMAPI_HOST = 'demo.api.myteslamate.com'

/** Test hook: overrides the URL/session switch (null = use the switch). */
let forced: MockSourceMode | null = null
/** Set by saving / disconnecting in the mock (beats the URL switch until the next setMockSource). */
let runtime: MockSourceMode | null = null
export function setMockSource(mode: MockSourceMode | null) {
  forced = mode
  runtime = null
  resetMockMirror()
}
function switchTo(mode: MockSourceMode) {
  if (forced) forced = mode
  runtime = mode
  try {
    window.sessionStorage.setItem(MOCK_SOURCE_KEY, mode)
  } catch {
    /* node tests */
  }
}

export function mockSourceMode(): MockSourceMode {
  if (forced) return forced
  if (runtime) return runtime
  const v = param('mockSource', MOCK_SOURCE_KEY)
  return v === 'mirror' || v === 'importing' || v === 'unconfigured' ? v : 'teslamate'
}
const mirrorMode = (m = mockSourceMode()) => m === 'mirror' || m === 'importing'
export const mockSource = (): DataSource => (mirrorMode() ? 'teslamateapi' : 'teslamate')

export const MOCK_GEOFENCES_KEY = 'aperture.mockGeofences'
/** Test hook: overrides the ?mockGeofences switch (null = use the switch). */
let forcedGeofences: GeofenceSync | null = null
export function setMockGeofenceSync(mode: GeofenceSync | null) {
  forcedGeofences = mode
}
/** `MirrorStatus.geofences`: null in "teslamate" mode, else the switch (default "aperture_only"). */
export function mockGeofenceSync(mode = mockSourceMode()): GeofenceSync | null {
  if (!mirrorMode(mode)) return null
  if (forcedGeofences) return forcedGeofences
  const v = param('mockGeofences', MOCK_GEOFENCES_KEY)
  return v === 'synced' || v === 'synced_read_only' ? v : 'aperture_only'
}

/** The connection saved in the mock (the default demo one until the onboarding saves another). */
const saved = { host: MOCK_TMAPI_HOST, user: 'demo' as string | null, last4: 'x7Qe', auth: 'basic' as 'basic' | 'bearer' }

// ---- state: the import advances on its own (≈ 2 drives/s) and by 300 details per "Sync now", like the backend's per-run cap.
const IMPORT = { drives: 3000, charges: 820, startDrives: 1234, startCharges: 310 }
const RUN_CAP = 300
const SYNC_MS = 2_500
const state = { startedAt: 0, extra: 0, syncUntil: 0, lastSyncAt: 0 }

export function resetMockMirror() {
  Object.assign(state, { startedAt: 0, extra: 0, syncUntil: 0, lastSyncAt: 0 })
  Object.assign(saved, { host: MOCK_TMAPI_HOST, user: 'demo', last4: 'x7Qe', auth: 'basic' })
}

const providerOfHost = (h: string): MirrorProvider => (h.endsWith('.api.myteslamate.com') ? 'myteslamate' : 'teslamateapi')

const iso = (t: number) => new Date(t).toISOString()

export function mirrorStatus(now = Date.now()): MirrorStatus {
  const mode = mockSourceMode()
  if (!mirrorMode(mode))
    return {
      source: 'teslamate', host: null, auth: null, token_last4: null, reachable: null, blocked_reason: null, syncing: false,
      last_sync_at: null, last_success_at: null, last_error: null, live_polled_at: null,
      counts: { cars: 0, drives: 0, drives_with_path: 0, charges: 0, charges_with_curve: 0, updates: 0 }, backfill_complete: true,
      config_source: null, provider: null, user: null, geofences: null,
    }
  state.startedAt ||= now
  state.lastSyncAt ||= now - 3 * 60_000
  const net = mockInternet()
  let counts: MirrorStatus['counts']
  if (mode === 'importing') {
    const done = Math.min(IMPORT.drives, IMPORT.startDrives + state.extra + Math.floor((now - state.startedAt) / 500))
    const ratio = done / IMPORT.drives
    const curves = Math.min(IMPORT.charges, Math.max(IMPORT.startCharges, Math.round(IMPORT.charges * ratio)))
    counts = { cars: 1, drives: IMPORT.drives, drives_with_path: done, charges: IMPORT.charges, charges_with_curve: curves, updates: 14 }
  } else {
    counts = { cars: 1, drives: drives.length, drives_with_path: drives.length, charges: charges.length, charges_with_curve: charges.length, updates: 14 }
  }
  const syncing = net && now < state.syncUntil
  return {
    source: 'teslamateapi',
    host: saved.host,
    auth: saved.auth,
    token_last4: null, // never part of a secret (#54)
    reachable: net,
    blocked_reason: net ? null : 'Ultra Secure Mode is on: internet access is off',
    syncing,
    last_sync_at: iso(state.lastSyncAt),
    last_success_at: net ? iso(state.lastSyncAt) : iso(state.lastSyncAt - 3600_000),
    last_error: null,
    live_polled_at: net ? iso(now - 12_000) : null,
    counts,
    backfill_complete: counts.drives_with_path >= counts.drives && counts.charges_with_curve >= counts.charges,
    config_source: 'settings',
    provider: providerOfHost(saved.host),
    user: saved.auth === 'basic' ? saved.user : null,
    geofences: mockGeofenceSync(mode),
  }
}

type Err = { error: { code: string; message: string } }
const e = (code: string, message: string): Err => ({ error: { code, message } })

/** GET /setup. */
export function mockSetup(): SetupStatus {
  const mode = mockSourceMode()
  const st = mode === 'teslamate' ? 'teslamate' : mode === 'unconfigured' ? 'unconfigured' : providerOfHost(saved.host)
  return { state: st, can_configure_mirror: mode !== 'teslamate', encryption: mockEncryption().at_rest, view_only: mockViewOnly() }
}

/** POST /mirror/test: invalid URL → 400; "wrong-password" → 401 upstream; internet off → blocked (MyTeslaMate only). */
export function mockTestMirror(b: Partial<MirrorConfigInput> | null): [number, MirrorTestResult | Err] {
  const u = checkMirrorUrl(b?.url ?? '')
  const provider = u.provider
  if (!u.ok || !provider) return [400, e('invalid_request', u.error ?? 'url: required')]
  if (!b?.token || b.token.length < 8 || b.token.includes(' ')) return [400, e('invalid_request', 'token: at least 8 characters, no spaces')]
  const fail = (error_code: MirrorTestResult['error_code'], error: string): [number, MirrorTestResult] => [
    200,
    { ok: false, provider, cars: [], units: null, error, error_code },
  ]
  if (provider === 'myteslamate' && !mockInternet()) return fail('blocked', `Internet access is off (Ultra Secure Mode): Aperture cannot reach ${u.host}.`)
  if (b.token === 'wrong-password') return fail('unauthorized', 'The login or password was not accepted (HTTP 401). Check them in MyTeslaMate and try again.')
  return [200, { ok: true, provider, cars: [{ id: 1, name: 'Demo' }], units: { length: 'mi', temperature: 'F' }, error: null, error_code: null }]
}

/** PUT /mirror/config: the test first, 409 mirror_not_empty for another instance without reset; switches to "importing". */
export function mockSaveMirrorConfig(b: Partial<MirrorConfigInput> | null, now = Date.now()): [number, MirrorStatus | Err] {
  const mode = mockSourceMode()
  if (mode === 'teslamate') return [409, e('teslamate_mode', 'Aperture reads TeslaMate’s database (DATABASE_*); that can’t be changed here')]
  if (mockViewOnly()) return [403, e('view_only', 'Aperture is in View-only mode; nothing can be changed')]
  const [code, r] = mockTestMirror(b)
  if (code !== 200) return [code, r as Err]
  const t = r as MirrorTestResult
  if (!t.ok) return [400, e('mirror_test_failed', t.error ?? 'The connection test failed')]
  if (!mockEncryption().at_rest) return [409, e('encryption_key_missing', 'Saving keys in Settings needs a master key (encryption at rest).')]
  const host = checkMirrorUrl(b?.url ?? '').host ?? ''
  if (mirrorMode(mode) && host !== saved.host && !b?.reset)
    return [409, e('mirror_not_empty', `Aperture holds data imported from ${saved.host}. Resend with "reset": true to replace it.`)]
  const fresh = mode === 'unconfigured' || host !== saved.host
  const auth = t.provider === 'myteslamate' ? 'basic' : (b?.auth ?? 'basic')
  Object.assign(saved, { host, auth, user: auth === 'basic' ? b?.user || host.split('.')[0] : null, last4: (b?.token ?? '').slice(-4) })
  if (fresh) {
    Object.assign(state, { startedAt: now, extra: 0, syncUntil: now + SYNC_MS, lastSyncAt: now })
    switchTo('importing')
  }
  return [200, mirrorStatus(now)]
}

/** DELETE /mirror/config: back to the first-run state (a real backend keeps the imported data). */
export function mockDeleteMirrorConfig(now = Date.now()): [number, MirrorStatus | Err] {
  if (!mirrorMode()) return [409, e('not_found', 'No mirror connection is saved')]
  if (mockViewOnly()) return [403, e('view_only', 'Aperture is in View-only mode; nothing can be changed')]
  switchTo('unconfigured')
  return [200, mirrorStatus(now)]
}


/** POST /mirror/sync: 404 in "teslamate" mode, 409 busy while a run is active, else 202. */
export function mockMirrorSync(now = Date.now()): [number, MirrorStatus | { error: { code: string; message: string } }] {
  if (!mirrorMode()) return [404, { error: { code: 'not_found', message: 'Not found' } }]
  if (now < state.syncUntil) return [409, { error: { code: 'busy', message: 'A sync is already running' } }]
  mirrorStatus(now) // initialise the clock
  state.lastSyncAt = now
  if (mockInternet()) {
    state.syncUntil = now + SYNC_MS
    if (mockSourceMode() === 'importing') state.extra += RUN_CAP
  }
  return [202, mirrorStatus(now)]
}

const latency = () => delay(120 + Math.random() * 200)

const csrf = (request: Request) =>
  request.headers.get('X-Aperture') !== '1' ? HttpResponse.json(e('csrf', 'Missing X-Aperture header'), { status: 403 }) : null
async function body<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T
  } catch {
    return null
  }
}

export const makeMirrorHandlers = (API = API_BASE) => [
  http.get(`${API}/setup`, async () => {
    await latency()
    return HttpResponse.json(mockSetup())
  }),
  http.post(`${API}/mirror/test`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await delay(400 + Math.random() * 400)
    const [status, r] = mockTestMirror(await body<MirrorConfigInput>(request))
    return HttpResponse.json(r, { status })
  }),
  http.put(`${API}/mirror/config`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await latency()
    const [status, r] = mockSaveMirrorConfig(await body<MirrorConfigInput>(request))
    return HttpResponse.json(r, { status })
  }),
  http.delete(`${API}/mirror/config`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await latency()
    const [status, r] = mockDeleteMirrorConfig()
    return HttpResponse.json(r, { status })
  }),

  http.get(`${API}/mirror`, async () => {
    await latency()
    return HttpResponse.json(mirrorStatus())
  }),
  http.post(`${API}/mirror/sync`, async ({ request }) => {
    const bad = csrf(request)
    if (bad) return bad
    await latency()
    const [status, body] = mockMirrorSync()
    return HttpResponse.json(body, { status })
  }),
]

export const mirrorHandlers = makeMirrorHandlers()
