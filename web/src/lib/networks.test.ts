import { describe, expect, it } from 'vitest'
import { networkBadge, networkLink } from './networks'

describe('network display helpers', () => {
  it('badges show the network for DC sessions, the kind otherwise', () => {
    expect(networkBadge({ kind: 'dc', network: { key: 'tesla', name: 'Tesla Supercharger', source: 'teslamate' } })).toBe('Supercharger')
    expect(networkBadge({ kind: 'dc', network: { key: 'evgo', name: 'EVgo', source: 'dcfc' } })).toBe('EVgo')
    expect(networkBadge({ kind: 'dc', network: { key: 'other_dc', name: 'Other DC fast charging', source: 'kind' } })).toBe('DC')
    expect(networkBadge({ kind: 'ac', network: { key: 'home', name: 'Home', source: 'kind' } })).toBe('AC')
    expect(networkBadge({ kind: null, network: null })).toBeNull()
  })
  it('links only valid keys', () => {
    expect(networkLink({ key: 'evgo', name: 'EVgo', source: 'dcfc' })).toBe(true)
    expect(networkLink({ key: 'Bad Key', name: 'x', source: 'dcfc' })).toBe(false)
    expect(networkLink(null)).toBe(false)
  })
})
