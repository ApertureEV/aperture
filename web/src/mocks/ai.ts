// Ion (AI assistant) mocks: settings, a scripted streaming conversation with
// tool chips and a proposal card, proposals apply/dismiss/undo, MCP clients.
// Fake data only; no real keys (a key is only its source: env for the demo, settings once saved).
import { delay, http, HttpResponse } from 'msw'
import { API_BASE } from '@/api/client'
import type { AiChatEvent, AiConversationDetail, AiProposal, AiSettings, AiSettingsInput, AiToolActivity, McpClient } from '@/api/types'
import { charges, drives, settings as appSettings } from './data'
import { allTrips, batteryHealth } from './insights'
import { mockEnvOnly } from './control'

const API = API_BASE
const now = () => new Date().toISOString()

const MODELS = {
  anthropic: [
    { id: 'claude-opus-5-5', label: 'Opus 5.5', input_usd_per_mtok: 4, output_usd_per_mtok: 20, cache_read_usd_per_mtok: 0.2 },
    { id: 'claude-sonnet-5-5', label: 'Sonnet 5.5', input_usd_per_mtok: 2, output_usd_per_mtok: 10, cache_read_usd_per_mtok: 0.1 },
    { id: 'claude-haiku-5-5', label: 'Haiku 5.5', input_usd_per_mtok: 0.1, output_usd_per_mtok: 0.5, cache_read_usd_per_mtok: 0.01 },
  ],
  openai: [
    { id: 'gpt-6.2-sol', label: 'GPT-6.2 Sol', input_usd_per_mtok: 2, output_usd_per_mtok: 10, cache_read_usd_per_mtok: 0.1 },
    { id: 'gpt-6.2-astra', label: 'GPT-6.2 Astra', input_usd_per_mtok: 8, output_usd_per_mtok: 40, cache_read_usd_per_mtok: 0.4 },
    { id: 'gpt-6.1-terra', label: 'GPT-6.1 Terra', input_usd_per_mtok: 1, output_usd_per_mtok: 5, cache_read_usd_per_mtok: 0.05 },
    { id: 'gpt-6-luna', label: 'GPT-6 Luna', input_usd_per_mtok: 0.1, output_usd_per_mtok: 0.5, cache_read_usd_per_mtok: 0.01 },
  ],
  gemini: [
    { id: 'gemini-3.8-flash', label: 'Gemini 3.8 Flash', input_usd_per_mtok: 1.5, output_usd_per_mtok: 7.5, cache_read_usd_per_mtok: 0.15 },
    { id: 'gemini-4-carbon', label: 'Gemini 4 Carbon', input_usd_per_mtok: 4, output_usd_per_mtok: 20, cache_read_usd_per_mtok: 0.2 },
    { id: 'gemini-3.5-flash-lite', label: 'Gemini 3.5 Flash-Lite', input_usd_per_mtok: 0.3, output_usd_per_mtok: 2.5, cache_read_usd_per_mtok: 0.03 },
  ],
  local: [],
} as const

const HOSTS = { anthropic: 'api.anthropic.com', openai: 'api.openai.com', gemini: 'generativelanguage.googleapis.com', local: null }
const LABELS = { anthropic: 'Anthropic', openai: 'OpenAI', gemini: 'Google Gemini', local: 'Local (OpenAI-compatible)' }

const state = {
  enabled: true,
  provider: 'anthropic' as AiSettings['provider'],
  models: { anthropic: 'claude-opus-5-5', openai: 'gpt-6.2-sol', gemini: 'gemini-3.8-flash', local: 'llama3.1' } as Record<string, string>,
  keys: { anthropic: 'env', openai: null, gemini: null, local: null } as Record<string, 'env' | 'settings' | null>,
  local_url: null as string | null,
  effort: 'medium' as AiSettings['effort'],
  monthly_cap_usd: 10,
  share_precise_locations: false,
  mcp_enabled: true,
  spent: 1.84,
  requests: 37,
}

const AI_HOSTS: Record<string, string> = { anthropic: 'api.anthropic.com', openai: 'api.openai.com', gemini: 'generativelanguage.googleapis.com' }
/** The selected AI provider for `Health.egress` (null while Ion is off). */
export function aiEgress(): { provider: 'anthropic' | 'openai' | 'gemini' | 'local'; host: string } | null {
  if (!state.enabled || !state.provider) return null
  return { provider: state.provider, host: AI_HOSTS[state.provider] ?? 'local' }
}

function settings(): AiSettings {
  return {
    enabled: state.enabled,
    provider: state.provider,
    model: state.models[state.provider],
    local_url: state.local_url,
    effort: state.effort,
    monthly_cap_usd: state.monthly_cap_usd,
    share_precise_locations: state.share_precise_locations,
    mcp_enabled: state.mcp_enabled,
    keys_writable: true,
    state_dir: '/data/state',
    providers: (['anthropic', 'openai', 'gemini', 'local'] as const).map((id) => {
      const models = [...MODELS[id]]
      return {
        id,
        label: LABELS[id],
        host: HOSTS[id],
        key_required: id !== 'local',
        key: { configured: !!state.keys[id], source: state.keys[id] ?? null, last4: null },
        model: state.models[id],
        models,
        priced: models.some((m) => m.id === state.models[id]),
      }
    }),
    usage: {
      month: now().slice(0, 7),
      spent_usd: state.spent,
      cap_usd: state.monthly_cap_usd,
      remaining_usd: Math.max(0, state.monthly_cap_usd - state.spent),
      requests: state.requests,
      input_tokens: 412_000,
      output_tokens: 38_500,
      cache_read_tokens: 1_260_000,
      cache_write_tokens: 96_000,
      unpriced_requests: 0,
    },
  }
}

const proposals = new Map<string, AiProposal>()
/** Conversations started in this tab (kept in memory only). */
const conversations = new Map<string, AiConversationDetail>()
let clients: McpClient[] = [
  { id: '1a2b3c4d', name: 'Claude Code (laptop)', token_prefix: 'apmcp_1a2b3c4d', created_at: '2026-11-02T18:20:00Z', last_used_at: new Date(Date.now() - 3_600_000).toISOString(), revoked_at: null },
]

function costProposal(conversation: string): AiProposal | null {
  const rec = charges.find((x) => x.summary.cost == null && x.summary.kind === 'dc') ?? charges.find((x) => x.summary.cost == null)
  if (!rec) return null
  const c = rec.summary
  const kwh = c.energy_added_kwh ?? 0
  const cost = Math.round((kwh * 0.48 + 1) * 100) / 100
  const id = `prop_${Math.random().toString(36).slice(2, 10)}`
  const p: AiProposal = {
    id,
    kind: 'charge_cost',
    status: 'pending',
    title: 'Set charge cost',
    summary: `Set the cost of the ${c.kind === 'dc' ? 'DC' : 'AC'} charge on ${c.start_date.slice(0, 10)} at ${c.place.geofence_name ?? c.place.address ?? 'Demo Fast Plaza'} (${kwh.toFixed(1)} kWh) from no cost to ${cost.toFixed(2)} USD.`,
    reason: 'The station posted 0.48 USD/kWh plus a 1.00 USD session fee on that day.',
    before: { cost: c.cost, cost_source: c.cost_source, currency: 'USD' },
    after: { cost, currency: 'USD' },
    target: { type: 'charge', id: c.id },
    undoable: false,
    source: 'chat',
    source_label: 'Ion',
    conversation_id: conversation,
    error: null,
    created_at: now(),
    applied_at: null,
    expires_at: new Date(Date.now() + 7 * 86_400_000).toISOString(),
  }
  proposals.set(id, p)
  return p
}

/** Apply / undo a charge-cost proposal against the in-memory mock charges. */
function writeChargeCost(p: AiProposal, undo: boolean) {
  const rec = charges.find((x) => x.summary.id === p.target.id)
  if (!rec) return
  const s = rec.summary
  const cost = ((undo ? p.before : p.after)?.cost ?? null) as number | null
  s.cost = cost
  s.cost_source = undo ? ((p.before?.cost_source ?? null) as typeof s.cost_source) : 'manual'
  s.cost_per_kwh = cost != null && s.energy_added_kwh ? Math.round((cost / s.energy_added_kwh) * 1000) / 1000 : null
}

const usd = (v: number) => `${v.toFixed(2)} USD`
const MI = 1.609344
const miles = () => appSettings.teslamate.unit_of_length === 'mi'
/** A distance in the driver's units (the Austin demo uses miles). */
const dist = (km: number, d = 1) => (miles() ? `${(km / MI).toFixed(d)} mi` : `${km.toFixed(d)} km`)
const eff = (whKm: number) => (miles() ? `${(whKm * MI).toFixed(0)} Wh/mi` : `${whKm.toFixed(0)} Wh/km`)

function costAnswer(): string {
  const since = Date.now() - 31 * 86_400_000
  const recent = charges.map((c) => c.summary).filter((c) => Date.parse(c.start_date) >= since)
  const sum = (xs: typeof recent, f: (c: (typeof recent)[number]) => number | null) => xs.reduce((a, c) => a + (f(c) ?? 0), 0)
  const home = recent.filter((c) => c.kind !== 'dc')
  const fast = recent.filter((c) => c.kind === 'dc')
  const total = sum(recent, (c) => c.cost)
  const kwh = sum(recent, (c) => c.energy_added_kwh)
  const unpriced = recent.filter((c) => c.cost == null).length
  return (
    `Charging cost you **${usd(total)}** over the last 31 days across ${recent.length} sessions ` +
    `(${kwh.toFixed(0)} kWh, ${kwh ? (total / kwh).toFixed(2) : '0.00'} USD/kWh on average).\n\n` +
    `- Home and AC: ${usd(sum(home, (c) => c.cost))} (${sum(home, (c) => c.energy_added_kwh).toFixed(0)} kWh)\n` +
    `- Fast chargers: ${usd(sum(fast, (c) => c.cost))} (${sum(fast, (c) => c.energy_added_kwh).toFixed(0)} kWh)\n\n` +
    (unpriced ? `${unpriced} session${unpriced > 1 ? 's have' : ' has'} no price yet; ask me to propose one.` : 'Every session has a price.')
  )
}

function efficiencyAnswer(): string {
  const list = drives
    .map((d) => d.summary)
    .filter((d) => d.efficiency_wh_km != null && (d.distance_km ?? 0) > 5)
    .sort((a, b) => (b.efficiency_wh_km ?? 0) - (a.efficiency_wh_km ?? 0))
  const worst = list.slice(0, 3)
  const avg = list.reduce((a, d) => a + (d.efficiency_wh_km ?? 0), 0) / Math.max(1, list.length)
  const rows = worst
    .map((d) => `- ${d.start_date.slice(0, 10)}, ${d.start.geofence_name ?? d.start.address ?? '?'} → ${d.end.geofence_name ?? d.end.address ?? '?'}: **${eff(d.efficiency_wh_km ?? 0)}** over ${dist(d.distance_km ?? 0)}`)
    .join('\n')
  return (
    `Your average is **${eff(avg)}** over drives longer than ${dist(5, 0)}. The least efficient were:\n\n${rows}\n\n` +
    'They share the usual causes: interstate speeds, a cold cabin being heated at the start, and short hops where ' +
    'warming the battery is a large share of the trip. Pre-conditioning while plugged in helps the most.'
  )
}

function batteryAnswer(): string {
  const b = batteryHealth()
  const pct = b.health_pct != null ? `${b.health_pct.toFixed(1)}%` : 'not known yet'
  return (
    `Your battery health is **${pct}** of its original capacity, based on ${b.samples} charging sessions.\n\n` +
    `- Estimated capacity: ${b.current_capacity_kwh?.toFixed(1) ?? '?'} kWh (was ${b.baseline_capacity_kwh?.toFixed(1) ?? '?'} kWh)\n` +
    `- Range at 100%: ${b.current_range_at_100_km != null ? dist(b.current_range_at_100_km, 0) : '?'}\n\n` +
    'That is a normal curve: most loss happens early and then flattens. Charging to 80% day to day is a good habit.'
  )
}

function tripsAnswer(): string {
  const trips = allTrips()
    .filter((t) => (t.distance_km ?? 0) > 100)
    .sort((a, b) => b.start_date.localeCompare(a.start_date))
  const sc = charges.map((c) => c.summary).filter((c) => c.fast_charger_brand === 'Tesla' && c.kind === 'dc')
  const scCost = sc.reduce((a, c) => a + (c.cost ?? 0), 0)
  const scKwh = sc.reduce((a, c) => a + (c.energy_added_kwh ?? 0), 0)
  const longest = [...trips].sort((a, b) => (b.distance_km ?? 0) - (a.distance_km ?? 0))[0]
  const rows = trips
    .slice(0, 4)
    .map((t) => `- ${t.start_date.slice(0, 10)}: ${t.farthest?.geofence_name ?? t.farthest?.address ?? 'a trip'}, ${dist(t.distance_km ?? 0, 0)}, ${t.dc_stops} Supercharger stop${t.dc_stops === 1 ? '' : 's'}`)
    .join('\n')
  return (
    `You took **${trips.length} road trips** over ${dist(100, 0)}${longest ? `; the longest was ${dist(longest.distance_km ?? 0, 0)} to ${longest.farthest?.geofence_name ?? longest.farthest?.address ?? 'a destination'}` : ''}.\n\n` +
    (rows ? `${rows}\n\n` : '') +
    `Supercharging: ${sc.length} sessions, ${scKwh.toFixed(0)} kWh for ${usd(scCost)} (${scKwh ? (scCost / scKwh).toFixed(2) : '0.00'} USD/kWh). ` +
    'Arriving low and leaving around 80% keeps the stops short.'
  )
}

const FALLBACK =
  'This is the Aperture demo, so Ion answers from a short script on sample data. Try one of these:\n\n' +
  '- What did charging cost me last month?\n- Which drives were least efficient and why?\n' +
  '- Find charging sessions without a price and propose fixes\n- How healthy is my battery?\n- How did my road trips and Supercharging go?\n\n' +
  'With your own TeslaMate, Ion uses the provider and model you pick in Settings.'

function script(message: string, conversation: string): { ev: AiChatEvent; wait: number }[] {
  const out: { ev: AiChatEvent; wait: number }[] = [{ ev: { type: 'conversation', conversation_id: conversation, turn_id: 'turn_mock' }, wait: 50 }]
  const words = (t: string) => t.split(/(?<= )/).map((w) => ({ ev: { type: 'text', delta: w } as AiChatEvent, wait: 24 }))
  const tool = (id: string, name: string, label: string) => [
    { ev: { type: 'tool', id, name, label, status: 'running' } as AiChatEvent, wait: 250 },
    { ev: { type: 'tool', id, name, label, status: 'ok' } as AiChatEvent, wait: 450 },
  ]
  if (/price|unpriced|without|propose|fix/i.test(message)) {
    out.push(...tool('t1', 'search_charges', 'Charges'), ...tool('t2', 'get_dcfc_prices', 'Station prices'))
    const p = costProposal(conversation)
    if (p) {
      out.push(...words(`I found a session without a price. Based on the posted rate at that station, I propose **${usd((p.after as { cost: number }).cost)}**:\n\n`))
      out.push(...tool('t3', 'propose_charge_cost', 'Proposed charge cost'))
      out.push({ ev: { type: 'proposal', proposal: p }, wait: 120 })
      out.push(...words('It waits for your approval: tap **Apply** to save it (you can Undo), or Dismiss.'))
    } else out.push(...words('Every charging session already has a price. Nothing to fix.'))
  } else if (/efficien|consum|wh\/km|least/i.test(message)) {
    out.push(...tool('t1', 'search_drives', 'Drives'), ...tool('t2', 'get_drive_stats', 'Drive stats'))
    out.push(...words(efficiencyAnswer()))
  } else if (/battery|health|degrad|capacity/i.test(message)) {
    out.push(...tool('t1', 'get_battery_health', 'Battery health'))
    out.push(...words(batteryAnswer()))
  } else if (/trip|road|supercharg|travel/i.test(message)) {
    out.push(...tool('t1', 'search_trips', 'Trips'), ...tool('t2', 'search_charges', 'Charges'))
    out.push(...words(tripsAnswer()))
  } else if (/cost|spend|spent|charg|month|price/i.test(message)) {
    out.push(...tool('t1', 'search_charges', 'Charges'), ...tool('t2', 'get_charge_stats', 'Charge stats'))
    out.push(...words(costAnswer()))
  } else {
    out.push(...words(FALLBACK))
  }
  out.push({
    ev: { type: 'done', stop_reason: 'end_turn', cost_usd: 0.0214, month_spent_usd: state.spent + 0.0214, usage: { input_tokens: 2100, output_tokens: 310, cache_read_input_tokens: 18400, cache_creation_input_tokens: 0 } },
    wait: 40,
  })
  return out
}

function recordTurn(id: string, message: string, events: AiChatEvent[]) {
  const at = now()
  const c = conversations.get(id) ?? {
    conversation: { id, title: message.slice(0, 60), car_id: 1, model: state.models[state.provider ?? 'anthropic'] ?? '', spent_usd: 0, created_at: at, updated_at: at },
    messages: [],
  }
  const tools = new Map<string, AiToolActivity>()
  let text = ''
  const props: AiProposal[] = []
  for (const e of events) {
    if (e.type === 'text') text += e.delta
    else if (e.type === 'tool') tools.set(e.id, { id: e.id, name: e.name, label: e.label, ok: e.status === 'running' ? null : e.status === 'ok' })
    else if (e.type === 'proposal') props.push(e.proposal)
  }
  const n = c.messages.length
  c.messages.push(
    { id: `${id}_m${n + 1}`, role: 'user', text: message, tools: [], proposals: [], created_at: at, stop_reason: null },
    { id: `${id}_m${n + 2}`, role: 'assistant', text, tools: [...tools.values()], proposals: props, created_at: at, stop_reason: 'end_turn' },
  )
  c.conversation.updated_at = at
  c.conversation.spent_usd = Math.round((c.conversation.spent_usd + 0.0214) * 10_000) / 10_000
  conversations.set(id, c)
}

export const aiHandlers = [
  http.get(`${API}/ai/settings`, async () => {
    await delay(120)
    return HttpResponse.json(settings())
  }),
  http.put(`${API}/ai/settings`, async ({ request }) => {
    const b = (await request.json()) as AiSettingsInput
    const target = b.provider ?? state.provider
    const envOnly = b.api_key || b.clear_key ? mockEnvOnly(`APERTURE_${target === 'local' ? 'LOCAL_AI' : target.toUpperCase()}_API_KEY`) : null
    if (envOnly) return HttpResponse.json({ error: { code: envOnly[1], message: envOnly[2] } }, { status: envOnly[0] })
    if (b.enabled != null) state.enabled = b.enabled
    if (b.provider) state.provider = b.provider
    if (b.model) state.models[target] = b.model
    if (b.local_url !== undefined) state.local_url = b.local_url || null
    if (b.effort) state.effort = b.effort
    if (b.monthly_cap_usd != null) state.monthly_cap_usd = b.monthly_cap_usd
    if (b.share_precise_locations != null) state.share_precise_locations = b.share_precise_locations
    if (b.mcp_enabled != null) state.mcp_enabled = b.mcp_enabled
    if (b.api_key) state.keys[target] = 'settings'
    if (b.clear_key) state.keys[target] = null
    await delay(150)
    return HttpResponse.json(settings())
  }),
  http.post(`${API}/ai/chat`, async ({ request }) => {
    const body = (await request.json()) as { message: string; conversation_id?: string | null }
    const conversation = body.conversation_id ?? `conv_${Math.random().toString(36).slice(2, 8)}`
    const steps = script(body.message, conversation)
    recordTurn(conversation, body.message, steps.map((s) => s.ev))
    const enc = new TextEncoder()
    // The page may close the stream mid-answer (navigation, a new question): stop writing then.
    let closed = false
    const stream = new ReadableStream({
      async start(ctl) {
        for (const s of steps) {
          await new Promise((r) => setTimeout(r, s.wait))
          if (closed || request.signal.aborted) return
          ctl.enqueue(enc.encode(`event: ${s.ev.type}\ndata: ${JSON.stringify(s.ev)}\n\n`))
        }
        state.spent += 0.0214
        state.requests += 2
        closed = true
        ctl.close()
      },
      cancel() {
        closed = true
      },
    })
    return new HttpResponse(stream, { headers: { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' } })
  }),
  http.get(`${API}/ai/conversations`, () => HttpResponse.json([...conversations.values()].map((c) => c.conversation).sort((a, b) => b.updated_at.localeCompare(a.updated_at)))),
  http.get(`${API}/ai/conversations/:id`, ({ params }) => {
    const c = conversations.get(String(params.id))
    if (!c) return HttpResponse.json({ error: { code: 'not_found', message: 'no such conversation' } }, { status: 404 })
    return HttpResponse.json(c)
  }),
  http.delete(`${API}/ai/conversations/:id`, ({ request, params }) => {
    if (request.headers.get('X-Aperture') !== '1') return HttpResponse.json({ error: { code: 'csrf', message: 'Missing X-Aperture header' } }, { status: 403 })
    if (!conversations.delete(String(params.id))) return HttpResponse.json({ error: { code: 'not_found', message: 'no such conversation' } }, { status: 404 })
    return new HttpResponse(null, { status: 204 })
  }),
  http.get(`${API}/ai/proposals`, ({ request }) => {
    const st = new URL(request.url).searchParams.get('status')
    return HttpResponse.json([...proposals.values()].filter((p) => !st || p.status === st))
  }),
  http.post(`${API}/ai/proposals/:id/:action`, async ({ params }) => {
    const p = proposals.get(String(params.id))
    if (!p) return HttpResponse.json({ error: { code: 'not_found', message: 'no such proposal' } }, { status: 404 })
    await delay(300)
    const action = String(params.action)
    if (action === 'apply' && p.status === 'pending') {
      writeChargeCost(p, false)
      Object.assign(p, { status: 'applied', undoable: true, applied_at: now() })
    } else if (action === 'dismiss' && p.status === 'pending') p.status = 'dismissed'
    else if (action === 'undo' && p.status === 'applied') {
      writeChargeCost(p, true)
      Object.assign(p, { status: 'undone', undoable: false })
    }
    else return HttpResponse.json({ error: { code: 'proposal_not_pending', message: `the proposal is ${p.status}` } }, { status: 409 })
    return HttpResponse.json(p)
  }),
  http.get(`${API}/ai/audit`, () => HttpResponse.json([])),
  http.get(`${API}/ai/mcp/clients`, () => HttpResponse.json(clients)),
  http.post(`${API}/ai/mcp/clients`, async ({ request }) => {
    const { name } = (await request.json()) as { name: string }
    const id = Math.random().toString(16).slice(2, 10).padEnd(8, '0')
    const c: McpClient = { id, name, token_prefix: `apmcp_${id}`, created_at: now(), last_used_at: null, revoked_at: null }
    clients = [c, ...clients]
    // A visibly fake demo token (mock only).
    return HttpResponse.json({ client: c, token: `apmcp_${id}_DEMO-TOKEN-SHOWN-ONCE-not-a-real-secret` }, { status: 201 })
  }),
  http.delete(`${API}/ai/mcp/clients/:id`, ({ params }) => {
    clients = clients.map((c) => (c.id === params.id ? { ...c, revoked_at: now() } : c))
    return new HttpResponse(null, { status: 204 })
  }),
]
