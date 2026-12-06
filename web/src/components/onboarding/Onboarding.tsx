// First run (GET /setup → "unconfigured"): a full page instead of empty screens. "Where is your TeslaMate?"
// → MyTeslaMate (TeslaMate API form, optional API Access, the first import) or "I host TeslaMate myself".
// docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)", UI.
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { NavArrowLeft, NavArrowRight } from 'iconoir-react'
import { useMirrorStatus, useSetup } from '@/api/queries'
import type { SetupStatus } from '@/api/types'
import { Button } from '@/components/ui/button'
import { MIRROR_DOCS_URL, MYTESLAMATE_PRICING_URL, MYTESLAMATE_URL, SECRETS_DOCS_URL, SELF_HOSTED_DOCS_URL, ofLine, percent } from '@/lib/mirror'
import { nextStep, setupBlocker, stepLabel, type OnboardingEvent, type OnboardingStep } from '@/lib/onboarding'
import { cn } from '@/lib/utils'
import { ApiAccessConnect } from './ApiAccess'
import { MirrorForm } from './MirrorForm'

function Ext({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
      {children}
    </a>
  )
}

/** The page frame: centered column, large title, generous white space. */
function Frame({ step, title, lead, back, children }: { step: OnboardingStep; title: ReactNode; lead?: ReactNode; back?: () => void; children: ReactNode }) {
  const label = stepLabel(step)
  const heading = useRef<HTMLHeadingElement>(null)
  // Move focus to the new step's title so keyboard and screen-reader users land at the top.
  useEffect(() => heading.current?.focus(), [step])
  return (
    <div className="min-h-full bg-bg text-fg" data-onboarding={step}>
      <main className="mx-auto flex w-full max-w-[560px] flex-col px-6 pb-20 pt-14 md:pt-24">
        <div className="mb-8 flex h-6 items-center justify-between text-[15px]">
          {back ? (
            <button type="button" onClick={back} className="-ml-1.5 inline-flex items-center gap-0.5 rounded-full px-1.5 py-1 text-link hover:bg-elev focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-accent/25">
              <NavArrowLeft className="size-5" aria-hidden /> Back
            </button>
          ) : (
            <span />
          )}
          {label ? <span className="text-[13px] font-medium text-subtle">{label}</span> : null}
        </div>
        <h1 ref={heading} tabIndex={-1} className="text-[40px] font-semibold leading-[1.08] tracking-[-0.025em] outline-none md:text-[48px]">
          {title}
        </h1>
        {lead ? <p className="mt-4 text-[19px] leading-[1.45] text-muted">{lead}</p> : null}
        <div className="mt-10">{children}</div>
      </main>
    </div>
  )
}

function Notice({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div role="note" data-setup-notice className="mb-8 rounded-[14px] bg-elev px-5 py-4 text-[15px]">
      <div className="font-semibold">{title}</div>
      <div className="mt-1 text-muted">{children}</div>
    </div>
  )
}

function Choice({ title, caption, onClick, ...rest }: { title: string; caption: string; onClick: () => void } & Record<`data-${string}`, unknown>) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="group flex w-full items-center gap-4 rounded-[18px] bg-elev px-6 py-5 text-left transition-colors hover:bg-elev-hover focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-accent/25"
      {...rest}
    >
      <span className="min-w-0 flex-1">
        <span className="block text-[21px] font-semibold tracking-[-0.01em]">{title}</span>
        <span className="mt-1 block text-[15px] text-muted">{caption}</span>
      </span>
      <NavArrowRight className="size-5 shrink-0 text-subtle transition-transform group-hover:translate-x-0.5" aria-hidden />
    </button>
  )
}

export function ChooseStep({ dispatch }: { dispatch: (e: OnboardingEvent) => void }) {
  return (
    <Frame step="choose" title="Where is your TeslaMate?" lead="Aperture shows your drives, charging and costs. First, tell it where your TeslaMate data lives.">
      <div className="space-y-3" role="group" aria-label="Where is your TeslaMate?">
        <Choice data-choose="myteslamate" title="MyTeslaMate" caption="Hosted TeslaMate. Connect with the TeslaMate API included in your subscription." onClick={() => dispatch({ type: 'choose', path: 'myteslamate' })} />
        <Choice data-choose="self" title="I host TeslaMate myself" caption="TeslaMate runs on your own server or NAS." onClick={() => dispatch({ type: 'choose', path: 'self' })} />
      </div>
    </Frame>
  )
}

export function SelfHostedStep({ dispatch }: { dispatch: (e: OnboardingEvent) => void }) {
  return (
    <Frame step="self" back={() => dispatch({ type: 'back' })} title="Connect it on the server" lead="With your own TeslaMate, Aperture reads its database directly. That is set up where Aperture runs, not here.">
      <ol className="space-y-4 text-[17px] leading-[1.5]">
        <li className="flex gap-3">
          <span className="font-semibold text-subtle">1</span>
          <span>
            Give Aperture TeslaMate’s database with the <code className="rounded bg-sunken px-1.5 py-0.5 font-mono text-[14px]">DATABASE_*</code> settings (and{' '}
            <code className="rounded bg-sunken px-1.5 py-0.5 font-mono text-[14px]">MQTT_*</code> for live updates).
          </span>
        </li>
        <li className="flex gap-3">
          <span className="font-semibold text-subtle">2</span>
          <span>Restart Aperture. This page then gives way to your dashboard.</span>
        </li>
      </ol>
      <p className="mt-8 text-[15px]">
        <Ext href={SELF_HOSTED_DOCS_URL}>Installation guide</Ext>
      </p>
    </Frame>
  )
}

export function MyTeslaMateStep({ setup, dispatch }: { setup: SetupStatus | undefined; dispatch: (e: OnboardingEvent) => void }) {
  const block = setupBlocker(setup)
  const cannotSave = !!block && block.docs === 'mirror'
  return (
    <Frame
      step="myteslamate"
      back={() => dispatch({ type: 'back' })}
      title="Connect MyTeslaMate"
      lead="Aperture copies your history from the TeslaMate API that comes with your MyTeslaMate subscription, and keeps it up to date."
    >
      {block ? (
        <Notice title={block.title}>
          {block.body} <Ext href={block.docs === 'secrets' ? SECRETS_DOCS_URL : MIRROR_DOCS_URL}>Learn more</Ext>
        </Notice>
      ) : null}
      <section aria-labelledby="mtm-how" className="mb-10">
        <h2 id="mtm-how" className="text-[13px] font-medium uppercase tracking-[0.02em] text-subtle">
          In MyTeslaMate
        </h2>
        <ol className="mt-3 space-y-2.5 text-[15px] leading-[1.5]">
          <li className="flex gap-3">
            <span className="font-semibold text-subtle">1</span>
            <span>Open the page that lists your add-ons and services.</span>
          </li>
          <li className="flex gap-3">
            <span className="font-semibold text-subtle">2</span>
            <span>
              Turn on <span className="font-medium">TeslaMate API</span> and choose <span className="font-medium">Basic Auth</span>.
            </span>
          </li>
          <li className="flex gap-3">
            <span className="font-semibold text-subtle">3</span>
            <span>Copy the endpoint URL, the login and the password into the fields below.</span>
          </li>
        </ol>
        <p className="mt-3 text-[13px] text-subtle">
          Labels in MyTeslaMate may differ slightly. <Ext href={MYTESLAMATE_URL}>myteslamate.com</Ext>
        </p>
      </section>
      <MirrorForm saveDisabled={!!block} testDisabled={cannotSave} onSaved={() => dispatch({ type: 'saved' })} />
    </Frame>
  )
}

export function AccessStep({ dispatch }: { dispatch: (e: OnboardingEvent) => void }) {
  const done = () => dispatch({ type: 'access-done' })
  return (
    <Frame step="access" title="Add API Access for Supercharger bills" lead="Optional. MyTeslaMate’s pay-as-you-go API Access lets Aperture read what Tesla billed for each Supercharger session and put the real cost on your charges.">
      <p className="mb-8 text-[13px] text-subtle">
        Billed per call by MyTeslaMate (see their <Ext href={MYTESLAMATE_PRICING_URL}>pricing</Ext>). Aperture caps its calls per day. You can add it later in Settings → MyTeslaMate.
      </p>
      <ApiAccessConnect onDone={done} skip={done} />
    </Frame>
  )
}

export function ImportingStep({ onDone }: { onDone: () => void }) {
  const s = useMirrorStatus(true).data
  const c = s?.counts
  const complete = !!s?.backfill_complete
  const drives = c ? percent(c.drives_with_path, c.drives) : 0
  return (
    <Frame
      step="importing"
      title={complete ? 'Your history is here' : 'Importing your history…'}
      lead={complete ? 'Every drive and charge has been imported. New ones arrive every few minutes.' : 'Recent drives show up first. Routes and charge curves follow a few at a time; you can start using Aperture now.'}
    >
      <div className="space-y-5" data-importing>
        <Bar label="Drives with route" done={c?.drives_with_path ?? 0} total={c?.drives ?? 0} known={!!c && c.drives > 0} />
        <Bar label="Charges with charge curve" done={c?.charges_with_curve ?? 0} total={c?.charges ?? 0} known={!!c && c.charges > 0} />
        {s?.last_error ? <p className="text-[13px] text-danger">{s.last_error}</p> : null}
      </div>
      <div className="mt-10">
        <Button size="lg" onClick={onDone} data-onboarding-finish>
          {complete ? 'Open Aperture' : drives > 0 ? 'Continue in the background' : 'Open Aperture'}
        </Button>
      </div>
    </Frame>
  )
}

function Bar({ label, done, total, known }: { label: string; done: number; total: number; known: boolean }) {
  const p = known ? percent(done, total) : 0
  return (
    <div>
      <div className="mb-2 flex items-baseline justify-between text-[15px]">
        <span className="font-medium">{label}</span>
        <span className="tabular text-[13px] text-muted">{known ? ofLine(done, total) : 'Waiting for the first sync…'}</span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-sunken" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={p}>
        <div className={cn('h-full rounded-full bg-fg transition-[width] duration-500')} style={{ width: `${p}%` }} />
      </div>
    </div>
  )
}

/** The whole flow. `onDone` hands over to the app. */
export function Onboarding({ onDone, initialStep = 'choose' }: { onDone: () => void; initialStep?: OnboardingStep }) {
  const [step, setStep] = useState<OnboardingStep>(initialStep)
  const setup = useSetup().data
  const dispatch = (e: OnboardingEvent) => setStep((s) => nextStep(s, e))
  switch (step) {
    case 'choose':
      return <ChooseStep dispatch={dispatch} />
    case 'self':
      return <SelfHostedStep dispatch={dispatch} />
    case 'myteslamate':
      return <MyTeslaMateStep setup={setup} dispatch={dispatch} />
    case 'access':
      return <AccessStep dispatch={dispatch} />
    case 'importing':
      return <ImportingStep onDone={onDone} />
  }
}
