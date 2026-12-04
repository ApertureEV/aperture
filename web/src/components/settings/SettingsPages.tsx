// Settings v2 (iOS-style): the root list with search, and every drill-down page.
import { Link, useNavigate } from '@tanstack/react-router'
import { useEffect, useMemo, useRef, useState, lazy, Suspense, type ReactNode } from 'react'
import { Hexagon, LogOut, NavArrowLeft, Search, ShieldCheck, Xmark } from 'iconoir-react'
import { api } from '@/api/client'
import { FEATURE_LABEL, featureList } from '@/components/layout/SchemaBanner'
import { useHealth, useMe, useMirrorProvider, useMirrorStatus, useSecurity, useSettings, useUpdateSettings } from '@/api/queries'
import type { AppSettings } from '@/api/types'
import { useApp } from '@/hooks/app'
import { gsap, useReducedMotion } from '@/hooks/useMotion'
import { Reveal } from '@/components/fx/reveal'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { Select } from '@/components/ui/select'
import { Slider } from '@/components/ui/slider'
import { ErrorState } from '@/components/ui/states'
import { ViewOnlyFieldset, ViewOnlyNote, useViewOnly } from '@/components/common/ViewOnly'
import { money } from '@/lib/format'
import { canSignOut, signOut, ssoProviderName } from '@/lib/session'
import { hasAdvanced, hiddenSections, rootGroups, searchSettings, section, sectionPath, trail, type SectionDef, type SectionId } from '@/lib/settingsNav'
import { blocked as blockedState, BLOCKED_PILL } from '@/lib/ultraSecure'
import { cn } from '@/lib/utils'
import { ConnectivitySection } from './ConnectivitySection'
import { DcfcSection } from './DcfcSection'
import { FuelSection, TripsSection } from './InsightsSection'
import { IonSection } from './IonSection'
import { NotificationsSection } from './NotificationsSection'
import { ParkingSection } from './ParkingSection'
import { PrivacySection } from './PrivacySection'
import { VehicleSection } from './VehicleSection'
import { TeslaFleetSection } from './TeslaFleetSection'
import { DataSourceSection } from './DataSourceSection'
import { MyTeslaMateSection } from './MyTeslaMateSection'
import { sourceName } from '@/lib/mirror'
import { AdvancedRow, BlockedPill, NavRow, SaveState, SettingsGroup, SettingsRow } from './ios'

const CURRENCIES = ['USD', 'EUR', 'GBP', 'CHF', 'NOK', 'SEK', 'DKK', 'PLN', 'CAD', 'AUD', 'NZD', 'JPY', 'CNY', 'KRW', 'INR', 'BRL', 'MXN', 'ZAR']
export const REPO_URL = 'https://github.com/ApertureEV/aperture'
export const DOCS_URL = 'https://github.com/ApertureEV/docs'
export const DEMO_URL = 'https://apertureev.github.io/aperture/'

// Pages demo only (compiled out of the normal build).
const DemoNote = import.meta.env.VITE_DEMO === '1' ? lazy(() => import('@/demo/DemoChrome').then((m) => ({ default: m.DemoSettingsNote }))) : null

/** Large title + breadcrumb (iOS back button on phones). */
function PageTitle({ id, advanced }: { id?: SectionId; advanced?: boolean }) {
  const crumbs = id ? trail(id) : []
  const current = id ? section(id) : undefined
  const parent = advanced ? current : crumbs.length > 1 ? crumbs[crumbs.length - 2] : undefined
  const backTo = advanced && id ? sectionPath(id) : parent ? sectionPath(parent.id) : '/settings'
  const backLabel = advanced ? current?.title : parent?.title ?? 'Settings'
  return (
    <div data-reveal className="space-y-2">
      {id ? (
        <nav aria-label="Breadcrumb" className="flex items-center gap-1 text-[15px]" data-breadcrumb>
          <Link to={backTo as '/'} className="-ml-1.5 inline-flex items-center gap-0.5 rounded-full px-1.5 py-1 text-link hover:bg-elev sm:hidden" aria-label={`Back to ${backLabel}`}>
            <NavArrowLeft className="size-5" /> {backLabel}
          </Link>
          <ol className="hidden items-center gap-1 text-muted sm:flex">
            <li>
              <Link to="/settings" className="text-link hover:underline">
                Settings
              </Link>
            </li>
            {crumbs.map((c, i) => (
              <li key={c.id} className="flex items-center gap-1">
                <span aria-hidden>›</span>
                {i < crumbs.length - 1 || advanced ? (
                  <Link to={sectionPath(c.id) as '/'} className="text-link hover:underline">
                    {c.title}
                  </Link>
                ) : (
                  <span aria-current="page">{c.title}</span>
                )}
              </li>
            ))}
            {advanced ? (
              <li className="flex items-center gap-1">
                <span aria-hidden>›</span>
                <span aria-current="page">Advanced</span>
              </li>
            ) : null}
          </ol>
        </nav>
      ) : null}
      <h1 className="text-[34px] font-semibold leading-[1.1] tracking-[-0.02em] md:text-[40px]">{advanced ? 'Advanced' : current?.title ?? 'Settings'}</h1>
    </div>
  )
}

/** Flash the row search jumped to (GSAP; respects reduced motion). */
function useHighlight(hl: string | undefined) {
  const reduced = useReducedMotion()
  useEffect(() => {
    if (!hl) return
    let tries = 0
    let timer: number | undefined
    const find = () => {
      const el = document.querySelector<HTMLElement>(`[data-setting="${CSS.escape(hl)}"]`)
      if (!el) {
        if (tries++ < 20) timer = window.setTimeout(find, 100)
        return
      }
      el.scrollIntoView({ block: 'center', behavior: reduced ? 'auto' : 'smooth' })
      el.setAttribute('data-highlighted', '')
      if (!reduced) gsap.fromTo(el, { backgroundColor: 'color-mix(in oklab, var(--accent) 16%, transparent)' }, { backgroundColor: 'transparent', duration: 2.2, delay: 0.3, ease: 'power2.out', clearProps: 'backgroundColor' })
    }
    find()
    return () => window.clearTimeout(timer)
  }, [hl, reduced])
}

// ------------------------------------------------------------------ root

export function SettingsRoot() {
  const [q, setQ] = useState('')
  const provider = useMirrorProvider()
  const results = useMemo(() => searchSettings(q, 12, hiddenSections(provider)), [q, provider])
  return (
    <Reveal className="mx-auto max-w-2xl space-y-7" data-settings-root>
      <PageTitle />
      {DemoNote ? (
        <Suspense fallback={null}>
          <DemoNote />
        </Suspense>
      ) : null}
      <SearchField value={q} onChange={setQ} />
      {q.trim() ? <SearchResults query={q} results={results} /> : <RootList />}
    </Reveal>
  )
}

function SearchField({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const ref = useRef<HTMLInputElement>(null)
  return (
    <div data-reveal className="relative">
      <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-subtle" aria-hidden />
      <input
        ref={ref}
        type="search"
        role="searchbox"
        aria-label="Search settings"
        placeholder="Search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === 'Escape' && onChange('')}
        className="h-10 w-full rounded-[12px] bg-elev pl-9 pr-9 text-[16px] text-fg placeholder:text-subtle focus:outline-none focus:ring-4 focus:ring-accent/15 [&::-webkit-search-cancel-button]:hidden"
      />
      {value ? (
        <button type="button" aria-label="Clear search" onClick={() => (onChange(''), ref.current?.focus())} className="absolute right-2.5 top-1/2 grid size-5 -translate-y-1/2 place-items-center rounded-full bg-subtle text-bg">
          <Xmark className="size-3" />
        </button>
      ) : null}
    </div>
  )
}

export function SearchResults({ query, results }: { query: string; results: ReturnType<typeof searchSettings> }) {
  if (!results.length)
    return (
      <div data-reveal className="py-10 text-center text-[15px] text-muted" data-search-empty>
        No results for “{query.trim()}”
      </div>
    )
  return (
    <SettingsGroup data-search-results>
      {results.map((r) => (
        <NavRow
          key={`${r.section.id}.${r.row?.id ?? ''}`}
          to={r.path}
          search={r.hl ? { hl: r.hl } : undefined}
          icon={r.section.icon}
          tone={r.section.id === 'privacy' ? 'fg' : r.section.id === 'about' ? 'muted' : 'accent'}
          label={r.row?.label ?? r.section.title}
          detail={[...trail(r.section.id).map((s) => s.title), ...(r.row?.advanced ? ['Advanced'] : [])].join(' › ')}
        />
      ))}
    </SettingsGroup>
  )
}

function RootList() {
  const me = useMe()
  const sec = useSecurity()
  const groups = rootGroups(useMirrorProvider())
  const b = blockedState(sec.data)
  const detail = (s: SectionDef): ReactNode => {
    if (s.id === 'privacy' && b.ultra) return 'Ultra Secure Mode is on'
    return s.summary
  }
  return (
    <div className="space-y-7">
      {groups.map((ids, i) =>
        ids[0] === 'account' ? (
          <SettingsGroup key="account">
            <Link to="/settings/$section" params={{ section: 'account' }} className="flex items-center gap-4 px-4 py-3.5 transition-colors hover:bg-elev-hover" data-setting="account.user">
              <span className="grid size-14 shrink-0 place-items-center rounded-full bg-sunken text-[22px] font-semibold">{(me.data?.user ?? '?').trim().charAt(0).toUpperCase() || '?'}</span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[19px] font-semibold">{me.data?.user ?? 'Not signed in'}</span>
                <span className="block truncate text-[13px] text-subtle">{me.data ? `Account · ${ssoProviderName(me.data.auth_mode)}` : 'Account'}</span>
              </span>
              <NavArrowLeft className="size-4 rotate-180 text-subtle" aria-hidden />
            </Link>
          </SettingsGroup>
        ) : (
          <SettingsGroup key={i}>
            {ids.map((id) => {
              const s = section(id)!
              return (
                <NavRow
                  key={id}
                  to={sectionPath(id)}
                  icon={s.icon}
                  tone={id === 'privacy' ? 'fg' : id === 'about' ? 'muted' : 'accent'}
                  label={s.title}
                  detail={detail(s)}
                  badge={id === 'privacy' && b.ultra ? <BlockedPill label="On" /> : null}
                />
              )
            })}
          </SettingsGroup>
        ),
      )}
    </div>
  )
}

// ------------------------------------------------------------------ detail pages

/** Pages that handle View-only mode themselves (sign-out stays available; Privacy has the switch). */
const VIEW_ONLY_FREE: ReadonlySet<SectionId> = new Set<SectionId>(['account', 'privacy', 'about'])

export function SettingsDetail({ id, advanced = false, hl }: { id: string; advanced?: boolean; hl?: string }) {
  const s = section(id)
  const viewOnly = useViewOnly()
  useHighlight(hl)
  if (!s || (advanced && !hasAdvanced(s.id)))
    return (
      <Reveal className="mx-auto max-w-2xl space-y-7">
        <PageTitle />
        <SettingsGroup>
          <SettingsRow label="This setting does not exist" hint="It may have moved. Search for it instead.">
            <Link to="/settings" className="text-sm text-link">
              All settings
            </Link>
          </SettingsRow>
        </SettingsGroup>
      </Reveal>
    )
  return (
    <Reveal className="mx-auto max-w-2xl space-y-7" data-settings-page={s.id} data-advanced={advanced ? '' : undefined} deps={[id, advanced]}>
      <PageTitle id={s.id} advanced={advanced} />
      {viewOnly && !VIEW_ONLY_FREE.has(s.id) ? <ViewOnlyNote className="px-4" /> : null}
      {/* View-only mode: every control on the page is disabled (Privacy keeps its own View-only switch actionable). */}
      {VIEW_ONLY_FREE.has(s.id) ? (
        <Page id={s.id} advanced={advanced} />
      ) : (
        <ViewOnlyFieldset className="space-y-7">
          <Page id={s.id} advanced={advanced} />
        </ViewOnlyFieldset>
      )}
      {!advanced && hasAdvanced(s.id) ? <AdvancedRow section={s.id} detail={advancedDetail(s)} /> : null}
    </Reveal>
  )
}

function advancedDetail(s: SectionDef): string {
  return s.rows
    .filter((r) => r.advanced)
    .map((r) => r.label)
    .slice(0, 3)
    .join(', ')
}

function Page({ id, advanced }: { id: SectionId; advanced: boolean }) {
  const part = advanced ? 'advanced' : 'main'
  switch (id) {
    case 'account':
      return <AccountPage />
    case 'general':
      return advanced ? <GeneralAdvanced /> : <GeneralPage />
    case 'vehicle':
      return <VehicleSection part={part} />
    case 'connectivity':
      return <ConnectivitySection />
    case 'charging':
      return <ChargingPage />
    case 'dcfc':
      return <DcfcSection part={part} />
    case 'fuel':
      return <FuelSection part={part} />
    case 'places':
      return <PlacesPage />
    case 'ion':
      return <IonSection part={part} />
    case 'notifications':
      return <NotificationsSection part={part} />
    case 'privacy':
      return <PrivacySection advanced={advanced} />
    case 'remote':
      return <RemotePage />
    case 'source':
      return <DataSourceSection />
    case 'myteslamate':
      return <MyTeslaMateSection />
    case 'tesla':
      return <TeslaFleetSection part={part} />
    case 'about':
      return <AboutPage />
  }
}

function AccountPage() {
  const me = useMe()
  const navigate = useNavigate()
  const m = me.data
  return (
    <>
      <SettingsGroup
        footer={m?.auth_mode === 'cloudflare_access' ? 'Signing out ends your Cloudflare Access session for all apps of your team.' : 'Your identity comes from the sign-in method Aperture runs behind.'}
      >
        {me.isError ? (
          <div className="p-4">
            <ErrorState error={me.error} onRetry={() => me.refetch()} />
          </div>
        ) : (
          <>
            <SettingsRow sid="account.user" label="Signed in as">
              <span className="text-[15px] text-muted">{m?.user ?? 'Not signed in'}</span>
            </SettingsRow>
            <SettingsRow sid="account.method" label="Sign-in method">
              <span className="text-[15px] text-muted">{m ? ssoProviderName(m.auth_mode) : '—'}</span>
            </SettingsRow>
          </>
        )}
      </SettingsGroup>
      {canSignOut(m) && m ? (
        <SettingsGroup>
          <button
            type="button"
            data-setting="account.signout"
            className="flex min-h-[48px] w-full items-center justify-center gap-2 px-4 text-[15px] font-medium text-danger hover:bg-elev-hover"
            onClick={async () => {
              const r = await signOut(m, { logout: api.logout, assign: (u) => window.location.assign(u) })
              if (r === 'login') void navigate({ to: '/login' })
            }}
          >
            <LogOut className="size-4" /> Sign out
          </button>
        </SettingsGroup>
      ) : (
        <SettingsGroup footer="Sign out at your access proxy; Aperture has no session of its own in this mode.">
          <SettingsRow sid="account.signout" label="Sign out" hint="Not available with this sign-in method" />
        </SettingsGroup>
      )}
    </>
  )
}

function GeneralPage() {
  const s = useSettings()
  const update = useUpdateSettings()
  const { theme, setTheme } = useApp()
  const put = (p: Partial<AppSettings>) => update.mutate(p)
  const tm = s.data?.teslamate
  return (
    <>
      <SettingsGroup action={<SaveState pending={update.isPending} success={update.isSuccess} />}>
        <SettingsRow sid="general.theme" label="Appearance">
          <AnimatedTabs
            size="sm"
            ariaLabel="Theme"
            value={theme}
            onChange={setTheme}
            options={[
              { value: 'light', label: 'Light' },
              { value: 'dark', label: 'Dark' },
              { value: 'system', label: 'Automatic' },
            ]}
          />
        </SettingsRow>
        <SettingsRow sid="general.currency" label="Currency" hint={s.data ? `Example: ${money(1234.5, s.data.app.currency)}` : undefined}>
          {s.data ? (
            <Select
              ariaLabel="Currency"
              className="w-32"
              value={s.data.app.currency}
              onValueChange={(v) => put({ currency: v })}
              options={[...new Set([s.data.app.currency, ...CURRENCIES])].map((c) => ({ value: c, label: c }))}
            />
          ) : null}
        </SettingsRow>
        {update.isError ? <div className="px-4 py-2 text-xs text-danger">{(update.error as Error).message}</div> : null}
      </SettingsGroup>
      <SettingsGroup title="Units" footer="Read from TeslaMate; change them in TeslaMate’s settings.">
        <SettingsRow sid="general.units" label="Distance">
          <span className="text-[15px] text-muted">{tm ? (tm.unit_of_length === 'mi' ? 'Miles' : 'Kilometres') : '—'}</span>
        </SettingsRow>
        <SettingsRow label="Temperature">
          <span className="text-[15px] text-muted">{tm ? (tm.unit_of_temperature === 'F' ? '°F' : '°C') : '—'}</span>
        </SettingsRow>
      </SettingsGroup>
      {s.isError ? <ErrorState error={s.error} onRetry={() => s.refetch()} /> : null}
    </>
  )
}

function GeneralAdvanced() {
  const s = useSettings()
  const viewOnly = useViewOnly()
  const update = useUpdateSettings()
  const [resLocal, setRes] = useState<number | null>(null)
  const res = resLocal ?? s.data?.app.heatmap_default_resolution ?? null
  const tm = s.data?.teslamate
  return (
    <>
      <SettingsGroup title="TeslaMate" footer="Read from TeslaMate.">
        <SettingsRow sid="general.range" label="Preferred range">
          <span className="text-[15px] text-muted">{tm ? (tm.preferred_range === 'ideal' ? 'Ideal' : 'Rated') : '—'}</span>
        </SettingsRow>
        <SettingsRow sid="general.language" label="Language">
          <span className="text-[15px] text-muted">{tm?.language ?? '—'}</span>
        </SettingsRow>
      </SettingsGroup>
      <SettingsGroup title="Maps" action={<SaveState pending={update.isPending} />}>
        <SettingsRow sid="general.heatmap" label="Heat-map detail" hint="Default H3 resolution (6 = coarse, 11 = street level)">
          <div className="flex w-56 items-center gap-3">
            <Hexagon className="size-4 text-muted" />
            <Slider
              min={6}
              max={11}
              step={1}
              value={[res ?? 9]}
              onValueChange={([v]) => setRes(v)}
              onValueCommit={([v]) => update.mutate({ heatmap_default_resolution: v })}
              disabled={viewOnly}
              aria-label="Default heat-map resolution"
            />
            <span className="w-5 font-mono text-sm tabular">{res ?? '—'}</span>
          </div>
        </SettingsRow>
      </SettingsGroup>
      <TripsSection />
    </>
  )
}

function ChargingPage() {
  const sec = useSecurity()
  const b = blockedState(sec.data)
  const pill = b.internet ? <BlockedPill label={b.ultra ? BLOCKED_PILL : 'Internet off'} /> : null
  return (
    <>
      <SettingsGroup footer="Time-of-use schedules live on each geofence: open Geofences and pick Home, Work or any charging spot.">
        <NavRow sid="charging.tou" to="/geofences" icon="map-pin" label="Time-of-use pricing" detail="Peak / off-peak rates per geofence" />
      </SettingsGroup>
      <SettingsGroup title="Prices" footer="Both run on this server. DCFC Tracker and the EIA/ECB sources are opt-in and need the internet.">
        <NavRow sid="charging.dcfc" to={sectionPath('dcfc')} icon="gauge" label="DCFC Tracker" detail="Prices for DC fast-charging sessions" badge={pill} />
        <NavRow sid="charging.fuel" to={sectionPath('fuel')} icon="fuel" label="Fuel comparison" detail="Savings vs. a comparable gas car" />
        <NavRow sid="charging.co2" to={sectionPath('fuel')} search={{ hl: 'fuel.co2' }} icon="globe" label="CO₂" detail="Grid carbon intensity" />
      </SettingsGroup>
    </>
  )
}

function PlacesPage() {
  return (
    <>
      <SettingsGroup footer="Geofences name places such as Home and Work. They are TeslaMate’s own geofences, so TeslaMate sees the same list.">
        <NavRow sid="places.geofences" to="/geofences" icon="map-pin" label="Geofences" detail="Add, edit and price places" />
      </SettingsGroup>
      <ParkingSection />
    </>
  )
}

const ACCESS: Record<string, string> = {
  tailscale: 'Reached over your tailnet with tailscale serve. Your Tailscale identity signs you in.',
  password: 'Protected by Aperture’s own password and a signed cookie.',
  none: 'No sign-in. Aperture only listens on this machine (development).',
  cloudflare_access: 'Behind Cloudflare Access. Every request carries a signed token that Aperture verifies.',
  pangolin: 'Behind Pangolin SSO. Aperture trusts the identity header only from your proxy.',
  proxy_header: 'Behind an SSO proxy. Aperture trusts the identity header only from your proxy.',
}

function RemotePage() {
  const me = useMe()
  const m = me.data
  return (
    <SettingsGroup footer={<>Set with APERTURE_AUTH and related variables on the server; read-only here. Setup guides are in the docs (Access).</>}>
      <SettingsRow sid="remote.mode" label="Access method" hint={m ? ACCESS[m.auth_mode] : undefined}>
        <span className="text-[15px] text-muted">{m ? ssoProviderName(m.auth_mode) : '—'}</span>
      </SettingsRow>
      <SettingsRow sid="remote.logout" label="Sign-out URL" hint="Where Sign out sends you after Aperture">
        <span className="font-mono text-[13px] text-muted">{m?.logout_url ?? 'none'}</span>
      </SettingsRow>
    </SettingsGroup>
  )
}

function AboutPage() {
  const h = useHealth()
  const d = h.data
  const mirror = useMirrorStatus(d?.source === 'teslamateapi').data
  const ok = (v: boolean) => <span className={cn('text-[15px]', v ? 'text-ok' : 'text-danger')}>{v ? 'Connected' : 'Down'}</span>
  return (
    <>
      <SettingsGroup>
        {h.isError ? (
          <div className="p-4">
            <ErrorState error={h.error} onRetry={() => h.refetch()} />
          </div>
        ) : (
          <>
            <SettingsRow sid="about.version" label="Version">
              <span className="font-mono text-[13px] text-muted">{d?.version ?? '—'}</span>
            </SettingsRow>
            <SettingsRow sid="about.health" label="Status">
              <span className={cn('text-[15px]', d?.status === 'ok' ? 'text-ok' : 'text-warn')}>{d ? (d.status === 'ok' ? 'All systems normal' : 'Degraded') : '—'}</span>
            </SettingsRow>
            <SettingsRow label="Database">{d ? ok(d.db) : null}</SettingsRow>
            {d?.source === 'teslamateapi' ? (
              <SettingsRow label="MQTT">
                <span className="text-[15px] text-muted">Not used ({sourceName(mirror)})</span>
              </SettingsRow>
            ) : (
              <SettingsRow label="MQTT">{d ? ok(d.mqtt) : null}</SettingsRow>
            )}
            <SettingsRow sid="about.schema" label="TeslaMate schema">
              <span className="font-mono text-[13px] text-muted">{d?.teslamate_schema_version ?? '—'}</span>
              {d?.teslamate_schema === 'mismatch' ? <span className="ml-2 text-[15px] text-warn">Changed</span> : null}
            </SettingsRow>
          </>
        )}
      </SettingsGroup>
      <SchemaProblems />
      <SettingsGroup footer="Compare the egress fingerprint with the release notes to check your build.">
        <SettingsRow sid="about.fingerprint" label="Egress fingerprint" stack hint={<span className="break-all font-mono text-[12px]">{d?.egress?.fingerprint ?? '—'}</span>} />
      </SettingsGroup>
      <SettingsGroup>
        <NavRow sid="about.docs" href={DOCS_URL} icon="info" tone="muted" label="Documentation" />
        <NavRow sid="about.demo" href={DEMO_URL} icon="globe" tone="muted" label="Live demo" />
        <NavRow sid="about.github" href={REPO_URL} icon="plug" tone="muted" label="GitHub" detail="ApertureEV/aperture" />
      </SettingsGroup>
    </>
  )
}

/** What the TeslaMate schema check found missing (only when it found something). */
function SchemaProblems() {
  const r = useSettings().data?.teslamate_schema
  if (r?.status !== 'mismatch') return null
  return (
    <SettingsGroup
      title="TeslaMate schema"
      footer={`${featureList(r.affected)} may not load. A TeslaMate update probably changed its database; update Aperture, or check the database user's permissions for “privilege” items.`}
    >
      {r.problems.map((p) => (
        <SettingsRow key={`${p.kind}:${p.object}`} label={p.object} hint={p.features.map((f) => FEATURE_LABEL[f]).join(', ')}>
          <span className="text-[13px] text-muted">{p.kind === 'enum_value' ? 'enum value' : p.kind} missing</span>
        </SettingsRow>
      ))}
    </SettingsGroup>
  )
}

/** Small bit used by the top bar too. */
export function UltraSecureShield({ className }: { className?: string }) {
  const sec = useSecurity()
  if (!sec.data || !(sec.data.ultra_secure || sec.data.locked)) return null
  return (
    <Link
      to="/settings/$section"
      params={{ section: 'privacy' }}
      data-ultra-shield
      className={cn('grid size-9 place-items-center rounded-full text-fg transition-colors hover:bg-sunken', className)}
      aria-label={sec.data.locked ? 'Ultra Secure Mode is on (locked)' : 'Ultra Secure Mode is on'}
      title={sec.data.locked ? 'Ultra Secure Mode (locked by APERTURE_ULTRA_SECURE)' : 'Ultra Secure Mode is on'}
    >
      <ShieldCheck className="size-[18px]" strokeWidth={1.75} aria-hidden />
    </Link>
  )
}

