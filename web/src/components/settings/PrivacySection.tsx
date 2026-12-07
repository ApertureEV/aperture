import { useState } from 'react'
import { Key, Lock } from 'iconoir-react'
import { useAiSettings, useCarControl, useHealth, useSecurity, useUpdateAiSettings, useUpdateSecurity } from '@/api/queries'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'
import { ConfirmDialog } from '@/components/ui/dialog'
import { ErrorState } from '@/components/ui/states'
import {
  CLOUDFLARE_NOTE, CONFIRM_OFF, INTERNET_SERVICES, LOCKED_NOTE, ULTRA_DESCRIPTION, confirmOffText, toggleUltra, ultraView,
} from '@/lib/ultraSecure'
import { encryptionView } from '@/lib/secrets'
import type { EncryptionStatus, SecuritySettings } from '@/api/types'
import { CONFIRM_VIEW_ONLY_OFF, VIEW_ONLY_CONFIRM_TEXT, VIEW_ONLY_DESCRIPTION, VIEW_ONLY_LOCKED_NOTE, toggleViewOnly, viewOnlyView } from '@/lib/viewOnly'
import { ViewOnlyFieldset } from '@/components/common/ViewOnly'
import { CarControlCard } from './CarControlSection'
import { IconTile, LoadingRows, SettingsGroup, SettingsRow } from './ios'

/** The three switches: Ultra Secure Mode (master) with Internet Access and Vehicle Controls underneath. */
export function UltraSecureGroup() {
  const q = useSecurity()
  const update = useUpdateSecurity()
  const [confirming, setConfirming] = useState(false)
  const s = q.data
  const v = ultraView(s)
  const onUltra = (want: boolean) => {
    const a = toggleUltra(s, want)
    if (a.kind === 'put') update.mutate(a.patch)
    else if (a.kind === 'confirm') setConfirming(true)
  }
  const controlsHint = !s
    ? null
    : s.car_control !== 'enabled'
      ? `Not available: ${s.car_control_reason === 'not compiled in' ? 'this build has no car-control feature' : 'APERTURE_CAR_CONTROL is off'}. Aperture is read-only.`
      : s.ultra_secure || s.locked
        ? 'Compiled in and enabled, but forced off by Ultra Secure Mode. Nothing can be sent to the car.'
        : s.vehicle_controls
          ? 'Compiled in and enabled. Every command still needs your confirmation.'
          : 'Compiled in and enabled, but switched off here. Nothing can be sent to the car.'

  return (
    <>
      <SettingsGroup
        data-ultra-secure
        data-state={v.locked ? 'locked' : v.ultra.checked ? 'on' : 'off'}
        footer={
          v.locked ? (
            <span className="inline-flex items-center gap-1.5 font-medium text-fg" data-locked-note>
              <Lock className="size-3.5" /> {LOCKED_NOTE}
            </span>
          ) : (
            'Turning it on takes effect at once. Turning it off asks you to confirm.'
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
            <SettingsRow
              sid="privacy.ultra"
              icon={<IconTile icon="shield" tone="fg" className="size-[40px] rounded-[10px] [&_svg]:size-[22px]" />}
              label={<span className="text-[17px] font-semibold">Ultra Secure Mode</span>}
              hint={ULTRA_DESCRIPTION}
              className="py-4"
            >
              <Switch aria-label="Ultra Secure Mode" checked={v.ultra.checked} disabled={v.ultra.disabled || update.isPending} onCheckedChange={onUltra} />
            </SettingsRow>
            <SettingsRow
              sid="privacy.internet"
              label="Internet Access"
              hint={
                <>
                  {v.internet.checked ? 'Turning it off blocks:' : 'Blocked now:'}{' '}
                  <span data-blocked-services>{INTERNET_SERVICES.map((x) => x.label).join(', ')}</span>. {CLOUDFLARE_NOTE}
                </>
              }
            >
              <Switch
                aria-label="Internet Access"
                checked={v.internet.checked}
                disabled={v.internet.disabled || update.isPending}
                onCheckedChange={(on) => update.mutate({ internet_access: on })}
              />
            </SettingsRow>
            <SettingsRow
              sid="privacy.controls"
              label="Vehicle Controls"
              hint={
                <>
                  {controlsHint}
                </>
              }
            >
              <Switch
                aria-label="Vehicle Controls"
                checked={v.controls.checked}
                disabled={v.controls.disabled || update.isPending}
                onCheckedChange={(on) => update.mutate({ vehicle_controls: on })}
              />
            </SettingsRow>
            {update.isError ? <div className="px-4 py-2 text-xs text-danger">{(update.error as Error).message}</div> : null}
          </>
        )}
      </SettingsGroup>
      {s ? (
        <ConfirmDialog
          open={confirming}
          onOpenChange={setConfirming}
          title="Turn off Ultra Secure Mode?"
          description={confirmOffText(s)}
          confirmLabel="Turn Off"
          destructive
          onConfirm={() => update.mutate(CONFIRM_OFF)}
        />
      ) : null}
    </>
  )
}

/** On / Off for a switch that comes from the environment (#54): a badge, never a control. */
function EnvState({ on, label }: { on: boolean; label: string }) {
  return (
    <Badge tone={on ? 'ok' : 'neutral'} aria-label={`${label}: ${on ? 'On' : 'Off'}`} data-env-state={on ? 'on' : 'off'}>
      {on ? 'On' : 'Off'}
    </Badge>
  )
}

/** Shown on a switch that is stricter than the environment because an earlier version saved it. */
const SAVED_EARLIER = 'Turned on in Settings by an earlier version. Changing it here needs APERTURE_ALLOW_UI_SECRETS=true once.'

/**
 * #54 default (no APERTURE_ALLOW_UI_SECRETS): View-only, Ultra Secure, Internet Access and Vehicle
 * Controls come from the server environment. Status only, with the variable that sets each one.
 */
export function EnvSecurityGroup({ s }: { s: SecuritySettings }) {
  const ultraEarlier = s.ultra_secure && !s.locked
  const internetEarlier = !s.ultra_secure && !s.internet_access && !s.internet_locked
  const controlsEarlier = !s.ultra_secure && !s.vehicle_controls && s.car_control === 'enabled'
  const viewOnlyEarlier = s.view_only && !s.view_only_locked
  return (
    <SettingsGroup
      data-env-security
      footer="Set with environment variables on the server; read-only here. Restart Aperture after changing them."
    >
      <SettingsRow
        sid="privacy.viewonly"
        label="View-only mode"
        hint={<>{VIEW_ONLY_DESCRIPTION} {viewOnlyEarlier ? SAVED_EARLIER : 'APERTURE_VIEW_ONLY=on turns it on.'}</>}
      >
        <EnvState on={s.view_only} label="View-only mode" />
      </SettingsRow>
      <SettingsRow
        sid="privacy.ultra"
        icon={<IconTile icon="shield" tone="fg" className="size-[40px] rounded-[10px] [&_svg]:size-[22px]" />}
        label={<span className="text-[17px] font-semibold">Ultra Secure Mode</span>}
        hint={<>{ULTRA_DESCRIPTION} {ultraEarlier ? SAVED_EARLIER : 'APERTURE_ULTRA_SECURE=on turns it on.'}</>}
        className="py-4"
      >
        <EnvState on={s.ultra_secure} label="Ultra Secure Mode" />
      </SettingsRow>
      <SettingsRow
        sid="privacy.internet"
        label="Internet Access"
        hint={
          <>
            {s.effective.internet ? 'Used for:' : 'Blocked now:'}{' '}
            <span data-blocked-services>{INTERNET_SERVICES.map((x) => x.label).join(', ')}</span>. {CLOUDFLARE_NOTE}{' '}
            {internetEarlier ? SAVED_EARLIER.replace('Turned on', 'Turned off') : 'APERTURE_INTERNET_ACCESS=off turns it off.'}
          </>
        }
      >
        <EnvState on={s.effective.internet} label="Internet Access" />
      </SettingsRow>
      <SettingsRow
        sid="privacy.controls"
        label="Vehicle Controls"
        hint={
          s.car_control !== 'enabled'
            ? `Off: ${s.car_control_reason === 'not compiled in' ? 'this build has no car-control feature' : 'APERTURE_CAR_CONTROL is off'}. Aperture is read-only.`
            : controlsEarlier
              ? SAVED_EARLIER.replace('Turned on', 'Turned off')
              : 'APERTURE_CAR_CONTROL=on. Every command still needs your confirmation.'
        }
      >
        <EnvState on={s.effective.vehicle_controls} label="Vehicle Controls" />
      </SettingsRow>
    </SettingsGroup>
  )
}

/** Settings → Privacy & Security. */
export function PrivacySection({ advanced = false }: { advanced?: boolean }) {
  const q = useSecurity()
  const sec = q.data
  if (advanced) return <PrivacyAdvanced />
  // Status only until the server says the opt-in is on: never show switches that would answer 409 env_only.
  if (!sec && !q.isError)
    return (
      <SettingsGroup data-env-security-loading>
        <LoadingRows n={4} />
      </SettingsGroup>
    )
  if (sec && !sec.ui_secrets)
    return (
      <div className="space-y-7">
        <EnvSecurityGroup s={sec} />
        <EncryptionGroup />
      </div>
    )
  return (
    <>
      <ViewOnlyGroup />
      {/* While View-only is on, the backend accepts only turning it off; everything else is read-only. */}
      <ViewOnlyFieldset className="space-y-7">
        <UltraSecureGroup />
        <EncryptionGroup />
      </ViewOnlyFieldset>
    </>
  )
}

/** View-only mode: on is instant, off asks to confirm, APERTURE_VIEW_ONLY locks it on. */
export function ViewOnlyGroup() {
  const q = useSecurity()
  const update = useUpdateSecurity()
  const [confirming, setConfirming] = useState(false)
  const s = q.data
  const v = viewOnlyView(s)
  const onToggle = (want: boolean) => {
    const a = toggleViewOnly(s, want)
    if (a.kind === 'put') update.mutate(a.patch)
    else if (a.kind === 'confirm') setConfirming(true)
  }
  if (q.isError || !s) return null
  return (
    <>
      <SettingsGroup
        data-view-only-group
        data-state={v.locked ? 'locked' : v.checked ? 'on' : 'off'}
        footer={
          v.locked ? (
            <span className="inline-flex items-center gap-1.5 font-medium text-fg" data-view-only-locked-note>
              <Lock className="size-3.5" /> {VIEW_ONLY_LOCKED_NOTE}
            </span>
          ) : (
            'Turning it on takes effect at once. Turning it off asks you to confirm.'
          )
        }
      >
        <SettingsRow sid="privacy.viewonly" label="View-only mode" hint={VIEW_ONLY_DESCRIPTION}>
          <Switch aria-label="View-only mode" checked={v.checked} disabled={v.disabled || update.isPending} onCheckedChange={onToggle} />
        </SettingsRow>
        {update.isError ? <div className="px-4 py-2 text-xs text-danger">{(update.error as Error).message}</div> : null}
      </SettingsGroup>
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        title="Turn off View-only mode?"
        description={VIEW_ONLY_CONFIRM_TEXT}
        confirmLabel="Turn Off"
        destructive
        onConfirm={() => update.mutate(CONFIRM_VIEW_ONLY_OFF)}
      />
    </>
  )
}

/** Encryption at rest: on with the master key, else how to set one up. Read-only. */
export function EncryptionGroup() {
  const q = useSecurity()
  if (q.isError) return null
  return <EncryptionCard encryption={q.data?.encryption} />
}

export function EncryptionCard({ encryption }: { encryption: EncryptionStatus | undefined }) {
  const v = encryptionView(encryption)
  return (
    <SettingsGroup
      data-encryption
      data-state={v ? (v.on ? 'on' : 'off') : undefined}
      footer={v ? 'Env variables and _FILE secrets always work. The master key never goes in the database, the logs or the state directory.' : null}
    >
      {!v ? (
        <LoadingRows n={1} />
      ) : (
        <>
          <SettingsRow
            sid="privacy.encryption"
            icon={
              <span aria-hidden className={`grid size-[30px] shrink-0 place-items-center rounded-[8px] ${v.on ? 'bg-accent text-white' : 'bg-sunken text-muted'}`}>
                <Key className="size-[17px]" strokeWidth={2} />
              </span>
            }
            label={v.label}
            hint={v.hint}
          >
            <Badge tone={v.on ? 'accent' : 'warn'}>{v.on ? 'On' : 'Off'}</Badge>
          </SettingsRow>
          {v.setup ? (
            <div className="space-y-2 px-4 py-3 text-[13px] leading-[1.4] text-muted" data-encryption-setup>
              <p className="font-medium text-fg">Turn on encryption</p>
              <p>{v.setup[0]}</p>
              <pre className="overflow-x-auto whitespace-pre-wrap break-all rounded-[10px] bg-inset px-3 py-2 font-mono text-[12px] text-fg">{v.setup[1]}</pre>
              <p>{v.setup[2]}</p>
            </div>
          ) : null}
          {v.pending ? (
            <div className="px-4 py-3 text-[13px] leading-[1.4] text-warn" data-plaintext-pending>
              {v.pending}
            </div>
          ) : null}
        </>
      )}
    </SettingsGroup>
  )
}

function PrivacyGroup() {
  const ai = useAiSettings()
  const update = useUpdateAiSettings()
  return (
    <SettingsGroup title="Privacy" footer="Ion only sees what its tools return. API keys, drive paths and TeslaMate credentials are never sent.">
      <SettingsRow
        sid="privacy.location"
        label="Location sharing for Ion"
        hint={ai.data?.share_precise_locations ? 'Precise coordinates are shared with the AI provider' : 'Coordinates rounded to about 1 km, addresses reduced to the city'}
      >
        <Switch
          aria-label="Share precise locations with Ion"
          checked={!!ai.data?.share_precise_locations}
          disabled={!ai.data}
          onCheckedChange={(on) => update.mutate({ share_precise_locations: on })}
        />
      </SettingsRow>
    </SettingsGroup>
  )
}

function PrivacyAdvanced() {
  const health = useHealth()
  const sec = useSecurity()
  const cc = useCarControl()
  const e = health.data?.egress
  return (
    <>
      <ViewOnlyFieldset>
        <PrivacyGroup />
      </ViewOnlyFieldset>
      <SettingsGroup
        title="Network"
        footer={
          <>
            Compare the fingerprint with the value in the release notes. A different value means the binary was built from a modified network policy (docs/NETWORK.md).
          </>
        }
      >
        <SettingsRow sid="privacy.vin" label="VIN masking" hint="The API only ever returns the last 6 characters of your VIN. The full VIN never leaves the server, except to NHTSA if you turn on VIN decode.">
          <span className="font-mono text-sm text-muted">***********000000</span>
        </SettingsRow>
        <SettingsRow sid="privacy.fingerprint" label="Egress fingerprint" stack hint={<span className="break-all font-mono text-[12px]">{e?.fingerprint ?? '—'}</span>} />
        <SettingsRow
          sid="privacy.egress"
          label="Network destinations"
          stack
          hint={
            e ? (
              <>
                Internet: {e.internet_access ? (e.external.length ? e.external.join(', ') : 'none (no online feature is on)') : 'off'}
                <br />
                Your Docker network: {e.internal.length ? e.internal.join(', ') : 'none'}
                {e.tailnet ? ' · tailnet allowed' : ''}
              </>
            ) : (
              '—'
            )
          }
        />
      </SettingsGroup>
      <SettingsGroup title="Privacy">
      <SettingsRow sid="privacy.vin" label="VIN masking" hint="The API only ever returns the last 6 characters of your VIN. The full VIN never leaves the server, except to NHTSA if you turn on VIN decode.">
        <span className="font-mono text-sm text-muted">***********000000</span>
      </SettingsRow>
      </SettingsGroup>
      {sec.data?.car_control === 'enabled' ? <CarControlCard commands={cc.commands} /> : null}
    </>
  )
}
