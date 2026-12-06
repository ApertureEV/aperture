import { useMemo, useState } from 'react'
import type { Bucket, DriveStats } from '@/api/types'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { num } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, type Units } from '@/lib/units'
import { ChartCard, ChartHeadline } from './ChartCard'
import { EChart, useChartTheme } from './EChart'
import { bucketMetricOption, summarize } from './options'
import { perBucket } from './theme'

export type ActivityMetric = 'distance' | 'energy' | 'efficiency'

/** Distance | Energy | Efficiency per bucket in one card, Apple Fitness style: headline, rounded bars, avg line. */
export function DriveActivityCard({ stats, bucket, units, loading }: { stats: DriveStats | undefined; bucket: Bucket; units: Units; loading?: boolean }) {
  const [metric, setMetric] = useState<ActivityMetric>('distance')
  const t = useChartTheme()
  const view = useMemo(() => (stats ? activityView(stats, bucket, units, metric) : null), [stats, bucket, units, metric])
  const option = useMemo(() => (view ? bucketMetricOption(t, view.metric) : null), [t, view])
  const empty = !stats?.buckets.length || (view != null && view.summary.count === 0)
  // Drives exist but none has energy: say so, and keep a way back (the tabs hide while empty).
  const noEnergy = empty && !!stats?.buckets.length && metric !== 'distance'
  return (
    <ChartCard
      title="Activity"
      subtitle={`${metric === 'distance' ? 'Distance' : metric === 'energy' ? 'Energy used' : 'Efficiency'} ${perBucket(bucket)}`}
      loading={loading}
      empty={empty}
      emptyTitle={noEnergy ? 'No energy data for these drives yet' : 'No drives in this range'}
      emptyHint={
        noEnergy ? (
          <button type="button" className="underline underline-offset-2" onClick={() => setMetric('distance')}>
            Show distance
          </button>
        ) : undefined
      }
      height={300}
      className="lg:col-span-2"
    >
      {view && option ? (
        <>
          <div className="mb-4 flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
            <ChartHeadline items={view.headline} className="mb-0" />
            <AnimatedTabs
              size="sm"
              ariaLabel="Chart metric"
              value={metric}
              onChange={setMetric}
              className="order-first sm:order-last sm:mb-1"
              options={[
                { value: 'distance', label: 'Distance' },
                { value: 'energy', label: 'Energy' },
                { value: 'efficiency', label: 'Efficiency' },
              ]}
            />
          </div>
          <EChart option={option} height={240} focusOnAxis={view.metric.kind === 'bar'} ariaLabel={`${view.label} ${perBucket(bucket)}`} />
        </>
      ) : null}
    </ChartCard>
  )
}

function activityView(s: DriveStats, b: Bucket, u: Units, metric: ActivityMetric) {
  const starts = s.buckets.map((x) => x.start)
  const dl = distanceLabel(u.length)
  const per = perBucket(b)
  if (metric === 'efficiency') {
    const values = s.buckets.map((x) => (x.efficiency_wh_km != null ? Math.round(efficiency(x.efficiency_wh_km, u.length)) : null))
    const avg = s.totals.efficiency_wh_km != null ? Math.round(efficiency(s.totals.efficiency_wh_km, u.length)) : null
    const summary = summarize(values)
    const best = summary.count ? summary.min : null
    return {
      label: 'Efficiency',
      summary,
      metric: { starts, values, bucket: b, unit: effLabel(u.length), kind: 'line' as const, avg },
      headline: [
        { value: num(avg), unit: effLabel(u.length), caption: 'Average for the period' },
        { value: num(best), unit: effLabel(u.length), caption: `Best ${per.replace('per ', '')}` },
      ],
    }
  }
  const energy = metric === 'energy'
  const values = s.buckets.map((x) => (energy ? +x.energy_kwh.toFixed(1) : +distance(x.distance_km, u.length).toFixed(1)))
  const summary = summarize(values)
  const unit = energy ? 'kWh' : dl
  return {
    label: energy ? 'Energy used' : 'Distance',
    summary,
    metric: { starts, values, bucket: b, unit, kind: 'bar' as const, digits: energy ? 1 : 0 },
    headline: [
      { value: num(summary.total), unit, caption: `Total · ${num(s.totals.drives)} drives` },
      { value: num(summary.avg, energy ? 1 : 0), unit, caption: `Average ${per}` },
    ],
  }
}
