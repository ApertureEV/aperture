// The MyTeslaMate / TeslaMateApi connection form: URL (checked as you type), login, password, Test, Save.
// Used by the first-run onboarding and by Settings → MyTeslaMate → Change. The password is write-only: it
// is never shown again, and the field is cleared after saving.
import { useId, useState } from 'react'
import { Check, WarningCircle } from 'iconoir-react'
import { useSaveMirrorConfig, useTestMirror } from '@/api/queries'
import type { MirrorAuth, MirrorConfigInput, MirrorStatus, MirrorTestResult } from '@/api/types'
import { Button } from '@/components/ui/button'
import { ConfirmDialog } from '@/components/ui/dialog'
import { Input, Label } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { checkMirrorUrl, isMirrorNotEmpty, saveError, testLine, tokenError, userError } from '@/lib/mirror'
import { cn } from '@/lib/utils'

export interface MirrorFormProps {
  /** prefill (Change): the current URL and login; never the password */
  initial?: { url?: string; user?: string | null }
  /** saving is impossible here (View-only, no database); Test may still work unless `testDisabled` */
  saveDisabled?: boolean
  testDisabled?: boolean
  submitLabel?: string
  onSaved?: (s: MirrorStatus) => void
  /** test hook: a result shown as if Test had just run for the prefilled values */
  initialResult?: MirrorTestResult
}

/** Inputs → request body (Basic: the login defaults to the instance name on the server too). */
export function bodyOf(url: string, auth: MirrorAuth, user: string, token: string): MirrorConfigInput {
  return { url, auth, user: auth === 'basic' && user.trim() ? user.trim() : null, token }
}

export function MirrorForm({ initial, saveDisabled, testDisabled, submitLabel = 'Save and import', onSaved, initialResult }: MirrorFormProps) {
  const id = useId()
  const [url, setUrl] = useState(initial?.url ?? '')
  const [user, setUser] = useState(initial?.user ?? '')
  const [userTouched, setUserTouched] = useState(!!initial?.user)
  const [token, setToken] = useState('')
  const [auth, setAuth] = useState<MirrorAuth>('basic')
  const [tested, setTested] = useState<{ key: string; result: MirrorTestResult } | null>(initialResult ? { key: '', result: initialResult } : null)
  const [confirmReset, setConfirmReset] = useState(false)
  const test = useTestMirror()
  const save = useSaveMirrorConfig()

  const u = checkMirrorUrl(url)
  const mtm = u.provider === 'myteslamate'
  const effAuth: MirrorAuth = mtm ? 'basic' : auth
  const login = userTouched ? user : (u.instance ?? user)
  const tokErr = tokenError(token)
  const usrErr = effAuth === 'basic' ? userError(login) : null
  const ready = u.ok && token.length >= 8 && !tokErr && !usrErr && (effAuth === 'bearer' || mtm || login.trim() !== '')
  const body = u.url ? bodyOf(u.url, effAuth, login, token) : null
  const key = JSON.stringify(body)
  const result = tested && (tested.key === key || (initialResult && tested.key === '')) ? tested.result : null
  const passed = result?.ok === true
  const err = save.isError ? saveError(save.error) : null

  const runTest = () => {
    if (!body) return
    test.mutate(body, { onSuccess: (r) => setTested({ key, result: r }) })
  }
  const runSave = (reset = false) => {
    if (!body) return
    save.mutate(reset ? { ...body, reset: true } : body, {
      onSuccess: (s) => {
        setToken('')
        onSaved?.(s)
      },
      onError: (e) => {
        if (isMirrorNotEmpty(e)) setConfirmReset(true)
      },
    })
  }

  return (
    <form
      data-mirror-form
      className="space-y-5"
      noValidate
      onSubmit={(e) => {
        e.preventDefault()
        if (passed && !saveDisabled) runSave()
        else if (ready && !testDisabled) runTest()
      }}
    >
      <div>
        <Label htmlFor={`${id}-url`}>Endpoint URL</Label>
        <Input
          id={`${id}-url`}
          name="url"
          type="url"
          inputMode="url"
          autoComplete="url"
          spellCheck={false}
          placeholder="https://your-instance.api.myteslamate.com"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          aria-invalid={u.error ? true : undefined}
          aria-describedby={`${id}-url-hint`}
          className="h-11 font-mono text-[14px]"
          data-mirror-url
        />
        <p id={`${id}-url-hint`} className={cn('mt-1.5 text-[13px]', u.error ? 'text-danger' : 'text-subtle')} aria-live="polite" data-url-hint>
          {u.error ?? (mtm ? `MyTeslaMate · instance “${u.instance}”` : u.ok ? (u.note ?? 'Self-hosted TeslaMateApi on your private network') : 'The address of your TeslaMate API.')}
        </p>
      </div>

      {u.ok && !mtm ? (
        <div>
          <span className="mb-1.5 block text-xs font-semibold text-muted" id={`${id}-auth`}>
            Sign-in
          </span>
          <Segmented<MirrorAuth>
            size="sm"
            ariaLabel="Sign-in method"
            value={auth}
            onChange={setAuth}
            options={[
              { value: 'basic', label: 'Basic Auth' },
              { value: 'bearer', label: 'API token' },
            ]}
          />
        </div>
      ) : null}

      {effAuth === 'basic' ? (
        <div>
          <Label htmlFor={`${id}-user`}>Login</Label>
          <Input
            id={`${id}-user`}
            name="username"
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            placeholder={u.instance ?? 'Login'}
            value={login}
            onChange={(e) => {
              setUserTouched(true)
              setUser(e.target.value)
            }}
            aria-invalid={usrErr ? true : undefined}
            className="h-11"
            data-mirror-user
          />
          {usrErr ? <p className="mt-1.5 text-[13px] text-danger">{usrErr}</p> : mtm ? <p className="mt-1.5 text-[13px] text-subtle">Usually your instance name.</p> : null}
        </div>
      ) : null}

      <div>
        <Label htmlFor={`${id}-token`}>{effAuth === 'basic' ? 'Password' : 'API token'}</Label>
        <Input
          id={`${id}-token`}
          name="password"
          type="password"
          autoComplete="new-password"
          spellCheck={false}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          aria-invalid={tokErr ? true : undefined}
          className="h-11 font-mono"
          data-mirror-token
        />
        <p className={cn('mt-1.5 text-[13px]', tokErr ? 'text-danger' : 'text-subtle')}>{tokErr ?? 'Stored encrypted on your server. Never shown again.'}</p>
      </div>

      {result ? (
        <div
          role="status"
          data-mirror-test-result={result.ok ? 'ok' : 'error'}
          className={cn('flex items-start gap-2.5 rounded-[12px] px-4 py-3 text-[15px]', result.ok ? 'bg-elev' : 'bg-danger/10 text-danger')}
        >
          {result.ok ? <Check className="mt-0.5 size-5 shrink-0 text-ok" aria-hidden /> : <WarningCircle className="mt-0.5 size-5 shrink-0" aria-hidden />}
          <div className="min-w-0">
            <div className={result.ok ? 'font-medium text-fg' : undefined}>{testLine(result)}</div>
            {result.ok && result.units ? (
              <div className="text-[13px] text-subtle">
                Units: {result.units.length === 'mi' ? 'miles' : 'kilometers'}, °{result.units.temperature}
              </div>
            ) : null}
          </div>
        </div>
      ) : test.isError ? (
        <p role="status" className="text-[13px] text-danger">
          {(test.error as Error).message}
        </p>
      ) : null}
      {err ? (
        <p role="alert" className="text-[13px] text-danger" data-mirror-save-error>
          {err}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center gap-3 pt-1">
        <Button type="button" size="lg" variant={passed ? 'secondary' : 'default'} disabled={!ready || testDisabled || test.isPending} onClick={runTest} data-mirror-test>
          {test.isPending ? 'Testing…' : 'Test connection'}
        </Button>
        <Button type="button" size="lg" variant={passed ? 'default' : 'secondary'} disabled={!passed || saveDisabled || save.isPending} onClick={() => runSave()} data-mirror-save>
          {save.isPending ? 'Saving…' : submitLabel}
        </Button>
      </div>

      <ConfirmDialog
        open={confirmReset}
        onOpenChange={setConfirmReset}
        destructive
        title="Replace the imported data?"
        description="Aperture already holds data imported from another TeslaMate. Switching deletes that copy (drives, charges and the rest of the imported history) and imports this one instead. Your Aperture settings, geofences and price schedules stay."
        confirmLabel="Delete and switch"
        onConfirm={() => runSave(true)}
      />
    </form>
  )
}
