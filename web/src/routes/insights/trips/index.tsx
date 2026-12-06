import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useState } from 'react'
import { NavArrowRight } from 'iconoir-react'
import { useInsightSettings, useTrips } from '@/api/queries'
import type { TripSummary } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { PresetTabs } from '@/components/common/RangeControls'
import { duration, fmt, money, num, shortDate } from '@/lib/format'
import { tripTitle } from '@/lib/insights'
import { distance, distanceLabel, type Units } from '@/lib/units'
import { presetRange, type RangePreset } from '@/lib/utils'

export const Route = createFileRoute('/insights/trips/')({ component: TripsPage })

function TripsPage() {
  const { carId, units } = useApp()
  const [preset, setPreset] = useState<RangePreset>('all')
  const range = useMemo(() => presetRange(preset), [preset])
  const q = useTrips(carId, range)
  const settings = useInsightSettings()
  const items = q.data?.items
  const totalKm = items?.reduce((a, t) => a + t.distance_km, 0) ?? null
  const stops = items?.reduce((a, t) => a + t.charging_stops, 0) ?? null
  const cost = items?.some((t) => t.cost != null) ? items.reduce((a, t) => a + (t.cost ?? 0), 0) : null

  return (
    <Reveal className="space-y-10" deps={[carId, !!items]}>
      <div className="flex flex-col gap-3 md:flex-row md:items-center md:justify-between" data-reveal>
        <p className="text-[15px] text-muted">
          {settings.data
            ? `Drives less than ${num(settings.data.trip_gap_hours, 1)} h apart, with a DC charge or over ${fmt.dist(settings.data.trip_min_km, units)}.`
            : 'Drives grouped into road trips.'}
        </p>
        <PresetTabs value={preset} onChange={setPreset} />
      </div>
      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
        <StatTile label="Trips" loading={q.isLoading} value={items?.length} format={(v) => num(v)} />
        <StatTile label="Distance" loading={q.isLoading} value={totalKm != null ? distance(totalKm, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} />
        <StatTile label="Charging stops" loading={q.isLoading} value={stops} format={(v) => num(v)} />
        <StatTile label="Charging cost" loading={q.isLoading} value={cost} format={(v) => money(v, units.currency)} />
      </section>
      {q.isError ? (
        <Card>
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </Card>
      ) : q.isLoading ? (
        <div className="space-y-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-24 rounded-xl" />
          ))}
        </div>
      ) : !items?.length ? (
        <Card>
          <EmptyState title="No trips in this range" hint="Longer drives and DC charging stops show up here as trips." />
        </Card>
      ) : (
        <ul className="space-y-3">
          {items.map((t) => (
            <li key={t.id} data-reveal>
              <TripRow t={t} units={units} />
            </li>
          ))}
        </ul>
      )}
    </Reveal>
  )
}

function TripRow({ t, units }: { t: TripSummary; units: Units }) {
  return (
    <Link
      to="/insights/trips/$id"
      params={{ id: String(t.id) }}
      className="flex items-center gap-4 rounded-xl bg-elev p-tile transition-colors duration-[250ms] hover:bg-elev-hover"
    >
      <div className="min-w-0 flex-1">
        <div className="text-[13px] text-muted">
          {shortDate(t.start_date)} · {duration(t.duration_min)}
        </div>
        <div className="mt-0.5 truncate text-[19px] font-semibold tracking-[-0.01em]">{tripTitle(t)}</div>
        <div className="mt-1 text-[13px] text-subtle">
          {t.drives} drives · {t.charging_stops ? `${t.charging_stops} charging stop${t.charging_stops > 1 ? 's' : ''}` : 'no charging'}
          {t.cost != null ? ` · ${money(t.cost, units.currency)}` : ''}
        </div>
      </div>
      <div className="shrink-0 text-right">
        <div className="text-[24px] font-semibold leading-none tracking-[-0.02em] tabular">
          {num(distance(t.distance_km, units.length))}
          <span className="ml-1 text-[13px] font-medium">{distanceLabel(units.length)}</span>
        </div>
        <div className="mt-1 text-[13px] text-subtle">{fmt.kwh(t.energy_kwh, 0)}</div>
      </div>
      <NavArrowRight className="size-5 shrink-0 text-subtle" />
    </Link>
  )
}
