import { describe, expect, it } from 'vitest'
import { ApiError } from '@/api/client'
import type { MirrorStatus } from '@/api/types'
import { checkMirrorUrl, providerOf, saveError, sourceName, testLine, tokenError, userError } from './mirror'

describe('checkMirrorUrl (mirrors the backend rules)', () => {
  it('accepts a MyTeslaMate TeslaMate API address and derives the instance', () => {
    for (const raw of ['https://demo.api.myteslamate.com', 'https://demo.api.myteslamate.com/', ' HTTPS://Demo.api.MyTeslaMate.com ', 'demo.api.myteslamate.com', 'https://demo.api.myteslamate.com:443']) {
      const c = checkMirrorUrl(raw)
      expect(c, raw).toMatchObject({ ok: true, url: 'https://demo.api.myteslamate.com', provider: 'myteslamate', instance: 'demo', error: null })
    }
  })

  it('refuses what the server refuses', () => {
    for (const raw of [
      'http://demo.api.myteslamate.com',
      'https://demo.api.myteslamate.com:8443',
      'https://a.b.api.myteslamate.com',
      'https://-x.api.myteslamate.com',
      'https://demo.api.myteslamate.com/api/v1',
      'https://user:pw@demo.api.myteslamate.com',
      'https://demo.api.myteslamate.com/?token=x',
      'https://app.myteslamate.com',
      'ftp://teslamateapi',
      'https://8.8.8.8',
      'not a url',
      'demo',
    ]) {
      const c = checkMirrorUrl(raw)
      expect(c.ok, raw).toBe(false)
      expect(c.error, raw).toBeTruthy()
    }
    expect(checkMirrorUrl('').error).toBeNull()
  })

  it('accepts a self-hosted TeslaMateApi on the private network', () => {
    expect(checkMirrorUrl('http://teslamateapi:8080')).toMatchObject({ ok: true, url: 'http://teslamateapi:8080', provider: 'teslamateapi', instance: null, note: null })
    expect(checkMirrorUrl('http://192.168.1.20:8080')).toMatchObject({ ok: true, provider: 'teslamateapi', note: null })
    expect(checkMirrorUrl('http://10.0.0.5')).toMatchObject({ ok: true })
    expect(checkMirrorUrl('http://172.20.0.3:8080')).toMatchObject({ ok: true })
    // A public-looking name is allowed (it may resolve privately) but flagged.
    expect(checkMirrorUrl('https://tmapi.example.com').note).toMatch(/private network/)
  })
})

describe('form helpers', () => {
  it('validates the password and login like the server', () => {
    expect(tokenError('')).toBeNull()
    expect(tokenError('short')).toMatch(/8/)
    expect(tokenError('has a space')).toMatch(/spaces/)
    expect(tokenError('long-enough-1')).toBeNull()
    expect(userError('demo')).toBeNull()
    expect(userError('a:b')).toMatch(/:/)
  })

  it('summarizes a test result', () => {
    const base = { provider: 'myteslamate' as const, units: null, error: null, error_code: null }
    expect(testLine({ ...base, ok: true, cars: [{ id: 1, name: 'Demo' }] })).toBe('Found Demo.')
    expect(testLine({ ...base, ok: true, cars: [{ id: 1, name: 'Demo' }, { id: 2, name: null }] })).toBe('Found 2 cars: Demo, Car 2.')
    expect(testLine({ ...base, ok: true, cars: [] })).toMatch(/no cars/)
    expect(testLine({ ...base, ok: false, cars: [], error: 'Wrong password', error_code: 'unauthorized' })).toBe('Wrong password')
  })

  it('maps save errors (mirror_not_empty opens the confirmation instead)', () => {
    expect(saveError(new ApiError(409, 'mirror_not_empty', 'x'))).toBeNull()
    expect(saveError(new ApiError(409, 'encryption_key_missing', 'x'))).toMatch(/master key/)
    expect(saveError(new ApiError(400, 'mirror_test_failed', 'The login was not accepted'))).toBe('The login was not accepted')
  })

  it('names the provider: MyTeslaMate for *.api.myteslamate.com, else TeslaMateApi', () => {
    const s = (host: string | null, provider?: MirrorStatus['provider']) => ({ host, provider }) as MirrorStatus
    expect(providerOf(s('demo.api.myteslamate.com'))).toBe('myteslamate')
    expect(providerOf(s('teslamateapi'))).toBe('teslamateapi')
    expect(providerOf(s(null))).toBeNull()
    expect(providerOf(s('teslamateapi', 'myteslamate'))).toBe('myteslamate')
    expect(sourceName(s('demo.api.myteslamate.com'))).toBe('MyTeslaMate')
    expect(sourceName(s('teslamateapi'))).toBe('TeslaMateApi')
  })
})
