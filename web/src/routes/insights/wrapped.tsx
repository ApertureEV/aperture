import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState, type ReactNode } from 'react'
import { useRecap } from '@/api/queries'
import type { Recap } from '@/api/types'
import { useApp } from '@/hooks/app'
import { CountUp } from '@/components/fx/count-up'
import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { ScrollReveal } from '@/components/insights/ScrollReveal'
import { EChart, axis, avgMarkLine, barSeries, baseOption, tooltipCard, useChartTheme, xaxis, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { summarize } from '@/components/charts/options'
import { bucketAxisLabels, bucketTitle, deltaVsAvg, tooltipBase } from '@/components/charts/theme'
import { co2Label, tripTitle } from '@/lib/insights'
import { consumptionLabel, fuelUnit, gasVolume } from '@/lib/fuel'
import { duration, money, num, placeName, shortDate } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, type Units } from '@/lib/units'

export const Route = createFileRoute('/insights/wrapped')({ component: WrappedPage })

function WrappedPage() {
  const { carId, car, units } = useApp()
  const thisYear = new Date().getUTCFullYear()
  const years = [thisYear, thisYear - 1, thisYear - 2]
  const [year, setYear] = useState(thisYear)
  const q = useRecap(carId, { year })
  const r = q.data
  return (
    <div className="space-y-6">
      <div className="flex md:justify-end" data-noprint>
        <AnimatedTabs size="sm" ariaLabel="Year" value={String(year)} onChange={(v) => setYear(Number(v))} options={years.map((y) => ({ value: String(y), label: String(y) }))} />
      </div>
      {q.isError ? (
        <Card>
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </Card>
      ) : !r ? (
        <Skeleton className="h-[70vh] rounded-xl" />
      ) : (
        <Wrapped r={r} units={units} carName={car?.label ?? 'your car'} />
      )}
    </div>
  )
}

function Big({ value, format, unit, accent }: { value: number | null | undefined; format: (v: number) => string; unit?: string; accent?: boolean }) {
  return (
    <div className="flex flex-wrap items-baseline gap-x-3">
      <CountUp value={value} format={format} duration={1.1} className={`font-semibold tabular text-[64px] leading-[0.95] tracking-[-0.045em] sm:text-[96px] lg:text-[128px] ${accent ? 'text-accent' : ''}`} />
      {unit && value != null ? <span className="text-[24px] font-semibold tracking-[-0.02em] sm:text-[32px]">{unit}</span> : null}
    </div>
  )
}

function Section({ eyebrow, children, caption, tone = 'plain' }: { eyebrow: string; children: ReactNode; caption?: ReactNode; tone?: 'plain' | 'tile' }) {
  return (
    <section data-scroll-reveal className={tone === 'tile' ? 'rounded-xl bg-elev px-tile py-12 sm:px-12 sm:py-16' : 'px-1 py-10 sm:py-14'}>
      <div className="mb-4 text-[13px] font-semibold uppercase tracking-[0.04em] text-muted">{eyebrow}</div>
      {children}
      {caption ? <p className="mt-5 max-w-2xl text-[19px] leading-snug text-muted sm:text-[21px]">{caption}</p> : null}
    </section>
  )
}

function Wrapped({ r, units, carName }: { r: Recap; units: Units; carName: string }) {
  const t = useChartTheme()
  const option = useMemo(() => monthsOption(r, units, t), [r, units, t])
  const co2 = co2Label(r.savings.co2_saved_kg)
  const dl = distanceLabel(units.length)
  const earth = r.distance_km / 40_075
  return (
    <ScrollReveal className="space-y-4" deps={[r.label]}>
      <section data-scroll-reveal className="rounded-xl bg-elev px-tile py-16 text-center sm:px-12 sm:py-24">
        <div className="text-[15px] font-semibold text-muted">{carName} · Wrapped</div>
        <div className="mt-2 text-[96px] font-semibold leading-none tracking-[-0.05em] sm:text-[160px]">{r.label}</div>
        <p className="mx-auto mt-6 max-w-xl text-[19px] text-muted sm:text-[21px]">
          {r.drives ? `${num(r.drives)} drives on ${num(r.days_driven)} days. Here’s how your year went.` : 'No drives recorded this year yet.'}
        </p>
      </section>

      <Section eyebrow="You drove" caption={earth >= 0.05 ? `That’s ${num(earth * 100)}% of the way around the Earth, in ${duration(r.driving_min)} behind the wheel.` : `${duration(r.driving_min)} behind the wheel.`}>
        <Big value={distance(r.distance_km, units.length)} format={(v) => num(v)} unit={dl} />
      </Section>

      <Section
        eyebrow="Energy used"
        tone="tile"
        caption={r.efficiency_wh_km != null ? `An average of ${num(efficiency(r.efficiency_wh_km, units.length))} ${effLabel(units.length)}. Another ${num(r.idle_kwh)} kWh went to standby while parked.` : undefined}
      >
        <Big value={r.energy_kwh} format={(v) => num(v)} unit="kWh" />
      </Section>

      <Section
        eyebrow="You charged"
        caption={`${num(r.charging_sessions)} sessions, ${num(r.ac_kwh)} kWh AC and ${num(r.dc_kwh)} kWh DC${r.cost_per_100km != null ? `, about ${money(r.cost_per_100km * (units.length === 'mi' ? 1.609344 : 1), units.currency)} per 100 ${dl}` : ''}.`}
      >
        <Big value={r.cost} format={(v) => money(v, units.currency, { digits: 0 })} />
      </Section>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <Section
          eyebrow={r.savings.ev_cost_complete ? 'Saved vs. gas' : 'Saved vs. gas · incomplete'}
          tone="tile"
          caption={`A ${r.savings.fuel.vehicle.label.toLowerCase()} at ${consumptionLabel(r.savings.fuel.vehicle, units.length)} would have needed ${num(gasVolume(r.savings.petrol_litres, units.length))} ${fuelUnit(units.length)} costing ${money(r.savings.petrol_cost, units.currency, { digits: 0 })}.`}
        >
          <Big value={r.savings.saved} format={(v) => money(v, units.currency, { digits: 0 })} accent />
        </Section>
        <Section eyebrow="CO₂ avoided" tone="tile" caption={`${num(r.savings.ev_co2_kg)} kg from the grid instead of ${num(r.savings.petrol_co2_kg)} kg from a tailpipe.`}>
          <Big value={co2?.value ?? null} format={(v) => num(v, co2?.unit === 't' ? 1 : 0)} unit={co2?.unit} accent />
        </Section>
      </div>

      {r.top_places.length ? (
        <Section eyebrow="Your top places">
          <ol className="space-y-3">
            {r.top_places.map((p, i) => (
              <li key={p.name} className="flex items-baseline gap-4">
                <span className="w-10 shrink-0 text-[32px] font-semibold tabular text-subtle sm:text-[40px]">{i + 1}</span>
                <span className="min-w-0 flex-1 truncate text-[28px] font-semibold tracking-[-0.02em] sm:text-[40px]">{p.name}</span>
                <span className="shrink-0 text-[15px] text-muted">{p.visits} visits</span>
              </li>
            ))}
          </ol>
        </Section>
      ) : null}

      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        {r.longest_trip ? (
          <Highlight
            eyebrow="Longest trip"
            title={tripTitle(r.longest_trip)}
            value={`${num(distance(r.longest_trip.distance_km, units.length))} ${dl}`}
            sub={`${shortDate(r.longest_trip.start_date)} · ${r.longest_trip.charging_stops} charging stop${r.longest_trip.charging_stops === 1 ? '' : 's'}`}
            to={{ trip: r.longest_trip.id }}
          />
        ) : null}
        {r.longest_drive ? (
          <Highlight
            eyebrow="Longest drive"
            title={`${placeName(r.longest_drive.start)} → ${placeName(r.longest_drive.end)}`}
            value={`${num(distance(r.longest_drive.distance_km ?? 0, units.length))} ${dl}`}
            sub={`${shortDate(r.longest_drive.start_date)} · ${duration(r.longest_drive.duration_min)}`}
            to={{ drive: r.longest_drive.id }}
          />
        ) : null}
        {r.most_efficient_drive ? (
          <Highlight
            eyebrow="Most efficient drive"
            title={`${placeName(r.most_efficient_drive.start)} → ${placeName(r.most_efficient_drive.end)}`}
            value={`${num(efficiency(r.most_efficient_drive.efficiency_wh_km ?? 0, units.length))} ${effLabel(units.length)}`}
            sub={`${shortDate(r.most_efficient_drive.start_date)} · ${num(distance(r.most_efficient_drive.distance_km ?? 0, units.length))} ${dl}`}
            to={{ drive: r.most_efficient_drive.id }}
          />
        ) : null}
      </div>

      <section data-scroll-reveal className="rounded-xl bg-elev px-tile py-8 sm:px-10">
        <div className="mb-2 text-[13px] font-semibold uppercase tracking-[0.04em] text-muted">Month by month</div>
        <EChart option={option} height={260} focusOnAxis />
      </section>
    </ScrollReveal>
  )
}

function Highlight({ eyebrow, title, value, sub, to }: { eyebrow: string; title: string; value: string; sub: string; to: { trip: number } | { drive: number } }) {
  const body = (
    <>
      <div className="text-[13px] font-semibold uppercase tracking-[0.04em] text-muted">{eyebrow}</div>
      <div className="mt-4 text-[40px] font-semibold leading-none tracking-[-0.03em] tabular">{value}</div>
      <div className="mt-3 truncate text-[17px] font-medium">{title}</div>
      <div className="mt-1 text-[13px] text-subtle">{sub}</div>
    </>
  )
  const cls = 'block rounded-xl bg-elev px-tile py-8 transition-colors duration-[250ms] hover:bg-elev-hover'
  return 'trip' in to ? (
    <Link data-scroll-reveal to="/insights/trips/$id" params={{ id: String(to.trip) }} className={cls}>
      {body}
    </Link>
  ) : (
    <Link data-scroll-reveal to="/drives/$id" params={{ id: String(to.drive) }} className={cls}>
      {body}
    </Link>
  )
}

function monthsOption(r: Recap, u: Units, t: ChartTheme): EChartOption {
  const vals = r.buckets.map((b) => Math.round(distance(b.distance_km, u.length)))
  const dl = distanceLabel(u.length)
  const avg = summarize(vals).avg
  return {
    ...baseOption(t),
    legend: { show: false },
    grid: { left: 4, right: 4, top: 20, bottom: 4, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      axisPointer: { type: 'shadow', shadowStyle: tooltipBase(t).axisPointer.shadowStyle },
      formatter: (ps: { dataIndex: number }[]) => {
        const i = ps[0]?.dataIndex ?? 0
        return tooltipCard(t, bucketTitle(r.buckets[i].start, 'month'), [{ value: num(vals[i]), unit: dl }], deltaVsAvg(vals[i], avg))
      },
    },
    xAxis: { type: 'category', data: bucketAxisLabels(r.buckets.map((b) => b.start), 'month'), ...xaxis(t) },
    yAxis: { type: 'value', ...axis(t, { axisLabel: { show: false }, splitNumber: 2 }) },
    series: [barSeries(t, { name: 'Distance', color: t.accent, data: vals, extra: { markLine: avgMarkLine(t, avg) } })],
  }
}
