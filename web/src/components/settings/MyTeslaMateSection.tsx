// Settings → MyTeslaMate (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)", UI): replaces "Data
// source" when the mirror's host is *.api.myteslamate.com. Two tiers: the TeslaMate API that comes with the
// subscription (Aperture's data source) and the optional, pay-as-you-go API Access (Tesla Fleet provider
// "myteslamate", for Supercharger bills).
import { useMirrorStatus, useTeslaFleet, useTeslaFleetStatus } from '@/api/queries'
import type { MirrorStatus, TeslaFleetSettings } from '@/api/types'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { EditOnly } from '@/components/common/ViewOnly'
import { ApiAccessConnect, apiAccessState, useDisconnectApiAccess } from '@/components/onboarding/ApiAccess'
import { blockedReason } from '@/lib/fleet'
import { MIRROR_DOCS_URL, MYTESLAMATE_PRICING_URL } from '@/lib/mirror'
import { envOnlyHint, saveErrorMessage, sourceLabel } from '@/lib/secrets'
import { sectionPath } from '@/lib/settingsNav'
import { ConnectionActions, ConnectionGroup, EnvFooter, ImportGroup, SyncGroup } from './DataSourceSection'
import { BlockedNotice, KeyStatus, NavRow, SettingsGroup, SettingsRow, useUiSecrets } from './ios'

export const TMAPI_GROUP_TITLE = 'TeslaMate API, included with your subscription'
export const ACCESS_GROUP_TITLE = 'API Access, optional, pay as you go'

export function MyTeslaMateSection() {
  const q = useMirrorStatus(true)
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
  return <MyTeslaMateBody s={q.data} />
}

export function MyTeslaMateBody({ s }: { s: MirrorStatus }) {
  return (
    <div data-myteslamate className="space-y-7">
      <div data-setting="myteslamate.tmapi" className="space-y-7">
        <ConnectionGroup
          s={s}
          title={TMAPI_GROUP_TITLE}
          sid="myteslamate"
          footer={
            s.config_source === 'settings' ? (
              'Aperture copies your history from it into its own database and keeps it up to date.'
            ) : s.config_source ? (
              <EnvFooter />
            ) : (
              <>
                Not connected.{' '}
                <a href={MIRROR_DOCS_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
                  Setup guide
                </a>
              </>
            )
          }
        />
      </div>
      <SyncGroup s={s} sid="myteslamate" />
      <ImportGroup s={s} sid="myteslamate" />
      <ConnectionActions s={s} sid="myteslamate" />
      <ApiAccessGroup />
    </div>
  )
}

const ACCESS_FOOTER = (
  <>
    Tesla’s Fleet API through your MyTeslaMate account, billed per call by MyTeslaMate (
    <a href={MYTESLAMATE_PRICING_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
      pricing
    </a>
    ). Separate from the TeslaMate API above; Aperture caps its calls per day.
  </>
)

/** The optional API Access tier, through the existing Tesla connection endpoints. */
export function ApiAccessGroup() {
  const fleet = useTeslaFleet()
  if (fleet.isError)
    return (
      <SettingsGroup title={ACCESS_GROUP_TITLE}>
        <div className="p-4">
          <ErrorState error={fleet.error} onRetry={() => fleet.refetch()} />
        </div>
      </SettingsGroup>
    )
  return <ApiAccessBody s={fleet.data} />
}

export function ApiAccessBody({ s }: { s: TeslaFleetSettings | undefined }) {
  const state = apiAccessState(s)
  const status = useTeslaFleetStatus(state === 'connected')
  const disconnect = useDisconnectApiAccess()
  const uiSecrets = useUiSecrets()
  const blocked = state === 'connected' ? blockedReason(s, status.data) : null
  const st = status.data
  return (
    <SettingsGroup title={ACCESS_GROUP_TITLE} footer={ACCESS_FOOTER} data-api-access={state}>
      <SettingsRow sid="myteslamate.access" label="Supercharger bills" hint="What Tesla billed for each Supercharger session, put on the matching charge as its cost." />
      {state === 'loading' ? (
        <div className="p-4">
          <Skeleton className="h-10" />
        </div>
      ) : state === 'connected' && s ? (
        <>
          {blocked ? <BlockedNotice label="API Access is paused">{blocked}</BlockedNotice> : null}
          <SettingsRow label="API Access" hint={uiSecrets ? sourceLabel(s.token) : envOnlyHint('APERTURE_MYTESLAMATE_TOKEN', s.token)}>
            <KeyStatus configured={s.token.configured} source={s.token.source} uiSecrets={uiSecrets} />
          </SettingsRow>
          <SettingsRow label="Calls today" hint="Aperture’s own limit; change it in Tesla Connection → Advanced.">
            <span className="tabular text-[15px] text-muted" data-api-calls>
              {st ? `${st.calls_today} of ${st.daily_call_cap}` : '—'}
            </span>
          </SettingsRow>
          <NavRow to={sectionPath('tesla', true)} label="Imports and sync status" detail="Matching, history import, sessions" />
          <EditOnly>
            <SettingsRow label="Disconnect API Access" hint={disconnect.error ? <span className="text-danger">{saveErrorMessage(disconnect.error)}</span> : 'Aperture stops calling it. Costs already imported stay.'}>
              <Button size="sm" variant="ghost" className="text-danger" disabled={disconnect.pending} onClick={() => void disconnect.run(s).catch(() => undefined)} data-api-access-disconnect>
                Disconnect
              </Button>
            </SettingsRow>
          </EditOnly>
        </>
      ) : (
        <EditOnly fallback={<SettingsRow label="API Access" hint="Not connected" />}>
          <div className="px-4 py-4">
            <ApiAccessConnect />
          </div>
        </EditOnly>
      )}
    </SettingsGroup>
  )
}
