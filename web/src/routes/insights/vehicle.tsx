import { createFileRoute, Link } from '@tanstack/react-router'
import { useRecalls, useVehicle } from '@/api/queries'
import type { RecallList, VehicleReport, WarrantyItem } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Reveal } from '@/components/fx/reveal'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState, ErrorState } from '@/components/ui/states'
import { SpecBlock, StatTile } from '@/components/dashboard/StatTile'
import { num, shortDate } from '@/lib/format'
import { distance, distanceLabel, effLabel, efficiency as effUnit, type Units } from '@/lib/units'
import { chemistryLabel, chemistryShort, decodeRows, efficiencyVerdict, recallFlags, timeLeft, warrantyDistance, warrantyProgress } from '@/lib/vehicle'

export const Route = createFileRoute('/insights/vehicle')({ component: VehiclePage })

function VehiclePage() {
  const { carId, units } = useApp()
  const q = useVehicle(carId)
  const r = q.data
  const recalls = useRecalls(carId, !!r?.settings.nhtsa_recalls)
  if (q.isError)
    return (
      <Card>
        <ErrorState error={q.error} onRetry={() => q.refetch()} />
      </Card>
    )
  return (
    <Reveal className="space-y-10" deps={[carId, !!r]}>
      <Hero r={r} loading={q.isLoading} />
      <section className="grid grid-cols-2 gap-3 sm:gap-5 lg:grid-cols-4">
        <StatTile label="Usable when new" loading={q.isLoading} value={r?.profile.spec?.usable_kwh} format={(v) => num(v, 1)} unit="kWh" sub={r?.profile.spec?.confidence === 'approx' ? 'approximate' : undefined} />
        <StatTile
          label="Battery health"
          loading={q.isLoading}
          value={r?.battery.health_pct}
          format={(v) => num(v, 1)}
          unit="%"
          sub={r ? (r.battery.basis === 'nominal' ? 'vs. nominal capacity' : 'vs. first months (estimate)') : undefined}
        />
        <StatTile
          label="EPA range"
          loading={q.isLoading}
          value={r?.profile.spec?.epa_range_km != null ? distance(r.profile.spec.epa_range_km, units.length) : null}
          format={(v) => num(v)}
          unit={distanceLabel(units.length)}
        />
        <StatTile label="Peak DC charging" loading={q.isLoading} value={r?.profile.spec?.peak_dc_kw} format={(v) => num(v)} unit="kW" />
      </section>
      {r ? (
        <>
          <div className="grid gap-5 lg:grid-cols-2">
            <AdviceCard r={r} />
            <EfficiencyCard r={r} units={units} />
          </div>
          <WarrantyCard r={r} units={units} />
          <CurveCard r={r} />
          <div className="grid gap-5 lg:grid-cols-2">
            <IdentityCard r={r} />
            <RecallsCard enabled={r.settings.nhtsa_recalls} list={recalls.data} loading={recalls.isLoading} error={recalls.error} />
          </div>
          <SpecNote r={r} />
        </>
      ) : (
        <Skeleton className="h-64" />
      )}
    </Reveal>
  )
}

function Hero({ r, loading }: { r: VehicleReport | undefined; loading: boolean }) {
  const p = r?.profile
  const title = p ? [p.model_year, p.model_name].filter(Boolean).join(' ') || 'Unknown model' : ''
  return (
    <Card data-reveal>
      <CardBody className="grid gap-6 px-tile py-8 sm:px-8 sm:py-10 md:grid-cols-[1.4fr_1fr] md:items-end">
        <div className="min-w-0">
          {loading || !p ? (
            <Skeleton className="h-14 w-72" />
          ) : (
            <>
              <div className="text-[40px] font-semibold leading-[1.05] tracking-[-0.03em] sm:text-[48px]">{title}</div>
              <p className="mt-3 text-[15px] text-muted">{p.spec?.label ?? 'No matching spec yet'}</p>
            </>
          )}
          <div className="mt-4 flex flex-wrap gap-2">
            {p ? (
              <>
                <Badge tone="accent">{chemistryShort(p.chemistry)}</Badge>
                {p.vehicle_class ? <Badge>{p.vehicle_class}</Badge> : null}
                {p.spec?.confidence === 'approx' ? <Badge tone="warn">approx. specs</Badge> : null}
                {p.nhtsa ? <Badge tone="ok">NHTSA checked</Badge> : null}
              </>
            ) : null}
          </div>
        </div>
        <dl className="grid grid-cols-1 gap-x-6 gap-y-4 text-sm sm:grid-cols-2">
          <Fact label="Factory" value={p?.factory} />
          <Fact label="Drive unit" value={p?.drive_unit} />
          <Fact label="Battery" value={p ? chemistryLabel(p.chemistry) : undefined} />
          <Fact label="VIN" value={p?.vin_masked} mono />
        </dl>
      </CardBody>
    </Card>
  )
}

function Fact({ label, value, mono }: { label: string; value: string | null | undefined; mono?: boolean }) {
  return (
    <div className="min-w-0">
      <dt className="text-[12px] text-subtle">{label}</dt>
      <dd className={`mt-0.5 truncate font-medium ${mono ? 'font-mono text-[13px]' : ''}`} title={value ?? undefined}>
        {value ?? '—'}
      </dd>
    </div>
  )
}

function AdviceCard({ r }: { r: VehicleReport }) {
  const a = r.advice
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Charging" title={a.headline} />
      <CardBody>
        <p className="text-[15px] leading-relaxed text-muted">{a.detail}</p>
        <div className="mt-5 flex items-end gap-6">
          <SpecBlock value={a.daily_limit_pct} unit="%" caption="Daily charge limit" />
          {a.weekly_full ? <SpecBlock text="Weekly" caption="Charge to 100 %" /> : null}
        </div>
      </CardBody>
    </Card>
  )
}

function EfficiencyCard({ r, units }: { r: VehicleReport; units: Units }) {
  const e = r.efficiency
  const max = Math.max(e.rated_wh_km ?? 0, e.real_wh_km ?? 0, 1)
  const bar = (label: string, v: number | null, tone: string) => (
    <div>
      <div className="flex justify-between text-[13px]">
        <span className="text-muted">{label}</span>
        <span className="font-medium tabular">{v != null ? `${num(effUnit(v, units.length))} ${effLabel(units.length)}` : '—'}</span>
      </div>
      <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-sunken">
        <div className={`h-full rounded-full ${tone}`} style={{ width: `${v != null ? (v / max) * 100 : 0}%` }} />
      </div>
    </div>
  )
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Efficiency" title={efficiencyVerdict(e.ratio_pct)} subtitle={`Over ${num(distance(e.distance_km, units.length))} ${distanceLabel(units.length)} of driving`} />
      <CardBody className="space-y-4">
        {bar('Rated (EPA, battery side)', e.rated_wh_km, 'bg-subtle')}
        {bar('Yours (TeslaMate)', e.real_wh_km, 'bg-accent')}
      </CardBody>
    </Card>
  )
}

function WarrantyRow({ title, item, delivery, odometer, units }: { title: string; item: WarrantyItem; delivery: string; odometer: number | null; units: Units }) {
  const p = warrantyProgress(item, delivery, odometer)
  return (
    <div className="rounded-lg bg-inset px-4 py-3 sm:px-5 sm:py-4">
      <div className="flex items-baseline justify-between gap-3">
        <div className="font-medium">{title}</div>
        <Badge tone={item.active ? 'ok' : 'neutral'}>{item.active ? timeLeft(item.days_left) : 'Expired'}</Badge>
      </div>
      <div className="mt-1 text-[13px] text-muted">
        {item.years} years or {warrantyDistance(item.km, units.length)} · ends {shortDate(item.ends_on)}
        {item.km_left != null ? ` · ${num(distance(item.km_left, units.length))} ${distanceLabel(units.length)} left` : ''}
      </div>
      <div className="mt-3 space-y-1.5" aria-hidden>
        <Track label="Time" pct={p.timePct} />
        {p.distancePct != null ? <Track label="Distance" pct={p.distancePct} /> : null}
      </div>
    </div>
  )
}

function Track({ label, pct }: { label: string; pct: number }) {
  return (
    <div className="flex items-center gap-3 text-[12px] text-subtle">
      <span className="w-14">{label}</span>
      <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-sunken">
        <div className="h-full rounded-full bg-accent" style={{ width: `${pct}%` }} />
      </div>
      <span className="w-10 text-right tabular">{num(pct)}%</span>
    </div>
  )
}

function WarrantyCard({ r, units }: { r: VehicleReport; units: Units }) {
  const w = r.warranty
  return (
    <Card data-reveal>
      <CardHeader
        eyebrow="Warranty"
        title="Battery and drive unit"
        subtitle={
          w ? (
            <>
              From {shortDate(w.delivery_date)} ({w.delivery_source === 'override' ? 'your delivery date' : 'first TeslaMate data'}) ·{' '}
              <Link to="/settings/$section" params={{ section: 'vehicle' }} className="text-link">
                change
              </Link>
            </>
          ) : undefined
        }
      />
      <CardBody>
        {w ? (
          <div className="grid gap-4 md:grid-cols-2">
            <WarrantyRow title="Battery" item={w.battery} delivery={w.delivery_date} odometer={w.odometer_km} units={units} />
            <WarrantyRow title="Drive unit" item={w.drive_unit} delivery={w.delivery_date} odometer={w.odometer_km} units={units} />
          </div>
        ) : (
          <EmptyState title="No warranty terms" hint="Aperture needs the model and model year to look up the warranty." />
        )}
        {w && r.profile.spec?.battery_warranty.min_retention_pct ? (
          <p className="mt-3 text-[13px] text-subtle">Covers capacity loss below {r.profile.spec.battery_warranty.min_retention_pct}% within the warranty period.</p>
        ) : null}
      </CardBody>
    </Card>
  )
}

function CurveCard({ r }: { r: VehicleReport }) {
  const c = r.charging_curve
  return (
    <Card data-reveal>
      <CardHeader
        eyebrow="DC charging"
        title={c.slow_count ? `${c.slow_count} slow session${c.slow_count === 1 ? '' : 's'}` : 'Charging at full speed'}
        subtitle={`Sessions that started at ≤ ${c.min_start_soc}% and peaked below ${c.threshold_pct}% of the rated ${c.rated_peak_kw != null ? `${num(c.rated_peak_kw)} kW` : 'peak'}.`}
      />
      <CardBody>
        <div className="grid grid-cols-3 gap-4">
          <SpecBlock value={c.sessions} caption="DC sessions checked" />
          <SpecBlock value={c.median_peak_kw} unit="kW" caption="Median peak" />
          <SpecBlock value={c.median_ratio_pct} unit="%" caption="Of rated peak" />
        </div>
        {c.slow.length ? (
          <ul className="mt-5 divide-y divide-line rounded-lg bg-inset">
            {c.slow.slice(0, 6).map((s) => (
              <li key={s.charge_id}>
                <Link to="/charging/$id" params={{ id: String(s.charge_id) }} className="flex items-center justify-between gap-4 px-4 py-3 text-sm hover:bg-elev-hover">
                  <div className="min-w-0">
                    <div className="truncate font-medium">{s.place_name ?? 'Unknown place'}</div>
                    <div className="text-[12px] text-subtle">
                      {shortDate(s.start_date)} · started at {num(s.start_battery_level)}%{s.fast_charger_brand ? ` · ${s.fast_charger_brand}` : ''}
                    </div>
                  </div>
                  <div className="shrink-0 text-right">
                    <div className="font-semibold tabular">{num(s.power_max_kw)} kW</div>
                    <div className="text-[12px] text-warn">{num(s.ratio_pct)}% of rated</div>
                  </div>
                </Link>
              </li>
            ))}
          </ul>
        ) : null}
      </CardBody>
    </Card>
  )
}

function IdentityCard({ r }: { r: VehicleReport }) {
  const p = r.profile
  const d = p.decode
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Identity" title="Decoded from the VIN" subtitle={d ? (d.check_digit_ok ? 'Check digit valid' : 'Check digit does not match') : 'TeslaMate has no VIN for this car'} />
      <CardBody>
        {d ? (
          <table className="w-full text-sm">
            <tbody className="divide-y divide-line">
              {decodeRows(d).map((row) => (
                <tr key={row.pos}>
                  <td className="w-12 py-2 align-top font-mono text-[12px] text-subtle">{row.pos}</td>
                  <td className="w-32 py-2 align-top text-muted">{row.name}</td>
                  <td className={`py-2 align-top ${row.known ? '' : 'text-subtle'}`}>
                    {row.code ? <span className="mr-2 font-mono text-[12px] text-subtle">{row.code}</span> : null}
                    {row.value}
                  </td>
                </tr>
              ))}
              {p.wheels ? (
                <tr>
                  <td className="py-2 font-mono text-[12px] text-subtle">—</td>
                  <td className="py-2 text-muted">Wheels</td>
                  <td className="py-2">
                    {p.wheels.diameter_in ? `${p.wheels.diameter_in}″ ` : ''}
                    {p.wheels.tyre_front ? (p.wheels.tyre_rear && p.wheels.tyre_rear !== p.wheels.tyre_front ? `${p.wheels.tyre_front} / ${p.wheels.tyre_rear}` : p.wheels.tyre_front) : p.wheels.wheel_type}
                  </td>
                </tr>
              ) : null}
            </tbody>
          </table>
        ) : null}
        {p.nhtsa ? (
          <div className="mt-4 rounded-lg bg-inset px-4 py-3 text-[13px]">
            <div className="font-medium">NHTSA cross-check</div>
            <ul className="mt-1 space-y-0.5 text-muted">
              {p.nhtsa.cross_check.map((c) => (
                <li key={c.field}>
                  {c.field.replace('_', ' ')}: {c.agree == null ? 'not compared' : c.agree ? 'matches' : `differs (${c.offline ?? '—'} vs ${c.nhtsa ?? '—'})`}
                </li>
              ))}
            </ul>
          </div>
        ) : r.nhtsa_error ? (
          <div className="mt-4 text-[13px] text-danger">NHTSA: {r.nhtsa_error}</div>
        ) : null}
      </CardBody>
    </Card>
  )
}

function RecallsCard({ enabled, list, loading, error }: { enabled: boolean; list: RecallList | undefined; loading: boolean; error: unknown }) {
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Safety" title="Recalls" subtitle={list?.fetched_at ? `NHTSA, ${list.model} ${list.model_year} · updated ${shortDate(list.fetched_at)}` : undefined} />
      <CardBody>
        {!enabled ? (
          <EmptyState
            title="Recall check is off"
            hint={
              <>
                Turn on “Check recalls” in{' '}
                <Link to="/settings/$section" params={{ section: 'vehicle' }} className="text-link">
                  Settings
                </Link>
                . Only the make, model and year are sent to NHTSA.
              </>
            }
          />
        ) : loading ? (
          <Skeleton className="h-32" />
        ) : error ? (
          <ErrorState error={error} />
        ) : list?.error ? (
          <div className="text-sm text-danger">{list.error}</div>
        ) : !list?.items.length ? (
          <EmptyState title="No recalls" hint="NHTSA lists no recalls for this model and year." />
        ) : (
          <ul className="space-y-3">
            {list.items.map((x) => (
              <li key={x.campaign} className="rounded-lg bg-inset px-4 py-3">
                <div className="flex flex-wrap items-baseline justify-between gap-2">
                  <div className="text-sm font-medium">{x.component ?? 'Recall'}</div>
                  <div className="font-mono text-[12px] text-subtle">
                    {x.campaign}
                    {x.report_date ? ` · ${shortDate(x.report_date)}` : ''}
                  </div>
                </div>
                {x.summary ? <p className="mt-1 text-[13px] leading-relaxed text-muted">{x.summary}</p> : null}
                {recallFlags(x).length ? (
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {recallFlags(x).map((f) => (
                      <Badge key={f} tone={f === 'Over-the-air fix' ? 'ok' : 'danger'}>
                        {f}
                      </Badge>
                    ))}
                  </div>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </CardBody>
    </Card>
  )
}

function SpecNote({ r }: { r: VehicleReport }) {
  const s = r.profile.spec
  return (
    <p className="max-w-3xl text-[13px] leading-relaxed text-subtle" data-reveal>
      The model, year, plant, battery and drive unit are decoded from the VIN on this server, using Tesla’s VIN filings with NHTSA; codes that aren’t in those tables
      are shown as unknown. {s ? `Specs come from a reviewed table (matched on ${s.matched_on.join(', ')})${s.confidence === 'approx' ? '; usable capacity is approximate because Tesla does not publish it' : ''}.` : ''}
    </p>
  )
}
