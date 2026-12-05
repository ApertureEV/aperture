import { createFileRoute } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { BatteryCharging, Coins, Flash, Gift, MapPin } from 'iconoir-react'
import { useChargeStats, useChargingNetworks } from '@/api/queries'
import type { Bucket, ChargeStats } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { PageHeader } from '@/components/common/PageHeader'
import { SessionList } from '@/components/charging/SessionList'
import { NetworkCompare, NetworksCard } from '@/components/charging/Networks'
import { BucketTabs, PresetTabs, defaultBucket } from '@/components/common/RangeControls'
import { EChart, axis, xaxis, baseOption, barSeries, lineSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { ChartCard, ChartHeadline } from '@/components/charts/ChartCard'
import { summarize } from '@/components/charts/options'
import { bucketAxisLabels, bucketTitle, compactNumber, deltaVsAvg, niceScale, perBucket, tooltipBase } from '@/components/charts/theme'
import { currencySymbol, duration, fmt, money, num } from '@/lib/format'
import { presetRange, type RangePreset } from '@/lib/utils'
import type { Units } from '@/lib/units'

export const Route = createFileRoute('/charging/')({ component: Charging })

function Charging() {
  const { carId, units, car } = useApp()
  const [preset, setPreset] = useState<RangePreset>('1y')
  const [bucket, setBucket] = useState<Bucket>('month')
  const range = useMemo(() => presetRange(preset), [preset])
  const stats = useChargeStats(carId, { ...range, bucket })
  const networks = useChargingNetworks(carId, { ...range, bucket })
  const t = useChartTheme()
  const tot = stats.data?.totals

  return (
    <Reveal className="space-y-12" deps={[carId]}>
      <PageHeader
        title="Charging"
        subtitle="What charging costs you, and where"
        actions={
          <>
            <PresetTabs
              value={preset}
              onChange={(p) => {
                setPreset(p)
                setBucket(defaultBucket(p) === 'day' ? 'week' : defaultBucket(p))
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
          <section className="grid grid-cols-2 gap-5 lg:grid-cols-4">
            <StatTile label="Total cost" icon={<Coins />} loading={stats.isLoading} value={tot?.cost} format={(v) => money(v, units.currency, { digits: 0 })} glow="var(--dc)" sub={tot ? `${tot.sessions} sessions · ${duration(tot.duration_min)}` : undefined} className="col-span-2 lg:col-span-1" />
            <StatTile label="Avg cost / kWh" icon={<Flash />} loading={stats.isLoading} value={tot?.avg_cost_per_kwh} format={(v) => money(v, units.currency, { digits: 3 })} unit="/kWh" />
            <StatTile label="Energy added" icon={<BatteryCharging />} loading={stats.isLoading} value={tot?.energy_added_kwh} format={(v) => num(v)} unit="kWh" glow="var(--charge)" sub={tot ? `${fmt.kwh(tot.energy_used_kwh, 0)} drawn · ${fmt.ratio(tot.charger_efficiency)} efficient` : undefined} />
            <StatTile label="Free energy" icon={<Gift />} loading={stats.isLoading} value={tot?.free_kwh} format={(v) => num(v)} unit="kWh" glow="var(--accent-2)" sub={car?.free_supercharging ? 'Free Supercharging' : tot && tot.avg_cost_per_kwh ? `≈ ${money(tot.free_kwh * tot.avg_cost_per_kwh, units.currency, { digits: 0 })} saved` : undefined} />
          </section>
          <section className="grid gap-5 lg:grid-cols-3">
            <div className="min-w-0 lg:col-span-2">
              <NetworksCard data={networks.data} loading={networks.isLoading} currency={units.currency} />
            </div>
            <NetworkCompare data={networks.data} loading={networks.isLoading} currency={units.currency} />
          </section>
          <section className="grid gap-5 lg:grid-cols-3">
            <div className="lg:col-span-2">
              <ChartCard title="Cost & energy" subtitle={`AC and DC energy (bars), cost (line) ${perBucket(bucket)}`} loading={stats.isLoading} empty={!stats.data?.buckets.length} emptyTitle="No charging in this range" height={340}>
                {stats.data ? (
                  <>
                    <ChartHeadline
                      items={[
                        { value: money(tot?.cost, units.currency, { digits: 0 }), caption: 'Total cost' },
                        { value: money(summarize(stats.data.buckets.map((x) => x.cost)).avg, units.currency, { digits: 0 }), caption: `Average ${perBucket(bucket)}` },
                      ]}
                    />
                    <EChart option={costOption(stats.data, bucket, units, t)} height={260} focusOnAxis />
                  </>
                ) : null}
              </ChartCard>
            </div>
            <ChartCard title="AC / DC split" loading={stats.isLoading} empty={!tot || tot.ac_kwh + tot.dc_kwh === 0}>
              {tot ? <AcDcSplit ac={tot.ac_kwh} dc={tot.dc_kwh} free={tot.free_kwh} /> : null}
            </ChartCard>
          </section>
          <section className="grid gap-5 lg:grid-cols-2">
            <LocationsTable stats={stats.data} loading={stats.isLoading} units={units} />
            <ChartCard title="State of charge" subtitle="Where sessions start and end" loading={stats.isLoading} empty={!stats.data?.soc_start_histogram.length}>
              {stats.data ? <EChart option={socOption(stats.data, t)} height={260} focusOnAxis /> : null}
            </ChartCard>
          </section>
        </>
      )}
      <SessionList carId={carId} range={range} units={units} networks={networks.data?.networks} />
    </Reveal>
  )
}

function AcDcSplit({ ac, dc, free }: { ac: number; dc: number; free: number }) {
  const total = ac + dc || 1
  return (
    <div className="flex h-[240px] flex-col justify-center gap-5">
      <div className="flex h-2 overflow-hidden rounded-full bg-sunken">
        <div className="bg-accent transition-[width] duration-500" style={{ width: `${(ac / total) * 100}%` }} />
        <div className="bg-line-strong transition-[width] duration-500" style={{ width: `${(dc / total) * 100}%` }} />
      </div>
      <div className="grid grid-cols-2 gap-3">
        <div className="rounded-lg bg-inset p-4">
          <div className="flex items-center gap-1.5 text-xs text-muted">
            <span className="size-2 rounded-full bg-accent" /> AC
          </div>
          <div className="mt-1 text-xl font-semibold tabular">{num((ac / total) * 100)}%</div>
          <div className="text-xs text-subtle tabular">{fmt.kwh(ac, 0)}</div>
        </div>
        <div className="rounded-lg bg-inset p-4">
          <div className="flex items-center gap-1.5 text-xs text-muted">
            <span className="size-2 rounded-full bg-line-strong" /> DC
          </div>
          <div className="mt-1 text-xl font-semibold tabular">{num((dc / total) * 100)}%</div>
          <div className="text-xs text-subtle tabular">{fmt.kwh(dc, 0)}</div>
        </div>
      </div>
      {free > 0 ? (
        <div className="flex items-center gap-2 text-xs text-muted">
          <Gift className="size-3.5 text-muted" /> {fmt.kwh(free, 0)} free
        </div>
      ) : null}
    </div>
  )
}

function costOption(s: ChargeStats, b: Bucket, u: Units, t: ChartTheme): EChartOption {
  const sym = currencySymbol(u.currency)
  const ac = s.buckets.map((x) => +x.ac_kwh.toFixed(1))
  const dc = s.buckets.map((x) => +x.dc_kwh.toFixed(1))
  const cost = s.buckets.map((x) => (x.cost != null ? +x.cost.toFixed(2) : null))
  const kwh = niceScale(Math.max(0, ...s.buckets.map((x) => x.ac_kwh + x.dc_kwh)), 2)
  const money2 = niceScale(Math.max(0, ...cost.map((c) => c ?? 0)), 2)
  const r = [6, 6, 0, 0]
  // Round only the top of each stack: AC is on top when a bucket has no DC.
  const acData = ac.map((v, i) => ({ value: v, itemStyle: dc[i] > 0 ? undefined : { borderRadius: r } }))
  const dcData = dc.map((v) => ({ value: v, itemStyle: { borderRadius: r } }))
  const avgCost = summarize(cost).avg
  return {
    ...baseOption(t),
    grid: { left: 4, right: 4, top: 28, bottom: 36, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      axisPointer: { type: 'shadow', shadowStyle: tooltipBase(t).axisPointer.shadowStyle },
      formatter: (ps: { dataIndex: number }[]) => {
        const i = ps[0]?.dataIndex ?? 0
        const x = s.buckets[i]
        return tooltipCard(
          t,
          bucketTitle(x.start, b),
          [
            { label: 'Cost', value: x.cost != null ? money(x.cost, u.currency) : '—', color: t.fg },
            { label: 'AC', value: num(x.ac_kwh, 1), unit: 'kWh', color: t.accent },
            { label: 'DC', value: num(x.dc_kwh, 1), unit: 'kWh', color: t.series[2] },
          ],
          deltaVsAvg(x.cost, avgCost)?.replace('avg', 'avg cost'),
        )
      },
    },
    xAxis: { type: 'category', data: bucketAxisLabels(s.buckets.map((x) => x.start), b), ...xaxis(t) },
    yAxis: [
      { type: 'value', name: 'kWh', min: kwh.min, max: kwh.max, interval: kwh.interval, ...axis(t, { axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => compactNumber(v) } }) },
      { type: 'value', name: sym, min: money2.min, max: money2.max, interval: money2.interval, ...axis(t, { splitLine: { show: false }, axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => compactNumber(v) } }) },
    ],
    series: [
      barSeries(t, { name: 'AC', color: t.accent, data: acData, stack: 'e' }),
      barSeries(t, { name: 'DC', color: t.series[2], data: dcData, stack: 'e' }),
      lineSeries(t, { name: 'Cost', color: t.fg, data: cost, yAxisIndex: 1, dots: cost.filter((c) => c != null).length <= 2 }),
    ],
  }
}

function socOption(s: ChargeStats, t: ChartTheme): EChartOption {
  const socs = Array.from({ length: 11 }, (_, i) => i * 10)
  const val = (h: { soc: number; count: number }[], soc: number) => h.find((x) => x.soc === soc)?.count ?? 0
  const start = socs.map((x) => val(s.soc_start_histogram, x))
  const end = socs.map((x) => val(s.soc_end_histogram, x))
  const sc = niceScale(Math.max(1, ...start, ...end), 2)
  return {
    ...baseOption(t),
    grid: { left: 4, right: 4, top: 20, bottom: 36, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      axisPointer: { type: 'shadow', shadowStyle: tooltipBase(t).axisPointer.shadowStyle },
      formatter: (ps: { dataIndex: number }[]) => {
        const i = ps[0]?.dataIndex ?? 0
        return tooltipCard(t, `${socs[i]}% battery`, [
          { label: 'Started here', value: num(start[i]), color: t.series[2] },
          { label: 'Ended here', value: num(end[i]), color: t.accent },
        ])
      },
    },
    xAxis: { type: 'category', data: socs.map((x) => `${x}%`), ...xaxis(t) },
    yAxis: { type: 'value', minInterval: 1, min: sc.min, max: Math.max(sc.max, 2), interval: Math.max(1, sc.interval), ...axis(t) },
    series: [
      barSeries(t, { name: 'Start', color: t.series[2], data: start, extra: { barWidth: '30%', barGap: '20%' } }),
      barSeries(t, { name: 'End', color: t.accent, data: end, extra: { barWidth: '30%' } }),
    ],
  }
}

function LocationsTable({ stats, loading, units }: { stats: ChargeStats | undefined; loading: boolean; units: Units }) {
  const rows = stats?.by_location ?? []
  const max = Math.max(1, ...rows.map((r) => r.energy_added_kwh))
  return (
    <Card data-reveal>
      <CardHeader title="Top locations" icon={<MapPin />} />
      <CardBody className="pt-1">
        {loading ? (
          <Skeleton className="h-[240px]" />
        ) : !rows.length ? (
          <EmptyState title="No sessions in this range" />
        ) : (
          <div className="-mx-1 max-h-[300px] overflow-y-auto">
            <table className="w-full text-sm">
              <thead className="sticky top-0 bg-elev text-left text-[11px] uppercase tracking-wide text-subtle">
                <tr>
                  <th className="px-1 py-2 font-medium">Location</th>
                  <th className="px-1 py-2 text-right font-medium">kWh</th>
                  <th className="px-1 py-2 text-right font-medium">Cost</th>
                  <th className="px-1 py-2 text-right font-medium">/kWh</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {rows.map((r) => (
                  <tr key={`${r.geofence_id}-${r.name}`}>
                    <td className="max-w-0 px-1 py-2">
                      <div className="truncate font-medium">{r.name}</div>
                      <div className="mt-1 h-1 rounded-full bg-sunken">
                        <div className="h-1 rounded-full bg-accent" style={{ width: `${(r.energy_added_kwh / max) * 100}%` }} />
                      </div>
                      <div className="mt-0.5 text-[11px] text-subtle">{r.sessions} sessions</div>
                    </td>
                    <td className="px-1 py-2 text-right tabular">{num(r.energy_added_kwh)}</td>
                    <td className="px-1 py-2 text-right tabular">{money(r.cost, units.currency, { digits: 0 })}</td>
                    <td className="px-1 py-2 text-right tabular text-muted">{r.cost_per_kwh != null ? money(r.cost_per_kwh, units.currency, { digits: 2 }) : '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </CardBody>
    </Card>
  )
}
