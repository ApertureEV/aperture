import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { ArrowRight, Clock, DashboardSpeed, Flash, Leaf, PathArrow as RouteIcon } from 'iconoir-react'
import { useDriveStats, useDrivesInfinite } from '@/api/queries'
import type { Bucket, DriveStats, DriveSummary } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { PageHeader } from '@/components/common/PageHeader'
import { BucketTabs, PresetTabs, defaultBucket } from '@/components/common/RangeControls'
import { InfiniteSentinel } from '@/components/common/InfiniteSentinel'
import { ChartCard } from '@/components/charts/ChartCard'
import { DriveActivityCard } from '@/components/charts/DriveActivityCard'
import { EChart, axis, xaxis, baseOption, barSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { niceScale, tooltipBase, withAlpha } from '@/components/charts/theme'
import { duration, fmt, num, placeName } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, speed, speedLabel, temperature, tempLabel, type Units } from '@/lib/units'
import { presetRange, type RangePreset } from '@/lib/utils'

export const Route = createFileRoute('/drives/')({ component: Drives })

function Drives() {
  const { carId, units } = useApp()
  const [preset, setPreset] = useState<RangePreset>('90d')
  const [bucket, setBucket] = useState<Bucket>('week')
  const range = useMemo(() => presetRange(preset), [preset])
  const stats = useDriveStats(carId, { ...range, bucket })
  const t = useChartTheme()

  return (
    <Reveal className="space-y-12" deps={[carId]}>
      <PageHeader
        title="Drives"
        subtitle="Distance, energy and efficiency"
        actions={
          <>
            <PresetTabs
              value={preset}
              onChange={(p) => {
                setPreset(p)
                setBucket(defaultBucket(p))
              }}
            />
            <BucketTabs value={bucket} onChange={setBucket} />
          </>
        }
      />
      {stats.isError ? (
        <Card>
          <ErrorState error={stats.error} onRetry={() => stats.refetch()} />
        </Card>
      ) : (
        <>
          <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
            <StatTile label="Distance" icon={<RouteIcon />} loading={stats.isLoading} value={stats.data ? distance(stats.data.totals.distance_km, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} sub={stats.data ? `${stats.data.totals.drives} drives` : undefined} />
            <StatTile label="Energy used" icon={<Flash />} loading={stats.isLoading} value={stats.data?.totals.energy_kwh} format={(v) => num(v)} unit="kWh" glow="var(--dc)" />
            <StatTile label="Efficiency" icon={<Leaf />} loading={stats.isLoading} value={stats.data?.totals.efficiency_wh_km != null ? efficiency(stats.data.totals.efficiency_wh_km, units.length) : null} format={(v) => num(v)} unit={effLabel(units.length)} glow="var(--charge)" />
            <StatTile label="Time driving" icon={<Clock />} loading={stats.isLoading} value={stats.data?.totals.duration_min} format={(v) => duration(v)} sub={stats.data?.totals.avg_speed_kmh != null ? `avg ${fmt.speed(stats.data.totals.avg_speed_kmh, units)}` : undefined} glow="var(--accent-2)" />
          </section>
          <section className="grid gap-5 lg:grid-cols-2">
            <DriveActivityCard stats={stats.data} bucket={bucket} units={units} loading={stats.isLoading} />
            <ChartCard title="Efficiency vs temperature" subtitle="Bubble size = distance" loading={stats.isLoading} empty={!stats.data?.efficiency_by_temp.length}>
              {stats.data ? <EChart option={effTempOption(stats.data, units, t)} height={240} /> : null}
            </ChartCard>
            <ChartCard title="Efficiency vs speed" subtitle={`By average drive speed (${speedLabel(units.length)})`} loading={stats.isLoading} empty={!stats.data?.efficiency_by_speed.length}>
              {stats.data ? <EChart option={effSpeedOption(stats.data, units, t)} height={240} focusOnAxis /> : null}
            </ChartCard>
          </section>
        </>
      )}
      <DriveList carId={carId} range={range} units={units} />
    </Reveal>
  )
}

function effTempOption(s: DriveStats, u: Units, t: ChartTheme): EChartOption {
  const maxD = Math.max(1, ...s.efficiency_by_temp.map((x) => x.distance_km))
  const el = effLabel(u.length)
  const tl = tempLabel(u.temp)
  const dl = distanceLabel(u.length)
  return {
    ...baseOption(t),
    legend: { show: false },
    grid: { left: 4, right: 12, top: 28, bottom: 4, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      trigger: 'item',
      formatter: (p: { value: number[] }) => tooltipCard(t, `Around ${num(p.value[0])}${tl}`, [{ value: num(p.value[1]), unit: el }], `${num(p.value[2])} ${dl} driven`),
    },
    xAxis: { type: 'value', scale: true, ...xaxis(t, { axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => `${v}°` } }) },
    yAxis: { type: 'value', scale: true, name: el, ...axis(t) },
    series: [
      {
        type: 'scatter',
        data: s.efficiency_by_temp.map((x) => [+temperature(x.temp_c + 2.5, u.temp).toFixed(1), Math.round(efficiency(x.efficiency_wh_km, u.length)), Math.round(distance(x.distance_km, u.length))]),
        symbolSize: (v: number[]) => 8 + 26 * Math.sqrt(distance(v[2], 'km') / distance(maxD, u.length)),
        itemStyle: { color: withAlpha(t.accent, 0.22), borderColor: t.accent, borderWidth: 1.5 },
        emphasis: { scale: 1.1, itemStyle: { color: withAlpha(t.accent, 0.4) } },
      },
    ],
  }
}

function effSpeedOption(s: DriveStats, u: Units, t: ChartTheme): EChartOption {
  const el = effLabel(u.length)
  const sl = speedLabel(u.length)
  const vals = s.efficiency_by_speed.map((x) => Math.round(efficiency(x.efficiency_wh_km, u.length)))
  const labels = s.efficiency_by_speed.map((x) => `${num(speed(x.speed_kmh, u.length))}`)
  const sc = niceScale(Math.max(0, ...vals), 2)
  return {
    ...baseOption(t),
    legend: { show: false },
    grid: { left: 4, right: 12, top: 28, bottom: 4, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      axisPointer: { type: 'shadow', shadowStyle: tooltipBase(t).axisPointer.shadowStyle },
      formatter: (ps: { dataIndex: number }[]) => {
        const i = ps[0]?.dataIndex ?? 0
        const x = s.efficiency_by_speed[i]
        return tooltipCard(t, `Around ${labels[i]} ${sl}`, [{ value: num(vals[i]), unit: el }], x ? `${num(distance(x.distance_km, u.length))} ${distanceLabel(u.length)} driven` : null)
      },
    },
    xAxis: { type: 'category', data: labels, ...xaxis(t) },
    yAxis: { type: 'value', name: el, min: sc.min, max: sc.max, interval: sc.interval, ...axis(t) },
    series: [barSeries(t, { name: 'Efficiency', color: t.accent, data: vals })],
  }
}

function DriveList({ carId, range, units }: { carId: number | undefined; range: { from?: string; to?: string }; units: Units }) {
  const q = useDrivesInfinite(carId, range)
  const items = q.data?.pages.flatMap((p) => p.items) ?? []
  return (
    <Card data-reveal>
      <CardHeader title="All drives" icon={<RouteIcon />} />
      <CardBody className="px-2 sm:px-3">
        {q.isLoading ? (
          <div className="space-y-2 p-2">
            {Array.from({ length: 6 }).map((_, i) => (
              <Skeleton key={i} className="h-16" />
            ))}
          </div>
        ) : q.isError ? (
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        ) : !items.length ? (
          <EmptyState icon={<RouteIcon />} title="No drives in this range" />
        ) : (
          <>
            <ul className="divide-y divide-line">
              {items.map((d) => (
                <DriveRow key={d.id} d={d} units={units} />
              ))}
            </ul>
            <InfiniteSentinel hasMore={!!q.hasNextPage} loading={q.isFetchingNextPage} onMore={() => void q.fetchNextPage()} />
          </>
        )}
      </CardBody>
    </Card>
  )
}

function DriveRow({ d, units }: { d: DriveSummary; units: Units }) {
  const date = new Date(d.start_date)
  return (
    <li>
      <Link to="/drives/$id" params={{ id: String(d.id) }} className="flex items-center gap-3 rounded-lg px-3 py-3 transition-colors duration-[250ms] hover:bg-inset">
        <div className="w-11 shrink-0 text-center leading-tight">
          <div className="text-[10px] uppercase text-subtle">{date.toLocaleDateString(undefined, { month: 'short' })}</div>
          <div className="text-lg font-semibold tabular">{date.getDate()}</div>
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-1.5 text-sm font-medium">
            <span className="truncate">{placeName(d.start)}</span>
            <ArrowRight className="size-3.5 shrink-0 text-subtle" />
            <span className="truncate">{placeName(d.end)}</span>
          </div>
          <div className="mt-0.5 flex flex-wrap gap-x-3 text-xs text-subtle tabular">
            <span>{date.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}</span>
            <span>{duration(d.duration_min)}</span>
            <span className="hidden sm:inline">
              <DashboardSpeed className="mr-0.5 inline size-3" />
              {fmt.speed(d.speed_max, units)}
            </span>
            <span className="hidden sm:inline">{fmt.temp(d.outside_temp_avg, units, 0)}</span>
          </div>
        </div>
        <div className="shrink-0 text-right tabular">
          <div className="text-sm font-semibold">{fmt.dist(d.distance_km, units, 1)}</div>
          <div className="text-xs text-subtle">{fmt.eff(d.efficiency_wh_km, units)}</div>
        </div>
      </Link>
    </li>
  )
}
