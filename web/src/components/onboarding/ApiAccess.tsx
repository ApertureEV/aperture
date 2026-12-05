// MyTeslaMate "API Access" (optional, pay as you go): the Tesla Fleet provider `myteslamate`, saved with the
// existing Tesla connection endpoints (PUT /integrations/tesla). Unlocks the amounts Tesla billed for
// Supercharging. Shared by the onboarding's step 2 and Settings → MyTeslaMate.
import { useId, useState } from 'react'
import { useTeslaFleet, useUpdateTeslaFleet } from '@/api/queries'
import type { TeslaFleetSettings } from '@/api/types'
import { Button } from '@/components/ui/button'
import { Input, Label } from '@/components/ui/input'
import { MYTESLAMATE_TOKEN_URL } from '@/lib/fleet'
import { envOnlyHint, saveErrorMessage } from '@/lib/secrets'
import { useUiSecrets } from '@/components/settings/ios'

/** The connection state of API Access, from the Tesla connection settings. */
export function apiAccessState(s: TeslaFleetSettings | undefined): 'loading' | 'connected' | 'other' | 'off' {
  if (!s) return 'loading'
  if (s.provider === 'myteslamate') return s.token.configured ? 'connected' : 'off'
  return s.provider === 'none' ? 'off' : 'other'
}

/** Token field + Connect. `onDone` after a successful save; `skip` shows a Skip button (onboarding). */
export function ApiAccessConnect({ onDone, skip, disabled }: { onDone?: () => void; skip?: () => void; disabled?: boolean }) {
  const id = useId()
  const fleet = useTeslaFleet()
  const update = useUpdateTeslaFleet()
  const [token, setToken] = useState('')
  const uiSecrets = useUiSecrets()
  const state = apiAccessState(fleet.data)
  const other = state === 'other' ? fleet.data?.providers.find((p) => p.id === fleet.data?.provider)?.label : null
  const connect = () => {
    const t = token.trim()
    if (!t) return
    update.mutate({ provider: 'myteslamate', token: t }, { onSuccess: () => (setToken(''), onDone?.()) })
  }
  if (!uiSecrets) {
    // #54: the token comes from the environment; Connect only selects the provider.
    return (
      <form
        data-api-access-form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault()
          update.mutate({ provider: 'myteslamate' }, { onSuccess: () => onDone?.() })
        }}
      >
        {other ? <p className="text-[13px] text-subtle">Aperture’s Tesla connection uses {other} now. Connecting API Access replaces it.</p> : null}
        <p className="text-[13px] text-subtle" data-api-access-env>
          Create a token in MyTeslaMate (labels may differ slightly):{' '}
          <a href={MYTESLAMATE_TOKEN_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
            app.myteslamate.com
          </a>
          . {envOnlyHint('APERTURE_MYTESLAMATE_TOKEN')}
        </p>
        {update.isError ? (
          <p role="alert" className="text-[13px] text-danger">
            {saveErrorMessage(update.error)}
          </p>
        ) : null}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="submit" size="lg" disabled={disabled || update.isPending} data-api-access-connect>
            {update.isPending ? 'Connecting…' : 'Connect'}
          </Button>
          {skip ? (
            <Button type="button" size="lg" variant="ghost" onClick={skip} data-api-access-skip>
              Skip for now
            </Button>
          ) : null}
        </div>
      </form>
    )
  }
  return (
    <form
      data-api-access-form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault()
        connect()
      }}
    >
      {other ? <p className="text-[13px] text-subtle">Aperture’s Tesla connection uses {other} now. Connecting API Access replaces it.</p> : null}
      <div>
        <Label htmlFor={`${id}-token`}>API Access token</Label>
        <Input
          id={`${id}-token`}
          type="password"
          autoComplete="off"
          spellCheck={false}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          className="h-11 font-mono"
          data-api-access-token
        />
        <p className="mt-1.5 text-[13px] text-subtle">
          Create one in MyTeslaMate (labels may differ slightly):{' '}
          <a href={MYTESLAMATE_TOKEN_URL} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
            app.myteslamate.com
          </a>
          . Stored encrypted; never shown again.
        </p>
      </div>
      {update.isError ? (
        <p role="alert" className="text-[13px] text-danger">
          {saveErrorMessage(update.error)}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" size="lg" disabled={disabled || update.isPending || !token.trim()} data-api-access-connect>
          {update.isPending ? 'Connecting…' : 'Connect'}
        </Button>
        {skip ? (
          <Button type="button" size="lg" variant="ghost" onClick={skip} data-api-access-skip>
            Skip for now
          </Button>
        ) : null}
      </div>
    </form>
  )
}

/** Disconnect API Access: clear a Settings-saved token, then turn the Tesla connection off. */
export function useDisconnectApiAccess() {
  const uiSecrets = useUiSecrets()
  const update = useUpdateTeslaFleet()
  const run = async (s: TeslaFleetSettings) => {
    // Without the APERTURE_ALLOW_UI_SECRETS opt-in a saved token can't be cleared here (#54): only turn it off.
    if (uiSecrets && s.token.configured && s.token.source === 'settings') await update.mutateAsync({ clear_token: true })
    await update.mutateAsync({ provider: 'none' })
  }
  return { run, pending: update.isPending, error: update.error }
}
