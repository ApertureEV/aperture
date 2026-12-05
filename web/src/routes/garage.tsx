import { useMemo, useState } from 'react'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { Car as CarIcon, EditPencil, NavArrowRight } from 'iconoir-react'
import { useCarState, useGarageChargeStats, useGarageDriveStats, useGarageSummary, useUpdateCarProfile } from '@/api/queries'
import type { Bucket, Car, GarageChargeStats, GarageDriveStats, GarageSummary } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { AnimatedTabs } from '@/components/fx/animated-tabs'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Dialog } from '@/components/ui/dialog'
import { Input, Label } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { SocBar } from '@/components/dashboard/SocBar'
import { PageHeader } from '@/components/common/PageHeader'
import { BucketTabs, PresetTabs, defaultBucket } from '@/components/common/RangeControls'
import { EditOnly } from '@/components/common/ViewOnly'
import { ChartCard } from '@/components/charts/ChartCard'
import { DriveActivityCard } from '@/components/charts/DriveActivityCard'
import { EChart, useChartTheme } from '@/components/charts/EChart'
import { bucketMetricOption, summarize } from '@/components/charts/options'
import { perBucket } from '@/components/charts/theme'
import { carLabel, carSub } from '@/components/layout/CarSelector'
import { effectiveGarage, toggleGarageCar } from '@/lib/garage'
import { fmt, money, num } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, type Units } from '@/lib/units'
import { cn, presetRange, type RangePreset } from '@/lib/utils'

export const Route = createFileRoute('/garage')({ component: Garage })

const STATE_TONE: Record<string, 'ok' | 'accent' | 'neutral' | 'warn'> = {
  online: 'ok',
  driving: 'accent',
  charging: 'ok',
  asleep: 'neutral',
  suspended: 'neutral',
  offline: 'neutral',
  updating: 'warn',
}

/** One colour per car in the by-vehicle share bars (tokens, so light and dark both work). */
const SHARE_COLORS = ['var(--accent)', 'var(--fg-subtle)', 'var(--regen)', 'var(--warn)', 'var(--ok)']
const shareColor = (i: number) => SHARE_COLORS[i % SHARE_COLORS.length]

function Garage() {
  const { cars, units, garageCarIds, setGarageCarIds, setCarId } = useApp()
  const navigate = useNavigate()
  const [preset, setPreset] = useState<RangePreset>('1y')
  const [bucket, setBucket] = useState<Bucket>('month')
  const [editing, setEditing] = useState<Car | null>(null)
  const range = useMemo(() => presetRange(preset), [preset])
  const validIds = useMemo(() => cars.map((c) => c.id), [cars])
  const selected = effectiveGarage(garageCarIds, validIds)
  const summary = useGarageSummary(garageCarIds)
  const allSummary = useGarageSummary(null)
  const drives = useGarageDriveStats(garageCarIds, { ...range, bucket })
  const charges = useGarageChargeStats(garageCarIds, { ...range, bucket })

  const open = (c: Car) => {
    setCarId(c.id)
    void navigate({ to: '/' })
  }

  if (cars.length === 0) return <EmptyState icon={<CarIcon />} title="No vehicles found" hint="TeslaMate hasn’t recorded any vehicles yet." />

  return (
    <Reveal className="space-y-14 md:space-y-16" deps={[garageCarIds?.join(',')]}>
      <PageHeader eyebrow={`${cars.length} ${cars.length === 1 ? 'vehicle' : 'vehicles'}`} title="All vehicles" subtitle="Every car in one place" />

      <section className="space-y-4" data-reveal>
        <FilterRow cars={cars} selected={selected} onToggle={(id) => setGarageCarIds(toggleGarageCar(garageCarIds, id, validIds))} onAll={() => setGarageCarIds(null)} />
        {summary.isError ? (
          <Card>
            <ErrorState error={summary.error} onRetry={() => summary.refetch()} />
          </Card>
        ) : (
          <Totals s={summary.data} loading={summary.isLoading} units={units} />
        )}
      </section>

      <section>
        <SectionTitle eyebrow="Vehicles" title="Your garage." />
        <div className="grid gap-5 md:grid-cols-2 xl:grid-cols-3">
          {cars.map((c) => (
            <VehicleCard
              key={c.id}
              car={c}
              included={selected.includes(c.id)}
              summary={allSummary.data?.cars.find((x) => x.car_id === c.id)}
              loading={allSummary.isLoading}
              units={units}
              onOpen={() => open(c)}
              onEdit={() => setEditing(c)}
            />
          ))}
        </div>
      </section>

      <section className="space-y-5">
        <div className="flex flex-col gap-4 md:flex-row md:items-end md:justify-between" data-reveal>
          <SectionTitle eyebrow="Combined" title="Over time." className="mb-0" />
          <div className="flex flex-wrap items-center gap-2">
            <PresetTabs
              value={preset}
              onChange={(p) => {
                setPreset(p)
                setBucket(defaultBucket(p) === 'day' ? 'week' : defaultBucket(p))
              }}
            />
            <BucketTabs value={bucket} onChange={setBucket} />
          </div>
        </div>
        {drives.isError || charges.isError ? (
          <Card>
            <ErrorState error={drives.error ?? charges.error} onRetry={() => void Promise.all([drives.refetch(), charges.refetch()])} />
          </Card>
        ) : (
          <div className="grid gap-5 lg:grid-cols-2">
            <DriveActivityCard stats={drives.data} bucket={bucket} units={units} loading={drives.isLoading} />
            <ChargingCard stats={charges.data} bucket={bucket} units={units} loading={charges.isLoading} />
            <ShareCard cars={cars} drives={drives.data} charges={charges.data} units={units} loading={drives.isLoading || charges.isLoading} />
          </div>
        )}
      </section>

      {editing ? <EditProfileDialog car={editing} onClose={() => setEditing(null)} /> : null}
    </Reveal>
  )
}

function SectionTitle({ eyebrow, title, className }: { eyebrow: string; title: string; className?: string }) {
  return (
    <div className={cn('mb-6', className)} data-reveal>
      <div className="mb-1 text-xs font-semibold uppercase tracking-[0.02em] text-muted">{eyebrow}</div>
      <h2 className="text-[28px] font-semibold leading-tight tracking-[-0.02em]">{title}</h2>
    </div>
  )
}

// ---------------------------------------------------------------- filter + totals
function FilterRow({ cars, selected, onToggle, onAll }: { cars: Car[]; selected: number[]; onToggle: (id: number) => void; onAll: () => void }) {
  const all = selected.length === cars.length
  return (
    <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Vehicles included">
      {cars.map((c) => {
        const on = selected.includes(c.id)
        return (
          <button
            key={c.id}
            type="button"
            aria-pressed={on}
            onClick={() => onToggle(c.id)}
            className={cn(
              'inline-flex h-8 items-center rounded-full px-3.5 text-sm transition-colors focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-accent/25',
              on ? 'bg-fg text-bg' : 'bg-sunken text-muted hover:text-fg',
            )}
          >
            {carLabel(c)}
          </button>
        )
      })}
      <Button variant="ghost" size="sm" onClick={onAll} disabled={all}>
        All
      </Button>
      <span className="ml-1 text-[13px] text-muted tabular">
        {selected.length} of {cars.length} selected
      </span>
    </div>
  )
}

function Totals({ s, loading, units }: { s: GarageSummary | undefined; loading: boolean; units: Units }) {
  const m = s?.last_30d
  const l = s?.lifetime
  return (
    <div className="space-y-5">
      <div>
        <div className="mb-3 text-xs font-semibold uppercase tracking-[0.02em] text-muted">Last 30 days</div>
        <div className="grid grid-cols-2 gap-5 lg:grid-cols-5">
          <StatTile label="Distance" loading={loading} value={m ? distance(m.distance_km, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} />
          <StatTile label="Drives" loading={loading} value={m?.drives} format={(v) => num(v)} />
          <StatTile label="Energy added" loading={loading} value={m?.energy_added_kwh} format={(v) => num(v)} unit="kWh" />
          <StatTile label="Charging cost" loading={loading} value={m?.cost} format={(v) => money(v, units.currency, { digits: 0 })} />
          <StatTile label="Efficiency" loading={loading} value={m?.efficiency_wh_km != null ? efficiency(m.efficiency_wh_km, units.length) : null} format={(v) => num(v)} unit={effLabel(units.length)} className="col-span-2 lg:col-span-1" />
        </div>
      </div>
      <div>
        <div className="mb-3 text-xs font-semibold uppercase tracking-[0.02em] text-muted">Lifetime</div>
        <div className="grid grid-cols-2 gap-5 lg:grid-cols-5">
          <StatTile label="Distance" loading={loading} value={l ? distance(l.distance_km, units.length) : null} format={(v) => num(v)} unit={distanceLabel(units.length)} />
          <StatTile label="Drives" loading={loading} value={l?.drives} format={(v) => num(v)} />
          <StatTile label="Energy added" loading={loading} value={l?.energy_added_kwh} format={(v) => num(v)} unit="kWh" sub={l ? `${num(l.charges)} sessions` : undefined} />
          <StatTile label="Charging cost" loading={loading} value={l?.cost} format={(v) => money(v, units.currency, { digits: 0 })} />
          <StatTile label="Efficiency" loading={loading} value={l?.efficiency_wh_km != null ? efficiency(l.efficiency_wh_km, units.length) : null} format={(v) => num(v)} unit={effLabel(units.length)} className="col-span-2 lg:col-span-1" />
        </div>
      </div>
    </div>
  )
}

// ---------------------------------------------------------------- per-vehicle card
function VehicleCard({
  car,
  included,
  summary,
  loading,
  units,
  onOpen,
  onEdit,
}: {
  car: Car
  included: boolean
  summary: GarageSummary['cars'][number] | undefined
  loading: boolean
  units: Units
  onOpen: () => void
  onEdit: () => void
}) {
  const state = useCarState(car.id)
  const s = state.data
  const charging = s?.state === 'charging' || (s?.charger_power ?? 0) > 0
  const st = s?.state ?? 'unknown'
  const m = summary?.last_30d
  return (
    <Card data-reveal className={cn('flex flex-col', !included && 'opacity-60')}>
      <CardHeader
        eyebrow={carSub(car) || 'Vehicle'}
        title={carLabel(car)}
        action={
          <EditOnly>
            <Button variant="ghost" size="sm" onClick={onEdit} aria-label={`Edit ${carLabel(car)}`}>
              <EditPencil /> Edit
            </Button>
          </EditOnly>
        }
      />
      <CardBody className="flex flex-1 flex-col gap-5">
        {car.note ? <p className="line-clamp-2 text-sm text-muted">{car.note}</p> : null}
        <div>
          <div className="mb-3 flex items-center justify-between gap-3">
            {s ? (
              <Badge tone={STATE_TONE[st] ?? 'neutral'}>
                <span className={cn('size-1.5 rounded-full bg-current', charging && 'animate-pulse')} />
                {st.charAt(0).toUpperCase() + st.slice(1)}
              </Badge>
            ) : (
              <Skeleton className="h-5 w-20 rounded-full" />
            )}
            <span className="text-sm font-semibold tabular">{s ? fmt.pct(s.battery_level) : ''}</span>
          </div>
          {s ? <SocBar soc={s.battery_level} limit={s.charge_limit_soc} charging={charging} /> : <Skeleton className="h-1.5 w-full rounded-full" />}
        </div>
        <div className="grid grid-cols-2 gap-4">
          <Fact label="Distance, 30 d" loading={loading} value={m ? fmt.dist(m.distance_km, units) : null} />
          <Fact label="Charging, 30 d" loading={loading} value={m ? money(m.cost, units.currency, { digits: 0 }) : null} />
        </div>
        <div className="mt-auto pt-1">
          <Button variant="secondary" size="sm" onClick={onOpen}>
            Open <NavArrowRight />
          </Button>
        </div>
      </CardBody>
    </Card>
  )
}

function Fact({ label, value, loading }: { label: string; value: string | null; loading: boolean }) {
  return (
    <div className="min-w-0">
      {loading ? <Skeleton className="h-6 w-20" /> : <div className="truncate text-[21px] font-semibold leading-tight tracking-[-0.015em] tabular">{value ?? '—'}</div>}
      <div className="mt-0.5 text-[13px] text-muted">{label}</div>
    </div>
  )
}

// ---------------------------------------------------------------- edit dialog
const NICK_MAX = 40
const NOTE_MAX = 500

function EditProfileDialog({ car, onClose }: { car: Car; onClose: () => void }) {
  const save = useUpdateCarProfile()
  const [nickname, setNickname] = useState(car.nickname ?? '')
  const [note, setNote] = useState(car.note ?? '')
  const tooLong = nickname.trim().length > NICK_MAX || note.trim().length > NOTE_MAX
  const submit = () => {
    if (tooLong) return
    save.mutate({ id: car.id, body: { nickname: nickname.trim() || null, note: note.trim() || null } }, { onSuccess: onClose })
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Edit ${car.name ?? `Car ${car.id}`}`} description="A nickname and a note, stored in Aperture only. TeslaMate is never changed.">
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault()
          submit()
        }}
      >
        <div>
          <Label htmlFor="car-nickname">Nickname</Label>
          <Input id="car-nickname" value={nickname} maxLength={NICK_MAX} placeholder={car.name ?? `Car ${car.id}`} onChange={(e) => setNickname(e.target.value)} autoFocus />
          <div className="mt-1 text-right text-xs text-subtle tabular">
            {nickname.length}/{NICK_MAX}
          </div>
        </div>
        <div>
          <Label htmlFor="car-note">Note</Label>
          <textarea
            id="car-note"
            value={note}
            maxLength={NOTE_MAX}
            rows={3}
            placeholder="Lease ends 2027-06"
            onChange={(e) => setNote(e.target.value)}
            className="w-full resize-none rounded-[10px] border border-line-strong bg-inset px-3 py-2 text-[15px] text-fg placeholder:text-subtle focus:border-accent focus:outline-none focus:ring-4 focus:ring-accent/15"
          />
          <div className="mt-1 text-right text-xs text-subtle tabular">
            {note.length}/{NOTE_MAX}
          </div>
        </div>
        {save.isError ? <div className="text-sm text-danger">{(save.error as Error).message}</div> : null}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" disabled={save.isPending || tooLong}>
            {save.isPending ? 'Saving…' : 'Save'}
          </Button>
        </div>
      </form>
    </Dialog>
  )
}

// ---------------------------------------------------------------- stats cards
/** Charging energy | cost per bucket for the selected cars. */
function ChargingCard({ stats, bucket, units, loading }: { stats: GarageChargeStats | undefined; bucket: Bucket; units: Units; loading: boolean }) {
  const [metric, setMetric] = useState<'energy' | 'cost'>('energy')
  const t = useChartTheme()
  const option = useMemo(() => {
    if (!stats) return null
    const starts = stats.buckets.map((b) => b.start)
    const cost = metric === 'cost'
    const values = stats.buckets.map((b) => (cost ? (b.cost != null ? +b.cost.toFixed(2) : null) : +b.energy_added_kwh.toFixed(1)))
    return bucketMetricOption(t, { starts, values, bucket, unit: cost ? units.currency : 'kWh', kind: 'bar', digits: cost ? 0 : 1, format: cost ? (v) => money(v, units.currency, { digits: 0 }) : undefined })
  }, [stats, metric, bucket, units.currency, t])
  const values = stats ? stats.buckets.map((b) => (metric === 'cost' ? (b.cost ?? null) : b.energy_added_kwh)) : []
  const total = summarize(values).total
  return (
    <ChartCard title="Charging" subtitle={`${metric === 'cost' ? 'Cost' : 'Energy added'} ${perBucket(bucket)}`} loading={loading} empty={!stats?.buckets.length} emptyTitle="No charging in this range" height={300} className="lg:col-span-2">
      {option && stats ? (
        <>
          <div className="mb-4 flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
            <div>
              <div className="flex items-baseline gap-1">
                <span className="text-[32px] font-semibold leading-none tracking-[-0.025em] tabular">{metric === 'cost' ? money(total, units.currency, { digits: 0 }) : num(total)}</span>
                {metric === 'energy' ? <span className="text-[15px] font-medium">kWh</span> : null}
              </div>
              <div className="mt-1.5 text-[13px] text-muted">{num(stats.totals.sessions)} sessions</div>
            </div>
            <AnimatedTabs
              size="sm"
              ariaLabel="Chart metric"
              value={metric}
              onChange={setMetric}
              options={[
                { value: 'energy', label: 'Energy' },
                { value: 'cost', label: 'Cost' },
              ]}
            />
          </div>
          <EChart option={option} height={240} focusOnAxis ariaLabel={`Charging ${perBucket(bucket)}`} />
        </>
      ) : null}
    </ChartCard>
  )
}

type ShareMetric = 'distance' | 'energy' | 'cost'

/** How the selected cars split the distance, charging energy or cost: one stacked bar plus a legend. */
function ShareCard({ cars, drives, charges, units, loading }: { cars: Car[]; drives: GarageDriveStats | undefined; charges: GarageChargeStats | undefined; units: Units; loading: boolean }) {
  const [metric, setMetric] = useState<ShareMetric>('distance')
  const rows = useMemo(() => {
    const byDrive = new Map((drives?.by_car ?? []).map((x) => [x.car_id, x]))
    const byCharge = new Map((charges?.by_car ?? []).map((x) => [x.car_id, x]))
    const ids = metric === 'distance' ? [...byDrive.keys()] : [...byCharge.keys()]
    const list = ids.map((id) => {
      const c = cars.find((x) => x.id === id)
      const v = metric === 'distance' ? (byDrive.get(id)?.distance_km ?? 0) : metric === 'energy' ? (byCharge.get(id)?.energy_added_kwh ?? 0) : (byCharge.get(id)?.cost ?? 0)
      return { id, label: c ? carLabel(c) : `Car ${id}`, value: v, color: shareColor(cars.findIndex((x) => x.id === id)) }
    })
    const total = list.reduce((a, r) => a + r.value, 0)
    return { list: list.map((r) => ({ ...r, share: total > 0 ? r.value / total : 0 })), total }
  }, [cars, drives, charges, metric])
  const show = (v: number) => (metric === 'distance' ? fmt.dist(v, units) : metric === 'energy' ? fmt.kwh(v, 0) : money(v, units.currency, { digits: 0 }))
  return (
    <ChartCard
      title="By vehicle"
      subtitle="Share of the selected range"
      loading={loading}
      empty={rows.total <= 0}
      emptyTitle="Nothing recorded in this range"
      height={150}
      className="lg:col-span-2"
    >
      <AnimatedTabs
        size="sm"
        ariaLabel="Share of"
          value={metric}
          onChange={setMetric}
          options={[
            { value: 'distance', label: 'Distance' },
            { value: 'energy', label: 'Energy' },
            { value: 'cost', label: 'Cost' },
          ]}
        className="mb-5"
      />
      <div className="flex h-4 w-full overflow-hidden rounded-full bg-sunken" role="img" aria-label="Share by vehicle">
        {rows.list.map((r) => (
          <div key={r.id} title={`${r.label}: ${show(r.value)}`} style={{ width: `${(r.share * 100).toFixed(2)}%`, background: r.color }} />
        ))}
      </div>
      <ul className="mt-5 grid gap-x-8 gap-y-3 sm:grid-cols-2">
        {rows.list.map((r) => (
          <li key={r.id} className="flex items-baseline justify-between gap-3 text-[15px]">
            <span className="flex min-w-0 items-center gap-2">
              <span className="size-2.5 shrink-0 rounded-full" style={{ background: r.color }} />
              <span className="truncate">{r.label}</span>
            </span>
            <span className="shrink-0 tabular text-muted">
              <span className="font-semibold text-fg">{show(r.value)}</span> · {num(r.share * 100)}%
            </span>
          </li>
        ))}
      </ul>
    </ChartCard>
  )
}
