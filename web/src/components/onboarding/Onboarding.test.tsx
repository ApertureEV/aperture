// The first-run flow: the step machine, each step's markup, and the mock backend answering the same
// requests the form sends (msw/node intercepts fetch, so the real API client runs).
import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { createElement, type ReactElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { setupServer } from 'msw/node'
import { api, ApiError } from '@/api/client'
import { qk } from '@/api/queries'
import type { MirrorStatus, MirrorTestResult, SetupStatus } from '@/api/types'
import { makeMirrorHandlers, setMockSource } from '@/mocks/mirror'
import { makeFleetHandlers } from '@/mocks/fleet'
import { nextStep, type OnboardingStep } from '@/lib/onboarding'
import { AccessStep, ChooseStep, ImportingStep, MyTeslaMateStep, SelfHostedStep } from './Onboarding'
import { MirrorForm } from './MirrorForm'
import { ApiAccessConnect } from './ApiAccess'
import { setMockUiSecrets } from '@/mocks/control'

const ORIGIN = 'http://aperture.test'
const server = setupServer(...makeMirrorHandlers(`${ORIGIN}/api/v1`), ...makeFleetHandlers(`${ORIGIN}/api/v1`))
const realFetch = globalThis.fetch
const sent: { method: string; path: string; csrf: string | null; body: string }[] = []

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
  server.events.on('request:start', async ({ request }) =>
    sent.push({ method: request.method, path: new URL(request.url).pathname, csrf: request.headers.get('X-Aperture'), body: await request.clone().text() }),
  )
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

function render(el: ReactElement, data: { setup?: SetupStatus; mirror?: MirrorStatus } = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  if (data.setup) qc.setQueryData(qk.setup, data.setup)
  if (data.mirror) qc.setQueryData(qk.mirror, data.mirror)
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, el))
}
const noop = () => undefined
const MTM_URL = 'https://demo.api.myteslamate.com'

describe('First-run onboarding', () => {
  it('walks the MyTeslaMate path: choose, test, save, skip API Access, importing', async () => {
    setMockSource('unconfigured')
    const setup = await api.setup()
    expect(setup).toEqual({ state: 'unconfigured', can_configure_mirror: true, encryption: true, view_only: false })

    // 1. Where is your TeslaMate?
    let step: OnboardingStep = 'choose'
    const choose = render(createElement(ChooseStep, { dispatch: noop }))
    expect(choose).toContain('Where is your TeslaMate?')
    expect(choose).toContain('data-choose="myteslamate"')
    expect(choose).toContain('I host TeslaMate myself')
    expect(choose).not.toMatch(/<img|<svg[^>]*data-car/)
    step = nextStep(step, { type: 'choose', path: 'myteslamate' })

    // 2. The form: instructions (only "TeslaMate API" and Basic Auth named), labeled fields, password never echoed.
    const form = render(createElement(MyTeslaMateStep, { setup, dispatch: noop }), { setup })
    expect(form).toContain('data-onboarding="myteslamate"')
    expect(form).toContain('Step 1 of 2')
    expect(form).toContain('TeslaMate API')
    expect(form).toContain('Basic Auth')
    expect(form).toContain('may differ slightly')
    expect(form).toMatch(/<label[^>]*for="([^"]+)-url"[^>]*>Endpoint URL<\/label>/)
    expect(form).toMatch(/<input[^>]*type="password"[^>]*data-mirror-token/)
    expect(form).not.toContain('data-setup-notice')
    expect(form).not.toContain('streaming.myteslamate.com')

    // Test: a wrong password is a result, not an exception; the right one finds the car.
    const bad = await api.testMirror({ url: MTM_URL, auth: 'basic', user: 'demo', token: 'wrong-password' })
    expect(bad).toMatchObject({ ok: false, error_code: 'unauthorized' })
    const good: MirrorTestResult = await api.testMirror({ url: MTM_URL, auth: 'basic', user: null, token: 'fake-password-1234' })
    expect(good).toMatchObject({ ok: true, provider: 'myteslamate', cars: [{ id: 1, name: 'Demo' }] })
    const tested = render(createElement(MirrorForm, { initial: { url: MTM_URL }, initialResult: good }))
    expect(tested).toContain('Found Demo.')
    expect(tested).toContain('data-mirror-test-result="ok"')
    expect(tested).not.toMatch(/<button[^>]*disabled=""[^>]*data-mirror-save/)
    expect(tested).toContain('value="demo"') // login prefilled from the instance name
    expect(tested).not.toContain('fake-password-1234')

    // Save: the mock switches to the first import; /setup now says MyTeslaMate.
    const saved = await api.saveMirrorConfig({ url: MTM_URL, auth: 'basic', user: null, token: 'fake-password-1234' })
    expect(saved).toMatchObject({ source: 'teslamateapi', provider: 'myteslamate', config_source: 'settings', token_last4: null, backfill_complete: false })
    expect(JSON.stringify(saved)).not.toContain('fake-password')
    expect((await api.setup()).state).toBe('myteslamate')
    expect(sent.filter((r) => r.method !== 'GET').every((r) => r.csrf === '1')).toBe(true)
    expect(sent.find((r) => r.path.endsWith('/mirror/test'))?.body).not.toContain('reset')
    step = nextStep(step, { type: 'saved' })
    expect(step).toBe('access')

    // 3. Optional API Access, skippable.
    const access = render(createElement(AccessStep, { dispatch: noop }))
    expect(access).toContain('Add API Access for Supercharger bills')
    expect(access).toContain('Step 2 of 2')
    expect(access).toContain('data-api-access-skip')
    expect(access).not.toMatch(/FSD/)
    step = nextStep(step, { type: 'access-done' })
    expect(step).toBe('importing')

    // 4. Importing, with the progress from /mirror.
    const importing = render(createElement(ImportingStep, { onDone: noop }), { mirror: await api.mirror() })
    expect(importing).toContain('Importing your history…')
    expect(importing).toMatch(/role="progressbar"[^>]*aria-label="Drives with route"/)
    expect(importing).toContain('data-onboarding-finish')
  })

  it('API Access saves the Tesla connection provider myteslamate', async () => {
    // Default (#54): the token comes from APERTURE_MYTESLAMATE_TOKEN; Connect only selects the provider.
    await expect(api.updateTeslaFleet({ provider: 'myteslamate', token: 'fake-mtm-token-0001' })).rejects.toMatchObject({ status: 409, code: 'env_only' })
    const env = await api.updateTeslaFleet({ provider: 'myteslamate' })
    expect(env.provider).toBe('myteslamate')
    await api.updateTeslaFleet({ provider: 'none' })
    expect(render(createElement(ApiAccessConnect))).toContain('APERTURE_MYTESLAMATE_TOKEN')
    // With APERTURE_ALLOW_UI_SECRETS=true the token can be pasted (never returned, not even last4).
    setMockUiSecrets(true)
    try {
      const s = await api.updateTeslaFleet({ provider: 'myteslamate', token: 'fake-mtm-token-0001' })
      expect(s.provider).toBe('myteslamate')
      expect(s.token).toMatchObject({ configured: true, last4: null })
      await api.updateTeslaFleet({ provider: 'none' })
    } finally {
      setMockUiSecrets(null)
    }
  })

  it('another instance needs reset: true; disconnect returns to the first run', async () => {
    setMockSource('mirror')
    const other = { url: 'https://other.api.myteslamate.com', auth: 'basic' as const, user: null, token: 'fake-password-5678' }
    await expect(api.saveMirrorConfig(other)).rejects.toMatchObject({ status: 409, code: 'mirror_not_empty' })
    const s = await api.saveMirrorConfig({ ...other, reset: true })
    expect(s.host).toBe('other.api.myteslamate.com')
    const off = await api.deleteMirrorConfig()
    expect(off.provider).toBeNull()
    expect((await api.setup()).state).toBe('unconfigured')
  })

  it('refuses a bad URL (400) and a failing test (400 mirror_test_failed); self-hosted TeslaMate is not switchable', async () => {
    setMockSource('unconfigured')
    await expect(api.testMirror({ url: 'https://example.com/api', auth: 'basic', token: 'fake-password-1234' })).rejects.toMatchObject({ status: 400, code: 'invalid_request' })
    await expect(api.saveMirrorConfig({ url: MTM_URL, auth: 'basic', token: 'wrong-password' })).rejects.toMatchObject({ status: 400, code: 'mirror_test_failed' })
    setMockSource('teslamate')
    expect((await api.setup()).state).toBe('teslamate')
    const e = await api.saveMirrorConfig({ url: MTM_URL, auth: 'basic', token: 'fake-password-1234' }).catch((x: unknown) => x)
    expect(e).toBeInstanceOf(ApiError)
    expect((e as ApiError).code).toBe('teslamate_mode')
  })

  it('explains blockers and the self-hosted path', () => {
    const blocked = render(createElement(MyTeslaMateStep, { setup: { state: 'unconfigured', can_configure_mirror: false, encryption: true, view_only: false }, dispatch: noop }))
    expect(blocked).toContain('data-setup-notice')
    expect(blocked).toContain('APERTURE_DB_*')
    expect(blocked).toMatch(/<button[^>]*disabled=""[^>]*data-mirror-save/)
    const nokey = render(createElement(MyTeslaMateStep, { setup: { state: 'unconfigured', can_configure_mirror: true, encryption: false, view_only: false }, dispatch: noop }))
    expect(nokey).toContain('master key')
    expect(nokey).toContain('docs/SECRETS.md')
    const self = render(createElement(SelfHostedStep, { dispatch: noop }))
    expect(self).toContain('DATABASE_*')
    expect(self).toContain('href="https://github.com/ApertureEV/aperture#readme"')
  })
})
