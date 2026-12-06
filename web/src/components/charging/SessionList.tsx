import { Link } from '@tanstack/react-router'
import { useState } from 'react'
import { EvPlugCharging } from 'iconoir-react'
import { useChargesInfinite, useGeofences } from '@/api/queries'
import type { ChargeSummary, NetworkKey, NetworkStats } from '@/api/types'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Select } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { RecommendedChip } from '@/components/charging/PriceSuggestion'
import { InfiniteSentinel } from '@/components/common/InfiniteSentinel'
import { recommendedChip } from '@/lib/dcfc'
import { networkBadge } from '@/lib/networks'
import { duration, fmt, money, moneyPerKwh, placeName } from '@/lib/format'
import type { Units } from '@/lib/units'

type KindFilter = 'all' | 'ac' | 'dc'

/**
 * Infinite list of charging sessions with charger-type, network and location filters.
 * `network` pins the list to one network (its page), hiding the network and type filters.
 */
export function SessionList({
  carId,
  range,
  units,
  network,
  networks,
}: {
  carId: number | undefined
  range: { from?: string; to?: string }
  units: Units
  network?: NetworkKey
  /** filter options (the window's networks) */
  networks?: NetworkStats[]
}) {
  const [kind, setKind] = useState<KindFilter>('all')
  const [fence, setFence] = useState<string>('all')
  const [net, setNet] = useState<string>('all')
  const geofences = useGeofences()
  const pinned = network != null
  const q = useChargesInfinite(carId, {
    ...range,
    kind: pinned || kind === 'all' ? null : kind,
    geofence_id: fence === 'all' ? null : Number(fence),
    network: pinned ? network : net === 'all' ? null : net,
  })
  const items = q.data?.pages.flatMap((p) => p.items) ?? []
  return (
    <Card data-reveal>
      <CardHeader title="Sessions" icon={<EvPlugCharging />} />
      {/* Filters on their own row so they wrap at phone width instead of pushing the page sideways. */}
      <div className="flex flex-wrap items-center gap-2 px-6 pt-4">
        {pinned ? null : (
          <>
            <AnimatedTabs
              size="sm"
              ariaLabel="Charger type"
              value={kind}
              onChange={setKind}
              options={[
                { value: 'all', label: 'All' },
                { value: 'ac', label: 'AC' },
                { value: 'dc', label: 'DC' },
              ]}
            />
            <Select
              ariaLabel="Network"
              className="h-8 w-44 text-xs"
              value={net}
              onValueChange={setNet}
              options={[{ value: 'all', label: 'All networks' }, ...(networks ?? []).map((n) => ({ value: n.key, label: n.name }))]}
            />
          </>
        )}
        <Select
          ariaLabel="Location"
          className="h-8 w-44 text-xs"
          value={fence}
          onValueChange={setFence}
          options={[{ value: 'all', label: 'All locations' }, ...(geofences.data ?? []).map((g) => ({ value: String(g.id), label: g.name }))]}
        />
      </div>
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
          <EmptyState icon={<EvPlugCharging />} title="No charging sessions" hint="Try a wider date range or different filters." />
        ) : (
          <>
            <ul className="divide-y divide-line">
              {items.map((c) => (
                <SessionRow key={c.id} c={c} units={units} />
              ))}
            </ul>
            <InfiniteSentinel hasMore={!!q.hasNextPage} loading={q.isFetchingNextPage} onMore={() => void q.fetchNextPage()} />
          </>
        )}
      </CardBody>
    </Card>
  )
}

export function SessionRow({ c, units }: { c: ChargeSummary; units: Units }) {
  const date = new Date(c.start_date)
  const free = c.cost === 0
  const badge = networkBadge(c)
  return (
    <li>
      <Link to="/charging/$id" params={{ id: String(c.id) }} className="flex items-center gap-3 rounded-lg px-3 py-3 transition-colors duration-[250ms] hover:bg-inset">
        <div className="w-11 shrink-0 text-center leading-tight">
          <div className="text-[10px] uppercase text-subtle">{date.toLocaleDateString(undefined, { month: 'short' })}</div>
          <div className="text-lg font-semibold tabular">{date.getDate()}</div>
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate text-sm font-medium">{placeName(c.place)}</span>
            {badge ? (
              <Badge tone="neutral" className="shrink-0 whitespace-nowrap">
                {badge}
              </Badge>
            ) : null}
          </div>
          <div className="mt-0.5 flex flex-wrap gap-x-3 text-xs text-subtle tabular">
            <span>
              {fmt.pct(c.start_battery_level)} → {fmt.pct(c.end_battery_level)}
            </span>
            <span>{duration(c.duration_min)}</span>
            <span className="hidden sm:inline">max {fmt.kw(c.power_max_kw)}</span>
          </div>
        </div>
        <div className="shrink-0 text-right tabular">
          <div className="flex items-center justify-end gap-2 text-sm font-semibold">
            <RecommendedChip c={c} />
            {recommendedChip(c) ? null : free ? <span className="text-ok">Free</span> : money(c.cost, units.currency)}
          </div>
          <div className="text-xs text-subtle">
            {fmt.kwh(c.energy_added_kwh)}
            <span className="hidden sm:inline"> · {c.cost_per_kwh != null ? moneyPerKwh(c.cost_per_kwh, units.currency) : ''}</span>
          </div>
        </div>
      </Link>
    </li>
  )
}
