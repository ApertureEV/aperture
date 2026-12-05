import { Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { NavArrowRight } from 'iconoir-react'
import type { ChargingNetworks, NetworkKey, NetworkStats } from '@/api/types'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState } from '@/components/ui/states'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { ChartCard } from '@/components/charts/ChartCard'
import { EChart, axis, baseOption, barSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { tooltipBase } from '@/components/charts/theme'
import { duration, fmt, money, moneyPerKwh, num } from '@/lib/format'
import { networkLink } from '@/lib/networks'

/** Share of the window's spend when anything was paid, else of the energy added. */
function share(n: NetworkStats, byCost: boolean): number {
  return (byCost ? n.share_cost : n.share_energy) ?? 0
}

/** One row per network: name, share bar and the key numbers; each opens the network's page. */
export function NetworksCard({ data, loading, currency }: { data: ChargingNetworks | undefined; loading: boolean; currency: string }) {
  const rows = data?.networks ?? []
  const byCost = (data?.totals.cost ?? 0) > 0
  return (
    <Card data-reveal className="min-w-0">
      <CardHeader title="Networks" subtitle={byCost ? 'Where your charging money goes' : 'Where your energy comes from'} />
      <CardBody className="px-2 pt-3 sm:px-3">
        {loading ? (
          <div className="space-y-2 p-2">
            {Array.from({ length: 3 }).map((_, i) => (
              <Skeleton key={i} className="h-16" />
            ))}
          </div>
        ) : !rows.length ? (
          <EmptyState title="No charging in this range" hint="Try a wider date range." />
        ) : (
          <>
            <div className="hidden grid-cols-[minmax(0,1fr)_repeat(5,5rem)_16px] gap-4 px-3 pb-2 text-[11px] font-medium uppercase tracking-wide text-subtle md:grid">
              <span>Network</span>
              <span className="text-right">Spent</span>
              <span className="text-right">Per kWh</span>
              <span className="text-right">Energy</span>
              <span className="text-right">Time</span>
              <span className="text-right">Avg power</span>
              <span />
            </div>
            <ul className="divide-y divide-line">
              {rows.map((n) => (
                <NetworkRow key={n.key} n={n} byCost={byCost} currency={currency} />
              ))}
            </ul>
          </>
        )}
      </CardBody>
    </Card>
  )
}

function NetworkRow({ n, byCost, currency }: { n: NetworkStats; byCost: boolean; currency: string }) {
  const pct = share(n, byCost)
  const spent = n.cost === 0 ? 'Free' : money(n.cost, currency, { digits: 0 })
  const body = (
    <>
      <div className="min-w-0">
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate text-[17px] font-semibold tracking-[-0.01em]">{n.name}</span>
          <Badge tone="neutral" className="shrink-0">
            {n.kind.toUpperCase()}
          </Badge>
          <span className="ml-auto shrink-0 text-[17px] font-semibold tabular md:hidden">{spent}</span>
        </div>
        <div className="mt-2 h-1 overflow-hidden rounded-full bg-sunken">
          <div className="h-1 rounded-full bg-accent transition-[width] duration-500" style={{ width: `${Math.max(pct * 100, 1)}%` }} />
        </div>
        <div className="mt-1.5 flex flex-wrap gap-x-3 text-xs text-subtle tabular">
          <span>
            {n.sessions} {n.sessions === 1 ? 'session' : 'sessions'}
          </span>
          <span>
            {num(pct * 100)}% of {byCost ? 'spend' : 'energy'}
          </span>
          <span className="md:hidden">{n.cost_per_kwh != null ? moneyPerKwh(n.cost_per_kwh, currency) : null}</span>
          <span className="md:hidden">{fmt.kwh(n.energy_added_kwh, 0)}</span>
          <span className="md:hidden">{duration(n.duration_min)}</span>
          <span className="md:hidden">{n.avg_power_kw != null ? `${fmt.kw(n.avg_power_kw)} avg` : null}</span>
        </div>
      </div>
      <span className="hidden text-right text-[17px] font-semibold tabular md:block">{spent}</span>
      <span className="hidden whitespace-nowrap text-right tabular text-muted md:block">{n.cost_per_kwh != null ? money(n.cost_per_kwh, currency, { digits: 2 }) : '—'}</span>
      <span className="hidden whitespace-nowrap text-right tabular text-muted md:block">{fmt.kwh(n.energy_added_kwh, 0)}</span>
      <span className="hidden whitespace-nowrap text-right tabular text-muted md:block">{duration(n.duration_min)}</span>
      <span className="hidden whitespace-nowrap text-right tabular text-muted md:block">{fmt.kw(n.avg_power_kw)}</span>
      <NavArrowRight className="hidden size-4 text-subtle transition-transform duration-200 group-hover:translate-x-0.5 md:block" />
    </>
  )
  const cls = 'group grid items-center gap-4 rounded-lg px-3 py-4 transition-colors duration-[250ms] md:grid-cols-[minmax(0,1fr)_repeat(5,5rem)_16px]'
  return (
    <li>
      {networkLink(n) ? (
        <Link to="/charging/networks/$key" params={{ key: n.key }} className={`${cls} hover:bg-inset`}>
          {body}
        </Link>
      ) : (
        <div className={cls}>{body}</div>
      )}
    </li>
  )
}

type CompareMetric = 'price' | 'speed'

/** Compact horizontal bars comparing networks by price per kWh or average charging power. */
export function NetworkCompare({
  data,
  loading,
  currency,
  highlight,
  className,
}: {
  data: ChargingNetworks | undefined
  loading: boolean
  currency: string
  /** the network to set apart (its page); the others turn grey */
  highlight?: NetworkKey
  className?: string
}) {
  const t = useChartTheme()
  const [metric, setMetric] = useState<CompareMetric>('price')
  const rows = useMemo(() => {
    const pick = (n: NetworkStats) => (metric === 'price' ? n.cost_per_kwh : n.avg_power_kw)
    return (data?.networks ?? []).filter((n) => pick(n) != null).map((n) => ({ key: n.key, name: n.name, value: pick(n)! }))
  }, [data, metric])
  const option = useMemo(() => compareOption(rows, metric, currency, t, highlight), [rows, metric, currency, t, highlight])
  const height = Math.max(220, rows.length * 52 + 24)
  return (
    <ChartCard
      title="Compare"
      subtitle={metric === 'price' ? 'What a kWh costs on each' : 'Average charging power on each'}
      loading={loading}
      empty={!rows.length}
      emptyTitle={metric === 'price' ? 'No priced sessions in this range' : 'No sessions in this range'}
      height={height}
      className={className}
      action={
        <AnimatedTabs
          size="sm"
          ariaLabel="Compare by"
          value={metric}
          onChange={setMetric}
          options={[
            { value: 'price', label: 'Price' },
            { value: 'speed', label: 'Speed' },
          ]}
        />
      }
    >
      <EChart option={option} height={height} ariaLabel={`Networks compared by ${metric === 'price' ? 'price per kWh' : 'average power'}`} />
    </ChartCard>
  )
}

function compareOption(rows: { key: string; name: string; value: number }[], metric: CompareMetric, currency: string, t: ChartTheme, highlight?: NetworkKey): EChartOption {
  // Category axes draw bottom-up: reverse so the dearest / fastest is on top.
  const sorted = [...rows].sort((a, b) => a.value - b.value)
  const label = (v: number) => (metric === 'price' ? money(v, currency, { digits: 2 }) : `${num(v)} kW`)
  const color = (k: string) => (highlight == null || k === highlight ? t.accent : t.series[2])
  return {
    ...baseOption(t),
    legend: { show: false },
    grid: { left: 4, right: 64, top: 4, bottom: 4, containLabel: true },
    tooltip: {
      ...tooltipBase(t),
      trigger: 'item',
      formatter: (p: { dataIndex: number }) => {
        const r = sorted[p.dataIndex]
        return tooltipCard(t, r.name, [{ value: metric === 'price' ? money(r.value, currency, { digits: 3 }) : num(r.value, 1), unit: metric === 'price' ? '/kWh' : 'kW' }])
      },
    },
    xAxis: { type: 'value', min: 0, show: false },
    yAxis: {
      type: 'category',
      data: sorted.map((r) => r.name),
      ...axis(t, { axisLabel: { color: t.muted, fontSize: 12, margin: 12, width: 120, overflow: 'truncate' } }),
    },
    series: [
      barSeries(t, {
        name: metric,
        color: t.accent,
        data: sorted.map((r) => ({ value: r.value, itemStyle: { color: color(r.key), borderRadius: [0, 6, 6, 0] } })),
        extra: {
          barWidth: 14,
          label: { show: true, position: 'right', distance: 8, color: t.fg, fontSize: 12, fontWeight: 600, formatter: (p: { value: number }) => label(p.value) },
        },
      }),
    ],
  }
}
