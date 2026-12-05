import { describe, expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import type { Health, MirrorStatus } from '@/api/types'
import { qk } from '@/api/queries'
import { isImporting, ofLine, percent } from '@/lib/mirror'
import { MirrorBanner } from './MirrorBanner'

const health = (source: Health['source']): Health =>
  ({ status: 'ok', db: true, mqtt: false, version: 'test', teslamate_schema: 'ok', car_control: 'disabled', source }) as Health

const mirror = (over: Partial<MirrorStatus> = {}): MirrorStatus => ({
  source: 'teslamateapi', host: 'demo.api.myteslamate.com', auth: 'basic', token_last4: 'x7Qe', reachable: true, blocked_reason: null, syncing: false,
  last_sync_at: null, last_success_at: null, last_error: null, live_polled_at: null,
  counts: { cars: 1, drives: 3000, drives_with_path: 1234, charges: 820, charges_with_curve: 310, updates: 14 },
  backfill_complete: false, config_source: 'settings', provider: 'myteslamate', user: 'demo', geofences: 'aperture_only',
  ...over,
})

/** The banner links to Settings, so it needs a router around it. */
async function render(h: Health, m?: MirrorStatus) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData(qk.health, h)
  if (m) qc.setQueryData(qk.mirror, m)
  const rootRoute = createRootRoute({ component: () => createElement(MirrorBanner) })
  const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ['/'] }) })
  await router.load()
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(RouterProvider, { router })))
}

describe('Importing banner', () => {
  it('shows progress while the first import runs, linking to Settings → MyTeslaMate', async () => {
    const html = await render(health('teslamateapi'), mirror())
    expect(html).toContain('data-mirror-banner')
    expect(html).toContain('Importing your history from MyTeslaMate…')
    expect(html).toContain('1,234 of 3,000 drives')
    expect(html).toContain('href="/settings/myteslamate"')
  })

  it('names a self-hosted TeslaMateApi and links to Data source', async () => {
    const html = await render(health('teslamateapi'), mirror({ host: 'teslamateapi', provider: 'teslamateapi', config_source: 'env' }))
    expect(html).toContain('Importing your history from TeslaMateApi…')
    expect(html).toContain('href="/settings/source"')
  })

  it('is hidden once the import is done, and in TeslaMate mode', async () => {
    expect(await render(health('teslamateapi'), mirror({ backfill_complete: true }))).not.toContain('data-mirror-banner')
    expect(await render(health('teslamate'), mirror())).not.toContain('data-mirror-banner')
  })

  it('helpers', () => {
    expect(ofLine(1234, 3000)).toBe('1,234 of 3,000')
    expect(ofLine(5, 3)).toBe('3 of 3')
    expect(percent(2999, 3000)).toBe(99)
    expect(percent(0, 0)).toBe(100)
    expect(isImporting(undefined)).toBe(false)
    expect(isImporting(mirror({ source: 'teslamate' }))).toBe(false)
  })
})
