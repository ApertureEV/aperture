// Smoke test for the GitHub Pages demo. Drives a headless Chrome over the DevTools protocol with no
// npm dependencies (Node 22+ has a global WebSocket; GitHub's ubuntu runners ship Google Chrome).
// It serves dist/ under /aperture/ (scripts/serve-demo.mjs) unless a base URL is given, then at
// 1440 px and 390 px:
//   - checks the default scenario: parked at Home, plugged in and charging, not moving;
//   - loads every route, then clicks every tab on the page (Insights sections, Time to go, Map,
//     Geofences, Charging, Wrapped; not the theme switch);
//   - switches every demo-control phase and sign-in mode on the overview;
//   - on the overview, the energy map and a drive, checks the basemap loads the way the real app
//     loads it: GET /api/v1/map/config, then HTTP Range requests (206) for dist/tiles/basemap.pmtiles
//     that the MSW service worker does not touch, and MapLibre reports the tiles loaded with roads
//     and labels drawn (window.__apertureMapReady, demo builds only);
// and fails on any console error, uncaught exception, failed request, error-state / error-boundary
// text, a missing demo banner, an unrouted page, or horizontal overflow at 390 px.
//   pnpm build:demo && pnpm smoke:demo [baseUrl]
//   CHROME_PATH=/path/to/chrome overrides the browser; SMOKE_HEADFUL=1 shows the window.
//   The basemap checks need dist/tiles/basemap.pmtiles (scripts/fetch-basemap.sh); without it they are
//   skipped, unless SMOKE_REQUIRE_BASEMAP=1 (CI and the Pages deploy), which makes it a failure.
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const VIEWPORTS = [
  { name: 'desktop', width: 1440, height: 900, mobile: false, scale: 1 },
  { name: 'phone', width: 390, height: 844, mobile: true, scale: 2 },
]
const ROUTES = [
  '', 'drives', 'drives/:drive', 'charging', 'charging/:charge', 'charging/networks/tesla', 'charging/networks/home', 'map', 'geofences', 'parking',
  'insights', 'insights/vehicle', 'insights/energy', 'insights/trips', 'insights/trips/:trip', 'insights/fsd', 'insights/wrapped', 'insights/report', 'settings',
]
/** Tab groups not to click (they change state the next pages depend on). */
const SKIP_TABLISTS = new Set(['Theme'])
/** Text that only shows when a page failed: ErrorState, the router's error boundary, the 404 page. */
const ERROR_TEXT = ['Couldn’t load this', "Couldn't load this", 'Something went wrong', 'Page not found']
const SETTLE_MS = 1300

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

function chromePath() {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH
  const candidates = [
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
    '/usr/bin/google-chrome',
    '/usr/bin/google-chrome-stable',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
  ]
  const found = candidates.find((p) => fs.existsSync(p))
  if (!found) throw new Error('smoke: no Chrome found; set CHROME_PATH')
  return found
}

// ---------------------------------------------------------------- processes
const children = []
function cleanup() {
  for (const c of children) {
    try {
      c.kill('SIGTERM')
    } catch {
      /* gone */
    }
  }
}
process.on('exit', cleanup)
for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => process.exit(130))

/** Spawn and resolve with the first stdout/stderr match of `re`. */
function startProcess(cmd, args, re, what) {
  return new Promise((resolve, reject) => {
    const p = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'] })
    children.push(p)
    let buf = ''
    const t = setTimeout(() => reject(new Error(`smoke: ${what} did not start:\n${buf.slice(-2000)}`)), 30_000)
    const on = (d) => {
      buf += d
      const m = re.exec(buf)
      if (m) {
        clearTimeout(t)
        resolve({ proc: p, match: m })
      }
    }
    p.stdout.on('data', on)
    p.stderr.on('data', on)
    p.on('exit', (code) => reject(new Error(`smoke: ${what} exited (${code}):\n${buf.slice(-2000)}`)))
  })
}

// ---------------------------------------------------------------- DevTools protocol
class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url)
    this.id = 0
    this.pending = new Map()
    this.listeners = new Set()
    this.ws.onmessage = (ev) => {
      const msg = JSON.parse(String(ev.data))
      if (msg.id != null) {
        const p = this.pending.get(msg.id)
        this.pending.delete(msg.id)
        if (msg.error) p?.reject(new Error(`${p.method}: ${msg.error.message}`))
        else p?.resolve(msg.result)
      } else for (const fn of this.listeners) fn(msg)
    }
  }
  ready() {
    return new Promise((resolve, reject) => {
      this.ws.onopen = resolve
      this.ws.onerror = () => reject(new Error('smoke: DevTools connection failed'))
    })
  }
  send(method, params = {}, sessionId) {
    const id = ++this.id
    this.ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }))
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject, method }))
  }
}

class Page {
  constructor(cdp, sessionId) {
    this.cdp = cdp
    this.sid = sessionId
    /** Every problem the browser reported, in order; checks slice from a mark. */
    this.log = []
    /** The URL last navigated to. */
    this.document = null
    /** Basemap (.pmtiles) requests by request id: { range, status, fromServiceWorker, failed }. */
    this.basemap = new Map()
    cdp.listeners.add((m) => {
      if (m.sessionId !== sessionId) return
      if (m.method === 'Network.requestWillBeSent' && /\/tiles\/[^/?]+\.pmtiles(\?|$)/.test(m.params.request.url)) {
        const h = m.params.request.headers
        this.basemap.set(m.params.requestId, { url: m.params.request.url, method: m.params.request.method, range: h.Range ?? h.range ?? null, status: null, fromServiceWorker: false, failed: null })
      } else if (m.method === 'Network.responseReceived' && this.basemap.has(m.params.requestId)) {
        Object.assign(this.basemap.get(m.params.requestId), { status: m.params.response.status, fromServiceWorker: !!m.params.response.fromServiceWorker })
      } else if (m.method === 'Network.loadingFailed' && this.basemap.has(m.params.requestId)) {
        this.basemap.get(m.params.requestId).failed = m.params.errorText
      }
      if (m.method === 'Runtime.consoleAPICalled' && (m.params.type === 'error' || m.params.type === 'assert'))
        this.log.push(`console.error: ${m.params.args.map((a) => a.value ?? a.description ?? a.type).join(' ')}`)
      else if (m.method === 'Runtime.exceptionThrown') {
        const d = m.params.exceptionDetails
        this.log.push(`uncaught: ${d.exception?.description ?? d.text}`)
      } else if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error' && !expectedFailure(m.params.entry, this.document))
        this.log.push(`${m.params.entry.source}: ${m.params.entry.text}${m.params.entry.url ? ` (${m.params.entry.url})` : ''}`)
    })
  }
  send(method, params) {
    return this.cdp.send(method, params, this.sid)
  }
  async eval(expression) {
    const r = await this.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })
    if (r.exceptionDetails) throw new Error(`eval: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`)
    return r.result.value
  }
  async waitFor(expression, timeout = 15_000) {
    const end = Date.now() + timeout
    while (Date.now() < end) {
      try {
        if (await this.eval(expression)) return true
      } catch {
        /* navigating */
      }
      await sleep(100)
    }
    return false
  }
  mark() {
    return this.log.length
  }
  since(mark) {
    return this.log.slice(mark)
  }
}

/** Basemap tiles are added by scripts/fetch-basemap.sh, not by `pnpm build:demo`; without them the probe 404s. */
const BASEMAP_BUILT = fs.existsSync(path.join(HERE, '..', 'dist', 'tiles', 'basemap.pmtiles'))
if (process.env.SMOKE_REQUIRE_BASEMAP === '1' && !BASEMAP_BUILT && !process.argv[2])
  throw new Error('smoke: SMOKE_REQUIRE_BASEMAP=1 but dist/tiles/basemap.pmtiles is missing; run scripts/fetch-basemap.sh dist/tiles/basemap.pmtiles')
/** Allowed while a check expects it, e.g. the 401s of a signed-out password-mode session. */
const allow = { unauthorized: false }

/**
 * Failed requests that are not bugs: GitHub Pages answers a deep link (/aperture/drives/1) with
 * 404.html, which boots the SPA, so the document itself logs a 404; the missing local basemap.
 */
function expectedFailure(entry, documentUrl) {
  if (entry.source !== 'network' || !entry.url) return false
  if (documentUrl && entry.url === documentUrl && /status of 404/.test(entry.text)) return true
  if (!BASEMAP_BUILT && entry.url.endsWith('/tiles/basemap.pmtiles') && /status of 404/.test(entry.text)) return true
  if (allow.unauthorized && /status of 401/.test(entry.text)) return true
  return false
}

// ---------------------------------------------------------------- checks
const failures = []
let checks = 0
function report(label, problems) {
  checks++
  console.log(`${problems.length ? 'FAIL' : 'ok  '} ${label}${problems.length ? `  ← ${problems.join('; ')}` : ''}`)
  if (problems.length) failures.push(`${label}: ${problems.join('; ')}`)
}

async function settle(page) {
  const ok = await page.waitFor(`!!document.querySelector('[data-demo-banner]') && !!document.querySelector('main')`)
  await sleep(SETTLE_MS)
  return ok
}

async function pageProblems(page, vp) {
  const s = await page.eval(
    `({ path: location.pathname, w: innerWidth, sw: document.documentElement.scrollWidth, banner: !!document.querySelector('[data-demo-banner]'), text: document.body.innerText, title: document.querySelector('h1')?.textContent ?? null })`,
  )
  const problems = []
  if (!s.banner) problems.push('no demo banner')
  for (const t of ERROR_TEXT) if (s.text.includes(t)) problems.push(`shows "${t}"`)
  if (vp.mobile) {
    let wide = Math.max(s.sw, s.w)
    if (wide > vp.width) {
      // Charts size themselves after layout; measure once more before calling it overflow.
      await sleep(800)
      wide = await page.eval('Math.max(document.documentElement.scrollWidth, innerWidth)')
    }
    if (wide > vp.width) {
      const culprits = await page.eval(
        `[...document.querySelectorAll('body *')].filter((e) => { const r = e.getBoundingClientRect(); return r.right > ${vp.width + 1} && r.width > 0 && ![...e.children].some((c) => c.getBoundingClientRect().right > ${vp.width + 1}) }).slice(0, 3).map((e) => e.tagName.toLowerCase() + '.' + String(e.className).split(' ').slice(0, 4).join('.') + ' "' + (e.textContent || '').trim().slice(0, 24) + '"')`,
      )
      problems.push(`horizontal overflow ${wide}px > ${vp.width}px (${culprits.join(', ')})`)
    }
  }
  return { problems, title: s.title }
}

/** Clicks every tab of every tab group on the current page and checks after each click. */
async function sweepTabs(page, vp, where) {
  const groups = await page.eval(
    `[...document.querySelectorAll('main [role=tablist]')].map((l) => ({ label: l.getAttribute('aria-label') ?? '', tabs: [...l.querySelectorAll('[role=tab]')].map((t) => t.textContent.trim()) }))`,
  )
  for (const g of groups) {
    if (SKIP_TABLISTS.has(g.label)) continue
    for (let i = 0; i < g.tabs.length; i++) {
      const m = page.mark()
      const clicked = await page.eval(
        `(() => { const l = [...document.querySelectorAll('main [role=tablist]')].find((x) => (x.getAttribute('aria-label') ?? '') === ${JSON.stringify(g.label)}); const t = l?.querySelectorAll('[role=tab]')[${i}]; if (!t) return false; t.click(); return true })()`,
      )
      if (!clicked) continue
      await sleep(SETTLE_MS)
      const { problems } = await pageProblems(page, vp)
      problems.push(...page.since(m))
      report(`${vp.name.padEnd(7)} ${where} › ${g.label || 'tabs'} › ${g.tabs[i]}`, problems)
    }
  }
}

async function liveState(page, base) {
  return page.eval(`fetch(${JSON.stringify(`${new URL(base).pathname}api/v1/cars/1/state`)}).then((r) => r.json())`)
}

/** The demo must open parked at Home, plugged in and charging, with nothing moving. */
async function checkDefaultScenario(page, base) {
  const problems = []
  const a = await liveState(page, base)
  await sleep(4500) // a couple of SSE ticks
  const b = await liveState(page, base)
  if (a.state !== 'charging') problems.push(`state is ${a.state}, expected charging`)
  if (a.geofence !== 'Home') problems.push(`geofence is ${a.geofence}, expected Home`)
  if (!a.plugged_in) problems.push('not plugged in')
  if (a.shift_state !== 'P' || a.speed !== 0) problems.push(`moving (shift ${a.shift_state}, speed ${a.speed})`)
  if (!(a.charger_power >= 10 && a.charger_power <= 12)) problems.push(`charger power ${a.charger_power} kW, expected ~11`)
  if (a.latitude !== b.latitude || a.longitude !== b.longitude) problems.push('position changed while parked')
  if (!(b.charge_energy_added > a.charge_energy_added)) problems.push('energy added did not rise')
  if (!(b.time_to_full_charge <= a.time_to_full_charge && b.time_to_full_charge > 0)) problems.push('time to full did not count down')
  if (!(b.battery_level >= a.battery_level)) problems.push('SoC went down')
  const badge = await page.eval(`[...document.querySelectorAll('main h1 ~ div, main h1 + div')].some((e) => /Charging/.test(e.textContent))`)
  if (!badge) problems.push('overview does not show Charging')
  report(`default  scenario: parked at Home, charging ${a.charger_power} kW, SoC ${a.battery_level}%, ${a.time_to_full_charge} h to full`, problems)
}

/** Every demo-control chip on the overview, then back to the defaults. */
async function sweepDemoControls(page, vp) {
  const open = () => page.eval(`(() => { if (document.querySelector('[data-demo-controls]')) return true; document.querySelector('[data-demo-controls-button]')?.click(); return true })()`)
  const chips = async (label) => {
    await open()
    await page.waitFor(`!!document.querySelector('[data-demo-controls] [role=radiogroup][aria-label=${JSON.stringify(label)}]')`, 5000)
    return page.eval(`[...document.querySelectorAll('[data-demo-controls] [role=radiogroup][aria-label=${JSON.stringify(label)}] [role=radio]')].map((b) => b.textContent.trim())`)
  }
  const click = (label, name) =>
    page.eval(
      `(() => { const b = [...document.querySelectorAll('[data-demo-controls] [role=radiogroup][aria-label=${JSON.stringify(label)}] [role=radio]')].find((x) => x.textContent.trim() === ${JSON.stringify(name)}); b?.click(); return !!b })()`,
    )
  for (const label of ['Car phase', 'Auth mode']) {
    const names = await chips(label)
    if (!names.length) {
      report(`${vp.name.padEnd(7)} demo controls › ${label}`, ['chips not found'])
      continue
    }
    let prev = null
    for (const name of [...names.slice(1), names[0]]) {
      // Signed out in password mode, requests answer 401 (late ones land in the next check too).
      allow.unauthorized = label === 'Auth mode' && (name === 'Password' || prev === 'Password')
      prev = name
      const m = page.mark()
      await open()
      await page.waitFor(`!!document.querySelector('[data-demo-controls]')`, 5000)
      await click(label, name)
      await sleep(label === 'Car phase' ? 4500 : SETTLE_MS) // let the stream tick in each phase
      const problems = page.since(m)
      // Password mode shows the sign-in page (no main/h1), which is expected.
      if (!(label === 'Auth mode' && name === 'Password')) {
        const text = await page.eval('document.body.innerText')
        for (const t of ERROR_TEXT) if (text.includes(t)) problems.push(`shows "${t}"`)
      }
      report(`${vp.name.padEnd(7)} demo controls › ${label} › ${name}`, problems)
    }
    allow.unauthorized = false
  }
  // Every switch (car controls, Ultra Secure lock, …): flip it, check, flip it back.
  await open()
  await page.waitFor(`!!document.querySelector('[data-demo-controls]')`, 5000)
  const switches = await page.eval(`[...document.querySelectorAll('[data-demo-controls] [role=switch]')].map((b) => b.getAttribute('aria-label') ?? '')`)
  for (const name of switches) {
    for (const step of ['flip', 'restore']) {
      const m = page.mark()
      await open()
      await page.waitFor(`!!document.querySelector('[data-demo-controls]')`, 5000)
      await page.eval(`(() => { const b = [...document.querySelectorAll('[data-demo-controls] [role=switch]')].find((x) => (x.getAttribute('aria-label') ?? '') === ${JSON.stringify(name)}); b?.click(); return !!b })()`)
      await sleep(SETTLE_MS)
      const problems = page.since(m)
      const text = await page.eval('document.body.innerText')
      for (const t of ERROR_TEXT) if (text.includes(t)) problems.push(`shows "${t}"`)
      report(`${vp.name.padEnd(7)} demo controls › ${name} › ${step}`, problems)
    }
  }
}

/**
 * The basemap must load exactly as in the real app: the page asks GET /api/v1/map/config (mocked),
 * gets `pmtiles_url` (/aperture/tiles/basemap.pmtiles, a static file here, served by the backend
 * there), and the pmtiles client reads it with HTTP Range requests that the MSW worker never sees.
 * Then every map on the page must report its basemap tiles loaded, with roads and labels drawn.
 */
async function checkBasemap(page, vp, url, label) {
  page.basemap.clear()
  const m = page.mark()
  page.document = url
  await page.send('Page.navigate', { url })
  await settle(page)
  const ok = `(window.__apertureMapReady?.() ?? []).length > 0 && window.__apertureMapReady().every((s) => !s.moving && s.basemap && s.tilesLoaded && s.roads > 0 && s.labels > 0)`
  const ready = await page.waitFor(ok, 25_000)
  const maps = (await page.eval('window.__apertureMapReady?.() ?? []')) ?? []
  const reqs = [...page.basemap.values()]
  const problems = []
  if (!maps.length) problems.push('no map on the page (window.__apertureMapReady)')
  if (!ready)
    for (const [i, s] of maps.entries())
      problems.push(`map ${i}: moving ${s.moving}, basemap ${s.basemap}, tiles loaded ${s.tilesLoaded}, roads ${s.roads}, labels ${s.labels} at z${s.zoom.toFixed(1)} ${s.center.map((n) => n.toFixed(3)).join(',')}`)
  const ranged = reqs.filter((r) => r.method === 'GET' && r.range && r.status === 206)
  if (!ranged.length) problems.push(`no basemap Range request answered 206 (${reqs.length} basemap requests)`)
  const viaWorker = reqs.filter((r) => r.fromServiceWorker)
  if (viaWorker.length) problems.push(`${viaWorker.length} basemap request(s) went through the MSW service worker`)
  // net::ERR_ABORTED is MapLibre cancelling tiles the camera flew past, not a failure.
  for (const r of reqs.filter((x) => (x.failed && x.failed !== 'net::ERR_ABORTED') || (x.status != null && x.status >= 400))) problems.push(`basemap ${r.method} ${r.range ?? ''} → ${r.failed ?? r.status}`)
  problems.push(...page.since(m))
  const summary = maps.map((s) => `z${s.zoom.toFixed(1)} ${s.roads} roads ${s.labels} labels`).join(' | ')
  report(`${vp.name.padEnd(7)} basemap ${label.padEnd(12)} ${ranged.length}×206 ${summary}`, problems)
}

// ---------------------------------------------------------------- run
const arg = process.argv[2]
let base = arg
if (!base) {
  const port = 4300 + Math.floor(Math.random() * 500)
  if (!fs.existsSync(path.join(HERE, '..', 'dist', 'index.html'))) throw new Error('smoke: dist/ missing; run pnpm build:demo first')
  await startProcess(process.execPath, [path.join(HERE, 'serve-demo.mjs'), String(port)], /serve-demo: (http\S+)/, 'serve-demo')
  base = `http://127.0.0.1:${port}/aperture/`
}
base = base.replace(/\/?$/, '/')

const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'aperture-smoke-'))
const { match } = await startProcess(
  chromePath(),
  [
    ...(process.env.SMOKE_HEADFUL ? [] : ['--headless=new']),
    '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--disable-background-networking', '--disable-sync', '--mute-audio', '--enable-unsafe-swiftshader',
    '--use-angle=swiftshader', '--disable-dev-shm-usage', ...(process.env.CI ? ['--no-sandbox'] : []), 'about:blank',
  ],
  /DevTools listening on (ws:\/\/\S+)/,
  'Chrome',
)
const cdp = new Cdp(match[1])
await cdp.ready()

try {
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true })
  const page = new Page(cdp, sessionId)
  await page.send('Page.enable')
  await page.send('Runtime.enable')
  await page.send('Log.enable')
  await page.send('Network.enable')
  const goto = async (url) => {
    page.document = url
    await page.send('Page.navigate', { url })
    return settle(page)
  }
  const viewport = (vp) =>
    page.send('Emulation.setDeviceMetricsOverride', { width: vp.width, height: vp.height, deviceScaleFactor: vp.scale, mobile: vp.mobile })

  // The console capture must work, or "no console errors" would prove nothing.
  await viewport(VIEWPORTS[0])
  await goto(base)
  const m0 = page.mark()
  await page.eval(`console.error('smoke-selfcheck'); 1`)
  await sleep(100)
  if (!page.since(m0).some((e) => e.includes('smoke-selfcheck'))) throw new Error('smoke: console capture self-check failed')
  await checkDefaultScenario(page, base)

  const ids = {}
  for (const [key, list, prefix] of [['drive', 'drives', 'drives'], ['charge', 'charging', 'charging'], ['trip', 'insights/trips', 'trips']]) {
    await goto(base + list)
    await page.waitFor(`!!document.querySelector('a[href*="/${prefix}/"]')`, 8000)
    ids[key] = await page.eval(
      `(([...document.querySelectorAll('a[href*="/${prefix}/"]')].map((a) => a.getAttribute('href').match(/\\/${prefix}\\/(\\d+)/)).find(Boolean)) || [])[1] || null`,
    )
    if (!ids[key]) failures.push(`${list}: no detail link found`)
  }

  // Settings drill-downs (/settings/:section and their /advanced pages), discovered from the links
  // so new sections are covered without editing this list.
  const settingsLinks = async (re) =>
    page.eval(`[...new Set([...document.querySelectorAll('main a[href]')].map((a) => new URL(a.href).pathname).filter((p) => ${re}.test(p)))]`)
  const basePath = new URL(base).pathname
  const strip = (p) => p.slice(basePath.length)
  await goto(base + 'settings')
  const sections = (await settingsLinks('/\\/settings\\/[^/]+\\/?$/')).map(strip)
  const advanced = []
  for (const sct of sections) {
    await goto(base + sct)
    advanced.push(...(await settingsLinks('/\\/settings\\/[^/]+\\/advanced\\/?$/')).map(strip))
  }
  if (!sections.length) failures.push('settings: no section links found')
  const routes = [...ROUTES, ...new Set([...sections, ...advanced])]
  console.log(`settings: ${sections.length} sections, ${new Set(advanced).size} advanced pages`)

  for (const vp of VIEWPORTS) {
    await viewport(vp)
    if (BASEMAP_BUILT || arg) {
      for (const [label, p] of [['overview', ''], ['energy map', 'map'], ['drive', `drives/${ids.drive ?? 1}`]]) await checkBasemap(page, vp, base + p, label)
    } else console.log(`skip ${vp.name.padEnd(7)} basemap checks (no dist/tiles/basemap.pmtiles; scripts/fetch-basemap.sh makes it)`)
    for (const r of routes) {
      const p = r.replace(/:(\w+)/, (_, k) => ids[k] ?? '1')
      const m = page.mark()
      const loaded = await goto(base + p)
      const { problems, title } = await pageProblems(page, vp)
      if (!loaded) problems.push('page did not render')
      problems.push(...page.since(m))
      report(`${vp.name.padEnd(7)} /${p.padEnd(22)} ${title ?? ''}`, problems)
      await sweepTabs(page, vp, `/${p}`)
    }
    await goto(base)
    await sweepDemoControls(page, vp)
  }
} finally {
  try {
    await cdp.send('Browser.close')
  } catch {
    /* already gone */
  }
  cleanup()
  await sleep(300)
  fs.rmSync(profile, { recursive: true, force: true })
}

if (failures.length) {
  console.error(`\nsmoke: ${failures.length} failure(s) in ${checks} checks`)
  for (const f of failures) console.error(`  - ${f}`)
  process.exit(1)
}
console.log(`\nsmoke: all ${checks} checks passed (routes and Settings pages × ${VIEWPORTS.length} viewports, every tab, every demo control)`)
process.exit(0)
