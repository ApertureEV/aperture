import { useState } from 'react'
import { ShieldCheck } from 'iconoir-react'
import { useAiSettings, useUpdateAiSettings } from '@/api/queries'
import type { AiEffort, AiProvider, AiSettings } from '@/api/types'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { Switch } from '@/components/ui/switch'
import { ErrorState } from '@/components/ui/states'
import { IonMark } from '@/components/ai/IonMark'
import { money } from '@/lib/format'
import { BlockedNotice, BlockedPill, KeyField, LoadingRows, SaveState, SettingsGroup, SettingsRow, shows, useUiSecrets, type Part } from './ios'
import { McpSection } from './McpSection'
import { useBlockedLabel } from './useBlocked'
import { envOnlyHint, isExternal, saveErrorMessage, sourceLabel } from '@/lib/secrets'

const PROVIDER_SHORT: Record<AiProvider, string> = { anthropic: 'Anthropic', openai: 'OpenAI', gemini: 'Gemini', local: 'Local' }
const KEY_PLACEHOLDER: Record<AiProvider, string> = { anthropic: 'sk-ant-…', openai: 'sk-…', gemini: 'API key', local: 'optional' }
const AI_KEY_ENV: Record<AiProvider, string> = {
  anthropic: 'APERTURE_ANTHROPIC_API_KEY',
  openai: 'APERTURE_OPENAI_API_KEY',
  gemini: 'APERTURE_GEMINI_API_KEY',
  local: 'APERTURE_LOCAL_AI_API_KEY',
}

/** Month-to-date spend vs cap, with a slim bar. */
export function SpendMeter({ usage }: { usage: AiSettings['usage'] }) {
  const pct = usage.cap_usd > 0 ? Math.min(100, (usage.spent_usd / usage.cap_usd) * 100) : 100
  return (
    <div className="w-full sm:w-[300px]">
      <div className="flex items-baseline justify-between text-xs">
        <span className="font-medium tabular">{money(usage.spent_usd, 'USD', { digits: 2 })} this month</span>
        <span className="text-subtle tabular">of {money(usage.cap_usd, 'USD', { digits: 0 })}</span>
      </div>
      <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-sunken">
        <div className={`h-full rounded-full ${pct >= 100 ? 'bg-danger' : pct > 80 ? 'bg-warn' : 'bg-accent'}`} style={{ width: `${pct}%` }} />
      </div>
      <div className="mt-1 text-[11px] text-subtle tabular">
        {usage.requests} requests · {Math.round(usage.cache_read_tokens / 1000)}k cached tokens
        {usage.unpriced_requests ? ` · ${usage.unpriced_requests} without a known price` : ''}
      </div>
    </div>
  )
}

/** Settings → Ion: on/off, provider, key, spend cap; model, effort, location sharing and MCP behind Advanced. Keys are write-only. */
export function IonSection({ part = 'all' }: { part?: Part }) {
  const q = useAiSettings()
  const update = useUpdateAiSettings()
  const uiSecrets = useUiSecrets()
  const internetBlocked = useBlockedLabel('internet')
  const [customModel, setCustomModel] = useState<string | null>(null)
  const [cap, setCap] = useState<string | null>(null)
  const [localUrl, setLocalUrl] = useState<string | null>(null)
  const s = q.data
  const p = s?.providers.find((x) => x.id === s.provider)
  const curated = p?.models.some((m) => m.id === p.model)
  const blocked = s && s.provider !== 'local' ? internetBlocked : null
  const main = shows(part, false)
  const adv = shows(part, true)

  return (
    <>
    <SettingsGroup
      id="ion"
      data-ion-settings
      title={
        <span className="inline-flex items-center gap-1.5">
          <IonMark size={14} /> {part === 'advanced' ? 'Model' : 'Assistant'}
        </span>
      }
      action={blocked ? <BlockedPill label={blocked} /> : <SaveState pending={update.isPending} />}
      footer={part === 'advanced' ? null : 'Ask questions about your drives, charging and costs. Ion only proposes changes; you apply them.'}
    >
        {q.isError ? (
          <div className="p-4"><ErrorState error={q.error} onRetry={() => q.refetch()} /></div>
        ) : !s || !p ? (
          <LoadingRows />
        ) : (
          <>
            {main ? <BlockedNotice label={blocked}>Cloud providers are unreachable; a local model on your network still works.</BlockedNotice> : null}
            {main ? <>
            <SettingsRow sid="ion.enabled" label="Ion" hint="When off, Aperture contacts no AI provider at all">
              <Switch aria-label="Enable Ion" checked={s.enabled} onCheckedChange={(v) => update.mutate({ enabled: v })} />
            </SettingsRow>

            <SettingsRow sid="ion.provider" label="Provider" hint={p.host ? `Only ${p.host} is contacted` : 'An OpenAI-compatible server on your private network'}>
              <Segmented<AiProvider>
                size="sm"
                ariaLabel="AI provider"
                value={s.provider}
                onChange={(v) => {
                  setCustomModel(null)
                  update.mutate({ provider: v })
                }}
                options={s.providers.map((x) => ({ value: x.id, label: PROVIDER_SHORT[x.id] }))}
              />
            </SettingsRow>

            {s.provider === 'local' ? (
              <SettingsRow sid="ion.provider" label="Server URL" hint="e.g. http://ollama:11434 — private addresses only">
                <form
                  className="flex w-full gap-2 sm:w-[340px]"
                  onSubmit={(e) => {
                    e.preventDefault()
                    if (localUrl !== null) update.mutate({ local_url: localUrl }, { onSuccess: () => setLocalUrl(null) })
                  }}
                >
                  <Input aria-label="Local server URL" value={localUrl ?? s.local_url ?? ''} onChange={(e) => setLocalUrl(e.target.value)} placeholder="http://ollama:11434" className="h-9 font-mono text-sm" />
                  <Button type="submit" size="md" disabled={localUrl === null}>
                    Save
                  </Button>
                </form>
              </SettingsRow>
            ) : null}

            <SettingsRow
              sid="ion.key"
              label={s.provider === 'local' ? 'API key (optional)' : 'API key'}
              hint={
                !uiSecrets
                  ? envOnlyHint(AI_KEY_ENV[s.provider], p.key)
                  : p.key.configured
                    ? isExternal(p.key.source)
                      ? sourceLabel(p.key)
                      : 'Saved encrypted on the server'
                    : 'Stored on the server only; never shown again'
              }
            >
              <KeyField
                key={s.provider}
                configured={p.key.configured}
                last4={p.key.last4}
                source={p.key.source}
                readOnly={s.keys_writable ? null : 'Mount a writable state volume to save keys from Settings, or set the key via environment or _FILE.'}
                placeholder={KEY_PLACEHOLDER[s.provider]}
                ariaLabel={`${p.label} API key`}
                pending={update.isPending}
                onSave={(v, done) => update.mutate({ api_key: v }, { onSuccess: done })}
                onRemove={() => update.mutate({ clear_key: true })}
              />
            </SettingsRow>
            <SettingsRow sid="ion.cap" label="Monthly spend cap" hint={<SpendMeter usage={s.usage} />}>
              <form
                className="flex items-center gap-2"
                onSubmit={(e) => {
                  e.preventDefault()
                  const v = Number(cap)
                  if (cap !== null && Number.isFinite(v) && v >= 0 && v <= 1000) update.mutate({ monthly_cap_usd: v }, { onSuccess: () => setCap(null) })
                }}
              >
                <span className="text-sm text-muted">$</span>
                <Input aria-label="Monthly spend cap in USD" inputMode="decimal" value={cap ?? String(s.monthly_cap_usd)} onChange={(e) => setCap(e.target.value)} className="h-9 w-24 text-sm tabular" />
                <Button type="submit" size="md" variant="secondary" disabled={cap === null}>
                  Set
                </Button>
              </form>
            </SettingsRow>

            </> : null}
            {adv ? <>
            <SettingsRow
              sid="ion.model"
              label="Model"
              hint={
                p.priced
                  ? (() => {
                      const m = p.models.find((x) => x.id === p.model)
                      return m ? `${money(m.input_usd_per_mtok, 'USD')} / ${money(m.output_usd_per_mtok, 'USD')} per million tokens in / out` : null
                    })()
                  : 'Price unknown: the spend cap cannot count this model'
              }
            >
              <div className="flex flex-col items-start gap-2 sm:items-end">
                {p.models.length ? (
                  <Segmented<string>
                    size="sm"
                    ariaLabel="Model"
                    value={curated && customModel === null ? p.model : '__custom'}
                    onChange={(v) => {
                      if (v === '__custom') setCustomModel(curated ? '' : p.model)
                      else {
                        setCustomModel(null)
                        update.mutate({ model: v })
                      }
                    }}
                    options={[...p.models.map((m) => ({ value: m.id, label: m.label })), { value: '__custom', label: 'Custom' }]}
                  />
                ) : null}
                {!p.models.length || customModel !== null || !curated ? (
                  <form
                    className="flex w-full gap-2 sm:w-[300px]"
                    onSubmit={(e) => {
                      e.preventDefault()
                      const v = (customModel ?? p.model).trim()
                      if (v) update.mutate({ model: v }, { onSuccess: () => setCustomModel(null) })
                    }}
                  >
                    <Input aria-label="Model id" value={customModel ?? p.model} onChange={(e) => setCustomModel(e.target.value)} placeholder="model id" className="h-9 font-mono text-sm" />
                    <Button type="submit" size="md" variant="secondary">
                      Use
                    </Button>
                  </form>
                ) : null}
              </div>
            </SettingsRow>

            <SettingsRow sid="ion.effort" label="Effort" hint="How hard the model thinks: higher is slower and costs more">
              <Segmented<AiEffort>
                size="sm"
                ariaLabel="Effort"
                value={s.effort}
                onChange={(v) => update.mutate({ effort: v })}
                options={[
                  { value: 'low', label: 'Low' },
                  { value: 'medium', label: 'Medium' },
                  { value: 'high', label: 'High' },
                ]}
              />
            </SettingsRow>

            <SettingsRow sid="ion.location" label="Share precise locations" hint="Off: coordinates rounded to about 1 km and addresses reduced to the city">
              <Switch aria-label="Share precise locations" checked={s.share_precise_locations} onCheckedChange={(v) => update.mutate({ share_precise_locations: v })} />
            </SettingsRow>

            <div className="flex gap-3 px-4 py-3 text-xs text-muted" data-privacy-note>
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" />
              <p>
                When you ask Ion something, Aperture sends {p.host ? <>to <span className="font-medium text-fg">{p.host}</span></> : 'to your local model server'}: your question, the
                current time and time zone, and the results of the tools Ion uses (drive and charge statistics, costs, place names,
                {s.share_precise_locations ? ' precise coordinates' : ' coordinates rounded to ~1 km, addresses reduced to the city'}). Never sent: API keys,
                your VIN, drive paths or TeslaMate credentials. Nothing is changed until you tap Apply.
              </p>
            </div>
            </> : null}
            {update.isError ? <div className="px-4 py-2 text-xs text-danger">{saveErrorMessage(update.error)}</div> : null}
          </>
        )}
    </SettingsGroup>
    {adv ? <McpSection /> : null}
    </>
  )
}
