// Data source helpers (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)"). Pure, so they are unit-tested.
import { ApiError } from '@/api/client'
import type { DataSource, MirrorProvider, MirrorStatus, MirrorTestResult } from '@/api/types'

export const MIRROR_DOCS_URL = 'https://github.com/ApertureEV/aperture/blob/main/docs/MYTESLAMATE.md'
export const SECRETS_DOCS_URL = 'https://github.com/ApertureEV/aperture/blob/main/docs/SECRETS.md'
/** Self-hosted TeslaMate: DATABASE_* on the server (the README). */
export const SELF_HOSTED_DOCS_URL = 'https://github.com/ApertureEV/aperture#readme'
export const MYTESLAMATE_URL = 'https://www.myteslamate.com/'
export const MYTESLAMATE_PRICING_URL = 'https://www.myteslamate.com/pricing/'
/** MyTeslaMate's TeslaMate API add-on host suffix (the backend's `tmapi_myteslamate` allowlist entry). */
export const MYTESLAMATE_SUFFIX = '.api.myteslamate.com'

export const SOURCE_LABEL: Record<DataSource, string> = {
  teslamate: 'TeslaMate (direct database)',
  teslamateapi: 'TeslaMateApi',
}

/** User-facing name of a mirror provider: "MyTeslaMate" for *.api.myteslamate.com, else "TeslaMateApi". */
export const PROVIDER_LABEL: Record<MirrorProvider, string> = {
  myteslamate: 'MyTeslaMate',
  teslamateapi: 'TeslaMateApi',
}

/** The provider of a mirror status (older backends without `provider`: from the host). */
export function providerOf(s: Pick<MirrorStatus, 'host'> & { provider?: MirrorProvider | null } | undefined): MirrorProvider | null {
  if (!s) return null
  if (s.provider) return s.provider
  if (!s.host) return null
  return s.host.toLowerCase().endsWith(MYTESLAMATE_SUFFIX) ? 'myteslamate' : 'teslamateapi'
}

/** "MyTeslaMate" / "TeslaMateApi" for the source row, banner and About. */
export function sourceName(s: MirrorStatus | undefined): string {
  const p = providerOf(s)
  return p ? PROVIDER_LABEL[p] : SOURCE_LABEL.teslamateapi
}

export const AUTH_LABEL: Record<NonNullable<MirrorStatus['auth']>, string> = {
  basic: 'Basic Auth',
  bearer: 'Bearer token',
}

const nf = new Intl.NumberFormat('en-US')
/** "1,234 of 3,000" */
export function ofLine(done: number, total: number): string {
  return `${nf.format(Math.min(done, total))} of ${nf.format(total)}`
}

/** 0..100, rounded down so 99.9 % never reads as done. */
export function percent(done: number, total: number): number {
  if (total <= 0) return 100
  return Math.max(0, Math.min(100, Math.floor((done / total) * 100)))
}

/** Mirror mode with the first import still running: the "Importing your history" ribbon shows. */
export function isImporting(s: MirrorStatus | undefined): s is MirrorStatus {
  return s?.source === 'teslamateapi' && !s.backfill_complete
}

/** Connection state as one word + tone, for the "Connection" row. */
export function reachLine(s: MirrorStatus): { text: string; tone: 'ok' | 'danger' | 'muted' } {
  if (s.blocked_reason) return { text: 'Blocked', tone: 'muted' }
  if (s.reachable === null) return { text: 'Not checked yet', tone: 'muted' }
  return s.reachable ? { text: 'Reachable', tone: 'ok' } : { text: 'Not reachable', tone: 'danger' }
}

// ---------------------------------------------------------------- the connection form

export interface UrlCheck {
  ok: boolean
  /** normalized base URL (scheme + host [+ port]) when ok */
  url: string | null
  host: string | null
  provider: MirrorProvider | null
  /** the MyTeslaMate instance name (first DNS label), the default Basic-auth login */
  instance: string | null
  /** why it can't be used (null while empty or ok) */
  error: string | null
  /** a soft hint: the URL is accepted, but the server must be able to reach it privately */
  note: string | null
}

const EMPTY: UrlCheck = { ok: false, url: null, host: null, provider: null, instance: null, error: null, note: null }
const bad = (error: string): UrlCheck => ({ ...EMPTY, error })
const LABEL = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/

function privateIp(h: string): boolean | null {
  const v4 = h.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/)
  if (v4) {
    const [a, b] = [Number(v4[1]), Number(v4[2])]
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168)
  }
  if (h.startsWith('[')) return /^\[fd[0-9a-f]{2}:/i.test(h)
  return null
}

/**
 * Mirrors the backend's rules (`TmapiConfig::parse`): `https://<instance>.api.myteslamate.com` (one DNS
 * label, port 443), or an `http(s)://` TeslaMateApi on the private network. No path, query or credentials.
 * A bare `demo.api.myteslamate.com` gets `https://`. The backend has the final word (it resolves the host).
 */
export function checkMirrorUrl(raw: string): UrlCheck {
  let v = raw.trim()
  if (!v) return EMPTY
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(v)) {
    if (v.toLowerCase().endsWith(MYTESLAMATE_SUFFIX) || v.toLowerCase().endsWith(`${MYTESLAMATE_SUFFIX}/`)) v = `https://${v}`
    else return bad('Start with https:// (for example https://your-instance.api.myteslamate.com).')
  }
  let u: URL
  try {
    u = new URL(v)
  } catch {
    return bad('That is not a valid URL.')
  }
  if (u.username || u.password) return bad('Leave the login and password out of the URL; use the fields below.')
  if (u.search || u.hash) return bad('Use the base URL only, without ?… or #….')
  if (u.pathname !== '/' && u.pathname !== '') return bad('Use the base URL only, without a path such as /api/v1.')
  const host = u.hostname.toLowerCase()
  const base = `${u.protocol}//${u.host.toLowerCase()}`
  if (host.endsWith(MYTESLAMATE_SUFFIX)) {
    const label = host.slice(0, -MYTESLAMATE_SUFFIX.length)
    if (!LABEL.test(label)) return bad('A MyTeslaMate address looks like https://your-instance.api.myteslamate.com.')
    if (u.protocol !== 'https:' || (u.port && u.port !== '443')) return bad('MyTeslaMate needs https:// on the standard port.')
    return { ...EMPTY, ok: true, url: `https://${host}`, host, provider: 'myteslamate', instance: label }
  }
  if (host === 'myteslamate.com' || host.endsWith('.myteslamate.com'))
    return bad('Use the TeslaMate API address: https://your-instance.api.myteslamate.com.')
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return bad('Use http:// or https://.')
  const ip = privateIp(host)
  if (ip === false) return bad('Only addresses on your private network are allowed for a self-hosted TeslaMateApi.')
  const local = ip === true || !host.includes('.') || /\.(local|lan|internal|home\.arpa)$/.test(host)
  return {
    ...EMPTY,
    ok: true,
    url: base,
    host,
    provider: 'teslamateapi',
    note: local ? null : 'Self-hosted: this name must resolve to an address on your private network, or the server refuses it.',
  }
}

/** The password/token as the backend accepts it: 8..512 characters, no spaces. */
export function tokenError(token: string): string | null {
  if (!token) return null
  if (/\s/.test(token)) return 'The password can’t contain spaces.'
  if (token.length < 8) return 'At least 8 characters.'
  if (token.length > 512) return 'At most 512 characters.'
  return null
}

/** Login: ≤ 128 characters, no ":". */
export function userError(user: string): string | null {
  if (user.includes(':')) return 'The login can’t contain “:”.'
  if (user.length > 128) return 'At most 128 characters.'
  return null
}

/** One line for a test result: "Found Demo" / "Found 2 cars: Demo, Work" / the error. */
export function testLine(r: MirrorTestResult): string {
  if (!r.ok) return r.error ?? 'The connection test failed.'
  const names = r.cars.map((c) => c.name || `Car ${c.id}`)
  if (names.length === 0) return 'Connected, but no cars were found yet.'
  if (names.length === 1) return `Found ${names[0]}.`
  return `Found ${names.length} cars: ${names.join(', ')}.`
}

/** Why a save failed, as the form shows it (null: 409 mirror_not_empty, which opens the confirmation). */
export function saveError(e: unknown): string | null {
  if (!(e instanceof ApiError)) return e instanceof Error ? e.message : e ? String(e) : null
  switch (e.code) {
    case 'mirror_not_empty':
      return null
    case 'encryption_key_missing':
      return 'Saving the password needs encryption at rest: add a master key on the server (see the Secrets guide), then try again.'
    case 'view_only':
      return 'View-only mode is on: nothing can be saved.'
    default:
      return e.message
  }
}

export const isMirrorNotEmpty = (e: unknown) => e instanceof ApiError && e.code === 'mirror_not_empty'
