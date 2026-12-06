import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { NavArrowRight, Navigator } from 'iconoir-react'
import { useFsdSummary } from '@/api/queries'
import type { FsdSummary } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { ChartCard } from '@/components/charts/ChartCard'
import { PresetTabs } from '@/components/common/RangeControls'
import { EChart, axis, baseOption, useChartTheme, xaxis, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { dateTime, num, shortDate } from '@/lib/format'
import { FSD_NOTE, fsdDistance, pctLabel } from '@/lib/fleet'
import { distance, distanceLabel, type LengthUnit } from '@/lib/units'
import { presetRange, type RangePreset } from '@/lib/utils'

export const Route = createFileRoute('/insights/fsd')({ component: FsdPage })

function FsdPage() {
  const { carId, units } = useApp()
  const [preset, setPreset] = useState<RangePreset>('1y')
  const range = useMemo(() => presetRange(preset), [preset])
  const q = useFsdSummary(carId, range)
  const t = useChartTheme()
  const f = q.data
  const option = useMemo(() => (f?.months.length ? monthsOption(f, units.length, t) : null), [f, units.length, t])

  if (q.isError)
    return (
      <Card>
        <ErrorState error={q.error} onRetry={() => q.refetch()} />
      </Card>
    )
  if (f && !f.available)
    return (
      <Card data-fsd-empty>
        <EmptyState
          icon={<Navigator />}
          title="No FSD miles yet"
          hint={
            <>
              FSD miles need the Teslemetry connection with “FSD miles” turned on. Aperture then records Tesla’s 1-mile FSD counter
              (HW4, firmware 2025.44.25.5 or later). It is an approximation, not FSD engagement state.
            </>
          }
          action={
            <Link to="/settings/$section" params={{ section: 'tesla' }} className="mt-2 text-[15px] text-link hover:underline">
              Set up the Tesla connection
            </Link>
          }
        />
      </Card>
    )

  return (
    <Reveal className="space-y-10" deps={[carId, !!f]}>
      <div className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between" data-reveal data-noprint>
        <p className="max-w-2xl text-[15px] text-muted">
          Approximate miles driven on FSD (Supervised), from Tesla’s 1-mile counter via Teslemetry.
          {f?.first_sample ? ` Recorded since ${shortDate(f.first_sample)}.` : ''}
        </p>
        <PresetTabs value={preset} onChange={setPreset} />
      </div>

      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
        <StatTile label="≈ FSD distance" loading={q.isLoading} value={f ? distance(f.fsd_km, units.length) : null} format={(v) => num(v, 0)} unit={distanceLabel(units.length)} />
        <StatTile label="≈ Share on FSD" loading={q.isLoading} value={f?.pct} format={(v) => num(v, 0)} unit="%" sub={f ? `of ${fsdDistance(f.driven_km, units.length, 0)} driven` : undefined} />
        <StatTile label="Drives with FSD" loading={q.isLoading} value={f ? f.drives.filter((d) => d.fsd_km > 0).length : null} format={(v) => num(v)} sub={f ? (f.covered_drives > f.drives.length ? `of the ${f.drives.length} newest of ${num(f.covered_drives)} covered drives` : `of ${f.covered_drives} covered drives`) : undefined} />
        <StatTile label="Last sample" loading={q.isLoading} value={f?.last_sample ? Date.parse(f.last_sample) : null} format={(v) => shortDate(v)} />
      </section>

      <ChartCard title="≈ FSD per month" subtitle={`${distanceLabel(units.length)} on FSD (bars) and share of distance driven (line)`} loading={q.isLoading} empty={!f?.months.length}>
        {option ? <EChart option={option} height={300} /> : null}
      </ChartCard>

      <DriveTable f={f} loading={q.isLoading} unit={units.length} />

      <p className="max-w-3xl text-[13px] leading-relaxed text-subtle" data-reveal>
        How it works: {FSD_NOTE} Each counter step is attributed to the drive it happened in; the share uses the car’s own odometer counter for the same window when it
        is available, else the drive distance. Drives before the first sample are not counted.
      </p>
    </Reveal>
  )
}

function DriveTable({ f, loading, unit }: { f: FsdSummary | undefined; loading: boolean; unit: LengthUnit }) {
  return (
    <Card data-reveal>
      <CardHeader title="Drives" subtitle="Newest first · approximate" />
      <CardBody className="pt-2">
        {loading ? (
          <Skeleton className="h-48" />
        ) : !f?.drives.length ? (
          <EmptyState title="No covered drives in this range" className="py-8" />
        ) : (
          <ul className="divide-y divide-line">
            {f.drives.map((d) => (
              <li key={d.drive_id}>
                <Link to="/drives/$id" params={{ id: String(d.drive_id) }} className="group flex items-center gap-4 py-3 text-[15px]">
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium">{dateTime(d.start_date)}</div>
                    <div className="text-[13px] text-subtle">{fsdDistance(d.distance_km, unit)} driven</div>
                  </div>
                  <div className="hidden w-32 sm:block" aria-hidden>
                    <div className="h-1.5 overflow-hidden rounded-full bg-sunken">
                      <div className="h-full rounded-full bg-accent" style={{ width: `${Math.min(100, d.pct ?? 0)}%` }} />
                    </div>
                  </div>
                  <div className="w-28 shrink-0 text-right tabular">
                    <div className="font-semibold">≈ {fsdDistance(d.fsd_km, unit)}</div>
                    <div className="text-[13px] text-subtle">{pctLabel(d.pct)}</div>
                  </div>
                  <NavArrowRight className="size-4 shrink-0 text-subtle group-hover:text-fg" />
                </Link>
              </li>
            ))}
          </ul>
        )}
      </CardBody>
    </Card>
  )
}

function monthsOption(f: FsdSummary, u: LengthUnit, t: ChartTheme): EChartOption {
  const base = baseOption(t)
  const label = distanceLabel(u)
  const months = f.months.map((m) => new Date(m.month).toLocaleDateString(undefined, { month: 'short', year: '2-digit', timeZone: 'UTC' }))
  return {
    ...base,
    legend: { ...(base.legend as object), data: [`≈ FSD (${label})`, 'Share (%)'] },
    grid: { left: 8, right: 8, top: 28, bottom: 36, containLabel: true },
    tooltip: { ...(base.tooltip as object), trigger: 'axis' },
    xAxis: { type: 'category', data: months, ...xaxis(t) },
    yAxis: [
      { type: 'value', name: label, ...axis(t), nameTextStyle: { color: t.subtle, fontSize: 10 } },
      { type: 'value', name: '%', min: 0, max: 100, ...axis(t), nameTextStyle: { color: t.subtle, fontSize: 10 } },
    ],
    series: [
      {
        name: `≈ FSD (${label})`,
        type: 'bar',
        barMaxWidth: 28,
        data: f.months.map((m) => Math.round(distance(m.fsd_km, u) * 10) / 10),
        itemStyle: { color: t.accent, borderRadius: [6, 6, 0, 0] },
      },
      {
        name: 'Share (%)',
        type: 'line',
        yAxisIndex: 1,
        smooth: 0.3,
        symbol: 'circle',
        symbolSize: 6,
        data: f.months.map((m) => (m.pct == null ? null : Math.round(m.pct))),
        lineStyle: { color: t.fg, width: 2 },
        itemStyle: { color: t.fg },
      },
    ],
  }
}
