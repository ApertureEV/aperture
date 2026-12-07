import { Refresh } from 'iconoir-react'
import { useDcfc, useDcfcStatus, useSyncDcfc, useTestDcfc, useUpdateDcfc } from '@/api/queries'
import type { DcfcMode } from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Segmented } from '@/components/ui/segmented'
import { Switch } from '@/components/ui/switch'
import { ErrorState } from '@/components/ui/states'
import { DcfcAttribution } from '@/components/charging/PriceSuggestion'
import { keyReadOnlyReason, keySourceLabel, statusLine, validateKeyInput } from '@/lib/dcfc'
import { BlockedNotice, BlockedPill, KeyField, LoadingRows, SaveState, SettingsGroup, SettingsRow, shows, useUiSecrets, type Part } from './ios'
import { useBlockedLabel } from './useBlocked'
import { envOnlyHint, isExternal, saveErrorMessage } from '@/lib/secrets'

const DCFC_ENV = 'APERTURE_DCFC_API_KEY'

/** Settings → Charging & Prices → DCFC Tracker. The key is never shown (status only unless APERTURE_ALLOW_UI_SECRETS). */
export function DcfcSection({ part = 'all' }: { part?: Part }) {
  const q = useDcfc()
  const status = useDcfcStatus(!!q.data)
  const update = useUpdateDcfc()
  const test = useTestDcfc()
  const sync = useSyncDcfc()
  const blocked = useBlockedLabel('internet')
  const uiSecrets = useUiSecrets()
  const s = q.data
  const readOnly = s ? keyReadOnlyReason(s) : null
  const main = shows(part, false)
  const adv = shows(part, true)

  return (
    <SettingsGroup
      data-dcfc
      id="dcfc"
      title={part === 'advanced' ? 'DCFC Tracker' : 'Price lookup'}
      action={blocked ? <BlockedPill label={blocked} /> : <SaveState pending={update.isPending} />}
      footer={
        part !== 'advanced' ? (
          <>When a DC fast-charging session has no price from TeslaMate or a geofence, Aperture looks it up with DCFC Tracker. </>
        ) : (
          <DcfcAttribution className="text-[13px] text-subtle" />
        )
      }
    >
      {q.isError ? (
        <div className="p-4">
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </div>
      ) : !s ? (
        <LoadingRows n={3} />
      ) : (
        <>
          {main ? <BlockedNotice label={blocked} /> : null}
          {main ? (
            <SettingsRow
              sid="dcfc.key"
              label="API key"
              hint={
                s.key.configured ? (
                  uiSecrets ? keySourceLabel(s.key) : envOnlyHint(DCFC_ENV, s.key)
                ) : (
                  <>
                    Your own Pro key from{' '}
                    <a href="https://dcfctracker.com/developers" target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
                      dcfctracker.com/developers
                    </a>
                    {uiSecrets ? null : <span className="block">{envOnlyHint(DCFC_ENV)}</span>}
                  </>
                )
              }
            >
              <KeyField
                configured={s.key.configured}
                last4={s.key.last4}
                source={s.key.source}
                readOnly={isExternal(s.key.source) ? null : readOnly}
                placeholder="dcfc_…"
                ariaLabel="DCFC Tracker API key"
                validate={validateKeyInput}
                pending={update.isPending}
                onSave={(v, done) => update.mutate({ api_key: v }, { onSuccess: () => (done(), test.reset()) })}
                onRemove={() => update.mutate({ clear_key: true })}
              />
            </SettingsRow>
          ) : null}
          {main ? (
            <SettingsRow sid="dcfc.enabled" label="Look up prices" hint="Runs in the background for new DC sessions without a price">
              <Switch aria-label="Look up prices" checked={s.enabled} onCheckedChange={(v) => update.mutate({ enabled: v })} />
            </SettingsRow>
          ) : null}
          {main ? (
            <SettingsRow
              sid="dcfc.mode"
              label="When a price is found"
              hint={
                !s.auto_available
                  ? `Auto needs USD as the app currency (now ${s.currency}) or ECB exchange rates (Fuel comparison → Advanced); prices are only recommended.`
                  : s.mode === 'auto'
                    ? s.fx_enabled && s.currency.toUpperCase() !== 'USD'
                      ? `The USD price is converted to ${s.currency} at the ECB rate of the session day and written to the session; you can undo it.`
                      : 'The price is written to the session; you can undo it.'
                    : 'You accept or reject each recommended price.'
              }
            >
              <Segmented<DcfcMode>
                size="sm"
                ariaLabel="Price mode"
                value={s.mode}
                onChange={(v) => update.mutate({ mode: v })}
                options={[
                  { value: 'suggest', label: 'Recommended — confirm price' },
                  { value: 'auto', label: 'Auto' },
                ]}
              />
            </SettingsRow>
          ) : null}
          {adv ? (
            <SettingsRow
              sid="dcfc.test"
              label="Test key"
              hint={
                test.data
                  ? `${test.data.plan.toUpperCase()} plan · ${test.data.remaining.toLocaleString('en-US')} of ${test.data.limit.toLocaleString('en-US')} requests left today`
                  : 'Checks the key with DCFC Tracker’s usage endpoint (free)'
              }
            >
              <div className="flex items-center gap-2">
                {test.isSuccess ? <Badge tone="ok">Key works</Badge> : null}
                {test.isError ? <span className="text-xs text-danger">{(test.error as Error).message}</span> : null}
                <Button size="sm" variant="secondary" disabled={!s.key.configured || test.isPending || !!blocked} onClick={() => test.mutate()}>
                  {test.isPending ? 'Testing…' : 'Test key'}
                </Button>
              </div>
            </SettingsRow>
          ) : null}
          {adv ? (
            <SettingsRow sid="dcfc.member" label="Tesla member rate" hint="Use the Tesla-vehicle rate at Superchargers when DCFC Tracker lists one">
              <Switch aria-label="Tesla member rate" checked={s.use_member_rate} onCheckedChange={(v) => update.mutate({ use_member_rate: v })} />
            </SettingsRow>
          ) : null}
          {adv ? (
            <SettingsRow
              sid="dcfc.sync"
              label="Sync now"
              hint={
                <>
                  {statusLine(status.data)}
                  {status.data?.last_error ? <span className="block text-danger">{status.data.last_error}</span> : null}
                </>
              }
            >
              <Button size="sm" variant="secondary" disabled={!s.key.configured || sync.isPending || status.data?.running || !!blocked} onClick={() => sync.mutate()}>
                <Refresh className={status.data?.running ? 'animate-spin' : undefined} /> Sync now
              </Button>
            </SettingsRow>
          ) : null}
          {update.isError ? <div className="px-4 py-2 text-xs text-danger">{saveErrorMessage(update.error)}</div> : null}
        </>
      )}
    </SettingsGroup>
  )
}
