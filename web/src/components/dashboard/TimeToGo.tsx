import { useMemo, useState, type ReactNode } from 'react'
import { CheckCircle, Clock, EvPlugCharging, Flash, Navigator, WarningTriangle } from 'iconoir-react'
import type { Car, DeparturePlan, LiveState } from '@/api/types'
import { useCarControl, useDeparture, useUpdateDeparture } from '@/api/queries'
import { Card } from '@/components/ui/card'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { Button } from '@/components/ui/button'
import { Slider } from '@/components/ui/slider'
import { Switch } from '@/components/ui/switch'
import { Skeleton } from '@/components/ui/skeleton'
import { useNow } from '@/hooks/useNow'
import { clockTime, countdownHuman, duration, fmt } from '@/lib/format'
import { browserTimezone, readiness, WEEKDAYS } from '@/lib/departure'
import { preferredRangeKm, type Units } from '@/lib/units'
import { cn } from '@/lib/utils'
import { CountdownRing } from './CountdownRing'
import { useCommandFlow } from '@/components/control/CommandSheet'
import { EditOnly, ViewOnlyFieldset, useViewOnly } from '@/components/common/ViewOnly'
import { departureCommandParams, departureNeedsSync } from '@/lib/carControl'
import { SmartChargeBanner, SmartChargingSection } from './SmartCharging'

type Tab = 'now' | 'plan'

export function TimeToGoCard({ state, car, units }: { state: LiveState | undefined; car: Car | undefined; units: Units }) {
  const [tab, setTab] = useState<Tab>('now')
  return (
    <Card className="flex h-full w-full min-w-0 flex-col overflow-hidden p-4 sm:p-6" data-testid="time-to-go">
      {/* Title row: the segmented control sits on the title block's centre line */}
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="mb-1 text-xs font-semibold uppercase tracking-[0.02em] text-muted">Time to go</div>
          <div className="truncate text-[21px] font-semibold leading-tight tracking-[-0.015em]">{tab === 'now' ? 'Right now' : 'Departure'}</div>
        </div>
        <AnimatedTabs
          size="sm"
          value={tab}
          onChange={setTab}
          ariaLabel="Time to go view"
          className="shrink-0"
          options={[
            { value: 'now', label: 'Now' },
            { value: 'plan', label: 'Departure' },
          ]}
        />
      </div>
      <div className="mt-4 empty:hidden">
        <SmartChargeBanner carId={car?.id} />
      </div>
      {tab === 'now' ? (
        // Fills the remaining height so the ring and text sit on the card's vertical centre.
        <div className="flex min-h-[124px] flex-1 items-center pt-5">
          <LiveTimeToGo state={state} units={units} />
        </div>
      ) : (
        <div className="pt-5">
          <DeparturePlanner state={state} car={car} units={units} />
        </div>
      )}
    </Card>
  )
}

/** Ring + text grid shared by every "Time to go" state and the Departure tab, so nothing jumps between them. */
const RING_ROW = 'grid w-full grid-cols-[88px_minmax(0,1fr)] items-center gap-5'

function RingRow({ ring, status, headline, meta }: { ring: ReactNode; status: ReactNode; headline: ReactNode; meta?: ReactNode }) {
  return (
    <div className={RING_ROW} data-ring-row>
      {ring}
      <div className="min-w-0">
        <div className="flex min-w-0 items-center gap-2 text-sm font-medium leading-5 [&_svg]:size-4 [&_svg]:shrink-0">{status}</div>
        <div className="mt-1 truncate text-[32px] font-semibold leading-[38px] tracking-[-0.025em] tabular">{headline}</div>
        {meta ? <div className="mt-1 text-xs leading-[18px] text-muted">{meta}</div> : null}
      </div>
    </div>
  )
}

function LiveTimeToGo({ state: s, units }: { state: LiveState | undefined; units: Units }) {
  const now = useNow(1000)
  if (!s) return <Skeleton className="h-[88px] w-full" />
  const charging = s.state === 'charging' || (s.charger_power ?? 0) > 0
  const navigating = s.active_route_destination != null && s.active_route_minutes_to_arrival != null
  const scheduled = s.scheduled_charging_start_time ? new Date(s.scheduled_charging_start_time) : null

  if (navigating) {
    const mins = s.active_route_minutes_to_arrival ?? 0
    const eta = new Date(now + mins * 60_000)
    const km = s.active_route_km_to_arrival ?? (s.active_route_miles_to_arrival != null ? s.active_route_miles_to_arrival * 1.609344 : null)
    return (
      <RingRow
        ring={
          <CountdownRing fraction={Math.min(1, mins / 120)} color="var(--accent)">
            <div className="text-sm font-semibold tabular">{clockTime(eta)}</div>
            <div className="text-[10px] uppercase tracking-wide text-subtle">ETA</div>
          </CountdownRing>
        }
        status={
          <>
            <Navigator className="text-accent" />
            <span className="truncate">{s.active_route_destination}</span>
          </>
        }
        headline={duration(mins)}
        meta={
          <span className="flex flex-wrap gap-x-3 gap-y-0.5">
            <span>{fmt.dist(km, units, 1)} left</span>
            {s.active_route_traffic_minutes_delay ? (
              <span className="inline-flex items-center gap-1 text-warn">
                <WarningTriangle className="size-3.5" /> +{duration(s.active_route_traffic_minutes_delay)} traffic
              </span>
            ) : (
              <span>No traffic delay</span>
            )}
            <span>Arrive at {fmt.pct(s.active_route_energy_at_arrival)}</span>
          </span>
        }
      />
    )
  }

  if (charging && s.time_to_full_charge != null && s.time_to_full_charge > 0) {
    const secs = s.time_to_full_charge * 3600
    const done = new Date(now + secs * 1000)
    const progress = s.charge_limit_soc ? (s.battery_level ?? 0) / s.charge_limit_soc : 0
    return (
      <RingRow
        ring={
          <CountdownRing fraction={progress} color="var(--ok)">
            <div className="text-sm font-semibold tabular">{clockTime(done)}</div>
            <div className="text-[10px] uppercase tracking-wide text-subtle">at {s.charge_limit_soc ?? '—'}%</div>
          </CountdownRing>
        }
        status={
          <span className="inline-flex items-center gap-2 text-ok">
            <Flash /> Charging to limit
          </span>
        }
        headline={countdownHuman(secs)}
        meta={
          <>
            Ready at {clockTime(done)} · {fmt.kw(s.charger_power)} · +{fmt.kwh(s.charge_energy_added)}
          </>
        }
      />
    )
  }

  const range = preferredRangeKm(s, units.preferredRange)
  return (
    <RingRow
      ring={
        <CountdownRing fraction={(s.battery_level ?? 0) / 100} color="var(--ok)">
          <div className="text-sm font-semibold tabular">{fmt.pct(s.battery_level)}</div>
          <div className="text-[10px] uppercase tracking-wide text-subtle">battery</div>
        </CountdownRing>
      }
      status={
        s.state === 'driving' ? (
          <span className="inline-flex items-center gap-2 text-accent">
            <Navigator /> On the road
          </span>
        ) : (
          <span className="inline-flex items-center gap-2 text-ok">
            <CheckCircle /> Ready
          </span>
        )
      }
      headline={fmt.dist(range, units)}
      meta={
        scheduled && scheduled.getTime() > now ? (
          <span>
            <Clock className="mr-1 inline size-3.5 align-[-3px]" /> Scheduled charging starts {clockTime(scheduled)}
          </span>
        ) : s.plugged_in ? (
          <span>
            <EvPlugCharging className="mr-1 inline size-3.5 align-[-3px]" /> Plugged in · range available now
          </span>
        ) : (
          'Range available now'
        )
      }
    />
  )
}

function DeparturePlanner({ state, car, units }: { state: LiveState | undefined; car: Car | undefined; units: Units }) {
  const q = useDeparture(car?.id)
  const save = useUpdateDeparture(car?.id)
  const now = useNow(1000)
  const [draft, setDraft] = useState<DeparturePlan | null>(null)
  // Car control: only when the server has it enabled and allows set_scheduled_departure.
  const cc = useCarControl()
  const canDepart = cc.enabled && cc.commands.includes('set_scheduled_departure')
  const departure = useCommandFlow(car?.id, car?.label ?? undefined)
  // View-only mode: the plan is shown, its controls are disabled and there is nothing to save.
  const viewOnly = useViewOnly()

  const plan = draft ?? q.data
  const r = useMemo(() => (plan ? readiness(plan, state, car?.battery_capacity_kwh, new Date(now)) : null), [plan, state, car?.battery_capacity_kwh, now])
  if (q.isLoading || !plan || !r) return <Skeleton className="h-48" />

  const dirty = draft != null && JSON.stringify(q.data) !== JSON.stringify(draft)
  const update = (patch: Partial<DeparturePlan>) => setDraft({ ...plan, ...patch })
  const toggleDay = (d: number) => update({ days: plan.days.includes(d) ? plan.days.filter((x) => x !== d) : [...plan.days, d].sort() })
  const secsLeft = r.departure ? (r.departure.getTime() - now) / 1000 : 0
  const departureLabel = r.departure ? clockTime(r.departure) : plan.time

  return (
    <div className="space-y-4">
      <div className={RING_ROW} data-ring-row>
        <CountdownRing fraction={secsLeft / 86400} color={r.verdict.kind === 'short' ? 'var(--warn)' : 'var(--accent)'}>
          <div className="text-[13px] font-semibold leading-tight tabular">{r.departure ? countdownHuman(secsLeft) : '—'}</div>
          <div className="text-[10px] uppercase tracking-wide text-subtle">to leave</div>
        </CountdownRing>
        <div className="min-w-0 flex-1">
          {!plan.enabled ? (
            <div className="text-sm text-muted">Planner is off. Turn it on to track readiness.</div>
          ) : r.verdict.kind === 'ready' ? (
            <div className="flex items-start gap-2">
              <CheckCircle className="mt-0.5 size-5 shrink-0 text-ok" />
              <div>
                <div className="font-semibold">Ready by {departureLabel}</div>
                <div className="text-xs text-muted">
                  {r.target}% target{r.readyAt && r.readyAt.getTime() > now + 60_000 ? ` · reached ${clockTime(r.readyAt)}` : ''}
                </div>
              </div>
            </div>
          ) : r.verdict.kind === 'short' ? (
            <div className="flex items-start gap-2">
              <WarningTriangle className="mt-0.5 size-5 shrink-0 text-warn" />
              <div>
                <div className="font-semibold">
                  Will be at {Math.floor(r.verdict.socAtDeparture)}% by {departureLabel}
                </div>
                <div className="text-xs text-muted">
                  Target {r.target}% — {r.verdict.advice === 'plug_in' ? 'plug in to make it' : 'raise charging power'}
                  {r.kwhNeeded != null ? ` · needs ${fmt.kwh(r.kwhNeeded)}` : ''}
                </div>
              </div>
            </div>
          ) : (
            <div className="text-sm text-muted">{r.verdict.reason}</div>
          )}
        </div>
      </div>

      <Timeline now={now} readyAt={r.readyAt} departure={r.departure} />

      <ViewOnlyFieldset className="space-y-4">
      <div className="grid gap-4 rounded-lg bg-inset p-4 sm:grid-cols-2">
        <div className="flex items-center justify-between gap-3 sm:col-span-2">
          <label htmlFor="dep-enabled" className="text-sm font-medium">
            Departure planner
          </label>
          <Switch id="dep-enabled" checked={plan.enabled} onCheckedChange={(v) => update({ enabled: v })} />
        </div>
        <div>
          <label htmlFor="dep-time" className="mb-1.5 block text-xs font-medium text-muted">
            Leave at
          </label>
          <input
            id="dep-time"
            type="time"
            value={plan.time}
            onChange={(e) => update({ time: e.target.value })}
            className="h-10 w-full rounded-[10px] bg-elev px-3 text-[15px] tabular focus:outline-none focus:ring-4 focus:ring-accent/15"
          />
        </div>
        <div>
          <div className="mb-1.5 text-xs font-medium text-muted">Repeat</div>
          <div className="flex gap-1">
            {WEEKDAYS.map((d, i) => (
              <button
                key={i}
                type="button"
                aria-pressed={plan.days.includes(i)}
                aria-label={['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'][i]}
                onClick={() => toggleDay(i)}
                className={cn(
                  'grid size-9 flex-1 place-items-center rounded-full text-[13px] font-medium transition-colors duration-200',
                  plan.days.includes(i) ? 'bg-accent text-accent-fg' : 'bg-elev text-muted hover:text-fg',
                )}
              >
                {d}
              </button>
            ))}
          </div>
        </div>
        <div className="sm:col-span-2">
          <div className="mb-1.5 flex items-center justify-between text-xs font-medium text-muted">
            <span>Target charge</span>
            <span className="flex items-center gap-2">
              <span>Use charge limit{state?.charge_limit_soc != null ? ` (${state.charge_limit_soc}%)` : ''}</span>
              <Switch checked={plan.target_soc == null} onCheckedChange={(v) => update({ target_soc: v ? null : (state?.charge_limit_soc ?? 80) })} aria-label="Use charge limit" />
            </span>
          </div>
          {plan.target_soc != null ? (
            <div className="flex items-center gap-3">
              <Slider value={[plan.target_soc]} min={10} max={100} step={1} disabled={viewOnly} onValueChange={([v]) => update({ target_soc: v })} />
              <span className="w-12 text-right font-mono text-sm tabular">{plan.target_soc}%</span>
            </div>
          ) : null}
        </div>
        {canDepart ? (
          <div className="space-y-3 border-t border-line pt-4 sm:col-span-2" data-departure-control>
            <div className="flex items-center justify-between gap-3">
              <label htmlFor="dep-precondition" className="text-sm">
                <span className="font-medium">Precondition before departure</span>
                <span className="block text-xs text-subtle">Warm or cool the cabin and battery by {plan.time}</span>
              </label>
              <Switch id="dep-precondition" checked={plan.precondition} onCheckedChange={(v) => update({ precondition: v })} />
            </div>
            <div className="flex items-center justify-between gap-3">
              <label htmlFor="dep-charge-ready" className="text-sm">
                <span className="font-medium">Start charging so it’s ready</span>
                <span className="block text-xs text-subtle">The car schedules charging to finish by {plan.time}</span>
              </label>
              <Switch id="dep-charge-ready" checked={plan.charge_ready} onCheckedChange={(v) => update({ charge_ready: v })} />
            </div>
          </div>
        ) : null}
        <div className="flex items-center justify-between gap-3 sm:col-span-2">
          <span className="text-xs text-subtle">
            {plan.days.length ? '' : 'Next occurrence only · '}Capacity {car?.battery_capacity_kwh ? fmt.kwh(car.battery_capacity_kwh, 0) : 'unknown'} · {fmt.dist(state ? preferredRangeKm(state, units.preferredRange) : null, units)} now
          </span>
          <EditOnly>
          <Button
            size="md"
            disabled={!dirty || save.isPending}
            onClick={() => {
              const { car_id: _c, ...rest } = plan
              const before = q.data
              save.mutate(
                { ...rest, timezone: browserTimezone() },
                {
                  onSuccess: (saved) => {
                    setDraft(null)
                    // Saving never commands the car; offer to send it, behind a confirmation.
                    if (canDepart && departureNeedsSync(before, saved)) {
                      departure.request({ command: 'set_scheduled_departure', params: departureCommandParams(saved) })
                    }
                  },
                },
              )
            }}
          >
            {save.isPending ? 'Saving…' : dirty ? 'Save plan' : 'Saved'}
          </Button>
          </EditOnly>
        </div>
        {save.isError ? <div className="text-xs text-danger sm:col-span-2">{(save.error as Error).message}</div> : null}
      </div>
      <SmartChargingSection carId={car?.id} carName={car?.label ?? undefined} />
      </ViewOnlyFieldset>
      {departure.sheet}
    </div>
  )
}

/** now → charge done → departure bar. */
function Timeline({ now, readyAt, departure }: { now: number; readyAt: Date | null; departure: Date | null }) {
  if (!departure) return null
  const end = Math.max(departure.getTime(), readyAt?.getTime() ?? 0)
  const span = Math.max(1, end - now)
  const pos = (t: number) => `${Math.max(0, Math.min(100, ((t - now) / span) * 100))}%`
  const late = readyAt && readyAt.getTime() > departure.getTime()
  return (
    <div className="px-1.5 pt-6 pb-7">
      <div className="relative h-1.5 rounded-full bg-sunken">
        {readyAt ? <div className={cn('absolute inset-y-0 left-0 rounded-full', late ? 'bg-warn/70' : 'bg-ok/70')} style={{ width: pos(readyAt.getTime()) }} /> : null}
        <Marker left="0%" label="Now" sub={clockTime(now)} align="start" />
        {readyAt && readyAt.getTime() > now + 60_000 ? <Marker left={pos(readyAt.getTime())} label="Charged" sub={clockTime(readyAt)} tone={late ? 'warn' : 'charge'} above /> : null}
        <Marker left={pos(departure.getTime())} label="Leave" sub={clockTime(departure)} tone="accent" align={late ? 'center' : 'end'} />
      </div>
    </div>
  )
}
function Marker({ left, label, sub, tone, align = 'center', above }: { left: string; label: string; sub: string; tone?: 'charge' | 'accent' | 'warn'; align?: 'start' | 'center' | 'end'; above?: boolean }) {
  const dot = tone === 'charge' ? 'bg-ok' : tone === 'accent' ? 'bg-accent' : tone === 'warn' ? 'bg-warn' : 'bg-fg/60'
  return (
    <div className="absolute top-1/2" style={{ left }}>
      <div className={cn('size-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-elev', dot)} />
      <div
        className={cn(
          'absolute whitespace-nowrap text-[10px] leading-tight text-muted',
          above ? 'bottom-3' : 'top-2',
          align === 'start' ? '-left-1.5 text-left' : align === 'end' ? '-right-1.5 text-right' : '-translate-x-1/2 text-center',
        )}
      >
        {above ? (
          <div className="tabular">
            <span className="font-medium text-fg/80">{label}</span> {sub}
          </div>
        ) : (
          <>
            <div className="font-medium text-fg/80">{label}</div>
            <div className="tabular">{sub}</div>
          </>
        )}
      </div>
    </div>
  )
}
