import { describe, expect, it, vi } from 'vitest'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import type { DcfcSettings, DcfcStatus, PriceSuggestionBrief } from '@/api/types'
import { request } from '@/api/client'
import { DcfcAttribution, RecommendedChip } from '@/components/charging/PriceSuggestion'
import { costSourceLabel, keyReadOnlyReason, keySourceLabel, maskedKey, rateLabel, recommendedChip, statusLine, validateKeyInput } from './dcfc'

const brief = (status: PriceSuggestionBrief['status'], cost = 23.4): PriceSuggestionBrief => ({
  cost, rate: 0.56, unit: 'kWh', station_name: 'Demo Fast Plaza', network: 'Electrify America', status, converted: null,
})
const settings = (key: Partial<DcfcSettings['key']>): DcfcSettings => ({
  enabled: true, mode: 'suggest', effective_mode: 'suggest', use_member_rate: false, currency: 'USD', auto_available: true, fx_enabled: false,
  key: { configured: true, source: 'settings', last4: 'xxxx', writable: true, state_dir: '/data/state', ...key },
})

describe('dcfc helpers', () => {
  it('validates keys like the backend', () => {
    expect(validateKeyInput('dcfc_test_xxxxxxxxxxxx')).toBeNull()
    expect(validateKeyInput('  dcfc_test_xxxxxxxxxxxx  ')).toBeNull()
    expect(validateKeyInput('')).toMatch(/Paste/)
    expect(validateKeyInput('other_prefix_notakey1')).toMatch(/starts with dcfc_/)
    expect(validateKeyInput('dcfc_short')).toMatch(/length/)
    expect(validateKeyInput('dcfc_test_x y z w v')).toMatch(/not allowed/)
    expect(validateKeyInput('dcfc_test_xxxx\nEVIL=1')).toMatch(/not allowed/)
  })

  it('only ever shows the last four characters', () => {
    expect(maskedKey('xxxx')).toBe('••••xxxx')
    expect(keySourceLabel(settings({}).key)).toBe('Saved in Settings')
    expect(keySourceLabel(settings({ source: 'env' }).key)).toBe('Configured via environment')
    expect(keySourceLabel(settings({ configured: false, source: null, last4: null }).key)).toBe('Not configured')
  })

  it('explains read-only keys', () => {
    expect(keyReadOnlyReason(settings({}))).toBeNull()
    expect(keyReadOnlyReason(settings({ source: 'env' }))).toMatch(/environment variable/)
    expect(keyReadOnlyReason(settings({ configured: false, source: null, writable: false }))).toBe(
      'Mount a volume at /data/state to save keys from Settings, or set APERTURE_DCFC_API_KEY.',
    )
  })

  it('formats rates and the recommended chip', () => {
    expect(rateLabel(0.56, 'kWh')).toBe('$0.56/kWh')
    expect(rateLabel(0.485, 'kWh')).toBe('$0.485/kWh')
    expect(rateLabel(0.26, 'minute')).toBe('$0.26/min')
    expect(recommendedChip({ cost: null, price_suggestion: brief('pending') })).toBe('Recommended $23.40')
    expect(recommendedChip({ cost: 23.4, price_suggestion: brief('pending') })).toBeNull()
    expect(recommendedChip({ cost: null, price_suggestion: brief('rejected') })).toBeNull()
    expect(recommendedChip({ cost: null, price_suggestion: null })).toBeNull()
    expect(costSourceLabel('dcfc')).toBe('From DCFC Tracker')
    expect(costSourceLabel(null)).toBeNull()
  })

  it('summarises status and quota', () => {
    const now = Date.parse('2026-11-30T12:00:00Z')
    const st: DcfcStatus = {
      enabled: true, configured: true, running: false, last_sync: '2026-11-30T11:50:00Z',
      last_result: null, last_error: null, pending: 2,
      quota: { limit: 3000, remaining: 2958, reset_at: null, plan: 'pro', updated_at: null },
    }
    expect(statusLine(st, now)).toBe('2,958 of 3,000 requests left today · Last sync 10 minutes ago · 2 to review')
    expect(statusLine({ ...st, configured: false }, now)).toMatch(/Nothing is sent/)
    expect(statusLine({ ...st, running: true, quota: null, last_sync: null, pending: 0 }, now)).toBe('Syncing… · Not synced yet')
  })
})

describe('dcfc UI bits', () => {
  it('renders the chip only for pending suggestions', () => {
    const html = renderToStaticMarkup(createElement(RecommendedChip, { c: { cost: null, price_suggestion: brief('pending') } }))
    expect(html).toContain('Recommended $23.40')
    expect(html).toContain('Demo Fast Plaza · DCFC Tracker')
    expect(renderToStaticMarkup(createElement(RecommendedChip, { c: { cost: null, price_suggestion: brief('auto') } }))).toBe('')
  })

  it('attribution is a plain outbound link', () => {
    const html = renderToStaticMarkup(createElement(DcfcAttribution, {}))
    expect(html).toContain('Prices from')
    expect(html).toContain('href="https://dcfctracker.com"')
    expect(html).toContain('rel="noopener noreferrer"')
  })

  it('suggestion actions and key saves send the CSRF header and never read the key back', async () => {
    const f = vi.fn(async (_url: string, _init?: RequestInit) => new Response(JSON.stringify({ status: 'accepted' }), { status: 200 }))
    await request('/charges/5/price-suggestion/accept', { method: 'POST' }, f as unknown as typeof fetch)
    await request('/integrations/dcfc', { method: 'PUT', body: { api_key: 'dcfc_test_xxxxxxxxxxxx' } }, f as unknown as typeof fetch)
    for (const [, init] of f.mock.calls) expect((init?.headers as Record<string, string>)['X-Aperture']).toBe('1')
    expect(f.mock.calls[0][0]).toBe('/api/v1/charges/5/price-suggestion/accept')
  })
})
