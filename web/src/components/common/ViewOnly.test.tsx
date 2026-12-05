import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { createElement, type ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import type { SecuritySettings, Settings } from '@/api/types'
import { qk } from '@/api/queries'
import { settings as mockSettings } from '@/mocks/data'
import { mockSecurity, mockUpdateSecurity, mockViewOnlyBlock, resetMockSecurity, setMockUiSecrets } from '@/mocks/control'
import { CONFIRM_VIEW_ONLY_OFF, toggleViewOnly, viewOnlyView } from '@/lib/viewOnly'
import { ViewOnlyGroup } from '@/components/settings/PrivacySection'
import { EditOnly, ViewOnlyFieldset, ViewOnlyPill } from './ViewOnly'

function client(viewOnly: boolean, security?: SecuritySettings) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData<Settings>(qk.settings, { ...mockSettings, view_only: viewOnly })
  if (security) qc.setQueryData(qk.security, security)
  return qc
}
function render(node: ReactNode, viewOnly: boolean, security?: SecuritySettings) {
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: client(viewOnly, security) }, node))
}
/** The pill is a router Link, so it needs a router around it. */
async function renderWithRouter(node: ReactNode, viewOnly: boolean) {
  const rootRoute = createRootRoute({ component: () => node })
  const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ['/'] }) })
  await router.load()
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: client(viewOnly) }, createElement(RouterProvider, { router })))
}
function sw(html: string, label: string) {
  const m = new RegExp(`<button[^>]*aria-label="${label}"[^>]*>`).exec(html)?.[0] ?? ''
  return { checked: /aria-checked="true"/.test(m), disabled: /disabled=""/.test(m) }
}

// These tests change the switches: the APERTURE_ALLOW_UI_SECRETS opt-in (#54; the env-only default is in EnvOnly.test.tsx).
beforeAll(() => setMockUiSecrets(true))
afterAll(() => setMockUiSecrets(null))
afterEach(() => resetMockSecurity())

describe('View-only mode: UI wrappers', () => {
  it('EditOnly hides edit controls only while View-only is on', () => {
    const node = createElement(EditOnly, { fallback: 'read-only', children: createElement('button', null, 'Save') })
    expect(render(node, false)).toContain('Save')
    const html = render(node, true)
    expect(html).not.toContain('Save')
    expect(html).toContain('read-only')
  })

  it('ViewOnlyFieldset disables every control inside', () => {
    const node = createElement(ViewOnlyFieldset, { children: createElement('input', { 'aria-label': 'x' }) })
    expect(render(node, false)).not.toMatch(/<fieldset[^>]*disabled/)
    expect(render(node, true)).toMatch(/<fieldset[^>]*disabled=""/)
  })

  it('the "View-only" pill shows only while on', async () => {
    expect(await renderWithRouter(createElement(ViewOnlyPill), false)).not.toContain('data-view-only-pill')
    const on = await renderWithRouter(createElement(ViewOnlyPill), true)
    expect(on).toContain('data-view-only-pill')
    expect(on).toContain('View-only')
  })
})

describe('Settings → Privacy & Security: View-only mode', () => {
  it('off → on is instant, on → off asks for confirmation, locked does nothing', () => {
    const off = mockSecurity()
    expect(off.view_only).toBe(false)
    expect(toggleViewOnly(off, true)).toEqual({ kind: 'put', patch: { view_only: true } })
    const on = { ...off, view_only: true }
    expect(toggleViewOnly(on, false)).toEqual({ kind: 'confirm' })
    expect(CONFIRM_VIEW_ONLY_OFF).toEqual({ view_only: false, confirm: true })
    const locked = { ...on, view_only_locked: true }
    expect(toggleViewOnly(locked, false)).toEqual({ kind: 'locked' })
    expect(viewOnlyView(locked)).toEqual({ checked: true, disabled: true, locked: true })
  })

  it('renders the switch: off, on, and locked with the APERTURE_VIEW_ONLY note', () => {
    const off = mockSecurity()
    let html = render(createElement(ViewOnlyGroup), false, off)
    expect(html).toContain('View-only mode')
    expect(sw(html, 'View-only mode')).toEqual({ checked: false, disabled: false })
    html = render(createElement(ViewOnlyGroup), true, { ...off, view_only: true })
    expect(html).toContain('data-state="on"')
    expect(sw(html, 'View-only mode')).toEqual({ checked: true, disabled: false })
    html = render(createElement(ViewOnlyGroup), true, { ...off, view_only: true, view_only_locked: true })
    expect(html).toContain('data-state="locked"')
    expect(html).toContain('Locked by APERTURE_VIEW_ONLY')
    expect(sw(html, 'View-only mode')).toEqual({ checked: true, disabled: true })
  })

  it('mock backend: while on only {view_only:false, confirm:true} is accepted; mutations get 403 view_only', () => {
    expect('ok' in mockUpdateSecurity({ view_only: true })).toBe(true)
    expect(mockSecurity().view_only).toBe(true)
    expect(mockViewOnlyBlock('PUT', '/api/v1/settings', '/api/v1')).toEqual([403, 'view_only', expect.any(String)])
    expect(mockViewOnlyBlock('POST', '/api/v1/ai/chat', '/api/v1')?.[1]).toBe('view_only')
    expect(mockViewOnlyBlock('GET', '/api/v1/settings', '/api/v1')).toBeNull()
    expect(mockViewOnlyBlock('POST', '/api/v1/auth/logout', '/api/v1')).toBeNull()
    expect(mockViewOnlyBlock('PUT', '/api/v1/security', '/api/v1')).toBeNull()
    expect(mockUpdateSecurity({ ultra_secure: true })).toEqual({ error: [403, 'view_only', expect.any(String)] })
    expect(mockUpdateSecurity({ view_only: false })).toEqual({ error: [400, 'confirmation_required', expect.any(String)] })
    expect(mockUpdateSecurity({ view_only: false, confirm: true, internet_access: false })).toEqual({ error: [403, 'view_only', expect.any(String)] })
    const r = mockUpdateSecurity(CONFIRM_VIEW_ONLY_OFF)
    expect('ok' in r && r.ok.view_only).toBe(false)
    expect(mockViewOnlyBlock('PUT', '/api/v1/settings', '/api/v1')).toBeNull()
  })
})
