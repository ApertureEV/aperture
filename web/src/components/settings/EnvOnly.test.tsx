// #54: without APERTURE_ALLOW_UI_SECRETS (Settings.ui_secrets false, the default) API keys and the
// Privacy & Security switches come from the server environment. Settings shows status only: never a
// value, never an input, never Replace/Remove, never a switch.
import { afterEach, describe, expect, it } from 'vitest'
import { createElement, type ReactElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { DcfcSettings, SecuritySettings, Settings } from '@/api/types'
import { qk } from '@/api/queries'
import { dcfcSettings, settings as mockSettings } from '@/mocks/data'
import { mockEnvOnly, mockSecurity, mockUpdateSecurity, resetMockSecurity, setMockUiSecrets } from '@/mocks/control'
import { envOnlyHint, sourceLabel } from '@/lib/secrets'
import { DcfcSection } from './DcfcSection'
import { KeyField } from './ios'
import { PrivacySection } from './PrivacySection'

afterEach(() => {
  setMockUiSecrets(null)
  resetMockSecurity()
})

function render(el: ReactElement, opts: { uiSecrets: boolean; dcfc?: DcfcSettings; security?: SecuritySettings }) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  const s: Settings = { ...mockSettings, ui_secrets: opts.uiSecrets }
  qc.setQueryData(qk.settings, s)
  if (opts.dcfc) qc.setQueryData(qk.dcfc, opts.dcfc)
  if (opts.security) qc.setQueryData(qk.security, opts.security)
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, el))
}

const keyField = (configured: boolean, source: 'env' | 'file' | 'settings' | null) =>
  createElement(KeyField, {
    configured,
    last4: null,
    source,
    placeholder: 'dcfc_…',
    ariaLabel: 'Test key',
    onSave: () => {},
    onRemove: () => {},
  })

describe('API keys: status only by default', () => {
  it('labels every source and never renders an input or Replace/Remove', () => {
    const cases: [boolean, 'env' | 'file' | 'settings' | null, string][] = [
      [true, 'env', 'Configured via environment'],
      [true, 'file', 'Configured by file (_FILE)'],
      [true, 'settings', 'Saved in an earlier version'],
      [false, null, 'Not configured'],
    ]
    for (const [configured, source, label] of cases) {
      const html = render(keyField(configured, source), { uiSecrets: false })
      expect(html).toContain(label)
      expect(html).toContain('data-key-status')
      expect(html).not.toContain('<input')
      expect(html).not.toContain('Replace')
      expect(html).not.toContain('Remove')
      expect(html).not.toContain('••••')
    }
  })

  it('the opt-in brings back the write-only editor (still without last4)', () => {
    const html = render(keyField(false, null), { uiSecrets: true })
    expect(html).toContain('type="password"')
    expect(html).toContain('Save')
    const saved = render(keyField(true, 'settings'), { uiSecrets: true })
    expect(saved).toContain('Replace')
    expect(saved).not.toContain('data-key-status')
  })

  it('DCFC section: status badge plus the variable to set', () => {
    const html = render(createElement(DcfcSection), { uiSecrets: false, dcfc: dcfcSettings })
    expect(html).toContain('Configured via environment')
    expect(html).toContain('APERTURE_DCFC_API_KEY')
    expect(html).not.toContain('aria-label="DCFC Tracker API key"')
  })

  it('hints name the variable and explain keys saved by an earlier version', () => {
    expect(envOnlyHint('APERTURE_EIA_API_KEY')).toBe('Set APERTURE_EIA_API_KEY (or APERTURE_EIA_API_KEY_FILE) on the server and restart Aperture.')
    expect(envOnlyHint('APERTURE_EIA_API_KEY', { configured: true, source: 'settings' })).toMatch(/earlier version and still used/)
    expect(sourceLabel({ configured: true, source: 'settings' })).toBe('Saved in Settings')
    expect(sourceLabel({ configured: true, source: 'settings' }, false)).toBe('Saved in an earlier version')
  })

  it('mock backend: 409 env_only naming the variable, unless opted in', () => {
    expect(mockEnvOnly('APERTURE_DCFC_API_KEY')).toEqual([409, 'env_only', expect.stringContaining('APERTURE_DCFC_API_KEY')])
    setMockUiSecrets(true)
    expect(mockEnvOnly('APERTURE_DCFC_API_KEY')).toBeNull()
  })
})

describe('Privacy & Security: status only by default', () => {
  it('shows On/Off with the variable for each switch; no switch, no confirmation', () => {
    const s = mockSecurity()
    expect(s.ui_secrets).toBe(false)
    const html = render(createElement(PrivacySection), { uiSecrets: false, security: s })
    expect(html).toContain('data-env-security')
    expect(html).not.toContain('role="switch"')
    for (const v of ['APERTURE_VIEW_ONLY', 'APERTURE_ULTRA_SECURE', 'APERTURE_INTERNET_ACCESS', 'APERTURE_CAR_CONTROL']) expect(html).toContain(v)
    expect(html).toContain('aria-label="Ultra Secure Mode: Off"')
    expect(html).toContain('aria-label="Internet Access: On"')
  })

  it('while loading: no switch at all (never a control that would answer 409 env_only)', () => {
    const html = render(createElement(PrivacySection), { uiSecrets: false })
    expect(html).toContain('data-env-security-loading')
    expect(html).not.toContain('role="switch"')
  })

  it('a stricter switch saved by an earlier version stays in force and says so', () => {
    const s: SecuritySettings = { ...mockSecurity(), ultra_secure: true, effective: { internet: false, vehicle_controls: false } }
    const html = render(createElement(PrivacySection), { uiSecrets: false, security: s })
    expect(html).toContain('aria-label="Ultra Secure Mode: On"')
    expect(html).toContain('Turned on in Settings by an earlier version')
  })

  it('mock backend: PUT /security → 409 env_only unless opted in', () => {
    const r = mockUpdateSecurity({ ultra_secure: true })
    expect('error' in r && r.error[1]).toBe('env_only')
    setMockUiSecrets(true)
    const ok = mockUpdateSecurity({ ultra_secure: true })
    expect('ok' in ok && ok.ok.ultra_secure).toBe(true)
  })
})
