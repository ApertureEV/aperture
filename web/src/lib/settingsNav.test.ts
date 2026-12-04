import { describe, expect, it } from 'vitest'
import { LEGACY_HASH, ROOT_GROUPS, SECTIONS, allRowKeys, hasAdvanced, hiddenSections, rootGroups, searchSettings, section, sectionPath, trail } from './settingsNav'

describe('Settings information architecture', () => {
  it('lists every top-level page once in the root list, child pages under their parent', () => {
    const root = ROOT_GROUPS.flat()
    expect(new Set(root).size).toBe(root.length)
    for (const s of SECTIONS) {
      if (s.parent) {
        expect(root).not.toContain(s.id)
        expect(section(s.parent)).toBeTruthy()
      } else if (s.replaces) {
        expect(root).not.toContain(s.id)
        expect(root).toContain(s.replaces)
      } else expect(root).toContain(s.id)
    }
    expect(root).toEqual(['account', 'general', 'vehicle', 'connectivity', 'charging', 'places', 'ion', 'notifications', 'privacy', 'remote', 'source', 'tesla', 'about'])
  })

  it('keeps every migrated setting reachable, with unique ids', () => {
    const keys = allRowKeys()
    expect(new Set(keys).size).toBe(keys.length)
    for (const k of [
      'general.theme', 'general.currency', 'general.heatmap', 'general.units', 'general.trip-gap', 'general.trip-min',
      'vehicle.vin-decode', 'vehicle.recalls', 'vehicle.delivery',
      'dcfc.key', 'dcfc.enabled', 'dcfc.mode', 'dcfc.test', 'dcfc.member', 'dcfc.sync',
      'fuel.compared', 'fuel.source', 'fuel.my-price', 'fuel.grade', 'fuel.co2', 'fuel.eia', 'fuel.ecb',
      'ion.enabled', 'ion.provider', 'ion.key', 'ion.cap', 'ion.model', 'ion.effort', 'ion.location', 'ion.mcp',
      'notifications.enabled', 'notifications.service', 'notifications.url', 'notifications.token', 'notifications.events', 'notifications.test',
      'places.parking', 'privacy.ultra', 'privacy.internet', 'privacy.controls', 'privacy.encryption', 'privacy.audit',
      'account.signout', 'about.version', 'about.health',
    ])
      expect(keys).toContain(k)
  })

  it('keeps detail pages short: the rest goes behind Advanced (About is a read-only info page)', () => {
    for (const s of SECTIONS.filter((x) => x.id !== 'about')) expect(s.rows.filter((r) => !r.advanced).length, s.id).toBeLessThanOrEqual(5)
    expect(hasAdvanced('ion')).toBe(true)
    expect(hasAdvanced('account')).toBe(false)
  })

  it('builds deep links and breadcrumbs', () => {
    expect(sectionPath('ion')).toBe('/settings/ion')
    expect(sectionPath('dcfc', true)).toBe('/settings/dcfc/advanced')
    expect(trail('dcfc').map((s) => s.title)).toEqual(['Charging & Prices', 'DCFC Tracker'])
    expect(trail('privacy').map((s) => s.id)).toEqual(['privacy'])
    expect(section('nope')).toBeUndefined()
    expect(LEGACY_HASH.savings.section).toBe('fuel')
    expect(LEGACY_HASH.mcp).toEqual({ section: 'ion', row: 'mcp' })
  })
})

describe('Settings search', () => {
  it('matches setting names and jumps to the row (advanced rows open the Advanced page)', () => {
    const [top] = searchSettings('effort')
    expect(top.row?.id).toBe('effort')
    expect(top.path).toBe('/settings/ion/advanced')
    expect(top.hl).toBe('ion.effort')
    const ultra = searchSettings('ultra secure')[0]
    expect(ultra.hl).toBe('privacy.ultra')
    expect(ultra.path).toBe('/settings/privacy')
  })

  it('matches keywords, ignores case and accents, and ranks names first', () => {
    const r = searchSettings('NTFY')
    expect(r[0].section.id).toBe('notifications')
    expect(searchSettings('co2').some((x) => x.hl === 'fuel.co2')).toBe(true)
    expect(searchSettings('dark')[0].hl).toBe('general.theme')
    expect(searchSettings('api key').map((x) => x.hl)).toEqual(expect.arrayContaining(['dcfc.key', 'ion.key']))
    expect(searchSettings('mcp')[0].hl).toBe('ion.mcp')
  })

  it('returns page hits and nothing for empty or unknown queries', () => {
    expect(searchSettings('')).toEqual([])
    expect(searchSettings('   ')).toEqual([])
    expect(searchSettings('zzzz-nothing')).toEqual([])
    expect(searchSettings('privacy').some((x) => !x.row && x.section.id === 'privacy')).toBe(true)
    expect(searchSettings('a', 3).length).toBeLessThanOrEqual(3)
  })
})

describe('MyTeslaMate replaces Data source', () => {
  it('swaps the root row only for a MyTeslaMate mirror', () => {
    expect(rootGroups('myteslamate').flat()).toContain('myteslamate')
    expect(rootGroups('myteslamate').flat()).not.toContain('source')
    for (const p of ['teslamateapi', null, undefined] as const) {
      expect(rootGroups(p).flat()).toContain('source')
      expect(rootGroups(p).flat()).not.toContain('myteslamate')
    }
  })

  it('search shows only the page that applies', () => {
    const mtm = searchSettings('api access', 12, hiddenSections('myteslamate'))
    expect(mtm[0].hl).toBe('myteslamate.access')
    expect(searchSettings('history import', 12, hiddenSections('myteslamate')).every((r) => r.section.id !== 'source')).toBe(true)
    expect(searchSettings('api access').some((r) => r.section.id === 'myteslamate')).toBe(false)
    expect(searchSettings('history import').some((r) => r.hl === 'source.backfill')).toBe(true)
  })
})
