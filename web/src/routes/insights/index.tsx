import { createFileRoute } from '@tanstack/react-router'
import { useMemo } from 'react'
import { useBatteryHealth } from '@/api/queries'
import type { BatteryHealth } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody } from '@/components/ui/card'
import { ErrorState } from '@/components/ui/states'
import { SpecBlock, StatTile } from '@/components/dashboard/StatTile'
import { ChartCard } from '@/components/charts/ChartCard'
import { EChart, axis, avgMarkLine, baseOption, lineSeries, tooltipCard, useChartTheme, xaxis, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { tooltipBase } from '@/components/charts/theme'
import { num, shortDate } from '@/lib/format'
import { distance, distanceLabel, type Units } from '@/lib/units'

export const Route = createFileRoute('/insights/')({ component: BatteryPage })

function BatteryPage() {
  const { carId, units } = useApp()
  const q = useBatteryHealth(carId)
  const t = useChartTheme()
  const b = q.data
  const option = useMemo(() => (b ? batteryOption(b, t) : null), [b, t])
  if (q.isError)
    return (
      <Card>
        <ErrorState error={q.error} onRetry={() => q.refetch()} />
      </Card>
    )
  return (
    <Reveal className="space-y-10" deps={[carId, !!b]}>
      <Card data-reveal>
        <CardBody className="grid gap-8 px-tile py-8 sm:px-8 sm:py-10 md:grid-cols-[1.2fr_1fr] md:items-end">
          <div>
            <SpecBlock
              size="hero"
              loading={q.isLoading}
              value={b?.health_pct}
              format={(v) => num(v, 1)}
              unit="%"
              caption={b?.basis === 'nominal' ? 'Battery capacity vs. nominal when new' : 'Battery capacity vs. new'}
            />
            <p className="mt-4 max-w-md text-[15px] text-muted">
              {b && b.degradation_pct != null
                ? b.basis === 'nominal'
                  ? `Your battery holds about ${num(b.current_capacity_kwh, 1)} kWh, ${num(b.degradation_pct, 1)}% less than the ${num(b.nominal_capacity_kwh, 1)} kWh this model had when new.`
                  : `Your battery holds about ${num(b.current_capacity_kwh, 1)} kWh, ${num(b.degradation_pct, 1)}% less than the ${num(b.baseline_capacity_kwh, 1)} kWh it held in its first months.`
                : 'Estimated from your charging sessions once there is enough data.'}
            </p>
          </div>
          <HealthBar health={b?.health_pct ?? null} />
        </CardBody>
      </Card>
      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
        <StatTile label="Capacity now" loading={q.isLoading} value={b?.current_capacity_kwh} format={(v) => num(v, 1)} unit="kWh" sub={b?.nominal_capacity_kwh != null ? `nominal ${num(b.nominal_capacity_kwh, 1)} kWh` : b?.baseline_capacity_kwh != null ? `new ≈ ${num(b.baseline_capacity_kwh, 1)} kWh` : undefined} />
        <StatTile label="Degradation" loading={q.isLoading} value={b?.degradation_pct} format={(v) => num(v, 1)} unit="%" />
        <StatTile
          label="Range at 100%"
          loading={q.isLoading}
          value={b?.current_range_at_100_km != null ? distance(b.current_range_at_100_km, units.length) : null}
          format={(v) => num(v)}
          unit={distanceLabel(units.length)}
          sub={b?.baseline_range_at_100_km != null ? `new ≈ ${num(distance(b.baseline_range_at_100_km, units.length))} ${distanceLabel(units.length)}` : undefined}
        />
        <StatTile label="Charges analysed" loading={q.isLoading} value={b?.samples} format={(v) => num(v)} sub={b?.months.length ? `since ${shortDate(b.months[0].month)}` : undefined} />
      </section>
      <ChartCard title="Capacity over time" subtitle="Each dot is one charge; the line is the monthly median" loading={q.isLoading} empty={!b?.points.length}>
        {option ? <EChart option={option} height={300} /> : null}
      </ChartCard>
      <MethodNote units={units} />
    </Reveal>
  )
}

function HealthBar({ health }: { health: number | null }) {
  const pct = health ?? 0
  return (
    <div data-reveal aria-hidden>
      <div className="relative h-3 overflow-hidden rounded-full bg-sunken">
        <div className="absolute inset-y-0 left-0 rounded-full bg-accent transition-[width] duration-700" style={{ width: `${pct}%` }} />
      </div>
      <div className="mt-2 flex justify-between text-[13px] text-subtle">
        <span>0%</span>
        <span>New</span>
      </div>
    </div>
  )
}

function MethodNote({ units }: { units: Units }) {
  return (
    <p className="max-w-3xl text-[13px] leading-relaxed text-subtle" data-reveal>
      How it works: for every charge that ends at 50% or more, Aperture extrapolates the rated range to 100% ({distanceLabel(units.length)} at the end of the charge ÷ state of charge),
      preferring TeslaMate’s usable battery level, and multiplies it by your car’s consumption factor. The monthly median smooths out temperature and calibration noise; “new” is the best month among
      the first three with data. When Aperture recognises your model from its VIN, health is measured against that model’s nominal usable capacity instead (see the Vehicle tab).
      It is an estimate, not a battery test.
    </p>
  )
}

function batteryOption(b: BatteryHealth, t: ChartTheme): EChartOption {
  const base = baseOption(t)
  return {
    ...base,
    legend: { ...(base.legend as object), data: ['Charge', 'Monthly median'] },
    grid: { left: 4, right: 12, top: 28, bottom: 36, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      trigger: 'item',
      formatter: (p: { seriesName: string; value: [number, number] }) =>
        tooltipCard(t, p.seriesName === 'Charge' ? new Date(p.value[0]).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' }) : `${new Date(p.value[0]).toLocaleDateString(undefined, { month: 'long', year: 'numeric' })} median`, [{ value: num(p.value[1], 1), unit: 'kWh' }], b.baseline_capacity_kwh ? `${num((p.value[1] / b.baseline_capacity_kwh) * 100, 1)}% of new` : null),
    },
    xAxis: { type: 'time', ...xaxis(t) },
    yAxis: { type: 'value', scale: true, name: 'kWh', ...axis(t, { splitNumber: 2 }) },
    series: [
      { name: 'Charge', type: 'scatter', symbolSize: 5, data: b.points, itemStyle: { color: t.series[2], opacity: 0.9 }, emphasis: { scale: 1.6, itemStyle: { color: t.subtle } } },
      lineSeries(t, {
        name: 'Monthly median',
        color: t.accent,
        width: 2.5,
        area: true,
        dots: b.months.length <= 2,
        data: b.months.map((m) => [Date.parse(m.month) + 14 * 86_400_000, m.capacity_kwh]),
        extra: { markLine: avgMarkLine(t, b.baseline_capacity_kwh, 'new') },
      }),
    ],
  }
}
