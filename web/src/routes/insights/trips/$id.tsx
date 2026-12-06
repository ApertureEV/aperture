import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo } from 'react'
import { PathLayer, ScatterplotLayer } from '@deck.gl/layers'
import { ArrowLeft, BatteryCharging, NavArrowRight, PathArrow as RouteIcon } from 'iconoir-react'
import { useTrip } from '@/api/queries'
import type { TripDetail, TripLeg } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { MapView, boundsOf } from '@/components/map/MapView'
import { dateTime, duration, fmt, money, num, placeName, shortDate } from '@/lib/format'
import { splitPath, tripTitle } from '@/lib/insights'
import { distance, distanceLabel, efficiency, effLabel, type Units } from '@/lib/units'

export const Route = createFileRoute('/insights/trips/$id')({ component: TripPage })

function TripPage() {
  const { id } = Route.useParams()
  const q = useTrip(Number(id))
  const { units } = useApp()
  const t = q.data
  if (q.isError) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  return (
    <Reveal className="space-y-10" deps={[id, !!t]}>
      <div data-reveal>
        <Link to="/insights/trips" className="inline-flex items-center gap-0.5 text-[15px] text-link hover:underline">
          <ArrowLeft className="size-4" /> Trips
        </Link>
        {t ? (
          <div className="mt-3">
            <div className="mb-1 text-xs font-semibold uppercase tracking-[0.02em] text-muted">
              {shortDate(t.start_date)} → {shortDate(t.end_date)}
            </div>
            <h2 className="break-words text-pretty text-[32px] font-semibold leading-tight tracking-[-0.02em] md:text-[40px]">{tripTitle(t)}</h2>
          </div>
        ) : (
          <Skeleton className="mt-3 h-10 w-72" />
        )}
      </div>
      {t ? <TripBody t={t} units={units} /> : <Skeleton className="h-[420px] rounded-xl" />}
    </Reveal>
  )
}

function TripBody({ t, units }: { t: TripDetail; units: Units }) {
  return (
    <>
      <TripMap t={t} />
      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-5">
        <StatTile label="Distance" value={distance(t.distance_km, units.length)} format={(v) => num(v)} unit={distanceLabel(units.length)} sub={`${t.drives} drives`} />
        <StatTile label="Duration" value={t.duration_min} format={(v) => duration(v)} sub={`${duration(t.driving_min)} driving`} />
        <StatTile label="Energy" value={t.energy_kwh} format={(v) => num(v, 1)} unit="kWh" sub={t.efficiency_wh_km != null ? `${num(efficiency(t.efficiency_wh_km, units.length))} ${effLabel(units.length)}` : undefined} />
        <StatTile label="Charging stops" value={t.charging_stops} format={(v) => num(v)} sub={t.charging_stops ? `${fmt.kwh(t.charged_kwh, 0)} · ${duration(t.charging_min)}` : 'none needed'} />
        <StatTile label="Charging cost" value={t.cost} format={(v) => money(v, units.currency)} sub={t.start_battery_level != null ? `battery ${fmt.pct(t.start_battery_level)} → ${fmt.pct(t.end_battery_level)}` : undefined} />
      </section>
      <Card data-reveal>
        <CardHeader title="Timeline" subtitle="Every drive and charging stop of this trip" />
        <CardBody className="pt-3">
          <ol className="relative space-y-1 before:absolute before:bottom-4 before:left-[15px] before:top-4 before:w-px before:bg-line-strong">
            {t.legs.map((l) => (
              <LegRow key={`${l.kind}-${l.kind === 'drive' ? l.drive.id : l.charge.id}`} leg={l} units={units} />
            ))}
          </ol>
        </CardBody>
      </Card>
    </>
  )
}

function LegRow({ leg, units }: { leg: TripLeg; units: Units }) {
  const icon = (
    <span className={`relative z-10 grid size-8 shrink-0 place-items-center rounded-full ${leg.kind === 'drive' ? 'bg-inset text-fg' : 'bg-accent text-accent-fg'}`}>
      {leg.kind === 'drive' ? <RouteIcon className="size-4" /> : <BatteryCharging className="size-4" />}
    </span>
  )
  if (leg.kind === 'drive') {
    const d = leg.drive
    return (
      <li>
        <Link to="/drives/$id" params={{ id: String(d.id) }} className="flex items-center gap-4 rounded-lg px-0 py-2.5 hover:bg-elev-hover">
          {icon}
          <div className="min-w-0 flex-1">
            <div className="truncate text-[15px] font-medium">
              {placeName(d.start)} → {placeName(d.end)}
            </div>
            <div className="text-[13px] text-subtle">
              {dateTime(d.start_date)} · {duration(d.duration_min)}
            </div>
          </div>
          <div className="shrink-0 text-right text-[15px] tabular">
            <div className="font-semibold">{fmt.dist(d.distance_km, units)}</div>
            <div className="text-[13px] text-subtle">{fmt.kwh(d.energy_kwh)}</div>
          </div>
          <NavArrowRight className="size-4 shrink-0 text-subtle" />
        </Link>
      </li>
    )
  }
  const c = leg.charge
  return (
    <li>
      <Link to="/charging/$id" params={{ id: String(c.id) }} className="flex items-center gap-4 rounded-lg py-2.5 hover:bg-elev-hover">
        {icon}
        <div className="min-w-0 flex-1">
          <div className="truncate text-[15px] font-medium">
            {c.kind === 'dc' ? 'DC charge' : 'AC charge'} · {placeName(c.place)}
          </div>
          <div className="text-[13px] text-subtle">
            {dateTime(c.start_date)} · {duration(c.duration_min)} · {fmt.pct(c.start_battery_level)} → {fmt.pct(c.end_battery_level)}
          </div>
        </div>
        <div className="shrink-0 text-right text-[15px] tabular">
          <div className="font-semibold">+{fmt.kwh(c.energy_added_kwh)}</div>
          <div className="text-[13px] text-subtle">{money(c.cost, units.currency)}</div>
        </div>
        <NavArrowRight className="size-4 shrink-0 text-subtle" />
      </Link>
    </li>
  )
}

/** Combined route of all drives plus charging-stop markers. */
function TripMap({ t }: { t: TripDetail }) {
  const { resolvedTheme } = useApp()
  const dark = resolvedTheme === 'dark'
  const segments = useMemo(() => splitPath(t.path).map((seg) => seg.map((p) => [p[1], p[0]] as [number, number])), [t.path])
  const stops = useMemo(
    () =>
      t.legs.flatMap((l) =>
        l.kind === 'charge' && l.charge.place.latitude != null && l.charge.place.longitude != null ? [{ p: [l.charge.place.longitude, l.charge.place.latitude] as [number, number], dc: l.charge.kind === 'dc' }] : [],
      ),
    [t.legs],
  )
  const ends = useMemo(() => {
    const pts = t.path
    if (!pts.length) return []
    return [
      { p: [pts[0][1], pts[0][0]] as [number, number], kind: 'start' },
      { p: [pts[pts.length - 1][1], pts[pts.length - 1][0]] as [number, number], kind: 'end' },
    ]
  }, [t.path])
  const layers = useMemo(
    () => [
      new PathLayer<[number, number][]>({
        id: 'trip-shadow',
        data: segments,
        getPath: (s) => s,
        getColor: dark ? [0, 0, 0, 160] : [255, 255, 255, 230],
        widthMinPixels: 8,
        capRounded: true,
        jointRounded: true,
      }),
      new PathLayer<[number, number][]>({
        id: 'trip',
        data: segments,
        getPath: (s) => s,
        getColor: dark ? [41, 151, 255, 255] : [0, 113, 227, 255],
        widthMinPixels: 4,
        capRounded: true,
        jointRounded: true,
      }),
      new ScatterplotLayer<{ p: [number, number]; kind: string }>({
        id: 'ends',
        data: ends,
        getPosition: (x) => x.p,
        getFillColor: (x) => (x.kind === 'start' ? [29, 155, 76, 255] : [29, 29, 31, 255]),
        getLineColor: [255, 255, 255, 255],
        stroked: true,
        lineWidthMinPixels: 2,
        radiusMinPixels: 6,
      }),
      new ScatterplotLayer<{ p: [number, number]; dc: boolean }>({
        id: 'stops',
        data: stops,
        getPosition: (x) => x.p,
        getFillColor: [255, 255, 255, 255],
        getLineColor: (x) => (x.dc ? [199, 107, 0, 255] : [0, 113, 227, 255]),
        stroked: true,
        lineWidthMinPixels: 3,
        radiusMinPixels: 7,
      }),
    ],
    [segments, ends, stops, dark],
  )
  const bounds = useMemo(() => boundsOf(t.path.map((p) => [p[1], p[0]])), [t.path])
  return (
    <Card className="relative h-[46vh] min-h-72 overflow-hidden md:h-[480px]" data-reveal>
      <MapView className="absolute inset-0" layers={layers} fitTo={bounds} fitPadding={56}>
        <div className="absolute left-4 top-4 z-10 flex items-center gap-3 rounded-full bg-popover px-3 py-1.5 text-xs text-muted shadow-pop">
          <span className="flex items-center gap-1.5">
            <span className="h-1.5 w-4 rounded-full bg-accent" /> Route
          </span>
          <span className="flex items-center gap-1.5">
            <span className="size-2.5 rounded-full border-2 border-dc bg-white" /> DC stop
          </span>
          <span className="flex items-center gap-1.5">
            <span className="size-2.5 rounded-full border-2 border-accent bg-white" /> AC stop
          </span>
        </div>
      </MapView>
    </Card>
  )
}
