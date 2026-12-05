import { createFileRoute, Link } from '@tanstack/react-router'
import { useMemo, useRef, useState } from 'react'
import { TripsLayer } from '@deck.gl/geo-layers'
import { ScatterplotLayer } from '@deck.gl/layers'
import { ArrowLeft, ArrowRight, Battery50, Clock, DashboardSpeed, Flash, Leaf, PathArrow as RouteIcon, Play, TemperatureHigh } from 'iconoir-react'
import { useDrive, useDriveFsd } from '@/api/queries'
import type { DriveDetail, DriveFsd, PathPoint } from '@/api/types'
import { useApp } from '@/hooks/app'
import { gsap, useGSAP, useReducedMotion } from '@/hooks/useMotion'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { StatTile } from '@/components/dashboard/StatTile'
import { MapView, boundsOf } from '@/components/map/MapView'
import { powerColor } from '@/components/map/routeColors'
import { EChart, axis, xaxis, baseOption, lineSeries, tooltipCard, useChartTheme, type ChartTheme, type EChartOption } from '@/components/charts/EChart'
import { compactNumber, insideZoom, tooltipBase } from '@/components/charts/theme'
import { dateTime, duration, fmt, num, placeName } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, speed, speedLabel, type Units } from '@/lib/units'
import { FSD_LEGEND, FSD_NOTE, fsdDistance, fsdRuns, pctLabel } from '@/lib/fleet'

export const Route = createFileRoute('/drives/$id')({ component: DrivePage })

function DrivePage() {
  const { id } = Route.useParams()
  const q = useDrive(Number(id))
  const { units } = useApp()
  if (q.isError) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const d = q.data
  return (
    <Reveal className="space-y-12" deps={[id, !!d]}>
      <div data-reveal>
        <Link to="/drives" className="inline-flex items-center gap-0.5 text-[15px] text-link hover:underline">
          <ArrowLeft className="size-4" /> Drives
        </Link>
        <div className="mt-3 min-w-0">
          {d ? (
            <>
              <div className="mb-2 text-xs font-semibold uppercase tracking-[0.02em] text-muted">
                {dateTime(d.start_date)} · {duration(d.duration_min)}
              </div>
              <h1 className="flex min-w-0 flex-wrap items-center gap-x-3 text-[32px] font-semibold leading-tight tracking-[-0.02em] md:text-[44px]">
                <span className="min-w-0 break-words">{placeName(d.start)}</span>
                <ArrowRight className="size-7 shrink-0 text-subtle" />
                <span className="min-w-0 break-words">{placeName(d.end)}</span>
              </h1>
            </>
          ) : (
            <Skeleton className="h-8 w-64" />
          )}
        </div>
      </div>
      {d ? <DriveBody d={d} units={units} /> : <Skeleton className="h-[420px] rounded-2xl" />}
    </Reveal>
  )
}

function DriveBody({ d, units }: { d: DriveDetail; units: Units }) {
  const t = useChartTheme()
  const option = useMemo(() => chartsOption(d.path, units, t), [d.path, units, t])
  const fsdQ = useDriveFsd(d.id)
  const fsd = fsdQ.data?.available ? fsdQ.data : null
  return (
    <>
      <RouteMap d={d} fsd={fsd} />
      {fsd ? <FsdStrip f={fsd} units={units} /> : null}
      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-6">
        <StatTile label="Distance" icon={<RouteIcon />} value={d.distance_km != null ? distance(d.distance_km, units.length) : null} format={(v) => num(v, 1)} unit={distanceLabel(units.length)} />
        <StatTile label="Duration" icon={<Clock />} value={d.duration_min} format={(v) => duration(v)} />
        <StatTile label="Energy" icon={<Flash />} value={d.energy_kwh} format={(v) => num(v, 1)} unit="kWh" glow="var(--dc)" />
        <StatTile label="Efficiency" icon={<Leaf />} value={d.efficiency_wh_km != null ? efficiency(d.efficiency_wh_km, units.length) : null} format={(v) => num(v)} unit={effLabel(units.length)} glow="var(--charge)" />
        <StatTile label="Max speed" icon={<DashboardSpeed />} value={d.speed_max != null ? speed(d.speed_max, units.length) : null} format={(v) => num(v)} unit={speedLabel(units.length)} sub={d.power_max != null ? `peak ${fmt.kw(d.power_max)} · regen ${fmt.kw(d.power_min != null ? -d.power_min : null)}` : undefined} />
        <StatTile label="Battery" icon={<Battery50 />} value={d.end_battery_level} format={(v) => `${num(v)}%`} sub={`from ${fmt.pct(d.start_battery_level)} · ${fmt.temp(d.outside_temp_avg, units, 0)} outside`} glow="var(--accent-2)" />
      </section>
      <Card data-reveal>
        <CardHeader
          eyebrow="Telemetry"
          title="Speed, power, elevation, battery"
          subtitle="Hover to compare; pinch or scroll to zoom"
          action={
            <span className="hidden items-center gap-1 text-xs text-subtle sm:inline-flex">
              <TemperatureHigh className="size-3.5" /> {fmt.temp(d.inside_temp_avg, units, 0)} cabin
            </span>
          }
        />
        <CardBody className="pt-1">{d.path.length > 1 ? <EChart option={option} height={520} group={`drive-${d.id}`} /> : <EmptyState title="No samples for this drive" />}</CardBody>
      </Card>
    </>
  )
}

/** FSD miles of this drive (Teslemetry, an approximation from the 1-mile counter). */
function FsdStrip({ f, units }: { f: DriveFsd; units: Units }) {
  return (
    <Card data-reveal data-drive-fsd>
      <CardBody className="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:gap-8">
        <div className="flex items-center gap-3">
          <span className="h-2.5 w-6 shrink-0 rounded-full" style={{ background: FSD_COLOR_CSS }} />
          <div>
            <div className="text-xs font-semibold uppercase tracking-[0.02em] text-muted">≈ FSD</div>
            <div className="text-[21px] font-semibold leading-tight tabular tracking-[-0.015em]">
              {fsdDistance(f.fsd_km, units.length)} <span className="text-[15px] font-normal text-muted">· {pctLabel(f.pct)} of {fsdDistance(f.driven_km, units.length)}</span>
            </div>
          </div>
        </div>
        <p className="min-w-0 flex-1 text-xs text-subtle">
          {FSD_NOTE} {f.denominator === 'telemetry' ? 'The share uses the car’s own odometer counter.' : 'The share uses the drive distance.'}
        </p>
      </CardBody>
    </Card>
  )
}

/** Shading colour for FSD stretches: Apple purple, distinct from the blue power scale and green regen. */
const FSD_RGBA: [number, number, number, number] = [175, 82, 222, 150]
const FSD_COLOR_CSS = 'rgb(175 82 222)'

/** Route drawn along its path (TripsLayer) with a moving dot, coloured by power; FSD stretches shaded underneath. */
function RouteMap({ d, fsd }: { d: DriveDetail; fsd: DriveFsd | null }) {
  const { resolvedTheme } = useApp()
  const dark = resolvedTheme === 'dark'
  const reduced = useReducedMotion()
  const pts = d.path
  const t0 = pts[0]?.[2] ?? 0
  const tEnd = (pts[pts.length - 1]?.[2] ?? t0) - t0
  const [time, setTime] = useState(reduced ? tEnd : 0)
  const [run, setRun] = useState(0)
  const holder = useRef<HTMLDivElement>(null)

  useGSAP(
    () => {
      if (reduced || tEnd <= 0) {
        setTime(tEnd)
        return
      }
      const o = { v: 0 }
      gsap.to(o, { v: tEnd, duration: Math.min(2.5, 1.2 + pts.length / 1500), ease: 'power1.inOut', delay: 0.4, onUpdate: () => setTime(o.v) })
    },
    { dependencies: [run, tEnd, reduced], scope: holder },
  )

  const trip = useMemo(
    () => [{ path: pts.map((p) => [p[1], p[0]] as [number, number]), timestamps: pts.map((p) => p[2] - t0), colors: pts.map((p) => powerColor(p[4], dark)) }],
    [pts, t0, dark],
  )
  const fsdTrips = useMemo(() => (fsd ? fsdRuns(pts, fsd.segments) : []), [pts, fsd])
  const head = useMemo(() => {
    if (!pts.length) return null
    let i = pts.findIndex((p) => p[2] - t0 >= time)
    if (i < 0) i = pts.length - 1
    return pts[i]
  }, [pts, t0, time])

  const layers = useMemo(
    () => [
      new TripsLayer<(typeof trip)[number]>({
        id: 'route-shadow',
        data: trip,
        getPath: (x) => x.path,
        getTimestamps: (x) => x.timestamps,
        getColor: dark ? [0, 0, 0, 160] : [255, 255, 255, 230],
        widthMinPixels: 8,
        capRounded: true,
        jointRounded: true,
        trailLength: 1e12,
        currentTime: time,
        fadeTrail: false,
      }),
      fsdTrips.length
        ? new TripsLayer<(typeof fsdTrips)[number]>({
            id: 'route-fsd',
            data: fsdTrips,
            getPath: (x) => x.path,
            getTimestamps: (x) => x.timestamps,
            getColor: FSD_RGBA,
            widthMinPixels: 14,
            capRounded: true,
            jointRounded: true,
            trailLength: 1e12,
            currentTime: time,
            fadeTrail: false,
          })
        : null,
      new TripsLayer<(typeof trip)[number]>({
        id: 'route',
        data: trip,
        getPath: (x) => x.path,
        getTimestamps: (x) => x.timestamps,
        getColor: ((x: (typeof trip)[number]) => x.colors) as never,
        widthMinPixels: 5,
        capRounded: true,
        jointRounded: true,
        trailLength: 1e12,
        currentTime: time,
        fadeTrail: false,
      }),
      new ScatterplotLayer<{ p: [number, number]; kind: 'start' | 'end' }>({
        id: 'ends',
        data: pts.length
          ? [
              { p: [pts[0][1], pts[0][0]], kind: 'start' },
              { p: [pts[pts.length - 1][1], pts[pts.length - 1][0]], kind: 'end' },
            ]
          : [],
        getPosition: (x) => x.p,
        getFillColor: (x) => (x.kind === 'start' ? [22, 163, 74, 255] : [10, 10, 10, 255]),
        getLineColor: [255, 255, 255, 255],
        stroked: true,
        lineWidthMinPixels: 2,
        radiusMinPixels: 6,
      }),
      head && time < tEnd
        ? new ScatterplotLayer<PathPoint>({
            id: 'head',
            data: [head],
            getPosition: (p) => [p[1], p[0]],
            getFillColor: [255, 255, 255, 255],
            getLineColor: [0, 111, 255, 255],
            stroked: true,
            lineWidthMinPixels: 3,
            radiusMinPixels: 7,
            updateTriggers: { getPosition: time },
          })
        : null,
    ],
    [trip, fsdTrips, time, head, pts, tEnd, dark],
  )

  const bounds = useMemo(() => boundsOf(pts.map((p) => [p[1], p[0]])), [pts])
  return (
    <Card className="relative h-[46vh] min-h-72 overflow-hidden md:h-[480px]" data-reveal>
      <div ref={holder} className="absolute inset-0">
        <MapView className="absolute inset-0" layers={layers} fitTo={bounds} pitch={reduced ? 0 : 30} fitPadding={56}>
          <div className="absolute bottom-4 left-4 z-10 flex max-w-[calc(100%-4.5rem)] flex-wrap items-center gap-x-3 gap-y-1 rounded-2xl bg-popover px-3 py-1.5 text-xs text-muted shadow-pop">
            <span className="flex items-center gap-1.5">
              <span className="flex h-1.5 w-6 overflow-hidden rounded-full">
                <span className="flex-1 bg-[#93c0ff]" />
                <span className="flex-1 bg-[#006fff]" />
                <span className="flex-1 bg-[#17258c]" />
              </span>
              Power
            </span>
            <span className="flex items-center gap-1.5">
              <span className="h-1.5 w-4 rounded-full bg-ok" /> Regen
            </span>
            {fsdTrips.length ? (
              <span className="flex items-center gap-1.5" title={FSD_NOTE}>
                <span className="h-2.5 w-4 rounded-full" style={{ background: FSD_COLOR_CSS, opacity: 0.7 }} /> {FSD_LEGEND}
              </span>
            ) : null}
          </div>
          {!reduced ? (
            <button type="button" onClick={() => setRun((r) => r + 1)} className="absolute bottom-12 right-4 z-10 grid size-8 place-items-center rounded-full bg-popover text-fg/80 shadow-pop hover:text-fg" aria-label="Replay route">
              <Play className="size-4" />
            </button>
          ) : null}
        </MapView>
      </div>
    </Card>
  )
}

function chartsOption(path: PathPoint[], u: Units, t: ChartTheme): EChartOption {
  const base = baseOption(t)
  const grids = [0, 1, 2, 3].map((i) => ({ left: 44, right: 12, top: 22 + i * 128, height: 92 }))
  const xs = path.map((p) => p[2])
  const mk = (i: number, name: string) => ({
    type: 'value',
    gridIndex: i,
    name,
    nameLocation: 'end',
    nameGap: 8,
    scale: true,
    ...axis(t, { splitNumber: 2, nameTextStyle: { color: t.subtle, fontSize: 11, align: 'right', padding: [0, 6, 0, 0] }, axisLabel: { color: t.subtle, fontSize: 11, margin: 8, formatter: (v: number) => compactNumber(v) } }),
  })
  // Nulls stay null so a gap in the telemetry breaks the line instead of plunging to 0.
  const pts = (data: (number | null)[]) => data.map((v, k) => [xs[k], v])
  const line = (i: number, data: (number | null)[], color: string, area = false) => lineSeries(t, { color, data: pts(data), xAxisIndex: i, yAxisIndex: i, area, sample: true, width: 2 })
  const labels = ['Speed', 'Power', 'Regen', 'Elevation', 'Battery']
  const unitsL = [speedLabel(u.length), 'kW', 'kW', 'm', '%']
  const colors = [t.accent, t.fg, t.regen, t.muted, t.muted]
  return {
    ...base,
    legend: { show: false },
    grid: grids,
    axisPointer: { link: [{ xAxisIndex: 'all' }] },
    tooltip: {
      ...tooltipBase(t),
      trigger: 'axis',
      formatter: (ps: { axisValue: number; seriesIndex: number; value: [number, number | null] }[]) => {
        const time = new Date(ps[0]?.axisValue ?? 0).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' })
        const rows = ps
          .filter((p) => p.value[1] != null && !(p.seriesIndex === 2 && p.value[1] === 0) && !(p.seriesIndex === 1 && p.value[1] === 0 && ps.some((q) => q.seriesIndex === 2 && (q.value[1] ?? 0) < 0)))
          .sort((a, b) => a.seriesIndex - b.seriesIndex)
          .map((p) => ({ label: labels[p.seriesIndex], value: num(p.value[1]), unit: unitsL[p.seriesIndex], color: colors[p.seriesIndex] }))
        return tooltipCard(t, time, rows)
      },
    },
    dataZoom: [insideZoom({ xAxisIndex: [0, 1, 2, 3] })],
    xAxis: grids.map((_, i) => ({ type: 'time', gridIndex: i, ...xaxis(t, { axisLabel: { show: i === 3, color: t.subtle, fontSize: 11, margin: 10, hideOverlap: true } }) })),
    yAxis: [
      mk(0, speedLabel(u.length)),
      mk(1, 'kW'),
      mk(2, 'm'),
      { ...mk(3, '%'), scale: false, min: (v: { min: number }) => Math.max(0, Math.floor(v.min / 10) * 10), max: (v: { max: number }) => Math.min(100, Math.ceil(v.max / 10) * 10) },
    ],
    series: [
      line(0, path.map((p) => (p[3] != null ? +speed(p[3], u.length).toFixed(1) : null)), t.accent, true),
      line(1, path.map((p) => (p[4] == null ? null : p[4] >= 0 ? p[4] : 0)), t.fg),
      line(1, path.map((p) => (p[4] == null ? null : p[4] < 0 ? p[4] : 0)), t.regen),
      line(2, path.map((p) => p[5]), t.muted),
      line(3, path.map((p) => p[6]), t.muted),
    ],
  }
}
