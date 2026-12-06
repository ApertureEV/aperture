import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { useEnergyBreakdown, useSavings, useVampire } from '@/api/queries'
import type { IdlePeriod } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { PresetTabs } from '@/components/common/RangeControls'
import { BreakdownBar } from '@/components/insights/BreakdownBar'
import { SavingsTiles } from '@/components/insights/SavingsTiles'
import { watts } from '@/lib/insights'
import { savingsCaption } from '@/lib/fuel'
import { dateTime, duration, num } from '@/lib/format'
import { distance, distanceLabel, type Units } from '@/lib/units'
import { presetRange, type RangePreset } from '@/lib/utils'

export const Route = createFileRoute('/insights/energy')({ component: EnergyPage })

function EnergyPage() {
  const { carId, units } = useApp()
  const [preset, setPreset] = useState<RangePreset>('1y')
  const range = useMemo(() => presetRange(preset), [preset])
  const vampire = useVampire(carId, range)
  const energy = useEnergyBreakdown(carId, range)
  const savings = useSavings(carId, range)
  const v = vampire.data
  const s = savings.data

  return (
    <Reveal className="space-y-12" deps={[carId]}>
      <div className="flex md:justify-end" data-reveal data-noprint>
        <PresetTabs value={preset} onChange={setPreset} />
      </div>

      <section className="space-y-5">
        <SectionTitle title="Vampire drain" subtitle={`Range lost while parked for an hour or more${v ? ` · ${v.totals.periods} idle periods, ${num(v.totals.hours / 24)} days` : ''}`} />
        {vampire.isError ? (
          <Card>
            <ErrorState error={vampire.error} onRetry={() => vampire.refetch()} />
          </Card>
        ) : (
          <>
            <div className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
              <StatTile label="Range lost per day" loading={vampire.isLoading} value={v?.totals.per_day_km != null ? distance(v.totals.per_day_km, units.length) : null} format={(x) => num(x, 1)} unit={distanceLabel(units.length)} />
              <StatTile label="Battery per day" loading={vampire.isLoading} value={v?.totals.per_day_pct} format={(x) => num(x, 2)} unit="%" />
              <StatTile label="Energy per day" loading={vampire.isLoading} value={v?.totals.per_day_kwh} format={(x) => num(x, 2)} unit="kWh" sub={v ? `${num(v.totals.energy_kwh, 1)} kWh in total` : undefined} />
              <StatTile label="Time asleep" loading={vampire.isLoading} value={v?.totals.asleep_pct} format={(x) => num(x)} unit="%" sub={v ? `asleep ${watts(v.rates.asleep_w)} · awake ${watts(v.rates.awake_w)}` : undefined} />
            </div>
            <IdleList periods={v?.periods.slice(0, 8)} loading={vampire.isLoading} units={units} />
          </>
        )}
      </section>

      <section className="space-y-5">
        <SectionTitle title="Energy breakdown" subtitle="Driving, charging losses and standby, for the selected period." />
        <Card data-reveal>
          <CardBody className="py-7">
            {energy.isError ? (
              <ErrorState error={energy.error} onRetry={() => energy.refetch()} />
            ) : energy.data ? (
              <BreakdownBar data={energy.data} />
            ) : (
              <Skeleton className="h-24" />
            )}
          </CardBody>
        </Card>
        <p className="max-w-3xl text-[13px] text-subtle" data-reveal>
          Charging losses are energy drawn minus energy added. Idle energy is split between asleep and awake (Sentry Mode, climate, apps) using the fitted drain power of each. “Other” covers short stops under an hour and the change in state of charge across the range.
        </p>
      </section>

      <section className="space-y-5">
        <SectionTitle title="Cost savings vs. gas" subtitle={s ? savingsCaption(s, units.length) : undefined} />
        {savings.isError ? (
          <Card>
            <ErrorState error={savings.error} onRetry={() => savings.refetch()} />
          </Card>
        ) : (
          <SavingsTiles s={s} loading={savings.isLoading} units={units} />
        )}
        <p className="text-[13px] text-subtle" data-reveal>
          Change the comparison in{' '}
          <Link to="/settings/$section" params={{ section: 'fuel' }} className="text-link hover:underline">
            Settings
          </Link>
          .
        </p>
      </section>
    </Reveal>
  )
}

function SectionTitle({ title, subtitle }: { title: string; subtitle?: string }) {
  return (
    <div data-reveal>
      <h2 className="text-[28px] font-semibold leading-tight tracking-[-0.02em]">{title}</h2>
      {subtitle ? <p className="mt-1 text-[15px] text-muted">{subtitle}</p> : null}
    </div>
  )
}

function IdleList({ periods, loading, units }: { periods: IdlePeriod[] | undefined; loading: boolean; units: Units }) {
  return (
    <Card data-reveal>
      <CardHeader title="Recent idle periods" />
      <CardBody className="pt-2">
        {loading ? (
          <Skeleton className="h-40" />
        ) : !periods?.length ? (
          <EmptyState title="No idle periods in this range" className="py-8" />
        ) : (
          <ul className="divide-y divide-line">
            {periods.map((p) => (
              <li key={p.start} className="flex items-center justify-between gap-4 py-3 text-[15px]">
                <div className="min-w-0">
                  <div className="truncate font-medium">{dateTime(p.start)}</div>
                  <div className="text-[13px] text-subtle">
                    {duration(p.hours * 60)} · {p.asleep_pct != null ? `${num(p.asleep_pct)}% asleep` : 'sleep unknown'}
                  </div>
                </div>
                <div className="shrink-0 text-right tabular">
                  <div className="font-semibold">−{num(p.range_lost_km != null ? distance(p.range_lost_km, units.length) : null, 1)} {distanceLabel(units.length)}</div>
                  <div className="text-[13px] text-subtle">
                    {num(p.soc_lost, 1)}% · {num(p.per_day_kwh, 2)} kWh/day
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </CardBody>
    </Card>
  )
}
