import { describe, expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { Car, Settings, TeslaFleetSettings } from '@/api/types'
import { qk } from '@/api/queries'
import { AppProvider } from '@/hooks/app'
import { FLEET_PROVIDERS, fleetStatus } from '@/mocks/fleet'
import { TeslaFleetSection } from './TeslaFleetSection'

const car = { id: 1, name: 'Demo', model: '3', vin: '5YJ3E1EA0XF000000' } as Car
const settings: Settings = {
  teslamate: { unit_of_length: 'km', unit_of_temperature: 'C', preferred_range: 'rated', language: 'en' },
  app: { currency: 'USD', heatmap_default_resolution: 9, theme: 'light' },
  car_control: 'disabled',
  car_control_reason: 'disabled by environment',
  car_commands: [],
  view_only: false,
  teslamate_schema: { status: 'ok', checked_at: null, teslamate_schema_version: null, problems: [], affected: [] },
  ui_secrets: true, // these tests cover the APERTURE_ALLOW_UI_SECRETS editing UI (#54)
}
const fleet = (over: Partial<TeslaFleetSettings> = {}): TeslaFleetSettings => ({
  provider: 'teslemetry', client_id: null, import_charging: true, overwrite_manual: false, fsd_enabled: true, daily_call_cap: 200, backfill_from: null,
  providers: FLEET_PROVIDERS, token: { configured: true, source: 'settings', last4: null }, writable: true, state_dir: '/data/state',
  internet_access: true, ultra_secure_locked: false, ...over,
})

function render(s: TeslaFleetSettings) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData(qk.settings, settings)
  qc.setQueryData(qk.cars, [car])
  qc.setQueryData(qk.tesla, s)
  qc.setQueryData(qk.teslaStatus, { ...fleetStatus(), provider: s.provider })
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(AppProvider, null, createElement(TeslaFleetSection))))
}

describe('Settings → Tesla connection', () => {
  it('Teslemetry: provider list, comparison, hosts, masked token and the FSD switch', () => {
    const html = render(fleet())
    expect(html).toContain('id="tesla"')
    expect(html).toContain('How the pieces fit')
    expect(html).toContain('api.teslemetry.com')
    expect(html).toMatch(/role="radio" aria-checked="true"[^>]*>.*?Teslemetry/)
    expect(html).toContain('500 credits for €1')
    expect(html).toContain('••••')
    expect(html).not.toContain('aria-label="API token"')
    expect(html).toContain('aria-label="FSD miles"')
    expect(html).toContain('Replace manual costs')
    expect(html).toContain('Daily API call cap')
    expect(html).toContain('Sync now')
    expect(html).not.toContain('The Tesla connection is blocked')
  })

  it('Tesla direct: region, client id, refresh token input and both hosts; no FSD switch', () => {
    const html = render(fleet({ provider: 'tesla_eu', token: { configured: false, source: null, last4: null } }))
    expect(html).toContain('aria-label="Tesla Fleet API region"')
    expect(html).toContain('aria-label="Client id"')
    expect(html).toContain('aria-label="Refresh token"')
    expect(html).toContain('type="password"')
    expect(html).toContain('fleet-api.prd.eu.vn.cloud.tesla.com')
    expect(html).toContain('fleet-auth.prd.vn.cloud.tesla.com')
    expect(html).not.toContain('aria-label="FSD miles"')
  })

  it('env token is read-only; Off hides the details', () => {
    const env = render(fleet({ token: { configured: true, source: 'env', last4: null } }))
    expect(env).toContain('Configured via environment')
    expect(env).not.toContain('>Replace<')
    const off = render(fleet({ provider: 'none', token: { configured: false, source: null, last4: null } }))
    expect(off).not.toContain('Daily API call cap')
    expect(off).toContain('Off: Aperture does not contact Tesla.')
  })

  it('Ultra Secure Mode shows the banner and disables test and sync', () => {
    const html = render(fleet({ internet_access: false, ultra_secure_locked: true }))
    expect(html).toContain('The Tesla connection is blocked')
    expect(html).toContain('APERTURE_ULTRA_SECURE')
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>Test connection<\/button>/)
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Sync now<\/button>/)
  })
})
