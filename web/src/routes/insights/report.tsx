import { createFileRoute } from '@tanstack/react-router'
import { useState } from 'react'
import { NavArrowLeft, NavArrowRight, Printer } from 'iconoir-react'
import { useRecap } from '@/api/queries'
import type { Recap } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/ui/states'
import { co2Label, monthTitle, shiftMonth, tripTitle } from '@/lib/insights'
import { savingsCaption } from '@/lib/fuel'
import { duration, fmt, money, num, placeName } from '@/lib/format'
import { distance, distanceLabel, efficiency, effLabel, type Units } from '@/lib/units'

export const Route = createFileRoute('/insights/report')({ component: ReportPage })

function ReportPage() {
  const { carId, car, units } = useApp()
  // The browser's current month (recap months are UTC calendar months).
  const now = new Date()
  const current = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`
  const [month, setMonth] = useState(current)
  const q = useRecap(carId, { month })
  return (
    <Reveal className="space-y-8" deps={[carId, month, !!q.data]}>
      <div className="flex flex-wrap items-center justify-between gap-3" data-noprint data-reveal>
        <div className="flex items-center gap-1">
          <Button variant="secondary" size="icon" aria-label="Previous month" onClick={() => setMonth((m) => shiftMonth(m, -1))}>
            <NavArrowLeft />
          </Button>
          <span className="min-w-40 text-center text-[17px] font-semibold">{monthTitle(month)}</span>
          <Button variant="secondary" size="icon" aria-label="Next month" disabled={month >= current} onClick={() => setMonth((m) => shiftMonth(m, 1))}>
            <NavArrowRight />
          </Button>
        </div>
        <Button onClick={() => window.print()} disabled={!q.data}>
          <Printer /> Print
        </Button>
      </div>
      {q.isError ? (
        <Card>
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </Card>
      ) : !q.data ? (
        <Skeleton className="h-[60vh] rounded-xl" />
      ) : (
        <Report r={q.data} units={units} carName={car?.label ?? 'Car'} month={month} />
      )}
    </Reveal>
  )
}

function Stat({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div className="report-tile rounded-lg bg-elev px-4 py-3.5" data-reveal>
      <div className="text-[24px] font-semibold leading-tight tracking-[-0.02em] tabular">{value}</div>
      <div className="mt-1 text-[12px] text-muted">{label}</div>
      {sub ? <div className="text-[12px] text-subtle">{sub}</div> : null}
    </div>
  )
}

function Report({ r, units, carName, month }: { r: Recap; units: Units; carName: string; month: string }) {
  const dl = distanceLabel(units.length)
  const co2 = co2Label(r.savings.co2_saved_kg)
  const days = r.buckets.filter((b) => b.distance_km > 0 || b.cost != null)
  return (
    <article className="report space-y-8">
      <header className="flex flex-wrap items-end justify-between gap-2 border-b border-line pb-4" data-reveal>
        <div>
          <div className="text-xs font-semibold uppercase tracking-[0.04em] text-muted">Aperture · monthly report</div>
          <h2 className="text-[28px] font-semibold tracking-[-0.02em]">
            {carName} · {monthTitle(month)}
          </h2>
        </div>
        <div className="text-[13px] text-subtle">Generated {new Date().toLocaleDateString()}</div>
      </header>

      <section className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
        <Stat label="Distance" value={`${num(distance(r.distance_km, units.length))} ${dl}`} sub={`${r.drives} drives · ${r.days_driven} days`} />
        <Stat label="Time driving" value={duration(r.driving_min)} />
        <Stat label="Energy used" value={fmt.kwh(r.energy_kwh, 0)} sub={`+ ${num(r.idle_kwh, 1)} kWh standby`} />
        <Stat label="Efficiency" value={r.efficiency_wh_km != null ? `${num(efficiency(r.efficiency_wh_km, units.length))} ${effLabel(units.length)}` : '—'} />
        <Stat label="Charged" value={fmt.kwh(r.added_kwh, 0)} sub={`${r.charging_sessions} sessions · AC ${num(r.ac_kwh)} / DC ${num(r.dc_kwh)} kWh`} />
        <Stat label="Charging cost" value={money(r.cost, units.currency)} sub={r.cost_per_100km != null ? `${money(r.cost_per_100km * (units.length === 'mi' ? 1.609344 : 1), units.currency)} per 100 ${dl}` : undefined} />
        <Stat
          label={r.savings.ev_cost_complete ? 'Saved vs. gas' : 'Saved vs. gas (incomplete)'}
          value={money(r.savings.saved, units.currency)}
          sub={`gas ≈ ${money(r.savings.petrol_cost, units.currency)} · ${r.savings.fuel.vehicle.label}`}
        />
        <Stat label="CO₂ avoided" value={co2 ? `${num(co2.value, co2.unit === 't' ? 2 : 0)} ${co2.unit}` : '—'} sub={`grid ${num(r.savings.ev_co2_kg)} kg`} />
      </section>

      <div className="grid grid-cols-[minmax(0,1fr)] gap-8 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
        <section className="report-tile" data-reveal>
          <h3 className="mb-2 text-[17px] font-semibold">Day by day</h3>
          {days.length ? (
            <table className="w-full text-[14px] tabular">
              <thead>
                <tr className="border-b border-line text-left text-[12px] text-muted">
                  <th className="py-1.5 font-medium">Day</th>
                  <th className="py-1.5 text-right font-medium">Distance</th>
                  <th className="py-1.5 text-right font-medium">Energy</th>
                  <th className="py-1.5 text-right font-medium">Cost</th>
                </tr>
              </thead>
              <tbody>
                {days.map((b) => (
                  <tr key={b.start} className="border-b border-line last:border-0">
                    <td className="py-1.5">{new Date(b.start).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', timeZone: 'UTC' })}</td>
                    <td className="py-1.5 text-right">{num(distance(b.distance_km, units.length), 1)} {dl}</td>
                    <td className="py-1.5 text-right">{fmt.kwh(b.energy_kwh)}</td>
                    <td className="py-1.5 text-right">{money(b.cost, units.currency)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <p className="text-[14px] text-muted">No drives or charges this month.</p>
          )}
        </section>

        <div className="space-y-8">
          <section className="report-tile" data-reveal>
            <h3 className="mb-2 text-[17px] font-semibold">Top places</h3>
            {r.top_places.length ? (
              <ol className="space-y-1 text-[14px]">
                {r.top_places.map((p, i) => (
                  <li key={p.name} className="flex justify-between gap-3">
                    <span className="truncate">
                      {i + 1}. {p.name}
                    </span>
                    <span className="shrink-0 text-muted">{p.visits}×</span>
                  </li>
                ))}
              </ol>
            ) : (
              <p className="text-[14px] text-muted">—</p>
            )}
          </section>
          <section className="report-tile" data-reveal>
            <h3 className="mb-2 text-[17px] font-semibold">Highlights</h3>
            <dl className="space-y-2 text-[14px]">
              <Row k="Longest trip" v={r.longest_trip ? `${tripTitle(r.longest_trip)} · ${num(distance(r.longest_trip.distance_km, units.length))} ${dl}` : '—'} />
              <Row k="Longest drive" v={r.longest_drive ? `${placeName(r.longest_drive.start)} → ${placeName(r.longest_drive.end)} · ${fmt.dist(r.longest_drive.distance_km, units)}` : '—'} />
              <Row
                k="Most efficient drive"
                v={r.most_efficient_drive ? `${placeName(r.most_efficient_drive.end)} · ${fmt.eff(r.most_efficient_drive.efficiency_wh_km, units)}` : '—'}
              />
            </dl>
          </section>
        </div>
      </div>
      <p className="text-[12px] text-subtle">
        {savingsCaption(r.savings, units.length)} Costs include only sessions with a known price.
      </p>
    </article>
  )
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div>
      <dt className="text-[12px] text-muted">{k}</dt>
      <dd className="truncate">{v}</dd>
    </div>
  )
}
