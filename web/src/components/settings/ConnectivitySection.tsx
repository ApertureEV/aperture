import { useConnectivity, useSyncRivianMate } from '@/api/queries'
import type { ConnectivityProvider, ProviderStatus } from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { ErrorState } from '@/components/ui/states'
import { num, relative } from '@/lib/format'
import { cn } from '@/lib/utils'
import { LoadingRows, SettingsGroup, SettingsRow } from './ios'

const STATUS: Record<ProviderStatus, { label: string; tone: 'ok' | 'warn' | 'danger' | 'neutral' }> = {
  connected: { label: 'Connected', tone: 'ok' },
  pending: { label: 'First sync', tone: 'warn' },
  error: { label: 'Needs attention', tone: 'danger' },
  not_configured: { label: 'Not set up', tone: 'neutral' },
  planned: { label: 'Coming later', tone: 'neutral' },
}

/**
 * The make as a small typographic badge. Manufacturer logos are trademarks we have no licence
 * to use, so every make gets the same neutral, monochrome mark: its name in small caps.
 */
export function MakeBadge({ make, muted = false }: { make: string; muted?: boolean }) {
  return (
    <span
      aria-hidden
      data-make-badge={make}
      className={cn(
        'grid h-[30px] w-[64px] shrink-0 place-items-center rounded-[8px] px-1 text-[10px] font-semibold uppercase tracking-[0.14em]',
        muted ? 'bg-sunken text-subtle' : 'bg-fg text-bg',
      )}
    >
      {make}
    </span>
  )
}

function StatusBadge({ status, syncing }: { status: ProviderStatus; syncing: boolean }) {
  const s = STATUS[status]
  return (
    <Badge tone={s.tone} data-provider-status={status}>
      {syncing ? 'Syncing…' : s.label}
    </Badge>
  )
}

function vehicleLine(p: ConnectivityProvider): string | null {
  if (!p.vehicles.length) return null
  return p.vehicles.map((v) => [v.name, v.model_year && v.model ? `${v.model_year} ${v.model}` : v.model].filter(Boolean).join(' · ')).join(', ')
}

function Provider({ p }: { p: ConnectivityProvider }) {
  const sync = useSyncRivianMate()
  const configured = p.status !== 'not_configured' && p.status !== 'planned'
  const vehicles = vehicleLine(p)
  return (
    <SettingsGroup
      data-provider={p.id}
      footer={
        p.id === 'teslamate'
          ? p.mode === 'mirror'
            ? 'Copied from your TeslaMateApi into Aperture’s database. Manage it in Data source.'
            : 'Read directly from TeslaMate’s database. Data source has the details.'
          : 'Copied read-only from RivianMate’s database on your network every 5 minutes. Nothing is sent to Rivian or the internet.'
      }
    >
      <SettingsRow
        sid={`connectivity.${p.id}`}
        icon={<MakeBadge make={p.make} />}
        label={p.name}
        hint={vehicles ?? (configured ? 'No vehicles yet' : `Logs ${p.make} vehicles`)}
      >
        <StatusBadge status={p.status} syncing={p.syncing} />
      </SettingsRow>
      {configured && p.host ? (
        <SettingsRow label="Database" hint={p.config_source === 'file' ? 'From a secret file' : 'From the environment'}>
          <span className="font-mono text-[13px] text-muted">{p.host}</span>
        </SettingsRow>
      ) : null}
      {p.counts ? (
        <SettingsRow label="Mirrored">
          <span className="text-[15px] text-muted tabular-nums">
            {num(p.counts.drives)} drives · {num(p.counts.charges)} charges · {num(p.counts.positions)} GPS points
          </span>
        </SettingsRow>
      ) : null}
      {/* Only RivianMate's mirror syncs from here; a mirrored TeslaMate (TeslaMateApi) is managed in Data source. */}
      {p.id === 'rivianmate' && configured ? (
        <SettingsRow label="Last sync" hint={p.last_success_at ? `Last successful ${relative(p.last_success_at)}` : undefined}>
          <div className="flex items-center gap-3">
            <span className="text-[15px] text-muted">{p.last_sync_at ? relative(p.last_sync_at) : 'Not yet'}</span>
            <Button size="sm" variant="outline" disabled={sync.isPending || p.syncing} onClick={() => sync.mutate()}>
              Sync now
            </Button>
          </div>
        </SettingsRow>
      ) : null}
      {p.last_error ? (
        <div data-provider-error className="px-4 py-3 text-[13px] leading-[1.4] text-danger">
          {p.last_error}
          {p.schema_missing.length ? ' Update Aperture, or check that RivianMate and Aperture are on supported versions.' : null}
        </div>
      ) : null}
      {p.status === 'not_configured' && p.setup_env ? (
        <SettingsRow label="Set up" hint="Restart Aperture after setting it. See docs/RIVIANMATE.md for the read-only role.">
          <code className="rounded-[6px] bg-sunken px-1.5 py-0.5 font-mono text-[12px] text-fg">{p.setup_env}</code>
        </SettingsRow>
      ) : null}
    </SettingsGroup>
  )
}

/** Settings → Vehicle Connectivity: where vehicle data comes from. */
export function ConnectivitySection() {
  const q = useConnectivity()
  if (q.isError)
    return (
      <SettingsGroup>
        <div className="p-4">
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </div>
      </SettingsGroup>
    )
  if (!q.data)
    return (
      <SettingsGroup>
        <LoadingRows n={3} />
      </SettingsGroup>
    )
  const active = q.data.providers.filter((p) => p.status !== 'planned')
  const planned = q.data.providers.filter((p) => p.status === 'planned')
  return (
    <>
      {active.map((p) => (
        <Provider key={p.id} p={p} />
      ))}
      {planned.length ? (
        <SettingsGroup title="Coming later" footer="Other open-source loggers, as they appear. Each one connects the same way: read-only, on your network.">
          {planned.map((p) => (
            <SettingsRow key={p.id} sid={p.id === planned[0].id ? 'connectivity.planned' : undefined} icon={<MakeBadge make={p.make} muted />} label={p.name} hint={`${p.make} vehicles`}>
              <StatusBadge status={p.status} syncing={false} />
            </SettingsRow>
          ))}
        </SettingsGroup>
      ) : null}
    </>
  )
}
