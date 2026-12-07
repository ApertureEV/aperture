import { describe, expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { Connectivity } from '@/api/types'
import { qk } from '@/api/queries'
import { connectivity } from '@/mocks/connectivity'
import { ConnectivitySection } from './ConnectivitySection'

function render(c: Connectivity) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData(qk.connectivity, c)
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(ConnectivitySection)))
}

describe('Settings → Vehicle Connectivity', () => {
  it('lists TeslaMate and RivianMate with vehicles, counts and status, then the planned loggers', () => {
    const html = render(connectivity())
    expect(html).toContain('data-provider="teslamate"')
    expect(html).toContain('data-provider="rivianmate"')
    expect(html).toContain('Demo R1S · 2025 R1S')
    expect(html).toContain('412 drives · 168 charges · 238,514 GPS points')
    expect(html).toContain('postgres:5432/rivianmate')
    expect(html).toContain('Sync now')
    expect(html).toContain('Coming later')
    for (const n of ['LucidMate', 'BYDMate', 'XiaomiMate']) expect(html).toContain(n)
    // Neutral typographic make badges, never manufacturer logos.
    expect(html).toContain('data-make-badge="Rivian"')
    expect(html).not.toMatch(/<img|<svg[^>]*data-make-badge/)
  })

  it('a mirrored TeslaMate (TeslaMateApi) gets no Sync now button: that would sync RivianMate', () => {
    const c = connectivity()
    c.providers[0] = { ...c.providers[0], mode: 'mirror', host: 'teslamateapi.example', last_sync_at: new Date().toISOString() }
    c.providers[1] = { ...c.providers[1], status: 'not_configured', host: null, counts: null, vehicles: [], last_sync_at: null, last_success_at: null }
    const html = render(c)
    expect(html).toContain('Manage it in Data source')
    expect(html).not.toContain('Sync now')
    expect(html).not.toContain('Last sync')
  })

  it('not set up: shows the variable to set; error: shows the reason and missing columns hint', () => {
    const c = connectivity()
    c.providers[1] = { ...c.providers[1], status: 'not_configured', host: null, counts: null, vehicles: [], last_sync_at: null, last_success_at: null }
    const off = render(c)
    expect(off).toContain('APERTURE_RIVIANMATE_DATABASE_URL')
    expect(off).toContain('Not set up')
    expect(off).not.toContain('Sync now')

    const e = connectivity()
    e.providers[1] = {
      ...e.providers[1],
      status: 'error',
      last_error: "RivianMate's database is missing columns Aperture reads: charging_sessions.pack_kwh",
      schema_missing: ['charging_sessions.pack_kwh'],
    }
    const err = render(e)
    expect(err).toContain('Needs attention')
    expect(err).toContain('charging_sessions.pack_kwh')
    expect(err).toContain('supported versions')
  })
})
