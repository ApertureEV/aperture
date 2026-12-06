import { describe, expect, it } from 'vitest'
import { createElement, type ReactElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import type { Health, MirrorStatus, Settings, TeslaFleetSettings, TeslaFleetStatus } from '@/api/types'
import { qk } from '@/api/queries'
import { settings as mockSettings } from '@/mocks/data'
import { fleetStatus, fleetView } from '@/mocks/fleet'
import { ACCESS_GROUP_TITLE, MyTeslaMateSection, TMAPI_GROUP_TITLE } from './MyTeslaMateSection'
import { TeslaFleetSection } from './TeslaFleetSection'

const health = { status: 'ok', db: true, mqtt: false, version: 'test', teslamate_schema: 'ok', car_control: 'disabled', source: 'teslamateapi' } as Health

const mirror = (over: Partial<MirrorStatus> = {}): MirrorStatus => ({
  source: 'teslamateapi', host: 'demo.api.myteslamate.com', auth: 'basic', token_last4: 'x7Qe', reachable: true, blocked_reason: null, syncing: false,
  last_sync_at: '2026-11-30T12:00:00Z', last_success_at: '2026-11-30T12:00:00Z', last_error: null, live_polled_at: null,
  counts: { cars: 1, drives: 3000, drives_with_path: 1234, charges: 820, charges_with_curve: 310, updates: 14 },
  backfill_complete: false, config_source: 'settings', provider: 'myteslamate', user: 'demo', geofences: 'aperture_only',
  ...over,
})

const fleet = (provider: TeslaFleetSettings['provider'], token = provider !== 'none'): TeslaFleetSettings => ({
  ...fleetView(),
  provider,
  token: { configured: token, source: token ? 'settings' : null, last4: token ? 'k9Zt' : null },
})

async function render(el: () => ReactElement, data: { mirror: MirrorStatus; fleet: TeslaFleetSettings; status?: TeslaFleetStatus; viewOnly?: boolean }) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData<Settings>(qk.settings, { ...mockSettings, view_only: !!data.viewOnly })
  qc.setQueryData(qk.health, health)
  qc.setQueryData(qk.mirror, data.mirror)
  qc.setQueryData(qk.tesla, data.fleet)
  qc.setQueryData(qk.teslaStatus, data.status ?? { ...fleetStatus(), calls_today: 12, daily_call_cap: 200 })
  const rootRoute = createRootRoute({ component: el })
  const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ['/'] }) })
  await router.load()
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(RouterProvider, { router })))
}
const page = () => createElement(MyTeslaMateSection)

describe('Settings → MyTeslaMate', () => {
  it('shows both tiers: the TeslaMate API (status, host, sign-in, password status, import, Sync now) and API Access', async () => {
    const html = await render(page, { mirror: mirror(), fleet: fleet('none') })
    expect(html).toContain('data-myteslamate')
    expect(html).toContain(TMAPI_GROUP_TITLE)
    expect(html).toContain(ACCESS_GROUP_TITLE)
    expect(html).toContain('demo.api.myteslamate.com')
    expect(html).toContain('Basic Auth · demo')
    expect(html).toContain('data-key-status'); expect(html).not.toContain('x7Qe') // never part of a secret (#54)
    expect(html).toContain('Reachable')
    expect(html).toContain('1,234 of 3,000')
    expect(html).toContain('data-mirror-sync')
    expect(html).toContain('Supercharger bills')
    expect(html).toContain('data-api-access="off"')
    expect(html).toContain('data-api-access-form')
    expect(html).not.toMatch(/FSD/)
    expect(html).not.toContain('streaming.myteslamate.com')
  })

  it('Change / Disconnect only for a connection saved in Settings', async () => {
    const saved = await render(page, { mirror: mirror(), fleet: fleet('none') })
    expect(saved).toContain('data-mirror-change')
    expect(saved).toContain('data-mirror-disconnect')
    for (const config_source of ['env', 'file'] as const) {
      const html = await render(page, { mirror: mirror({ config_source }), fleet: fleet('none') })
      expect(html).not.toContain('data-mirror-change')
      expect(html).not.toContain('data-mirror-disconnect')
      expect(html).toContain('APERTURE_TMAPI_*')
    }
  })

  it('connected API Access: token status, calls today, disconnect', async () => {
    const html = await render(page, { mirror: mirror(), fleet: fleet('myteslamate') })
    expect(html).toContain('data-api-access="connected"')
    expect(html).toContain('Saved in an earlier version'); expect(html).not.toContain('k9Zt') // status only (#54)
    expect(html).toContain('12 of 200')
    expect(html).toContain('data-api-access-disconnect')
    expect(html).not.toContain('data-api-access-form')
  })

  it('View-only: status stays, no Change/Disconnect/Connect', async () => {
    const html = await render(page, { mirror: mirror(), fleet: fleet('none'), viewOnly: true })
    expect(html).toContain('data-key-status'); expect(html).not.toContain('x7Qe') // never part of a secret (#54)
    expect(html).not.toContain('data-mirror-change')
    expect(html).not.toContain('data-api-access-form')
  })
})

describe('Settings → Tesla Connection with MyTeslaMate', () => {
  const tesla = () => createElement(TeslaFleetSection, { part: 'main' })

  it('points to the MyTeslaMate page instead of duplicating the token controls', async () => {
    const html = await render(tesla, { mirror: mirror(), fleet: fleet('myteslamate') })
    expect(html).toContain('Managed on the MyTeslaMate page')
    expect(html).toContain('href="/settings/myteslamate"')
    expect(html).not.toMatch(/<input[^>]*type="password"/)
  })

  it('keeps its own controls for other providers, or without a MyTeslaMate data source', async () => {
    const other = await render(tesla, { mirror: mirror(), fleet: fleet('teslemetry', false) })
    expect(other).not.toContain('Managed on the MyTeslaMate page')
    const selfHosted = await render(tesla, { mirror: mirror({ host: 'teslamateapi', provider: 'teslamateapi' }), fleet: fleet('myteslamate', false) })
    expect(selfHosted).not.toContain('Managed on the MyTeslaMate page')
  })
})
