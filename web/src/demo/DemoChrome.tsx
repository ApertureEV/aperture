// GitHub Pages demo only (VITE_DEMO=1): the "Live demo" ribbon and the floating demo controls.
// Loaded lazily from the root route, so it is not part of the normal build.
import * as P from '@radix-ui/react-popover'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowUpRight, Settings, Undo, Xmark } from 'iconoir-react'
import { useState, type ReactNode } from 'react'
import { Switch } from '@/components/ui/switch'
import { useMaybeApp } from '@/hooks/app'
import { BASE } from '@/lib/base'
import { session, useSession } from '@/lib/session'
import { cn } from '@/lib/utils'
import { DS } from '@/mocks/data'
import { applyDemoChange, DEMO_AUTH_MODES, DEMO_PHASES, readDemoState, type DemoChange } from './state'

const REPO_URL = 'https://github.com/ApertureEV/aperture'
const DOCS_URL = 'https://apertureev.github.io/docs/'

function OutLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className="inline-flex items-center gap-0.5 font-medium text-link hover:underline">
      {children}
      <ArrowUpRight className="size-3" aria-hidden />
    </a>
  )
}

/** The Aperture mark (brand/mark.svg: arc, particle, core orb) in the current text colour. */
function DemoMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden>
      <path d="M54.22 26.05 A23 23 0 1 1 37.95 9.78" fill="none" stroke="currentColor" strokeWidth="6.5" strokeLinecap="round" />
      <circle cx="48.26" cy="15.74" r="4.6" fill="currentColor" />
      <circle cx="32" cy="32" r="9.5" fill="currentColor" />
    </svg>
  )
}

/** Slim ribbon above the nav bar; scrolls away with the page. */
export function DemoBanner() {
  return (
    <div data-demo-banner data-noprint className="border-b border-line bg-elev px-4 py-1.5 text-center text-[12px] leading-5">
      <div className="mx-auto flex max-w-[1200px] flex-wrap items-center justify-center gap-x-3 gap-y-0.5">
        <span className="inline-flex items-center gap-1.5 text-fg">
          <DemoMark className="size-3.5" />
          <span>
            <span className="font-medium">Live demo</span>
            <span className="text-muted"> · a fictional driver in Austin, TX · nothing leaves your browser</span>
          </span>
        </span>
        <span className="inline-flex items-center gap-3">
          <OutLink href={REPO_URL}>GitHub</OutLink>
          <OutLink href={DOCS_URL}>Docs</OutLink>
        </span>
      </div>
    </div>
  )
}

function Chips<T extends string>({ value, options, onChange, label }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void; label: string }) {
  return (
    <div role="radiogroup" aria-label={label} className="flex flex-wrap gap-1.5">
      {options.map((o) => {
        const on = o.value === value
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={on}
            onClick={() => onChange(o.value)}
            className={cn(
              'rounded-full px-3 py-1 text-[13px] font-medium transition-colors',
              on ? 'bg-accent text-accent-fg' : 'bg-elev text-fg hover:bg-elev-hover',
            )}
          >
            {o.label}
          </button>
        )
      })}
    </div>
  )
}

function Section({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="space-y-2">
      <div>
        <div className="text-[13px] font-semibold text-fg">{title}</div>
        {hint ? <div className="text-[12px] text-subtle">{hint}</div> : null}
      </div>
      {children}
    </section>
  )
}

/** Floating "Demo controls" button with an Apple-style sheet of mock switches. */
export function DemoControls() {
  const qc = useQueryClient()
  const app = useMaybeApp()
  const { expired } = useSession()
  const [open, setOpen] = useState(false)
  const [st, setSt] = useState(readDemoState)

  const change = (c: DemoChange) => {
    const next = applyDemoChange(c)
    setSt(next)
    if (c.type === 'auth' || c.type === 'expire') session.setAuthMode(next.auth)
    void qc.invalidateQueries()
  }
  const reset = () => window.location.assign(BASE)

  return (
    <P.Root open={open} onOpenChange={setOpen}>
      <P.Trigger asChild>
        <button
          type="button"
          data-demo-controls-button
          aria-label="Demo controls"
          className="fixed bottom-above-island left-4 z-40 inline-flex items-center gap-1.5 rounded-full border border-line bg-bg/90 px-3.5 py-2 text-[13px] font-medium shadow-pop backdrop-blur-xl transition-transform hover:scale-[1.03] md:bottom-6 md:left-6"
        >
          <Settings className="size-4" />
          Demo
        </button>
      </P.Trigger>
      <P.Portal>
        <P.Content
          side="top"
          align="start"
          sideOffset={10}
          collisionPadding={16}
          data-demo-controls
          className="z-50 max-h-[var(--radix-popover-content-available-height)] w-[320px] max-w-[calc(100vw-32px)] space-y-4 overflow-y-auto rounded-[20px] border border-line bg-popover/95 p-4 shadow-pop backdrop-blur-xl"
        >
          <div className="flex items-start justify-between gap-3">
            <div>
              <div className="text-[15px] font-semibold">Demo controls</div>
              <div className="text-[12px] text-subtle">Sample data in this tab only. Reload to start over.</div>
            </div>
            <P.Close className="grid size-7 shrink-0 place-items-center rounded-full bg-elev text-muted hover:text-fg" aria-label="Close">
              <Xmark className="size-3.5" />
            </P.Close>
          </div>

          <Section title="Car" hint="Parked at Home and charging. Only Driving and Navigating move the car.">
            <Chips label="Car phase" value={st.phase} options={DEMO_PHASES} onChange={(phase) => change({ type: 'phase', phase })} />
          </Section>

          <label className="flex items-center justify-between gap-3">
            <span>
              <span className="block text-[13px] font-semibold">Car controls</span>
              <span className="block text-[12px] text-subtle">Off shows the read-only dashboard.</span>
            </span>
            <Switch checked={st.control} onCheckedChange={(on) => change({ type: 'control', on })} aria-label="Car controls" />
          </label>

          <label className="flex items-center justify-between gap-3">
            <span>
              <span className="block text-[13px] font-semibold">Lock Ultra Secure Mode</span>
              <span className="block text-[12px] text-subtle">As if APERTURE_ULTRA_SECURE=on. See Settings → Privacy &amp; Security.</span>
            </span>
            <Switch checked={st.ultraLocked} onCheckedChange={(on) => change({ type: 'ultraLocked', on })} aria-label="Lock Ultra Secure Mode" />
          </label>

          <Section title="Sign-in" hint="How Aperture is protected. Any password works.">
            <Chips label="Auth mode" value={st.auth} options={DEMO_AUTH_MODES} onChange={(auth) => change({ type: 'auth', auth })} />
          </Section>

          {app ? (
            <Section title="Appearance">
              <Chips
                label="Theme"
                value={app.resolvedTheme}
                options={[
                  { value: 'light', label: 'Light' },
                  { value: 'dark', label: 'Dark' },
                ]}
                onChange={(t) => app.setTheme(t)}
              />
            </Section>
          ) : null}

          <Section title="About the data">
            <div data-demo-about className="space-y-1.5 text-[12px] leading-[17px] text-muted">
              <p>
                {DS?.meta.persona ?? 'A fictional driver in Austin, TX: commutes to UT, errands and Supercharger road trips.'} Home is not a real
                address. The whole timeline is moved by whole weeks so it ends yesterday; the live car is simulated in real time.
              </p>
              <ul className="list-disc space-y-0.5 pl-4">
                {(DS?.meta.attribution ?? []).map((a) => (
                  <li key={a}>{a}</li>
                ))}
                <li>Map and routes © OpenStreetMap contributors</li>
              </ul>
            </div>
          </Section>

          <div className="flex flex-wrap gap-2 border-t border-line pt-3">
            <button
              type="button"
              disabled={expired || st.expired}
              onClick={() => change({ type: 'expire' })}
              className="rounded-full bg-elev px-3 py-1.5 text-[13px] font-medium hover:bg-elev-hover disabled:opacity-50"
            >
              Simulate session expiry
            </button>
            <button type="button" onClick={reset} className="inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-[13px] font-medium text-link hover:bg-elev">
              <Undo className="size-3.5" />
              Reset demo
            </button>
          </div>
        </P.Content>
      </P.Portal>
    </P.Root>
  )
}

/** Shown on Settings: keys typed in the demo stay in memory. */
export function DemoSettingsNote() {
  return (
    <div data-demo-note className="rounded-[14px] bg-elev px-4 py-3 text-[13px] text-muted">
      <span className="font-medium text-fg">Demo settings.</span> Everything here is sample data. API keys and passwords you type are kept in this
      tab’s memory only, are never sent anywhere, and are gone when you reload.
    </div>
  )
}
