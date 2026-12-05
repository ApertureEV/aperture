import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { ArrowLeft, EvStation } from 'iconoir-react'
import { useChargingNetworks, useNetworkCurve } from '@/api/queries'
import type { Bucket, ChargingNetworks, NetworkCurve, NetworkStats } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { PageHeader } from '@/components/common/PageHeader'
import { BucketTabs, PresetTabs, defaultBucket } from '@/components/common/RangeControls'
import { SessionList } from '@/components/charging/SessionList'
import { NetworkCompare } from '@/components/charging/Networks'
import { EChart, axis, xaxis, baseOption, barSeries, lineSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { ChartCard, ChartHeadline } from '@/components/charts/ChartCard'
import { bucketAxisLabels, bucketTitle, compactNumber, niceScale, perBucket, tooltipBase, withAlpha } from '@/components/charts/theme'
import { currencySymbol, dateTime, duration, fmt, money, moneyPerKwh, num, shortDate } from '@/lib/format'
import { presetRange, type RangePreset } from '@/lib/utils'
import type { Units } from '@/lib/units'

export const Route = createFileRoute('/charging/networks/$key')({ component: NetworkPage })

/** "electrify_america" → "Electrify America" until the data names it. */
const titleOf = (key: string) => key.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase())

function NetworkPage() {
  const { key } = Route.useParams()
  const { carId, units } = useApp()
  const [preset, setPreset] = useState<RangePreset>('1y')
  const [bucket, setBucket] = useState<Bucket>('month')
  const range = useMemo(() => presetRange(preset), [preset])
  const all = useChargingNetworks(carId, { ...range, bucket })
  const curve = useNetworkCurve(carId, key, range)
  const n = all.data?.networks.find((x) => x.key === key)
  const name = n?.name ?? curve.data?.name ?? titleOf(key)
  const loading = all.isLoading

  return (
    <Reveal className="space-y-12" deps={[carId, key]}>
      <div className="space-y-3">
        <div data-reveal>
          <Link to="/charging" className="inline-flex items-center gap-0.5 text-[15px] text-link hover:underline">
            <ArrowLeft className="size-4" /> Charging
          </Link>
        </div>
        <PageHeader
          eyebrow="Charging network"
          title={name}
          subtitle={n ? `${n.kind === 'dc' ? 'DC fast charging' : 'AC charging'} · ${n.sessions} ${n.sessions === 1 ? 'session' : 'sessions'} since ${shortDate(n.first_date)}` : 'Every session on this network'}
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
      </div>
      {all.isError ? (
        <Card>
          <ErrorState error={all.error} onRetry={() => all.refetch()} />
        </Card>
      ) : !loading && !n ? (
        <Card data-reveal>
          <EmptyState icon={<EvStation />} title={`No ${name} sessions in this range`} hint="Try a wider date range." />
        </Card>
      ) : (
        <>
          <Tiles n={n} loading={loading} units={units} />
          <CurveCard curve={curve.data} loading={curve.isLoading} error={curve.isError ? curve.error : null} onRetry={() => curve.refetch()} units={units} />
          <section className="grid gap-5 lg:grid-cols-2">
            <SpendCard data={all.data} keyName={key} bucket={bucket} loading={loading} units={units} />
            <TrendCard curve={curve.data} loading={curve.isLoading} units={units} />
          </section>
          <section className="grid gap-5 lg:grid-cols-3">
            <div className="min-w-0 lg:col-span-2">
              <StationsCard n={n} loading={loading} units={units} />
            </div>
            <NetworkCompare data={all.data} loading={loading} currency={units.currency} highlight={key} />
          </section>
        </>
      )}
      <SessionList carId={carId} range={range} units={units} network={key} />
    </Reveal>
  )
}

function Tiles({ n, loading, units }: { n: NetworkStats | undefined; loading: boolean; units: Units }) {
  const c = units.currency
  return (
    <section className="grid grid-cols-2 gap-5 lg:grid-cols-4">
      <StatTile label="Total spent" loading={loading} value={n?.cost} format={(v) => money(v, c, { digits: 0 })} sub={n ? (n.free_sessions ? `${n.free_sessions} free ${n.free_sessions === 1 ? 'session' : 'sessions'}` : `${n.priced_sessions} priced sessions`) : undefined} />
      <StatTile label="Cost / kWh" loading={loading} value={n?.cost_per_kwh} format={(v) => money(v, c, { digits: 3 })} unit="/kWh" />
      <StatTile label="Cost / session" loading={loading} value={n?.cost_per_session} format={(v) => money(v, c, { digits: 2 })} />
      <StatTile label="Sessions" loading={loading} value={n?.sessions} format={(v) => num(v)} sub={n?.avg_duration_min != null ? `${duration(n.avg_duration_min)} on average` : undefined} />
      <StatTile label="Energy added" loading={loading} value={n?.energy_added_kwh} format={(v) => num(v)} unit="kWh" sub={n?.avg_energy_kwh != null ? `${fmt.kwh(n.avg_energy_kwh, 0)} per session` : undefined} />
      <StatTile label="Average power" loading={loading} value={n?.avg_power_kw} format={(v) => num(v)} unit="kW" sub={n?.power_max_kw != null ? `${fmt.kw(n.power_max_kw)} max` : undefined} />
      <StatTile label="Time charging" loading={loading} value={n?.duration_min} format={(v) => duration(v)} className="col-span-2 lg:col-span-1" />
      <StatTile
        label="Average state of charge"
        loading={loading}
        value={n?.avg_soc_end}
        format={(v) => `${n?.avg_soc_start != null ? `${num(n.avg_soc_start)} → ` : ''}${num(v)}`}
        unit="%"
        className="col-span-2 lg:col-span-1"
      />
    </section>
  )
}

// ---------------------------------------------------------------- charging curve

function CurveCard({ curve, loading, error, onRetry, units }: { curve: NetworkCurve | undefined; loading: boolean; error: unknown; onRetry: () => void; units: Units }) {
  const t = useChartTheme()
  const option = useMemo(() => (curve ? curveOption(curve, t, units) : null), [curve, t, units])
  const peak = curve?.typical.reduce<{ soc: number; power_kw: number } | null>((m, x) => (!m || x.power_kw > m.power_kw ? x : m), null)
  const at50 = curve?.typical.reduce<{ soc: number; power_kw: number } | null>((m, x) => (!m || Math.abs(x.soc - 50) < Math.abs(m.soc - 50) ? x : m), null)
  const empty = !curve || (!curve.typical.length && !curve.sessions.some((s) => s.points.length))
  return (
    <Card data-reveal className="min-w-0">
      <CardHeader eyebrow="Charging curve" title="Power by state of charge" subtitle="Every session, newest brightest, with the typical curve" />
      <CardBody className="pt-1">
        {error ? (
          <ErrorState error={error} onRetry={onRetry} />
        ) : loading ? (
          <Skeleton className="h-[380px]" />
        ) : empty ? (
          <div className="grid h-[380px] place-items-center">
            <EmptyState title="No charging samples in this range" hint="Try a wider date range." className="py-0" />
          </div>
        ) : (
          <>
            <ChartHeadline
              items={[
                { value: num(peak?.power_kw), unit: 'kW', caption: peak ? `Typical peak, at ${peak.soc}%` : 'Typical peak' },
                { value: num(at50?.power_kw), unit: 'kW', caption: at50 ? `Typical at ${at50.soc}%` : 'Typical at 50%' },
                { value: num(curve.sessions.length), caption: curve.sessions.length >= 40 ? 'Newest sessions shown' : 'Sessions shown' },
              ]}
            />
            <EChart option={option!} height={380} ariaLabel="Charging power against state of charge for each session" />
            <div className="mt-3 flex flex-wrap items-center gap-x-6 gap-y-2 text-xs text-muted">
              <span className="inline-flex items-center gap-2">
                <span className="h-0.5 w-10 rounded-full" style={{ background: `linear-gradient(90deg, ${withAlpha(t.accent, 0.15)}, ${t.accent})` }} />
                Older → newest
              </span>
              <span className="inline-flex items-center gap-2">
                <span className="h-[3px] w-6 rounded-full bg-fg" />
                Typical (median)
              </span>
            </div>
          </>
        )}
      </CardBody>
    </Card>
  )
}

function curveOption(c: NetworkCurve, t: ChartTheme, u: Units): EChartOption {
  // Oldest first so the newest session draws on top.
  const sessions = [...c.sessions].reverse()
  const n = sessions.length
  const maxKw = Math.max(10, ...c.typical.map((x) => x.power_kw), ...sessions.flatMap((s) => s.points.map((p) => p[1])))
  const y = niceScale(maxKw, 3)
  const hidden = { opacity: 0 }
  const sessionSeries = sessions.map((s, i) => {
    const age = n <= 1 ? 0 : (n - 1 - i) / (n - 1) // 0 newest … 1 oldest
    const newest = i === n - 1
    return lineSeries(t, {
      name: `session-${s.charge_id}`,
      color: newest ? t.accent : withAlpha(t.accent, 0.55 - 0.45 * age),
      width: newest ? 2 : 1.25,
      data: s.points,
      extra: {
        z: newest ? 4 : 2,
        showSymbol: true,
        symbolSize: 7,
        itemStyle: { color: t.accent, borderColor: t.tooltipBg, borderWidth: 2, ...hidden },
        emphasis: { focus: 'series', blurScope: 'coordinateSystem', scale: 1, lineStyle: { width: 2.5, color: t.accent }, itemStyle: { opacity: 1 } },
        blur: { lineStyle: { opacity: 0.12 }, itemStyle: hidden },
        animationDuration: 600,
      },
    })
  })
  const typical = lineSeries(t, {
    name: 'Typical',
    color: t.fg,
    width: 3,
    data: c.typical.map((x) => [x.soc, x.power_kw]),
    extra: {
      z: 5,
      showSymbol: true,
      symbolSize: 8,
      itemStyle: { color: t.fg, borderColor: t.tooltipBg, borderWidth: 2, ...hidden },
      emphasis: { focus: 'series', blurScope: 'coordinateSystem', scale: 1, itemStyle: { opacity: 1 } },
      blur: { lineStyle: { opacity: 0.3 }, itemStyle: hidden },
    },
  })
  return {
    ...baseOption(t),
    legend: { show: false },
    grid: { left: 4, right: 12, top: 28, bottom: 8, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      trigger: 'item',
      formatter: (p: { seriesIndex: number; dataIndex: number; value: [number, number] }) => {
        const [soc, kw] = p.value
        if (p.seriesIndex >= n) {
          const x = c.typical[p.dataIndex]
          return tooltipCard(t, `Typical at ${soc}%`, [{ value: num(kw), unit: 'kW' }], x ? `median of ${x.sessions} ${x.sessions === 1 ? 'session' : 'sessions'}` : null)
        }
        const s = sessions[p.seriesIndex]
        return tooltipCard(
          t,
          dateTime(s.start_date),
          [
            { label: `At ${soc}%`, value: num(kw), unit: 'kW', color: t.accent },
            { label: 'Station', value: s.station },
            { label: 'Battery', value: `${fmt.pct(s.soc_start)} → ${fmt.pct(s.soc_end)}` },
            { label: 'Outside', value: fmt.temp(s.outside_temp_avg, u) },
          ],
          s.power_max_kw != null ? `peak ${fmt.kw(s.power_max_kw)} · ${fmt.kwh(s.energy_added_kwh)} added` : null,
        )
      },
    },
    xAxis: { type: 'value', min: 0, max: 100, interval: 20, ...xaxis(t, { axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => `${v}%` } }) },
    yAxis: { type: 'value', name: 'kW', min: 0, max: y.max, interval: y.interval, ...axis(t) },
    series: [...sessionSeries, typical],
  }
}

// ---------------------------------------------------------------- spend and trend

function SpendCard({ data, keyName, bucket, loading, units }: { data: ChargingNetworks | undefined; keyName: string; bucket: Bucket; loading: boolean; units: Units }) {
  const t = useChartTheme()
  const rows = useMemo(
    () => (data?.buckets ?? []).flatMap((b) => b.networks.filter((x) => x.key === keyName).map((x) => ({ start: b.start, ...x }))),
    [data, keyName],
  )
  const priced = rows.some((r) => r.cost != null && r.cost > 0)
  const option = useMemo(() => spendOption(rows, bucket, priced, units, t), [rows, bucket, priced, units, t])
  const total = rows.reduce((a, r) => a + (priced ? (r.cost ?? 0) : r.energy_added_kwh), 0)
  return (
    <ChartCard title="Spend over time" subtitle={priced ? `Cost (bars) and energy (line) ${perBucket(bucket)}` : `Energy added ${perBucket(bucket)}`} loading={loading} empty={!rows.length} emptyTitle="No sessions in this range" height={300}>
      <ChartHeadline items={[{ value: priced ? money(total, units.currency, { digits: 0 }) : num(total), unit: priced ? undefined : 'kWh', caption: priced ? 'Spent in this range' : 'Added in this range' }]} />
      <EChart option={option} height={240} focusOnAxis />
    </ChartCard>
  )
}

function spendOption(rows: { start: string; sessions: number; energy_added_kwh: number; cost: number | null }[], b: Bucket, priced: boolean, u: Units, t: ChartTheme): EChartOption {
  const cost = rows.map((r) => (r.cost != null ? +r.cost.toFixed(2) : null))
  const kwh = rows.map((r) => +r.energy_added_kwh.toFixed(1))
  const main = priced ? cost : kwh
  const ms = niceScale(Math.max(0, ...main.map((v) => v ?? 0)), 2)
  const ks = niceScale(Math.max(0, ...kwh), 2)
  return {
    ...baseOption(t),
    grid: { left: 4, right: 4, top: 28, bottom: 36, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      axisPointer: { type: 'shadow', shadowStyle: tooltipBase(t).axisPointer.shadowStyle },
      formatter: (ps: { dataIndex: number }[]) => {
        const r = rows[ps[0]?.dataIndex ?? 0]
        return tooltipCard(t, bucketTitle(r.start, b), [
          { label: 'Cost', value: r.cost != null ? money(r.cost, u.currency) : '—', color: t.accent },
          { label: 'Energy', value: num(r.energy_added_kwh, 1), unit: 'kWh', color: t.series[1] },
          { label: 'Sessions', value: num(r.sessions) },
        ])
      },
    },
    xAxis: { type: 'category', data: bucketAxisLabels(rows.map((r) => r.start), b), ...xaxis(t) },
    yAxis: [
      { type: 'value', name: priced ? currencySymbol(u.currency) : 'kWh', min: ms.min, max: ms.max, interval: ms.interval, ...axis(t, { axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => compactNumber(v) } }) },
      ...(priced ? [{ type: 'value', name: 'kWh', min: ks.min, max: ks.max, interval: ks.interval, ...axis(t, { splitLine: { show: false }, axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => compactNumber(v) } }) }] : []),
    ],
    series: [
      barSeries(t, { name: priced ? 'Cost' : 'Energy', color: t.accent, data: main }),
      ...(priced ? [lineSeries(t, { name: 'Energy', color: t.series[1], data: kwh, yAxisIndex: 1, dots: rows.length <= 2 })] : []),
    ],
  }
}

function TrendCard({ curve, loading, units }: { curve: NetworkCurve | undefined; loading: boolean; units: Units }) {
  const t = useChartTheme()
  const option = useMemo(() => trendOption(curve?.trend ?? [], units, t), [curve, units, t])
  const rows = curve?.trend ?? []
  return (
    <ChartCard title="Curve over time" subtitle="Average and peak power, and price per kWh, by month" loading={loading} empty={!rows.length} emptyTitle="No sessions in this range" height={300}>
      <EChart option={option} height={300} />
    </ChartCard>
  )
}

function trendOption(rows: NetworkCurve['trend'], u: Units, t: ChartTheme): EChartOption {
  const avg = rows.map((r) => r.avg_power_kw)
  const max = rows.map((r) => r.power_max_kw)
  const price = rows.map((r) => r.cost_per_kwh)
  const ks = niceScale(Math.max(1, ...max.map((v) => v ?? 0), ...avg.map((v) => v ?? 0)), 2)
  const ps = niceScale(Math.max(0.1, ...price.map((v) => v ?? 0)), 2)
  const dots = rows.length <= 3
  const hasPrice = price.some((p) => p != null)
  const base = baseOption(t)
  return {
    ...base,
    grid: { left: 4, right: 4, top: 28, bottom: 36, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      formatter: (p: { dataIndex: number }[]) => {
        const r = rows[p[0]?.dataIndex ?? 0]
        return tooltipCard(
          t,
          bucketTitle(r.start, 'month'),
          [
            { label: 'Average', value: num(r.avg_power_kw), unit: 'kW', color: t.accent },
            { label: 'Peak', value: num(r.power_max_kw), unit: 'kW', color: t.series[1] },
            ...(hasPrice ? [{ label: 'Price', value: r.cost_per_kwh != null ? moneyPerKwh(r.cost_per_kwh, u.currency) : '—', color: t.fg }] : []),
          ],
          `${r.sessions} ${r.sessions === 1 ? 'session' : 'sessions'}`,
        )
      },
    },
    xAxis: { type: 'category', data: bucketAxisLabels(rows.map((r) => r.start), 'month'), ...xaxis(t) },
    yAxis: [
      { type: 'value', name: 'kW', min: 0, max: ks.max, interval: ks.interval, ...axis(t) },
      ...(hasPrice ? [{ type: 'value', name: `${currencySymbol(u.currency)}/kWh`, min: 0, max: ps.max, interval: ps.interval, ...axis(t, { splitLine: { show: false }, axisLabel: { color: t.subtle, fontSize: 12, margin: 10, formatter: (v: number) => v.toFixed(2) } }) }] : []),
    ],
    series: [
      lineSeries(t, { name: 'Average kW', color: t.accent, data: avg, area: true, dots }),
      lineSeries(t, { name: 'Peak kW', color: t.series[1], data: max, dots }),
      ...(hasPrice ? [lineSeries(t, { name: 'Price / kWh', color: t.fg, data: price, yAxisIndex: 1, dots, width: 1.5, extra: { lineStyle: { color: t.fg, width: 1.5, type: [4, 4], cap: 'round' } } })] : []),
    ],
  }
}

// ---------------------------------------------------------------- stations

function StationsCard({ n, loading, units }: { n: NetworkStats | undefined; loading: boolean; units: Units }) {
  const rows = n?.stations ?? []
  const max = Math.max(1, ...rows.map((r) => r.sessions))
  const c = units.currency
  return (
    <Card data-reveal className="min-w-0">
      <CardHeader title="Stations" subtitle={rows.length ? `${rows.length} ${rows.length === 1 ? 'station' : 'stations'}, most visited first` : undefined} />
      <CardBody className="pt-1">
        {loading ? (
          <Skeleton className="h-[240px]" />
        ) : !rows.length ? (
          <EmptyState title="No stations in this range" />
        ) : (
          <div className="-mx-1">
            <table className="w-full table-fixed text-sm">
              <thead className="text-left text-[11px] uppercase tracking-wide text-subtle">
                <tr>
                  <th className="px-1 py-2 font-medium">Station</th>
                  <th className="w-12 px-1 py-2 text-right font-medium">kWh</th>
                  <th className="w-14 px-1 py-2 text-right font-medium">Cost</th>
                  <th className="hidden w-16 px-1 py-2 text-right font-medium sm:table-cell">/kWh</th>
                  <th className="hidden w-20 px-1 py-2 text-right font-medium md:table-cell">Time</th>
                  <th className="hidden w-24 px-1 py-2 text-right font-medium md:table-cell">Avg / max</th>
                  <th className="hidden w-24 px-1 py-2 text-right font-medium lg:table-cell">Last visit</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {rows.map((r) => (
                  <tr key={`${r.geofence_id}-${r.name}`}>
                    <td className="px-1 py-2.5">
                      <div className="truncate font-medium">{r.name}</div>
                      <div className="mt-1 h-1 rounded-full bg-sunken">
                        <div className="h-1 rounded-full bg-accent" style={{ width: `${(r.sessions / max) * 100}%` }} />
                      </div>
                      <div className="mt-0.5 truncate text-[11px] text-subtle tabular">
                        {r.sessions} {r.sessions === 1 ? 'session' : 'sessions'}
                        <span className="md:hidden"> · {fmt.kw(r.avg_power_kw)} avg · {fmt.kw(r.power_max_kw)} max</span>
                        <span className="lg:hidden"> · {shortDate(r.last_date)}</span>
                      </div>
                    </td>
                    <td className="px-1 py-2.5 text-right tabular">{num(r.energy_added_kwh)}</td>
                    <td className="px-1 py-2.5 text-right tabular">{r.cost === 0 ? <span className="text-ok">Free</span> : money(r.cost, c, { digits: 0 })}</td>
                    <td className="hidden px-1 py-2.5 text-right tabular text-muted sm:table-cell">{r.cost_per_kwh != null ? money(r.cost_per_kwh, c, { digits: 2 }) : '—'}</td>
                    <td className="hidden px-1 py-2.5 text-right tabular text-muted md:table-cell">{duration(r.duration_min)}</td>
                    <td className="hidden px-1 py-2.5 text-right tabular text-muted md:table-cell">
                      {num(r.avg_power_kw)} / {num(r.power_max_kw)}
                    </td>
                    <td className="hidden px-1 py-2.5 text-right tabular text-muted lg:table-cell">{shortDate(r.last_date)}</td>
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
