import { useMemo } from 'react'
import { createFileRoute, Link } from '@tanstack/react-router'
import { BatteryCharging, Car as CarIcon, NavArrowRight, PathArrow as RouteIcon, Wifi, WifiOff } from 'iconoir-react'
import { useCarControl, useCarSummary, useSavings } from '@/api/queries'
import { SavingsTiles } from '@/components/insights/SavingsTiles'
import { comparedWith } from '@/lib/fuel'
import { presetRange } from '@/lib/utils'
import { useApp } from '@/hooks/app'
import { useLiveState } from '@/hooks/useLiveState'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { SpecBlock, StatTile } from '@/components/dashboard/StatTile'
import { SocBar } from '@/components/dashboard/SocBar'
import { TimeToGoCard } from '@/components/dashboard/TimeToGo'
import { ChargingCard, TpmsCard, VehicleStatusCard } from '@/components/dashboard/Panels'
import { MiniMap } from '@/components/dashboard/MiniMap'
import { ControlsTile } from '@/components/control/ControlsCard'
import { RangeLauncher } from '@/components/range/RangeSheet'
import { carSub } from '@/components/layout/CarSelector'
import { dateTime, duration, fmt, money, num, placeName, relative } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, preferredRangeKm, temperature, tempLabel, type Units } from '@/lib/units'
import { cn } from '@/lib/utils'

export const Route = createFileRoute('/')({ component: Dashboard })

const STATE_TONE: Record<string, 'ok' | 'accent' | 'neutral' | 'warn'> = {
  online: 'ok',
  driving: 'accent',
  charging: 'ok',
  asleep: 'neutral',
  suspended: 'neutral',
  offline: 'neutral',
  updating: 'warn',
}

function Dashboard() {
  const { car, carId, cars, units } = useApp()
  const { state: s, status, isLoading, error } = useLiveState(carId)
  const summary = useCarSummary(carId)
  const control = useCarControl()
  const savingsRange = useMemo(() => presetRange('30d'), [])
  const savings = useSavings(carId, savingsRange)

  if (!isLoading && cars.length === 0 && !car) return <EmptyState icon={<CarIcon />} title="No cars found" hint="TeslaMate hasn’t recorded any vehicles yet." />

  const charging = s?.state === 'charging' || (s?.charger_power ?? 0) > 0
  const st = s?.state ?? 'unknown'
  const range = s ? preferredRangeKm(s, units.preferredRange) : null

  return (
    <Reveal className="space-y-14 md:space-y-16" deps={[carId]}>
      {/* Hero */}
      <section className="space-y-10">
        <div className="flex flex-wrap items-end justify-between gap-4" data-reveal>
          <div className="min-w-0">
            <div className="mb-2 text-xs font-semibold uppercase tracking-[0.02em] text-muted">{carSub(car) || 'Your car'}</div>
            <h1 className="text-[40px] font-semibold leading-[1.08] tracking-[-0.02em] md:text-[48px]">{car?.label ?? s?.display_name ?? 'Car'}</h1>
            <div className="mt-3 flex items-center gap-2.5 text-[15px]">
              {s ? (
                <Badge tone={STATE_TONE[st] ?? 'neutral'}>
                  <span className={cn('size-1.5 rounded-full bg-current', charging && 'animate-pulse')} />
                  {st.charAt(0).toUpperCase() + st.slice(1)}
                </Badge>
              ) : (
                <Skeleton className="h-5 w-20 rounded-full" />
              )}
              {s?.since ? <span className="text-muted">since {relative(s.since)}</span> : null}
            </div>
          </div>
          <span className="inline-flex items-center gap-1.5 text-[13px] text-muted" title={`Live stream: ${status}`}>
            {status === 'open' ? <Wifi className="size-3.5 text-ok" /> : <WifiOff className="size-3.5" />}
            {status === 'open' ? 'Live' : status === 'connecting' ? 'Connecting' : 'Reconnecting'}
          </span>
        </div>

        {error && !s ? (
          <Card>
            <ErrorState error={error} />
          </Card>
        ) : (
          <div data-reveal>
            <div className="grid grid-cols-2 gap-x-6 gap-y-10 md:grid-cols-4">
              <SpecBlock size="hero" loading={!s} value={s?.battery_level} format={(v) => num(v)} unit="%" caption="Battery" />
              <SpecBlock size="hero" loading={!s} value={range != null ? distance(range, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} caption={`${units.preferredRange === 'ideal' ? 'Ideal' : 'Rated'} range`} />
              {charging && s?.time_to_full_charge ? (
                <SpecBlock size="hero" text={heroDuration(s.time_to_full_charge * 3600).value} unit={heroDuration(s.time_to_full_charge * 3600).unit} caption={`To ${s.charge_limit_soc ?? '—'}% · ${fmt.kw(s.charger_power)}`} />
              ) : (
                <SpecBlock size="hero" loading={!s} value={s?.outside_temp != null ? temperature(s.outside_temp, units.temp) : null} format={(v) => num(v)} unit={tempLabel(units.temp)} caption="Outside" />
              )}
              <SpecBlock size="hero" loading={!s} value={s?.odometer != null ? distance(s.odometer, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} caption="Odometer" />
            </div>
            {s ? (
              <div className="mt-10">
                <SocBar soc={s.battery_level} limit={s.charge_limit_soc} charging={charging} />
                <div className="mt-2.5 flex justify-between text-[13px] text-muted tabular">
                  <span>{fmt.pct(s.battery_level)} charged</span>
                  <span>Limit {fmt.pct(s.charge_limit_soc)} · Est. {fmt.dist(s.est_battery_range_km, units)}</span>
                </div>
              </div>
            ) : null}
          </div>
        )}
      </section>

      {/* Map + Time to go */}
      <section className="grid items-stretch gap-5 lg:grid-cols-[1.4fr_1fr] [&>*]:min-w-0">
        <div className="min-h-72" data-reveal>
          {s ? <MiniMap s={s} /> : <Skeleton className="h-full min-h-72 rounded-xl" />}
        </div>
        <div className="flex" data-reveal>
          <TimeToGoCard state={s} car={car} units={units} />
        </div>
      </section>

      {/* Controls: only when the server has car control enabled */}
      {control.enabled && control.commands.length > 0 ? (
        <section>
          <SectionTitle eyebrow="Remote" title="Controls." />
          <div data-reveal>
            <ControlsTile state={s} carId={carId} carName={car?.label ?? s?.display_name ?? undefined} />
          </div>
        </section>
      ) : null}

      {/* Last 30 days */}
      <section>
        <SectionTitle eyebrow="Last 30 days" title="How you drove." />
        <div className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
          <StatTile label="Distance" loading={summary.isLoading} value={summary.data ? distance(summary.data.last_30d.distance_km, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} sub={summary.data ? `${summary.data.last_30d.drives} drives` : undefined} />
          <StatTile label="Energy added" loading={summary.isLoading} value={summary.data?.last_30d.energy_added_kwh} format={(v) => num(v)} unit="kWh" />
          <StatTile label="Charging cost" loading={summary.isLoading} value={summary.data?.last_30d.cost} format={(v) => money(v, units.currency, { digits: 0 })} sub={summary.data?.lifetime.cost != null ? `${money(summary.data.lifetime.cost, units.currency, { digits: 0 })} lifetime` : undefined} />
          <StatTile label="Efficiency" loading={summary.isLoading} value={summary.data?.last_30d.efficiency_wh_km != null ? efficiency(summary.data.last_30d.efficiency_wh_km, units.length) : null} format={(v) => num(v)} unit={effLabel(units.length)} sub={summary.data?.lifetime.efficiency_wh_km != null ? `${fmt.eff(summary.data.lifetime.efficiency_wh_km, units)} lifetime` : undefined} />
        </div>
      </section>

      {/* Savings vs. gas, last 30 days */}
      <section>
        <SectionTitle eyebrow="Last 30 days · vs. gas" title="What you saved." />
        <SavingsTiles s={savings.data} loading={savings.isLoading} units={units} />
        {savings.data ? (
          <p className="mt-4 text-[13px] text-subtle" data-reveal>
            Compared with {comparedWith(savings.data.fuel.vehicle, units.length)}.{' '}
            <Link to="/insights/energy" className="text-link hover:underline">
              Details
            </Link>
          </p>
        ) : null}
      </section>

      {s ? (
        <section>
          <SectionTitle eyebrow="Right now" title="Vehicle." />
          <div className="grid grid-cols-1 items-start gap-5 md:grid-cols-2 xl:grid-cols-3">
            <VehicleStatusCard s={s} units={units} />
            <ChargingCard s={s} />
            <div className="space-y-5">
              <TpmsCard s={s} units={units} />
              <RecentCard units={units} summary={summary.data} />
            </div>
          </div>
        </section>
      ) : isLoading ? (
        <section className="grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-72 rounded-xl" />
          ))}
        </section>
      ) : null}

      {/* Extras: kept quiet, at the very bottom */}
      <section data-reveal>
        <RangeLauncher />
      </section>
    </Reveal>
  )
}

function SectionTitle({ eyebrow, title }: { eyebrow: string; title: string }) {
  return (
    <div className="mb-6" data-reveal>
      <div className="mb-1 text-xs font-semibold uppercase tracking-[0.02em] text-muted">{eyebrow}</div>
      <h2 className="text-[28px] font-semibold leading-tight tracking-[-0.02em]">{title}</h2>
    </div>
  )
}

/** "42 min" / "1 h 05" split for spec blocks. */
function heroDuration(seconds: number): { value: string; unit: string } {
  const m = Math.max(0, Math.ceil(seconds / 60))
  if (m < 60) return { value: String(m), unit: 'min' }
  return { value: `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}`, unit: 'h' }
}

function RecentCard({ units, summary }: { units: Units; summary: ReturnType<typeof useCarSummary>['data'] }) {
  if (!summary) return null
  const d = summary.last_drive
  const c = summary.last_charge
  const row = 'flex items-center gap-3 rounded-lg px-3 py-3 text-[15px] transition-colors duration-[250ms] hover:bg-inset'
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Recent" title="Latest activity" />
      <div className="space-y-0.5 p-3">
        {d ? (
          <Link to="/drives/$id" params={{ id: String(d.id) }} className={row}>
            <RouteIcon className="size-5 shrink-0 text-muted" />
            <div className="min-w-0 flex-1">
              <div className="truncate font-medium">
                {placeName(d.start)} → {placeName(d.end)}
              </div>
              <div className="text-xs text-subtle">{dateTime(d.start_date)}</div>
            </div>
            <div className="text-right tabular">
              <div className="font-medium">{fmt.dist(d.distance_km, units, 1)}</div>
              <div className="text-xs text-subtle">{duration(d.duration_min)}</div>
            </div>
            <NavArrowRight className="size-4 text-subtle" />
          </Link>
        ) : null}
        {c ? (
          <Link to="/charging/$id" params={{ id: String(c.id) }} className={row}>
            <BatteryCharging className="size-5 shrink-0 text-muted" />
            <div className="min-w-0 flex-1">
              <div className="truncate font-medium">{placeName(c.place)}</div>
              <div className="text-xs text-subtle">{dateTime(c.start_date)}</div>
            </div>
            <div className="text-right tabular">
              <div className="font-medium">{fmt.kwh(c.energy_added_kwh)}</div>
              <div className="text-xs text-subtle">{money(c.cost, units.currency)}</div>
            </div>
            <NavArrowRight className="size-4 text-subtle" />
          </Link>
        ) : null}
      </div>
    </Card>
  )
}
