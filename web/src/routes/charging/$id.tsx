import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { ArrowLeft, BatteryCharging, Check, Clock, DashboardSpeed, EditPencil, Flash, NavArrowRight, Percentage, TemperatureHigh, Xmark } from 'iconoir-react'
import { useCharge, useUpdateChargeCost } from '@/api/queries'
import type { ChargeDetail, ChargePoint } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { SuggestionTile } from '@/components/charging/PriceSuggestion'
import { CostBreakdownCard } from '@/components/charging/CostBreakdown'
import { TeslaBillCard } from '@/components/charging/TeslaBill'
import { costSourceLabel } from '@/lib/dcfc'
import { networkLink } from '@/lib/networks'
import { EChart, axis, xaxis, baseOption, lineSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { insideZoom, tooltipBase } from '@/components/charts/theme'
import { currencySymbol, dateTime, duration, fmt, money, moneyPerKwh, num, placeName } from '@/lib/format'
import { type Units } from '@/lib/units'
import { useViewOnly } from '@/components/common/ViewOnly'

export const Route = createFileRoute('/charging/$id')({ component: ChargePage })

function ChargePage() {
  const { id } = Route.useParams()
  const q = useCharge(Number(id))
  const { units } = useApp()
  if (q.isError) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const c = q.data
  return (
    <Reveal className="space-y-12" deps={[id, !!c]}>
      <div data-reveal>
        <Link to="/charging" className="inline-flex items-center gap-0.5 text-[15px] text-link hover:underline">
          <ArrowLeft className="size-4" /> Charging
        </Link>
        <div className="mt-3 min-w-0">
          {c ? (
            <>
              <div className="mb-2 text-xs font-semibold uppercase tracking-[0.02em] text-muted">
                {dateTime(c.start_date)} · {duration(c.duration_min)}
                {c.fast_charger_brand ? ` · ${c.fast_charger_brand}` : ''}
              </div>
              <h1 className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-[32px] font-semibold leading-tight tracking-[-0.02em] md:text-[44px]">
                <span className="min-w-0 break-words">{placeName(c.place)}</span>
                {c.kind ? <Badge tone="neutral">{c.kind.toUpperCase()}</Badge> : null}
              </h1>
              {networkLink(c.network) ? (
                <Link to="/charging/networks/$key" params={{ key: c.network.key }} className="mt-2 inline-flex items-center gap-0.5 text-[15px] text-link hover:underline">
                  {c.network.name} <NavArrowRight className="size-4" />
                </Link>
              ) : null}
            </>
          ) : (
            <Skeleton className="h-12 w-72" />
          )}
        </div>
      </div>
      {c ? <ChargeBody c={c} units={units} /> : <Skeleton className="h-[420px] rounded-2xl" />}
    </Reveal>
  )
}

function ChargeBody({ c, units }: { c: ChargeDetail; units: Units }) {
  const t = useChartTheme()
  const option = useMemo(() => curveOption(c.samples, t), [c.samples, t])
  return (
    <>
      <div className="grid gap-5 lg:grid-cols-[1fr_360px] lg:items-start">
        <section className="grid grid-cols-2 gap-3 sm:gap-5 md:grid-cols-3">
          <StatTile label="Energy added" icon={<BatteryCharging />} value={c.energy_added_kwh} format={(v) => num(v, 1)} unit="kWh" glow="var(--charge)" sub={c.energy_used_kwh != null ? `${fmt.kwh(c.energy_used_kwh)} drawn` : undefined} />
          <StatTile label="Charger efficiency" icon={<Percentage />} value={c.charger_efficiency != null ? c.charger_efficiency * 100 : null} format={(v) => `${num(v)}%`} />
          <StatTile label="Peak power" icon={<Flash />} value={c.power_max_kw} format={(v) => num(v)} unit="kW" glow="var(--dc)" />
          <StatTile label="Battery" icon={<DashboardSpeed />} value={c.end_battery_level} format={(v) => `${num(v)}%`} sub={`from ${fmt.pct(c.start_battery_level)} · +${fmt.dist(c.end_range_km != null && c.start_range_km != null ? c.end_range_km - c.start_range_km : null, units)}`} />
          <StatTile label="Duration" icon={<Clock />} value={c.duration_min} format={(v) => duration(v)} />
          <StatTile label="Outside" icon={<TemperatureHigh />} value={c.outside_temp_avg} format={(v) => fmt.temp(v, units)} />
        </section>
        <div className="flex flex-col gap-5">
          <CostEditor c={c} units={units} />
          <TeslaBillCard c={c} currency={units.currency} />
          <CostBreakdownCard c={c} currency={units.currency} />
          <SuggestionTile c={c} currency={units.currency} />
        </div>
      </div>
      <Card data-reveal>
        <CardHeader eyebrow="Charging curve" title="Power and charge over time" />
        <CardBody className="pt-1">
          {c.samples.length > 1 ? (
            <EChart option={option} height={400} />
          ) : (
            <EmptyState title="No samples for this session" />
          )}
        </CardBody>
      </Card>
    </>
  )
}

function CostEditor({ c, units }: { c: ChargeDetail; units: Units }) {
  const m = useUpdateChargeCost(c.id)
  const viewOnly = useViewOnly()
  const [editingState, setEditing] = useState(false)
  // View-only mode: the cost is shown, never edited.
  const editing = editingState && !viewOnly
  const [value, setValue] = useState('')
  const parsed = value.trim() === '' ? null : Number(value.replace(',', '.'))
  const invalid = parsed !== null && (!Number.isFinite(parsed) || parsed < 0)
  const save = () => {
    if (invalid) return
    m.mutate(parsed, { onSuccess: () => setEditing(false) })
  }
  return (
    <Card data-reveal className="flex flex-col">
      <CardHeader eyebrow="Cost" title="This session" action={!editing && !viewOnly ? <Button variant="ghost" size="sm" onClick={() => { setValue(c.cost != null ? String(c.cost) : ''); setEditing(true) }}><EditPencil /> Edit</Button> : null} />
      <CardBody className="flex flex-1 flex-col justify-between gap-4">
        {!editing ? (
          <div>
            <div className="text-[48px] font-semibold leading-none tracking-[-0.03em] tabular">{c.cost === 0 ? <span className="text-ok">Free</span> : money(c.cost, units.currency)}</div>
            <div className="mt-1 text-sm text-muted">{c.cost_per_kwh != null ? moneyPerKwh(c.cost_per_kwh, units.currency) : 'No cost recorded'}</div>
            {costSourceLabel(c.cost_source) ? <div className="mt-1 text-xs text-subtle">{costSourceLabel(c.cost_source)}</div> : null}
          </div>
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault()
              save()
            }}
            className="space-y-3"
          >
            <div className="relative">
              <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-sm text-muted">{currencySymbol(units.currency)}</span>
              <Input autoFocus inputMode="decimal" aria-label="Cost" placeholder="Empty = unknown" value={value} onChange={(e) => setValue(e.target.value)} className="pl-9 font-mono text-lg" aria-invalid={invalid} />
            </div>
            {invalid ? <div className="text-xs text-danger">Enter a positive number, or leave empty.</div> : null}
            {parsed != null && !invalid && c.energy_added_kwh ? <div className="text-xs text-muted">≈ {moneyPerKwh(parsed / Math.max(c.energy_added_kwh, c.energy_used_kwh ?? 0), units.currency)}</div> : null}
            {m.isError ? <div className="text-xs text-danger">{(m.error as Error).message}</div> : null}
            <div className="flex gap-2">
              <Button type="submit" size="sm" disabled={invalid || m.isPending}>
                <Check /> {m.isPending ? 'Saving…' : 'Save'}
              </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => setEditing(false)}>
                <Xmark /> Cancel
              </Button>
              <Button type="button" variant="ghost" size="sm" className="ml-auto" onClick={() => setValue('0')}>
                Mark free
              </Button>
            </div>
          </form>
        )}
        <div className="text-xs text-subtle">Changing the cost here only affects this session. Use Geofences to set a location’s tariff.</div>
      </CardBody>
    </Card>
  )
}

function curveOption(samples: ChargePoint[], t: ChartTheme): EChartOption {
  const base = baseOption(t)
  const series = (name: string, idx: number, yAxisIndex: number, color: string, area = false) =>
    lineSeries(t, { name, color, yAxisIndex, area, sample: true, data: samples.map((s) => [s[0], s[idx]]) })
  return {
    ...base,
    grid: { left: 4, right: 4, top: 28, bottom: 36, containLabel: true },
    legend: { ...(base.legend as object), selected: { 'Voltage (V)': false, 'Current (A)': false } },
    tooltip: {
      ...tooltipBase(t),
      formatter: (ps: { seriesName: string; color: string; value: [number, number | null] }[]) =>
        tooltipCard(
          t,
          new Date(ps[0]?.value[0] ?? 0).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }),
          ps.filter((p) => p.value[1] != null).map((p) => {
            const m = /^(.*) \((.*)\)$/.exec(p.seriesName)
            return { label: m?.[1] ?? p.seriesName, value: num(p.value[1]), unit: m?.[2], color: p.color }
          }),
        ),
    },
    dataZoom: [insideZoom()],
    xAxis: { type: 'time', ...xaxis(t) },
    yAxis: [
      { type: 'value', name: 'kW', ...axis(t) },
      { type: 'value', name: '%', min: 0, max: 100, interval: 50, ...axis(t, { splitLine: { show: false } }) },
      { type: 'value', name: 'V', show: false, scale: true },
      { type: 'value', name: 'A', show: false, scale: true },
    ],
    series: [series('Power (kW)', 2, 0, t.accent, true), series('SoC (%)', 1, 1, t.muted), series('Voltage (V)', 3, 2, t.series[2]), series('Current (A)', 4, 3, t.regen)],
  }
}
