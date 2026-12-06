import { useState } from 'react'
import { Refresh } from 'iconoir-react'
import { useDataSource, useDeleteMirrorConfig, useMirrorStatus, useSyncMirror } from '@/api/queries'
import type { MirrorStatus } from '@/api/types'
import { Button } from '@/components/ui/button'
import { ConfirmDialog, Dialog } from '@/components/ui/dialog'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { EditOnly } from '@/components/common/ViewOnly'
import { MirrorForm } from '@/components/onboarding/MirrorForm'
import { dateTime, relative } from '@/lib/format'
import { AUTH_LABEL, MIRROR_DOCS_URL, SOURCE_LABEL, ofLine, percent, providerOf, reachLine, saveError } from '@/lib/mirror'
import { sectionPath } from '@/lib/settingsNav'
import { cn } from '@/lib/utils'
import { BlockedNotice, KeyStatus, NavRow, SettingsGroup, SettingsRow } from './ios'

const TONE = { ok: 'text-ok', danger: 'text-danger', muted: 'text-muted' } as const

export function EnvFooter() {
  return (
    <>
      Set on the server with APERTURE_SOURCE and APERTURE_TMAPI_*; read-only here.{' '}
      <a href={MIRROR_DOCS_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
        Setup guide
      </a>
    </>
  )
}

/** Settings → Data source: self-hosted TeslaMate, or a self-hosted TeslaMateApi mirror (MyTeslaMate has its own page). */
export function DataSourceSection() {
  const source = useDataSource()
  const q = useMirrorStatus(source === 'teslamateapi')
  if (source === undefined)
    return (
      <SettingsGroup>
        <div className="p-4">
          <Skeleton className="h-12" />
        </div>
      </SettingsGroup>
    )
  if (source === 'teslamate')
    return (
      <div data-data-source="teslamate" className="space-y-7">
        <SettingsGroup
          footer={
            <>
              TeslaMate’s database (DATABASE_*) is set on the server and can’t be switched here.{' '}
              <a href={MIRROR_DOCS_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
                Setup guide
              </a>
            </>
          }
        >
          <SettingsRow sid="source.mode" label="Source" hint="Aperture reads TeslaMate’s database and live MQTT updates directly.">
            <span className="text-[15px] text-muted">{SOURCE_LABEL.teslamate}</span>
          </SettingsRow>
        </SettingsGroup>
      </div>
    )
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
        <div className="space-y-3 p-4">
          <Skeleton className="h-24" />
          <Skeleton className="h-32" />
        </div>
      </SettingsGroup>
    )
  if (providerOf(q.data) === 'myteslamate')
    return (
      <div data-data-source="myteslamate" className="space-y-7">
        <SettingsGroup>
          <NavRow sid="source.mode" to={sectionPath('myteslamate')} icon="database" label="MyTeslaMate" detail="Managed on the MyTeslaMate page" />
        </SettingsGroup>
      </div>
    )
  return <MirrorBody s={q.data} />
}

function MirrorBody({ s }: { s: MirrorStatus }) {
  return (
    <div data-data-source="teslamateapi" className="space-y-7">
      <SettingsGroup footer={s.config_source === 'settings' ? undefined : <EnvFooter />}>
        <SettingsRow sid="source.mode" label="Source" hint="Aperture keeps its own copy of your data, read from your TeslaMateApi.">
          <span className="text-[15px] text-muted">{SOURCE_LABEL.teslamateapi}</span>
        </SettingsRow>
      </SettingsGroup>
      <ConnectionGroup s={s} title="TeslaMateApi" sid="source" />
      <SyncGroup s={s} sid="source" />
      <ImportGroup s={s} sid="source" />
      <ConnectionActions s={s} sid="source" />
    </div>
  )
}

/** Host, sign-in, whether the password/token is configured (never any of it) and reachability of the mirrored TeslaMateApi. */
export function ConnectionGroup({ s, title, sid, footer }: { s: MirrorStatus; title: string; sid: string; footer?: React.ReactNode }) {
  const reach = reachLine(s)
  return (
    <SettingsGroup title={title} footer={footer}>
      {s.blocked_reason ? <BlockedNotice label="Sync is paused">{s.blocked_reason}.</BlockedNotice> : null}
      <SettingsRow sid={`${sid}.status`} label="Connection">
        <span className={cn('text-[15px]', TONE[reach.tone])} data-mirror-reach>
          {reach.text}
        </span>
      </SettingsRow>
      <SettingsRow sid={`${sid}.host`} label="Host">
        <span className="break-all font-mono text-[13px] text-muted">{s.host ?? '—'}</span>
      </SettingsRow>
      <SettingsRow label="Sign-in">
        <span className="text-[15px] text-muted">
          {s.auth ? AUTH_LABEL[s.auth] : '—'}
          {s.auth === 'basic' && s.user ? ` · ${s.user}` : ''}
        </span>
      </SettingsRow>
      <SettingsRow label={s.auth === 'bearer' ? 'Token' : 'Password'}>
        <KeyStatus configured={!!s.auth} source={s.config_source} uiSecrets />
      </SettingsRow>
    </SettingsGroup>
  )
}

export function SyncGroup({ s, sid }: { s: MirrorStatus; sid: string }) {
  const sync = useSyncMirror()
  const busy = s.syncing || sync.isPending
  return (
    <SettingsGroup title="Sync" footer="Aperture checks for new drives and charges every 5 minutes.">
      <SettingsRow label="Last sync" hint={s.last_sync_at ? dateTime(s.last_sync_at) : undefined}>
        <span className="text-[15px] text-muted">{s.syncing ? 'Syncing…' : s.last_sync_at ? relative(s.last_sync_at) : 'Not yet'}</span>
      </SettingsRow>
      {s.last_success_at && s.last_success_at !== s.last_sync_at ? (
        <SettingsRow label="Last successful sync">
          <span className="text-[15px] text-muted">{relative(s.last_success_at)}</span>
        </SettingsRow>
      ) : null}
      {s.last_error ? (
        <SettingsRow label="Last error" stack>
          <span className="text-[13px] text-danger" data-mirror-error>
            {s.last_error}
          </span>
        </SettingsRow>
      ) : null}
      <EditOnly>
        <SettingsRow sid={`${sid}.sync`} label="Sync now" hint={sync.isError ? <span className="text-danger">{(sync.error as Error).message}</span> : undefined}>
          <Button size="sm" variant="secondary" disabled={busy || !!s.blocked_reason} onClick={() => sync.mutate()} data-mirror-sync>
            <Refresh className={s.syncing ? 'animate-spin' : undefined} /> Sync now
          </Button>
        </SettingsRow>
      </EditOnly>
    </SettingsGroup>
  )
}

export function ImportGroup({ s, sid }: { s: MirrorStatus; sid: string }) {
  const c = s.counts
  return (
    <SettingsGroup
      title="History import"
      footer={
        s.backfill_complete
          ? 'Every drive has its route and every charge its curve.'
          : 'Routes and charge curves are fetched a few at a time, up to 300 per sync. Until then, older drives show without a map.'
      }
    >
      <Progress sid={`${sid}.backfill`} label="Drives with route" done={c.drives_with_path} total={c.drives} />
      <Progress label="Charges with charge curve" done={c.charges_with_curve} total={c.charges} />
    </SettingsGroup>
  )
}

/** Change / Disconnect, only for a connection saved in Settings (env and _FILE are read-only). */
export function ConnectionActions({ s, sid }: { s: MirrorStatus; sid: string }) {
  const [editing, setEditing] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const del = useDeleteMirrorConfig()
  if (s.config_source !== 'settings') return null
  return (
    <EditOnly>
      <SettingsGroup
        data-mirror-actions
        footer="Disconnecting stops syncing and forgets the address and password. The imported history stays in Aperture."
      >
        <SettingsRow sid={`${sid}.change`} label="Connection" hint="Saved in Settings">
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="secondary" onClick={() => setEditing(true)} data-mirror-change>
              Change…
            </Button>
            <Button size="sm" variant="ghost" className="text-danger" onClick={() => setConfirm(true)} disabled={del.isPending} data-mirror-disconnect>
              Disconnect
            </Button>
          </div>
        </SettingsRow>
        {del.isError ? <div className="px-4 py-3 text-[13px] text-danger">{saveError(del.error)}</div> : null}
      </SettingsGroup>
      <Dialog open={editing} onOpenChange={setEditing} title="Change connection" description="Enter the endpoint URL, login and password again. A different instance replaces the imported history.">
        <MirrorForm initial={{ url: s.host ? `${s.provider === 'teslamateapi' ? 'http' : 'https'}://${s.host}` : '', user: s.user }} submitLabel="Save" onSaved={() => setEditing(false)} />
      </Dialog>
      <ConfirmDialog
        open={confirm}
        onOpenChange={setConfirm}
        destructive
        title="Disconnect?"
        description="Aperture stops syncing and forgets the address and password. Your imported history stays; until you connect again, Aperture shows the setup page."
        confirmLabel="Disconnect"
        onConfirm={() => del.mutate()}
      />
    </EditOnly>
  )
}

function Progress({ label, done, total, sid }: { label: string; done: number; total: number; sid?: string }) {
  const p = percent(done, total)
  return (
    <SettingsRow sid={sid} label={label} hint={<span className="tabular">{ofLine(done, total)}</span>}>
      <div className="flex items-center gap-3">
        <div className="h-1 w-28 overflow-hidden rounded-full bg-sunken" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={p}>
          <div className="h-full rounded-full bg-fg transition-[width] duration-500" style={{ width: `${p}%` }} />
        </div>
        <span className="w-10 text-right text-[13px] tabular text-muted">{p}%</span>
      </div>
    </SettingsRow>
  )
}
