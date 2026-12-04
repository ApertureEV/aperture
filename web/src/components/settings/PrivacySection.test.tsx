import { afterAll, afterEach, beforeAll, describe, expect, it } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { SecuritySettings } from '@/api/types'
import { qk } from '@/api/queries'
import { mockSecurity, mockUpdateSecurity, resetMockSecurity, setMockUiSecrets } from '@/mocks/control'
import { EncryptionCard, UltraSecureGroup } from './PrivacySection'
import { ENCRYPTION_KEY_MISSING_MESSAGE, saveErrorMessage, sourceBadge, sourceLabel } from '@/lib/secrets'
import { ApiError } from '@/api/client'

function render(s: SecuritySettings) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  qc.setQueryData(qk.security, s)
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(UltraSecureGroup)))
}

/** aria-checked / data-disabled of the switch with this label. */
function sw(html: string, label: string) {
  const m = new RegExp(`<button[^>]*aria-label="${label}"[^>]*>`).exec(html)?.[0] ?? ''
  return { checked: /aria-checked="true"/.test(m), disabled: /disabled=""/.test(m) }
}

// These tests change the switches: the APERTURE_ALLOW_UI_SECRETS opt-in (#54; the env-only default is in EnvOnly.test.tsx).
beforeAll(() => setMockUiSecrets(true))
afterAll(() => setMockUiSecrets(null))
afterEach(() => resetMockSecurity())

describe('Settings → Privacy & Security: Ultra Secure Mode', () => {
  it('off: master switch with the description, both sub-switches on, blocked services listed', () => {
    const html = render(mockSecurity())
    expect(html).toContain('Ultra Secure Mode')
    expect(html).toContain('Aperture won&#x27;t contact the internet and can&#x27;t send any command to your car. TeslaMate data keeps working.')
    expect(sw(html, 'Ultra Secure Mode')).toEqual({ checked: false, disabled: false })
    expect(sw(html, 'Internet Access')).toEqual({ checked: true, disabled: false })
    expect(sw(html, 'Vehicle Controls')).toEqual({ checked: true, disabled: false })
    for (const s of ['DCFC Tracker', 'Ion&#x27;s cloud provider', 'NHTSA', 'EIA', 'ECB', 'Tesla Connection']) expect(html).toContain(s)
    expect(html).toContain('Cloudflare sign-in keys stay reachable if you use Cloudflare Access.')
    expect(html).toContain('data-state="off"')
  })

  it('on (instant, no confirmation): sub-switches off and disabled', () => {
    const r = mockUpdateSecurity({ ultra_secure: true })
    expect('ok' in r).toBe(true)
    const html = render(mockSecurity())
    expect(html).toContain('data-state="on"')
    expect(sw(html, 'Ultra Secure Mode')).toEqual({ checked: true, disabled: false })
    expect(sw(html, 'Internet Access')).toEqual({ checked: false, disabled: true })
    expect(sw(html, 'Vehicle Controls')).toEqual({ checked: false, disabled: true })
    expect(html).toContain('forced off by Ultra Secure Mode')
  })

  it('off needs confirm: true (the confirmation sheet)', () => {
    mockUpdateSecurity({ ultra_secure: true })
    expect(mockUpdateSecurity({ ultra_secure: false })).toEqual({ error: [400, 'confirmation_required', expect.any(String)] })
    const r = mockUpdateSecurity({ ultra_secure: false, confirm: true })
    expect('ok' in r && r.ok.effective.internet).toBe(true)
  })

  it('locked by APERTURE_ULTRA_SECURE: on, every switch disabled, lock note, loosening refused', () => {
    const s: SecuritySettings = { ...mockSecurity(), ultra_secure: true, locked: true, effective: { internet: false, vehicle_controls: false } }
    const html = render(s)
    expect(html).toContain('data-state="locked"')
    expect(html).toContain('Locked by APERTURE_ULTRA_SECURE')
    expect(sw(html, 'Ultra Secure Mode')).toEqual({ checked: true, disabled: true })
    expect(sw(html, 'Internet Access').disabled).toBe(true)
    expect(sw(html, 'Vehicle Controls').disabled).toBe(true)
  })
})

describe('Settings → Privacy & Security: Encryption', () => {
  const on = mockSecurity().encryption
  const off = { at_rest: false, master_key: 'missing', scheme: 'age', plaintext_pending: false, ion_history: false, tesla_raw_json: false } as const
  const card = (e: SecuritySettings['encryption']) => renderToStaticMarkup(createElement(EncryptionCard, { encryption: e }))

  it('the mock reports a present master key', () => {
    expect(on).toEqual({ at_rest: true, master_key: 'present', scheme: 'age', plaintext_pending: false, ion_history: true, tesla_raw_json: true })
  })

  it('master key present: On (age), no setup prompt', () => {
    const html = card(on)
    expect(html).toContain('data-state="on"')
    expect(html).toContain('Encryption: On (age)')
    expect(html).toContain('Saved keys, Ion history and Tesla charging data are encrypted at rest')
    expect(html).not.toContain('data-encryption-setup')
    expect(html).not.toContain('data-plaintext-pending')
  })

  it('master key missing: Off with keygen, Docker secret and what is lost', () => {
    const html = card(off)
    expect(html).toContain('data-state="off"')
    expect(html).toContain('Encryption: Off')
    expect(html).toContain('data-encryption-setup')
    expect(html).toContain('docker run --rm ghcr.io/apertureev/aperture keygen &gt; secrets/master.key &amp;&amp; chmod 600 secrets/master.key')
    expect(html).toContain('aperture_master_key')
    expect(html).toContain('Ion history is not saved')
    expect(html).toContain('raw Tesla charging JSON is skipped')
    expect(html).not.toContain('data-plaintext-pending')
  })

  it('plaintext_pending: the old secrets file will be encrypted and deleted', () => {
    const html = card({ ...off, plaintext_pending: true })
    expect(html).toContain('data-plaintext-pending')
    expect(html).toContain('will be encrypted and deleted once a master key is added')
  })

  it('409 encryption_key_missing → the shared save message; file source labelled', () => {
    expect(saveErrorMessage(new ApiError(409, 'encryption_key_missing', 'no master key'))).toBe(ENCRYPTION_KEY_MISSING_MESSAGE)
    expect(saveErrorMessage(new ApiError(400, 'bad_request', 'nope'))).toBe('nope')
    expect(sourceBadge('file')).toBe('Configured by file (_FILE)')
    expect(sourceLabel({ configured: true, source: 'env' })).toBe('Configured via environment')
    expect(sourceLabel({ configured: true, source: 'settings' })).toBe('Saved in Settings')
  })
})
