import { useState } from 'react'
import { Key, Link, Send } from 'iconoir-react'
import { useCarControl, useNotifications, useTestNotifications, useUpdateNotifications } from '@/api/queries'
import type { NotifyProvider } from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { Switch } from '@/components/ui/switch'
import { ErrorState } from '@/components/ui/states'
import { ApiError } from '@/api/client'
import { EGRESS_POLICY_NOTE, visibleNotifyEvents, notifyStatusLine, notifyUrlError, targetLabel, urlPlaceholder } from '@/lib/notify'
import { maskedKey } from '@/lib/dcfc'
import { KeyStatus, LoadingRows, SettingsGroup, SettingsRow, shows, useUiSecrets, type Part } from './ios'
import { envOnlyHint, isExternal, saveErrorMessage } from '@/lib/secrets'

/** Write-only secret field: shows a masked chip once saved, an input while editing. */
function SecretField({
  configured,
  readOnly,
  chip,
  placeholder,
  ariaLabel,
  validate,
  onSave,
  onClear,
  pending,
}: {
  configured: boolean
  readOnly: boolean
  chip: React.ReactNode
  placeholder: string
  ariaLabel: string
  validate: (v: string) => string | null
  onSave: (v: string, done: () => void) => void
  onClear: () => void
  pending: boolean
}) {
  const [value, setValue] = useState('')
  const [editing, setEditing] = useState(false)
  const [touched, setTouched] = useState(false)
  const error = touched ? validate(value) : null
  if (configured && !editing) {
    return (
      <div className="flex flex-wrap items-center gap-2">
        {chip}
        {!readOnly ? (
          <>
            <Button size="sm" variant="ghost" onClick={() => setEditing(true)}>
              Replace
            </Button>
            <Button size="sm" variant="ghost" className="text-danger" onClick={onClear}>
              Remove
            </Button>
          </>
        ) : null}
      </div>
    )
  }
  return (
    <form
      className="flex w-full flex-col gap-2 sm:w-[340px]"
      onSubmit={(e) => {
        e.preventDefault()
        setTouched(true)
        if (validate(value)) return
        onSave(value.trim(), () => {
          setValue('')
          setTouched(false)
          setEditing(false)
        })
      }}
    >
      <div className="flex gap-2">
        <Input
          type="password"
          autoComplete="off"
          spellCheck={false}
          aria-label={ariaLabel}
          placeholder={placeholder}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onBlur={() => value && setTouched(true)}
          aria-invalid={!!error}
          className="h-9 font-mono text-sm"
        />
        <Button type="submit" size="md" disabled={pending || !value.trim()}>
          Save
        </Button>
      </div>
      {error ? <div className="text-xs text-danger">{error}</div> : null}
      {configured ? (
        <button type="button" className="self-start text-xs text-link hover:underline" onClick={() => setEditing(false)}>
          Cancel
        </button>
      ) : null}
    </form>
  )
}

/** Settings → Notifications. Opt-in egress: the backend POSTs only to the configured URL, only when enabled. */
export function NotificationsSection({ part = 'all' }: { part?: Part }) {
  const main = shows(part, false)
  const adv = shows(part, true)
  const q = useNotifications()
  const update = useUpdateNotifications()
  const test = useTestNotifications()
  const carControl = useCarControl().enabled
  const uiSecrets = useUiSecrets()
  const [pct, setPct] = useState<string | null>(null)
  const s = q.data
  const urlReadOnly = isExternal(s?.target.source) || (s ? !s.target.writable : false)
  const tokenReadOnly = isExternal(s?.token.source) || (s ? !s.target.writable : false)
  const pctValue = pct ?? String(s?.unplugged_below_pct ?? '')
  const pctNum = Number(pctValue)
  const pctError = pct != null && !(Number.isInteger(pctNum) && pctNum >= 5 && pctNum <= 95) ? 'Use 5–95' : null

  return (
    <SettingsGroup
      data-notifications
      id="notifications"
      title={part === 'advanced' ? 'Alerts' : 'Delivery'}
      action={update.isPending ? <Badge>Saving…</Badge> : s?.enabled && s.target.configured ? <Badge tone="ok">On</Badge> : null}
      footer={
        part === 'advanced'
          ? 'Choose which events send a message.'
          : 'Push alerts to your own ntfy topic or a webhook on your Docker network. The Aperture server POSTs only to this exact URL, only when enabled, and never follows redirects. Your browser never contacts it. Internal, so it keeps working in Ultra Secure Mode.'
      }
    >
        {q.isError ? (
          <div className="p-4"><ErrorState error={q.error} onRetry={() => q.refetch()} /></div>
        ) : !s ? (
          <LoadingRows n={3} />
        ) : (
          <>
            {main ? <>
            <SettingsRow sid="notifications.enabled" label="Send notifications" hint="Off by default. Nothing leaves this server until you turn it on.">
              <Switch aria-label="Send notifications" checked={s.enabled} onCheckedChange={(v) => update.mutate({ enabled: v })} />
            </SettingsRow>
            <SettingsRow sid="notifications.service" label="Service" hint={s.provider === 'ntfy' ? 'The message is the body; title and tags go in headers' : 'JSON: event, car_id, car_name, title, message, at'}>
              <Segmented<NotifyProvider>
                size="sm"
                ariaLabel="Notification service"
                value={s.provider}
                onChange={(v) => update.mutate({ provider: v })}
                options={[
                  { value: 'ntfy', label: 'ntfy' },
                  { value: 'webhook', label: 'Webhook' },
                ]}
              />
            </SettingsRow>
            <SettingsRow
              sid="notifications.url"
              label={s.provider === 'ntfy' ? 'Topic URL' : 'Webhook URL'}
              hint={
                !uiSecrets
                  ? s.target.configured
                    ? envOnlyHint('APERTURE_NOTIFY_URL', s.target)
                    : `A service on your Docker network, like http://ntfy/aperture. ${envOnlyHint('APERTURE_NOTIFY_URL')}`
                  : s.target.configured
                    ? targetLabel(s.target)
                    : 'Send to a service on your Docker network, like http://ntfy/aperture. Stored encrypted on the server, never shown again.'
              }
            >
              {!uiSecrets ? (
                <KeyStatus configured={s.target.configured} source={s.target.source} />
              ) : (
                <SecretField
                  configured={s.target.configured}
                  readOnly={urlReadOnly}
                  pending={update.isPending}
                  ariaLabel="Notification URL"
                  placeholder={urlPlaceholder(s.provider)}
                  validate={notifyUrlError}
                  chip={
                    <span className="inline-flex h-9 items-center gap-2 rounded-[10px] bg-inset px-3 text-sm">
                      <Link className="size-3.5 text-muted" />
                      {s.target.host ?? 'configured'}
                      <span className="font-mono text-subtle">/••••</span>
                    </span>
                  }
                  onSave={(url, done) => update.mutate({ url }, { onSuccess: done })}
                  onClear={() => update.mutate({ clear_url: true })}
                />
              )}
              {update.error instanceof ApiError && update.error.code === 'egress_blocked' ? (
                <div className="mt-1 max-w-[340px] text-xs text-danger" role="alert">
                  {update.error.message}
                </div>
              ) : null}
              {uiSecrets ? <div className="mt-1.5 max-w-[340px] text-xs text-subtle">{EGRESS_POLICY_NOTE}</div> : null}
              {uiSecrets && !s.target.writable && !isExternal(s.target.source) ? (
                <div className="mt-1 max-w-[340px] text-xs text-warn">Mount a volume at {s.target.state_dir} to save it here, or set APERTURE_NOTIFY_URL.</div>
              ) : null}
            </SettingsRow>
            <SettingsRow
              sid="notifications.test"
              label="Send test"
              hint={
                <>
                  {notifyStatusLine(s)}
                  {s.last_error ? <span className="block text-danger">{s.last_error}</span> : null}
                  {test.isError ? <span className="block text-danger">{(test.error as Error).message}</span> : null}
                  {test.isSuccess ? <span className="block text-ok">Test sent (HTTP {test.data.status}).</span> : null}
                </>
              }
            >
              <Button size="sm" variant="secondary" disabled={!s.target.configured || test.isPending} onClick={() => test.mutate()}>
                <Send /> {test.isPending ? 'Sending…' : 'Send test'}
              </Button>
            </SettingsRow>
            </> : null}
            {adv ? <>
            <SettingsRow
              sid="notifications.token"
              label="Access token"
              hint={
                uiSecrets
                  ? 'Optional. Sent as a Bearer token (ntfy access token or webhook secret)'
                  : `Optional Bearer token (ntfy access token or webhook secret). ${envOnlyHint('APERTURE_NOTIFY_TOKEN', s.token)}`
              }
            >
              {!uiSecrets ? (
                <KeyStatus configured={s.token.configured} source={s.token.source} />
              ) : (
                <SecretField
                  configured={s.token.configured}
                  readOnly={tokenReadOnly}
                  pending={update.isPending}
                  ariaLabel="Access token"
                  placeholder="tk_…"
                  validate={(v) => (!v.trim() ? 'Enter a token' : /\s/.test(v.trim()) ? 'No spaces' : null)}
                  chip={
                    <span className="inline-flex h-9 items-center gap-2 rounded-[10px] bg-inset px-3 font-mono text-sm tracking-wider">
                      <Key className="size-3.5 text-muted" />
                      {maskedKey(s.token.last4)}
                    </span>
                  }
                  onSave={(token, done) => update.mutate({ token }, { onSuccess: done })}
                  onClear={() => update.mutate({ clear_token: true })}
                />
              )}
            </SettingsRow>
            {visibleNotifyEvents(carControl).map((e, i) => (
              <SettingsRow key={e.key} sid={i === 0 ? 'notifications.events' : undefined} label={e.label} hint={e.hint}>
                <div className="flex items-center gap-3">
                  {e.key === 'unplugged_below' ? (
                    <span className="flex items-center gap-1.5">
                      <Input
                        type="number"
                        inputMode="numeric"
                        aria-label="Unplugged below percent"
                        min={5}
                        max={95}
                        value={pctValue}
                        aria-invalid={!!pctError}
                        onChange={(ev) => setPct(ev.target.value)}
                        onBlur={() => {
                          if (pct != null && !pctError) {
                            if (pctNum !== s.unplugged_below_pct) update.mutate({ unplugged_below_pct: pctNum })
                            setPct(null)
                          }
                        }}
                        className="h-8 w-16 text-right tabular"
                      />
                      <span className="text-sm text-muted">%</span>
                    </span>
                  ) : null}
                  <Switch aria-label={e.label} checked={s.events[e.key]} onCheckedChange={(v) => update.mutate({ events: { [e.key]: v } })} />
                </div>
              </SettingsRow>
            ))}
            </> : null}
            {update.isError && !(update.error instanceof ApiError && update.error.code === 'egress_blocked') ? (
              <div className="px-4 py-2 text-xs text-danger">{saveErrorMessage(update.error)}</div>
            ) : null}
          </>
        )}
    </SettingsGroup>
  )
}
