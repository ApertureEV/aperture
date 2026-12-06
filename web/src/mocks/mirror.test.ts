// Exercises the mirror MSW handlers and "Sync now" through the real API client (msw/node intercepts fetch).
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { setupServer } from 'msw/node'
import { MutationObserver, QueryClient } from '@tanstack/react-query'
import { api, ApiError } from '@/api/client'
import { qk, syncMirrorOptions } from '@/api/queries'
import type { MirrorStatus } from '@/api/types'
import { makeMirrorHandlers, setMockSource } from './mirror'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeMirrorHandlers(`${ORIGIN}/api/v1`))
const realFetch = globalThis.fetch
const sent: { method: string; url: string; csrf: string | null }[] = []

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
  server.events.on('request:start', ({ request }) => sent.push({ method: request.method, url: request.url, csrf: request.headers.get('X-Aperture') }))
  const intercepted = globalThis.fetch
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) =>
    intercepted(typeof input === 'string' && input.startsWith('/') ? `${ORIGIN}${input}` : input, init)) as typeof fetch
})
afterEach(() => {
  setMockSource(null)
  sent.length = 0
})
afterAll(() => {
  globalThis.fetch = realFetch
  server.close()
})

describe('TeslaMateApi mirror mocks', () => {
  it('defaults to TeslaMate: only `source` is meaningful and sync is 404', async () => {
    const s = await api.mirror()
    expect(s.source).toBe('teslamate')
    expect(s.host).toBeNull()
    await expect(api.syncMirror()).rejects.toMatchObject({ status: 404, code: 'not_found' })
  })

  it('mirror mode: fake host, masked token, complete import', async () => {
    setMockSource('mirror')
    const s = await api.mirror()
    expect(s).toMatchObject({ source: 'teslamateapi', host: 'demo.api.myteslamate.com', auth: 'basic', token_last4: 'x7Qe', reachable: true, backfill_complete: true })
    expect(s.counts.drives_with_path).toBe(s.counts.drives)
    expect(JSON.stringify(s)).not.toMatch(/password|secret/i)
  })

  it('importing: "Sync now" POSTs with X-Aperture, imports up to 300 more and is busy while running', async () => {
    setMockSource('importing')
    const before = await api.mirror()
    expect(before.backfill_complete).toBe(false)
    expect(before.counts.drives).toBe(3000)

    const qc = new QueryClient()
    const m = new MutationObserver<MirrorStatus, Error, void>(qc, syncMirrorOptions(qc))
    const after = await m.mutate()
    const post = sent.find((r) => r.method === 'POST')
    expect(post?.url).toBe(`${ORIGIN}/api/v1/mirror/sync`)
    expect(post?.csrf).toBe('1')
    expect(after.syncing).toBe(true)
    expect(after.counts.drives_with_path - before.counts.drives_with_path).toBeGreaterThanOrEqual(300)
    // The page shows the response right away.
    expect(qc.getQueryData<MirrorStatus>(qk.mirror)?.syncing).toBe(true)

    const busy = await api.syncMirror().catch((e: unknown) => e)
    expect(busy).toBeInstanceOf(ApiError)
    expect(busy).toMatchObject({ status: 409, code: 'busy' })
  })
})
