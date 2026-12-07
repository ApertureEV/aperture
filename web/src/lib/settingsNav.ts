// Settings information architecture (iOS-style): the root list, the drill-down pages, the rows on
// each page (used by search and deep links) and the search itself. Pure, so it is unit-tested.

export type SectionId =
  | 'account'
  | 'general'
  | 'vehicle'
  | 'connectivity'
  | 'charging'
  | 'dcfc'
  | 'fuel'
  | 'places'
  | 'ion'
  | 'notifications'
  | 'privacy'
  | 'remote'
  | 'tesla'
  | 'source'
  | 'myteslamate'
  | 'about'

/** Icon keys, mapped to Iconoir components in the UI (components/settings/ios.tsx). */
export type IconName =
  | 'user' | 'sliders' | 'car' | 'bolt' | 'fuel' | 'gauge' | 'map-pin' | 'sparkles' | 'bell' | 'shield' | 'globe' | 'plug' | 'info' | 'database' | 'antenna'

export interface SettingDef {
  /** unique within the section; rendered as data-setting="<section>.<id>" */
  id: string
  label: string
  keywords?: string[]
  /** lives behind the page's "Advanced" row */
  advanced?: boolean
}

export interface SectionDef {
  id: SectionId
  title: string
  icon: IconName
  /** grey line under the title in the root list */
  summary: string
  /** child page of another section (not in the root list) */
  parent?: SectionId
  /** shown in the root list instead of this section when it applies (see `rootGroups`) */
  replaces?: SectionId
  keywords: string[]
  rows: SettingDef[]
}

export const SECTIONS: SectionDef[] = [
  {
    id: 'account',
    title: 'Account',
    icon: 'user',
    summary: 'Signed-in user, sign-in method, sign out',
    keywords: ['user', 'login', 'logout', 'sso', 'profile'],
    rows: [
      { id: 'user', label: 'Signed in as', keywords: ['email', 'user', 'name'] },
      { id: 'method', label: 'Sign-in method', keywords: ['auth', 'sso', 'cloudflare', 'pangolin', 'password', 'tailscale'] },
      { id: 'signout', label: 'Sign out', keywords: ['logout', 'log out'] },
    ],
  },
  {
    id: 'general',
    title: 'General',
    icon: 'sliders',
    summary: 'Theme, currency, units',
    keywords: ['preferences', 'appearance'],
    rows: [
      { id: 'theme', label: 'Appearance', keywords: ['theme', 'dark', 'light', 'mode'] },
      { id: 'currency', label: 'Currency', keywords: ['money', 'usd', 'eur', 'price'] },
      { id: 'units', label: 'Units', keywords: ['miles', 'km', 'kilometres', 'temperature', 'celsius', 'fahrenheit', 'distance'] },
      { id: 'range', label: 'Preferred range', keywords: ['ideal', 'rated'], advanced: true },
      { id: 'language', label: 'Language', keywords: ['locale'], advanced: true },
      { id: 'heatmap', label: 'Heat-map detail', keywords: ['h3', 'resolution', 'map'], advanced: true },
      { id: 'trip-gap', label: 'Trip gap', keywords: ['trips', 'grouping'], advanced: true },
      { id: 'trip-min', label: 'Trip minimum distance', keywords: ['trips'], advanced: true },
    ],
  },
  {
    id: 'vehicle',
    title: 'Vehicle',
    icon: 'car',
    summary: 'Profile, warranty, recalls',
    keywords: ['car', 'vin', 'tesla', 'model'],
    rows: [
      { id: 'profile', label: 'Vehicle profile', keywords: ['spec', 'battery', 'vin'] },
      { id: 'delivery', label: 'Delivery date', keywords: ['warranty', 'start'] },
      { id: 'recalls', label: 'Check recalls', keywords: ['nhtsa', 'safety', 'recall'] },
      { id: 'vin-decode', label: 'Decode VIN with NHTSA', keywords: ['nhtsa', 'vpic', 'vin'], advanced: true },
    ],
  },
  {
    id: 'connectivity',
    title: 'Vehicle Connectivity',
    icon: 'antenna',
    summary: 'TeslaMate, RivianMate and other data sources',
    keywords: ['teslamate', 'rivianmate', 'rivian', 'lucid', 'byd', 'xiaomi', 'data source', 'logger', 'mirror', 'provider', 'sync'],
    rows: [
      { id: 'teslamate', label: 'TeslaMate', keywords: ['tesla', 'database', 'postgres'] },
      { id: 'rivianmate', label: 'RivianMate', keywords: ['rivian', 'r1t', 'r1s', 'r2', 'mirror', 'sync'] },
      { id: 'planned', label: 'Coming later', keywords: ['lucidmate', 'bydmate', 'xiaomimate', 'lucid', 'byd', 'xiaomi'] },
    ],
  },
  {
    id: 'charging',
    title: 'Charging & Prices',
    icon: 'bolt',
    summary: 'Time-of-use pricing, DCFC Tracker, fuel comparison, CO₂',
    keywords: ['cost', 'price', 'tariff', 'kwh'],
    rows: [
      { id: 'tou', label: 'Time-of-use pricing', keywords: ['geofence', 'tariff', 'peak', 'off-peak', 'rates'] },
      { id: 'dcfc', label: 'DCFC Tracker', keywords: ['supercharger', 'fast charging', 'dc'] },
      { id: 'fuel', label: 'Fuel comparison', keywords: ['petrol', 'gas', 'savings', 'mpg'] },
      { id: 'co2', label: 'CO₂', keywords: ['carbon', 'co2', 'emissions', 'grid'] },
    ],
  },
  {
    id: 'dcfc',
    parent: 'charging',
    title: 'DCFC Tracker',
    icon: 'gauge',
    summary: 'Prices for DC fast-charging sessions',
    keywords: ['supercharger', 'fast charging', 'dc', 'price lookup'],
    rows: [
      { id: 'key', label: 'API key', keywords: ['key', 'token', 'dcfc'] },
      { id: 'enabled', label: 'Look up prices', keywords: ['background', 'sync'] },
      { id: 'mode', label: 'When a price is found', keywords: ['auto', 'recommended', 'suggest'] },
      { id: 'test', label: 'Test key', keywords: ['usage', 'plan'], advanced: true },
      { id: 'member', label: 'Tesla member rate', keywords: ['supercharger'], advanced: true },
      { id: 'sync', label: 'Sync now', keywords: ['status', 'refresh'], advanced: true },
    ],
  },
  {
    id: 'fuel',
    parent: 'charging',
    title: 'Fuel comparison',
    icon: 'fuel',
    summary: 'Savings vs. a comparable gas car',
    keywords: ['petrol', 'gas', 'gasoline', 'savings'],
    rows: [
      { id: 'compared', label: 'Compared with', keywords: ['vehicle class', 'mpg', 'consumption'] },
      { id: 'source', label: 'Fuel price', keywords: ['eia', 'manual', 'average'] },
      { id: 'my-price', label: 'My price', keywords: ['gallon', 'litre'] },
      { id: 'co2', label: 'Grid carbon intensity', keywords: ['co2', 'carbon', 'emissions', 'grid'] },
      { id: 'grade', label: 'Fuel grade', keywords: ['regular', 'premium'], advanced: true },
      { id: 'eia', label: 'EIA fuel prices', keywords: ['eia', 'api key', 'online', 'region'], advanced: true },
      { id: 'ecb', label: 'ECB exchange rates', keywords: ['ecb', 'fx', 'currency', 'exchange'], advanced: true },
    ],
  },
  {
    id: 'places',
    title: 'Places',
    icon: 'map-pin',
    summary: 'Geofences, private places',
    keywords: ['geofence', 'home', 'work', 'location'],
    rows: [
      { id: 'geofences', label: 'Geofences', keywords: ['home', 'work', 'places'] },
      { id: 'parking', label: 'Hide places from the parking heat map', keywords: ['parking', 'privacy', 'home', 'work', 'heat map'] },
    ],
  },
  {
    id: 'ion',
    title: 'Ion',
    icon: 'sparkles',
    summary: 'Assistant provider, keys, spend cap, MCP clients',
    keywords: ['ai', 'assistant', 'llm', 'claude', 'openai', 'gemini', 'chat'],
    rows: [
      { id: 'enabled', label: 'Ion', keywords: ['assistant', 'enable'] },
      { id: 'provider', label: 'Provider', keywords: ['anthropic', 'openai', 'gemini', 'local', 'ollama'] },
      { id: 'key', label: 'API key', keywords: ['key', 'token'] },
      { id: 'cap', label: 'Monthly spend cap', keywords: ['budget', 'cost', 'usage'] },
      { id: 'model', label: 'Model', advanced: true },
      { id: 'effort', label: 'Effort', keywords: ['thinking'], advanced: true },
      { id: 'location', label: 'Share precise locations', keywords: ['privacy', 'coordinates'], advanced: true },
      { id: 'mcp', label: 'MCP server', keywords: ['mcp', 'claude desktop', 'claude code', 'tokens', 'clients'], advanced: true },
    ],
  },
  {
    id: 'notifications',
    title: 'Notifications',
    icon: 'bell',
    summary: 'ntfy or webhook alerts',
    keywords: ['ntfy', 'webhook', 'push', 'alerts'],
    rows: [
      { id: 'enabled', label: 'Send notifications', keywords: ['push'] },
      { id: 'service', label: 'Service', keywords: ['ntfy', 'webhook'] },
      { id: 'url', label: 'Topic URL', keywords: ['webhook url', 'ntfy topic'] },
      { id: 'test', label: 'Send test' },
      { id: 'token', label: 'Access token', keywords: ['bearer', 'secret'], advanced: true },
      { id: 'events', label: 'Alerts', keywords: ['charging complete', 'unplugged', 'events'], advanced: true },
    ],
  },
  {
    id: 'privacy',
    title: 'Privacy & Security',
    icon: 'shield',
    summary: 'View-only, Ultra Secure Mode, internet access, vehicle controls, encryption',
    keywords: ['security', 'privacy', 'offline', 'egress', 'lockdown', 'read-only'],
    rows: [
      { id: 'viewonly', label: 'View-only mode', keywords: ['read-only', 'readonly', 'lock', 'display only'] },
      { id: 'ultra', label: 'Ultra Secure Mode', keywords: ['offline', 'lockdown', 'airplane'] },
      { id: 'internet', label: 'Internet Access', keywords: ['egress', 'offline', 'network'] },
      { id: 'controls', label: 'Vehicle Controls', keywords: ['commands', 'car control', 'teslamateapi'] },
      { id: 'encryption', label: 'Encryption', keywords: ['encryption', 'master key', 'age', 'secrets', 'at rest', 'keygen'] },
      { id: 'location', label: 'Location sharing for Ion', keywords: ['coordinates', 'ai', 'privacy'], advanced: true },
      { id: 'vin', label: 'VIN masking', keywords: ['vin', 'privacy'], advanced: true },
      { id: 'fingerprint', label: 'Egress fingerprint', keywords: ['build', 'integrity', 'sha256'], advanced: true },
      { id: 'egress', label: 'Network destinations', keywords: ['egress', 'hosts', 'allowlist'], advanced: true },
      { id: 'audit', label: 'Command audit log', keywords: ['commands', 'log', 'history'], advanced: true },
    ],
  },
  {
    id: 'remote',
    title: 'Remote Access',
    icon: 'globe',
    summary: 'How Aperture is reached and protected',
    keywords: ['tailscale', 'cloudflare', 'pangolin', 'proxy', 'auth', 'sso'],
    rows: [
      { id: 'mode', label: 'Access method', keywords: ['tailscale', 'cloudflare', 'pangolin', 'password'] },
      { id: 'logout', label: 'Sign-out URL', keywords: ['logout'] },
    ],
  },
  {
    id: 'source',
    title: 'Data source',
    icon: 'database',
    summary: 'TeslaMate or a self-hosted TeslaMateApi',
    keywords: ['teslamate', 'teslamateapi', 'mirror', 'database', 'import', 'sync'],
    rows: [
      { id: 'mode', label: 'Source', keywords: ['teslamate', 'teslamateapi', 'mirror', 'direct'] },
      { id: 'host', label: 'TeslaMateApi host', keywords: ['url', 'endpoint', 'auth', 'basic', 'bearer', 'token', 'password'] },
      { id: 'status', label: 'Last sync', keywords: ['reachable', 'error', 'connection', 'status'] },
      { id: 'backfill', label: 'History import', keywords: ['backfill', 'progress', 'drives', 'charges'] },
      { id: 'sync', label: 'Sync now', keywords: ['refresh', 'import'] },
    ],
  },
  {
    id: 'myteslamate',
    replaces: 'source',
    title: 'MyTeslaMate',
    icon: 'database',
    summary: 'TeslaMate API and API Access',
    keywords: ['myteslamate', 'teslamate api', 'api access', 'data source', 'import', 'sync', 'supercharger'],
    rows: [
      { id: 'tmapi', label: 'TeslaMate API', keywords: ['host', 'url', 'login', 'password', 'basic', 'status', 'connection'] },
      { id: 'backfill', label: 'History import', keywords: ['backfill', 'progress', 'drives', 'charges'] },
      { id: 'sync', label: 'Sync now', keywords: ['refresh', 'import'] },
      { id: 'change', label: 'Change or disconnect', keywords: ['instance', 'password', 'remove'] },
      { id: 'access', label: 'API Access', keywords: ['fleet', 'supercharger', 'bills', 'pay as you go', 'credits', 'token'] },
    ],
  },
  {
    id: 'tesla',
    title: 'Tesla Connection',
    icon: 'plug',
    summary: 'Billed Supercharger sessions, FSD miles',
    keywords: ['fleet', 'teslemetry', 'myteslamate', 'tesla api', 'supercharger', 'fsd'],
    rows: [
      { id: 'provider', label: 'Connection for Aperture', keywords: ['provider', 'teslemetry', 'myteslamate', 'fleet api', 'region'] },
      { id: 'token', label: 'Access token', keywords: ['token', 'key', 'tesla'] },
      { id: 'client', label: 'Client id', keywords: ['tesla developer', 'fleet api'] },
      { id: 'test', label: 'Test connection', keywords: ['vehicles'] },
      { id: 'import', label: 'Import Supercharger costs', keywords: ['billing', 'supercharger', 'cost'], advanced: true },
      { id: 'overwrite', label: 'Replace manual costs', keywords: ['billing'], advanced: true },
      { id: 'fsd', label: 'FSD miles', keywords: ['full self-driving', 'teslemetry'], advanced: true },
      { id: 'cap', label: 'Daily API call cap', keywords: ['limit', 'quota'], advanced: true },
      { id: 'backfill', label: 'Import history from', keywords: ['backfill', 'history'], advanced: true },
      { id: 'status', label: 'Sync status', keywords: ['sync', 'rematch', 'sessions'], advanced: true },
      { id: 'compare', label: 'Compare providers', keywords: ['pricing', 'comparison'], advanced: true },
    ],
  },
  {
    id: 'about',
    title: 'About',
    icon: 'info',
    summary: 'Version, health, links',
    keywords: ['version', 'status', 'docs', 'github', 'demo'],
    rows: [
      { id: 'version', label: 'Version' },
      { id: 'health', label: 'Health', keywords: ['database', 'mqtt', 'status', 'schema'] },
      { id: 'fingerprint', label: 'Egress fingerprint', keywords: ['build', 'sha256'] },
      { id: 'docs', label: 'Documentation', keywords: ['help'] },
      { id: 'demo', label: 'Live demo' },
      { id: 'github', label: 'GitHub', keywords: ['source', 'code', 'issues'] },
    ],
  },
]

/** The root list, iOS-style clusters (account is rendered as the profile card on top). */
export const ROOT_GROUPS: SectionId[][] = [
  ['account'],
  ['general', 'vehicle', 'connectivity', 'charging', 'places'],
  ['ion', 'notifications'],
  ['privacy', 'remote', 'source', 'tesla'],
  ['about'],
]

const BY_ID = new Map(SECTIONS.map((s) => [s.id, s]))

/** Sections that only show in place of another one (MyTeslaMate instead of Data source). */
export const ALTERNATES: SectionId[] = SECTIONS.filter((s) => s.replaces).map((s) => s.id)

/**
 * The root list for this server: "MyTeslaMate" replaces "Data source" when the mirror's provider is
 * MyTeslaMate; otherwise the alternates are left out.
 */
export function rootGroups(mirrorProvider: 'myteslamate' | 'teslamateapi' | null | undefined): SectionId[][] {
  const swap = mirrorProvider === 'myteslamate'
  return ROOT_GROUPS.map((g) => g.map((id) => (swap && id === 'source' ? 'myteslamate' : id)))
}

/** Sections hidden from search for this server (the counterpart of `rootGroups`). */
export function hiddenSections(mirrorProvider: 'myteslamate' | 'teslamateapi' | null | undefined): SectionId[] {
  return mirrorProvider === 'myteslamate' ? ['source'] : ALTERNATES
}

export function section(id: string): SectionDef | undefined {
  return BY_ID.get(id as SectionId)
}

export function hasAdvanced(id: SectionId): boolean {
  return !!section(id)?.rows.some((r) => r.advanced)
}

/** Breadcrumb trail from the root (exclusive) to `id` (inclusive). */
export function trail(id: SectionId): SectionDef[] {
  const out: SectionDef[] = []
  for (let s = section(id); s; s = s.parent ? section(s.parent) : undefined) out.unshift(s)
  return out
}

/** `/settings/<id>` or `/settings/<id>/advanced`. */
export function sectionPath(id: SectionId, advanced = false): string {
  return `/settings/${id}${advanced ? '/advanced' : ''}`
}

/** Old `/settings#hash` anchors → the new page. */
export const LEGACY_HASH: Record<string, { section: SectionId; row?: string }> = {
  ion: { section: 'ion' },
  mcp: { section: 'ion', row: 'mcp' },
  vehicle: { section: 'vehicle' },
  savings: { section: 'fuel' },
  insights: { section: 'general', row: 'trip-gap' },
  dcfc: { section: 'dcfc' },
  notifications: { section: 'notifications' },
  parking: { section: 'places', row: 'parking' },
  tesla: { section: 'tesla' },
}

export interface SearchResult {
  section: SectionDef
  /** undefined: the page itself matched */
  row?: SettingDef
  path: string
  /** value for the `hl` search param ("<section>.<row>") */
  hl?: string
  score: number
}

const norm = (s: string) =>
  s
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/₂/g, '2')
    .replace(/[^a-z0-9]+/g, ' ')
    .trim()

/** 3 = starts with the query, 2 = a word starts with it, 1 = contains it, 0 = no match. */
function score(text: string, q: string): number {
  const t = norm(text)
  if (!t || !q) return 0
  if (t.startsWith(q)) return 3
  if (` ${t}`.includes(` ${q}`)) return 2
  return t.includes(q) ? 1 : 0
}

/**
 * Matches setting names (weighted highest), then keywords and page titles. Every word of the query
 * must match somewhere in the row (or its page). Best first, at most `limit`.
 */
export function searchSettings(query: string, limit = 12, hidden: readonly SectionId[] = ALTERNATES): SearchResult[] {
  const q = norm(query)
  if (!q) return []
  const words = q.split(' ')
  const out: SearchResult[] = []
  for (const s of SECTIONS) {
    if (hidden.includes(s.id)) continue
    const pageTexts = [s.title, ...s.keywords]
    const pageScore = (w: string) => Math.max(score(s.title, w) * 2, ...s.keywords.map((k) => score(k, w)))
    const page = words.every((w) => pageTexts.some((t) => score(t, w) > 0)) ? words.reduce((a, w) => a + pageScore(w), 0) : 0
    if (page > 0) out.push({ section: s, path: sectionPath(s.id), score: page + 1 })
    for (const r of s.rows) {
      let total = 0
      for (const w of words) {
        const best = Math.max(score(r.label, w) * 3, ...(r.keywords ?? []).map((k) => score(k, w) * 2), score(s.title, w))
        if (best === 0) {
          total = 0
          break
        }
        total += best
      }
      if (total > 0) out.push({ section: s, row: r, path: sectionPath(s.id, !!r.advanced), hl: `${s.id}.${r.id}`, score: total + 0.5 })
    }
  }
  return out.sort((a, b) => b.score - a.score || a.section.title.localeCompare(b.section.title)).slice(0, limit)
}

/** Every row id, for the "every setting stays reachable" test. */
export function allRowKeys(): string[] {
  return SECTIONS.flatMap((s) => s.rows.map((r) => `${s.id}.${r.id}`))
}
