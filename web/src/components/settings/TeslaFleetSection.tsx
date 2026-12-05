import { useState } from 'react'
import { Link } from '@tanstack/react-router'
import { ArrowRight, Check, Key, Refresh, Shuffle } from 'iconoir-react'
import {
  useMirrorProvider, useRematchTeslaFleet, useSyncTeslaFleet, useTeslaFleet, useTeslaFleetStatus, useTeslaSessions, useTestTeslaFleet, useUpdateTeslaFleet,
} from '@/api/queries'
import { ApiError } from '@/api/client'
import type { FleetProviderInfo, TeslaChargingSession, TeslaFleetSettings, TeslaFleetSettingsInput } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { Switch } from '@/components/ui/switch'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { dateTime, money, num } from '@/lib/format'
import {
  MYTESLAMATE_TOKEN_URL, PROVIDER_FACTS, TESLA_REGIONS, blockedReason, choiceOf, fsdLine, isTeslaDirect, maskedToken, providerFor, providerHosts,
  regionOf, sessionStatusLabel, sessionStatusTone, sessionsLine, statusLine, tokenEnvVar, tokenLabel, tokenReadOnlyReason, type ProviderChoice, type TeslaRegion,
} from '@/lib/fleet'
import { cn } from '@/lib/utils'
import { BlockedNotice, KeyStatus, NavRow, SaveState, SettingsGroup, SettingsRow, shows, useUiSecrets, type Part } from './ios'
import { sectionPath } from '@/lib/settingsNav'
import { envOnlyHint, isExternal, saveErrorMessage, sourceBadge, sourceLabel } from '@/lib/secrets'

function Row({ label, hint, children, sid }: { label: string; hint?: React.ReactNode; children: React.ReactNode; sid?: string }) {
  return (
    <SettingsRow sid={sid} label={label} hint={hint}>
      {children}
    </SettingsRow>
  )
}

function ExtLink({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
      {children}
    </a>
  )
}

/** Settings → Tesla Connection: Aperture's own, optional connection for billed Supercharger sessions and FSD miles. */
export function TeslaFleetSection({ part = 'all' }: { part?: Part }) {
  const q = useTeslaFleet()
  const s = q.data
  const update = useUpdateTeslaFleet()
  if (q.isError)
    return (
      <SettingsGroup>
        <div className="p-4">
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </div>
      </SettingsGroup>
    )
  if (!s)
    return (
      <SettingsGroup>
        <div className="space-y-3 p-4">
          <Skeleton className="h-24" />
          <Skeleton className="h-40" />
        </div>
      </SettingsGroup>
    )
  return (
    <div data-tesla-fleet id="tesla" className="space-y-7">
      <Body s={s} update={update} part={part} />
    </div>
  )
}

type Update = ReturnType<typeof useUpdateTeslaFleet>

function Body({ s, update, part }: { s: TeslaFleetSettings; update: Update; part: Part }) {
  const status = useTeslaFleetStatus(s.provider !== 'none')
  const blocked = blockedReason(s, status.data)
  const current = s.providers.find((p) => p.id === s.provider)
  const choice = choiceOf(s.provider)
  const put = (b: TeslaFleetSettingsInput) => update.mutate(b)
  const main = shows(part, false)
  const adv = shows(part, true)
  const on = s.provider !== 'none'
  // MyTeslaMate's API Access next to a MyTeslaMate data source: managed on that page, not duplicated here.
  const mirrorProvider = useMirrorProvider()
  const managed = s.provider === 'myteslamate' && mirrorProvider === 'myteslamate'
  return (
    <>
      {main ? (
        <SettingsGroup
          title="Connection for Aperture"
          action={<SaveState pending={update.isPending} success={update.isSuccess} />}
          footer="Optional. Adds what TeslaMate can’t see: the amounts Tesla billed for Supercharging, and FSD miles. TeslaMate keeps its own connection."
        >
          {blocked ? (
            <BlockedNotice label="The Tesla connection is blocked">{blocked}</BlockedNotice>
          ) : null}
          <div className="px-4 py-3" data-setting="tesla.provider">
            <ProviderList s={s} choice={choice} disabled={update.isPending} onChoose={(c) => c !== choice && put({ provider: providerFor(c, s.provider) })} />
            {choice === 'tesla' ? (
              <div className="mt-3 flex flex-wrap items-center gap-3 px-1">
                <span className="text-sm text-muted">Region</span>
                <Segmented<TeslaRegion>
                  size="sm"
                  ariaLabel="Tesla Fleet API region"
                  value={regionOf(s.provider)}
                  onChange={(r) => put({ provider: TESLA_REGIONS.find((x) => x.value === r)!.id })}
                  options={TESLA_REGIONS.map((r) => ({ value: r.value, label: r.label }))}
                />
              </div>
            ) : null}
          </div>
        </SettingsGroup>
      ) : null}
      {main && on && managed ? (
        <SettingsGroup title="Access">
          <NavRow sid="tesla.token" to={sectionPath('myteslamate')} label="Managed on the MyTeslaMate page" detail="API Access token, connection and calls today" />
        </SettingsGroup>
      ) : main && on ? (
        <SettingsGroup title="Access">
          <TokenRow s={s} provider={current} update={update} />
          {isTeslaDirect(s.provider) ? <ClientIdRow s={s} update={update} /> : null}
          <TestRow s={s} blocked={!!blocked} />
        </SettingsGroup>
      ) : null}
      {adv && on ? (
        <SettingsGroup title="Imports" action={<SaveState pending={update.isPending} />}>
          <Row sid="tesla.import" label="Import Supercharger costs" hint="Write the billed amount to the matched TeslaMate session (off: match only)">
            <Switch aria-label="Import Supercharger costs" checked={s.import_charging} onCheckedChange={(v) => put({ import_charging: v })} />
          </Row>
          <Row sid="tesla.overwrite" label="Replace manual costs" hint="Off: a cost you entered by hand is never replaced. On: the Tesla bill wins over it too.">
            <Switch aria-label="Replace manual costs" checked={s.overwrite_manual} onCheckedChange={(v) => put({ overwrite_manual: v })} />
          </Row>
          {current?.fsd_miles ? (
            <Row sid="tesla.fsd" label="FSD miles" hint="Subscribes to Tesla’s 1-mile FSD counter through Teslemetry; an approximation, not FSD engagement state">
              <Switch aria-label="FSD miles" checked={s.fsd_enabled} onCheckedChange={(v) => put({ fsd_enabled: v })} />
            </Row>
          ) : null}
          <CapRow s={s} update={update} />
          <BackfillRow s={s} update={update} />
        </SettingsGroup>
      ) : null}
      {adv && on ? (
        <SettingsGroup title="Status">
          <div className="px-4 pb-4" data-setting="tesla.status">
            <StatusBlock blocked={!!blocked} configured={!!status.data?.configured} status={status.data} />
          </div>
        </SettingsGroup>
      ) : null}
      {adv ? (
        <SettingsGroup title="Providers">
          <div className="space-y-4 p-4" data-setting="tesla.compare">
            <HowItFits provider={current} />
            <Comparison choice={choice} />
          </div>
        </SettingsGroup>
      ) : null}
      {update.isError ? <div className="px-4 text-xs text-danger">{saveErrorMessage(update.error)}</div> : null}
    </>
  )
}

/** TeslaMate's connection vs. Aperture's: two lanes, with the hosts Aperture would contact. */
function HowItFits({ provider }: { provider: FleetProviderInfo | undefined }) {
  const hosts = providerHosts(provider)
  const on = provider && provider.id !== 'none'
  return (
    <div className="rounded-lg bg-inset p-4">
      <div className="mb-3 text-xs font-semibold uppercase tracking-[0.02em] text-muted">How the pieces fit</div>
      <div className="grid gap-3 text-sm sm:grid-cols-2">
        <div className="rounded-[10px] bg-elev px-3 py-2.5">
          <div className="flex items-center gap-1.5 font-medium">
            TeslaMate <ArrowRight className="size-3.5 text-subtle" /> Tesla
          </div>
          <div className="mt-0.5 text-xs text-muted">
            TeslaMate keeps its own connection. The Owner API is recommended: it streams about every second, Fleet Telemetry at most about once a minute.
          </div>
        </div>
        <div className={cn('rounded-[10px] px-3 py-2.5', on ? 'bg-accent/10' : 'bg-elev')}>
          <div className="flex items-center gap-1.5 font-medium">
            Aperture <ArrowRight className="size-3.5 text-subtle" /> {on ? provider.label : 'nothing'}
          </div>
          <div className="mt-0.5 text-xs text-muted">
            Separate and optional, only for the extras: billed Supercharger sessions{provider?.fsd_miles ? ' and FSD miles' : ''}.
            {on ? ' Never used for TeslaMate’s data.' : ' Off: Aperture does not contact Tesla.'}
          </div>
          {hosts.length ? (
            <div className="mt-2 flex flex-wrap gap-1.5" aria-label="Hosts Aperture contacts">
              {hosts.map((h) => (
                <span key={h} className="rounded-full bg-inset px-2 py-0.5 font-mono text-[11px] text-fg">
                  {h}
                </span>
              ))}
            </div>
          ) : null}
        </div>
      </div>
    </div>
  )
}

const CHOICES: { choice: ProviderChoice; title: string; caption: string }[] = [
  { choice: 'none', title: 'Off', caption: 'Owner API only (TeslaMate). Nothing extra.' },
  { choice: 'myteslamate', title: 'MyTeslaMate', caption: 'Supercharger history · pay-as-you-go' },
  { choice: 'teslemetry', title: 'Teslemetry', caption: 'Supercharger history + FSD miles · subscription' },
  { choice: 'tesla', title: 'Tesla Fleet API (direct)', caption: 'Supercharger history · your own developer app' },
]

/** iOS-style grouped list with a checkmark on the selected provider. */
function ProviderList({ s, choice, onChoose, disabled }: { s: TeslaFleetSettings; choice: ProviderChoice; onChoose: (c: ProviderChoice) => void; disabled: boolean }) {
  const known = new Set(s.providers.map((p) => choiceOf(p.id)))
  return (
    <div role="radiogroup" aria-label="Tesla connection provider" className="overflow-hidden rounded-lg bg-inset">
      {CHOICES.filter((c) => known.has(c.choice) || c.choice === 'none').map((c, i) => {
        const selected = c.choice === choice
        return (
          <button
            key={c.choice}
            type="button"
            role="radio"
            aria-checked={selected}
            disabled={disabled}
            onClick={() => onChoose(c.choice)}
            className={cn(
              'flex w-full items-center gap-3 px-4 py-3 text-left transition-colors hover:bg-elev-hover disabled:opacity-60',
              i > 0 && 'border-t border-line',
            )}
          >
            <div className="min-w-0 flex-1">
              <div className={cn('text-[15px] font-medium', selected && 'text-accent')}>{c.title}</div>
              <div className="text-xs text-muted">{c.caption}</div>
            </div>
            <Check className={cn('size-5 shrink-0 text-accent', selected ? 'opacity-100' : 'opacity-0')} aria-hidden />
          </button>
        )
      })}
    </div>
  )
}

function Comparison({ choice }: { choice: ProviderChoice }) {
  return (
    <div>
      <div className="mb-2 text-xs font-semibold uppercase tracking-[0.02em] text-muted">Compare</div>
      <div className="-mx-1 overflow-x-auto px-1">
        <table className="w-full min-w-[640px] border-separate border-spacing-0 text-left text-xs">
          <thead>
            <tr className="text-subtle">
              <th className="px-3 pb-2 font-medium">Connection</th>
              <th className="px-3 pb-2 font-medium">Resolution</th>
              <th className="px-3 pb-2 font-medium">Cost</th>
              <th className="px-3 pb-2 font-medium">Setup</th>
              <th className="px-3 pb-2 font-medium">Unlocks</th>
            </tr>
          </thead>
          <tbody>
            {PROVIDER_FACTS.map((f) => {
              const sel = f.choice === choice
              const cell = cn('border-t border-line px-3 py-2.5 align-top', sel && 'bg-accent/5')
              return (
                <tr key={f.choice} aria-current={sel ? 'true' : undefined}>
                  <td className={cn(cell, 'whitespace-nowrap text-[13px] font-medium text-fg')}>{f.name}</td>
                  <td className={cn(cell, 'text-muted')}>{f.resolution}</td>
                  <td className={cn(cell, 'text-muted')}>
                    {f.cost}
                    {f.costUrl ? (
                      <>
                        {' '}
                        <ExtLink href={f.costUrl}>Pricing</ExtLink>
                      </>
                    ) : null}
                  </td>
                  <td className={cn(cell, 'text-muted')}>
                    <span className="font-medium text-fg">{f.setup}</span>
                    <div>{f.setupHint}</div>
                  </td>
                  <td className={cn(cell, 'text-muted')}>
                    <span className="font-medium text-fg">{f.unlocks}</span>
                    {f.missing ? <div>{f.missing}</div> : null}
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </div>
  )
}

function TokenRow({ s, provider, update }: { s: TeslaFleetSettings; provider: FleetProviderInfo | undefined; update: Update }) {
  const [token, setToken] = useState('')
  const [editing, setEditing] = useState(false)
  const uiSecrets = useUiSecrets()
  const readOnly = tokenReadOnlyReason(s)
  const label = tokenLabel(provider)
  const showInput = !readOnly && (!s.token.configured || editing)
  const tokenUrl = s.provider === 'myteslamate' ? MYTESLAMATE_TOKEN_URL : provider?.token_url
  const envConflict = update.error instanceof ApiError && update.error.code === 'key_set_via_env'
  if (!uiSecrets) {
    // #54: the token comes from the environment; status only.
    return (
      <Row
        sid="tesla.token"
        label={label}
        hint={
          <>
            {envOnlyHint(tokenEnvVar(s.provider), s.token)}
            {tokenUrl ? (
              <>
                {' '}
                <ExtLink href={tokenUrl}>Get a token</ExtLink>
              </>
            ) : null}
          </>
        }
      >
        <KeyStatus configured={s.token.configured} source={s.token.source} />
      </Row>
    )
  }
  const save = () => {
    const t = token.trim()
    if (!t) return
    update.mutate({ token: t }, { onSuccess: () => (setToken(''), setEditing(false)) })
  }
  return (
    <Row
      sid="tesla.token"
      label={label}
      hint={
        <>
          {sourceLabel(s.token)}
          {tokenUrl ? (
            <>
              {' · '}
              <ExtLink href={tokenUrl}>Get a token</ExtLink>
            </>
          ) : null}
        </>
      }
    >
      {showInput ? (
        <form
          className="flex w-full flex-col gap-2 sm:w-[340px]"
          onSubmit={(e) => {
            e.preventDefault()
            save()
          }}
        >
          <div className="flex gap-2">
            <Input
              type="password"
              autoComplete="off"
              spellCheck={false}
              aria-label={label}
              placeholder={label}
              value={token}
              onChange={(e) => setToken(e.target.value)}
              className="h-9 font-mono text-sm"
            />
            <Button type="submit" size="md" disabled={update.isPending || !token.trim()}>
              Save
            </Button>
          </div>
          <div className="text-xs text-subtle">Write-only: stored encrypted in the state directory, never shown again.</div>
          {s.token.configured ? (
            <button type="button" className="self-start text-xs text-link hover:underline" onClick={() => setEditing(false)}>
              Cancel
            </button>
          ) : null}
        </form>
      ) : s.token.configured ? (
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex h-9 items-center gap-2 rounded-[10px] bg-inset px-3 font-mono text-sm tracking-wider">
            <Key className="size-3.5 text-muted" />
            {maskedToken(s.token.last4)}
          </span>
          {sourceBadge(s.token.source) ? <Badge tone="neutral">{sourceBadge(s.token.source)}</Badge> : null}
          {!readOnly ? (
            <>
              <Button size="sm" variant="ghost" onClick={() => setEditing(true)}>
                Replace
              </Button>
              <Button size="sm" variant="ghost" className="text-danger" onClick={() => update.mutate({ clear_token: true })}>
                Remove
              </Button>
            </>
          ) : null}
        </div>
      ) : null}
      {readOnly && !isExternal(s.token.source) ? <div className="max-w-[340px] text-xs text-warn">{readOnly}</div> : null}
      {envConflict ? <div className="max-w-[340px] text-xs text-warn">{readOnly ?? 'The token is set via an environment variable. Change it there.'}</div> : null}
    </Row>
  )
}

function ClientIdRow({ s, update }: { s: TeslaFleetSettings; update: Update }) {
  const [draft, setDraft] = useState<string | null>(null)
  const value = draft ?? s.client_id ?? ''
  const commit = () => {
    if (draft === null || draft.trim() === (s.client_id ?? '')) return setDraft(null)
    update.mutate({ client_id: draft.trim() }, { onSettled: () => setDraft(null) })
  }
  return (
    <Row
      sid="tesla.client"
      label="Client id"
      hint={
        <>
          Of your app at <ExtLink href="https://developer.tesla.com">developer.tesla.com</ExtLink> (not a secret)
        </>
      }
    >
      <Input
        aria-label="Client id"
        spellCheck={false}
        autoComplete="off"
        placeholder="Client id"
        value={value}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === 'Enter' && commit()}
        className="h-9 font-mono text-sm sm:w-[340px]"
      />
    </Row>
  )
}

function TestRow({ s, blocked }: { s: TeslaFleetSettings; blocked: boolean }) {
  const test = useTestTeslaFleet()
  const ready = s.token.configured && (!isTeslaDirect(s.provider) || !!s.client_id)
  return (
    <Row
      sid="tesla.test"
      label="Test connection"
      hint={
        test.data
          ? `${test.data.vehicles} vehicle${test.data.vehicles === 1 ? '' : 's'}, ${test.data.matched_cars} matched to TeslaMate`
          : 'Lists your vehicles at the provider (1 API call)'
      }
    >
      <div className="flex flex-wrap items-center justify-end gap-2">
        {test.isSuccess ? <Badge tone="ok">Connected</Badge> : null}
        {test.isError ? <span className="text-xs text-danger">{(test.error as Error).message}</span> : null}
        <Button size="sm" variant="secondary" disabled={!ready || blocked || test.isPending} onClick={() => test.mutate()}>
          {test.isPending ? 'Testing…' : 'Test connection'}
        </Button>
      </div>
    </Row>
  )
}

function CapRow({ s, update }: { s: TeslaFleetSettings; update: Update }) {
  const [draft, setDraft] = useState<string | null>(null)
  const value = draft ?? String(s.daily_call_cap)
  const n = Number(value)
  const invalid = !Number.isInteger(n) || n < 10 || n > 5000
  const commit = () => {
    if (draft === null) return
    if (invalid || n === s.daily_call_cap) return setDraft(null)
    update.mutate({ daily_call_cap: n }, { onSettled: () => setDraft(null) })
  }
  return (
    <Row sid="tesla.cap" label="Daily API call cap" hint="REST calls per UTC day to the provider (10–5000). Streaming connections are not counted.">
      <div className="flex flex-col items-end gap-1">
        <Input
          aria-label="Daily API call cap"
          inputMode="numeric"
          value={value}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === 'Enter' && commit()}
          aria-invalid={draft !== null && invalid}
          className="h-9 w-28 text-right font-mono text-sm"
        />
        {draft !== null && invalid ? <div className="text-xs text-danger">10 to 5000</div> : null}
      </div>
    </Row>
  )
}

function BackfillRow({ s, update }: { s: TeslaFleetSettings; update: Update }) {
  return (
    <Row sid="tesla.backfill" label="Import history from" hint="Empty: the last 2 years. A later date saves API calls.">
      <div className="flex items-center gap-2">
        <Input
          type="date"
          aria-label="Import history from"
          value={s.backfill_from ?? ''}
          onChange={(e) => update.mutate({ backfill_from: e.target.value })}
          className="h-9 w-44 text-sm"
        />
        {s.backfill_from ? (
          <Button size="sm" variant="ghost" onClick={() => update.mutate({ backfill_from: '' })}>
            Clear
          </Button>
        ) : null}
      </div>
    </Row>
  )
}

function StatusBlock({ blocked, configured, status }: { blocked: boolean; configured: boolean; status: ReturnType<typeof useTeslaFleetStatus>['data'] }) {
  const sync = useSyncTeslaFleet()
  const rematch = useRematchTeslaFleet()
  const sessions = useTeslaSessions(10, configured)
  const running = !!status?.running
  const fsd = fsdLine(status)
  const counts = sessionsLine(status)
  return (
    <div className="space-y-4 pt-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0 space-y-0.5 text-xs">
          <div className="text-muted">{statusLine(status)}</div>
          {counts ? <div className="text-subtle">{counts}</div> : null}
          {fsd ? <div className="text-subtle">FSD miles: {fsd}</div> : null}
          {status?.last_error ? <div className="text-danger">{status.last_error}</div> : null}
          {status?.fsd.last_error ? <div className="text-danger">FSD: {status.fsd.last_error}</div> : null}
          {rematch.data ? (
            <div className="text-subtle">
              Re-matched {rematch.data.sessions} sessions: {rematch.data.matched} matched, {rematch.data.applied} applied, {rematch.data.unmatched} unmatched
            </div>
          ) : null}
          {sync.isError ? <div className="text-danger">{(sync.error as Error).message}</div> : null}
          {rematch.isError ? <div className="text-danger">{(rematch.error as Error).message}</div> : null}
        </div>
        <div className="flex shrink-0 gap-2 self-start">
          <Button size="sm" variant="secondary" disabled={!configured || blocked || rematch.isPending || running} onClick={() => rematch.mutate()}>
            <Shuffle /> Re-match
          </Button>
          <Button size="sm" variant="secondary" disabled={!configured || blocked || sync.isPending || running} onClick={() => sync.mutate({})}>
            <Refresh className={running ? 'animate-spin' : undefined} /> Sync now
          </Button>
        </div>
      </div>
      {configured && sessions.data?.items.length ? <SessionList items={sessions.data.items} /> : null}
    </div>
  )
}

const TONE_TEXT = { ok: 'text-ok', accent: 'text-accent', warn: 'text-warn', neutral: 'text-subtle' } as const

function SessionList({ items }: { items: TeslaChargingSession[] }) {
  const { units } = useApp()
  return (
    <div>
      <div className="mb-2 text-xs font-semibold uppercase tracking-[0.02em] text-muted">Recent billed sessions</div>
      <ul className="divide-y divide-line overflow-hidden rounded-lg bg-inset">
        {items.map((x) => (
          <li key={x.id} className="flex items-center gap-3 px-4 py-2.5">
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium">{x.site_name ?? 'Supercharger'}</div>
              <div className="truncate text-xs text-muted">
                {dateTime(x.start)}
                {x.energy_kwh != null ? ` · ${num(x.energy_kwh, 1)} kWh` : ''}
                {x.charge_id != null ? (
                  <>
                    {' · '}
                    <Link to="/charging/$id" params={{ id: String(x.charge_id) }} className="text-link hover:underline">
                      session
                    </Link>
                  </>
                ) : null}
              </div>
            </div>
            <div className="shrink-0 text-right">
              <div className="text-sm font-semibold tabular">{x.total != null && x.currency ? money(x.total, x.currency, { digits: 2 }) : '—'}</div>
              {x.fx && x.applied_cost != null ? <div className="text-[11px] text-subtle tabular">{money(x.applied_cost, units.currency, { digits: 2 })}</div> : null}
              <div className={cn('text-[11px] sm:hidden', TONE_TEXT[sessionStatusTone(x.status)])}>{sessionStatusLabel(x.status)}</div>
            </div>
            <Badge tone={sessionStatusTone(x.status)} className="hidden w-[132px] shrink-0 justify-center sm:inline-flex">
              {sessionStatusLabel(x.status)}
            </Badge>
          </li>
        ))}
      </ul>
    </div>
  )
}
