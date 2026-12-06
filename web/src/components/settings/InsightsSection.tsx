import { useState } from 'react'
import { Refresh } from 'iconoir-react'
import { useFuel, useInsightSettings, useSyncFuel, useUpdateFuel, useUpdateInsightSettings } from '@/api/queries'
import type { EiaArea, FuelPriceSource, FuelStatus, InsightSettings, VehicleClassId } from '@/api/types'
import { useApp } from '@/hooks/app'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Segmented } from '@/components/ui/segmented'
import { Select } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { ErrorState } from '@/components/ui/states'
import { INSIGHT_BOUNDS, type NumericInsightKey, validateInsightSetting } from '@/lib/insights'
import {
  FALLBACK_TEXT, comparedWith, consumptionLabel, fuelUnit, l100ToMpg, mpgToL100, pricePerLitre, pricePerUnit,
} from '@/lib/fuel'
import { currencySymbol, money, relative, shortDate } from '@/lib/format'
import type { LengthUnit } from '@/lib/units'
import { BlockedNotice, BlockedPill, KeyField, LoadingRows, SaveState, SettingsGroup, SettingsRow, shows, useUiSecrets, type Part } from './ios'
import { useBlockedLabel } from './useBlocked'
import { envOnlyHint, externalReason, isExternal, saveErrorMessage, sourceLabel } from '@/lib/secrets'

function Row({ label, hint, children, sid }: { label: React.ReactNode; hint?: React.ReactNode; children?: React.ReactNode; sid?: string }) {
  return (
    <SettingsRow sid={sid} label={label} hint={hint}>
      {children}
    </SettingsRow>
  )
}

/** Number input that saves on blur / Enter when valid. `toStored` maps the shown value to the stored one. */
function NumberField({
  k, value, unit, step, onSave, shown: shownValue, toStored, label,
}: {
  k: NumericInsightKey
  value: number
  unit: string
  step: number
  onSave: (k: NumericInsightKey, v: number) => void
  shown?: number
  toStored?: (v: number) => number
  label?: string
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const display = shownValue ?? value
  const shown = draft ?? String(Math.round(display * 1000) / 1000)
  const stored = (raw: string) => (toStored ? toStored(Number(raw)) : Number(raw))
  const error = draft != null ? validateInsightSetting(k, stored(draft)) : null
  const commit = () => {
    if (draft == null) return
    const v = stored(draft)
    if (!validateInsightSetting(k, v) && Math.abs(v - value) > 1e-9) onSave(k, v)
    if (!validateInsightSetting(k, v)) setDraft(null)
  }
  const [lo, hi] = INSIGHT_BOUNDS[k]
  return (
    <div className="flex flex-col items-start gap-1 sm:items-end">
      <div className="flex items-center gap-2">
        <Input
          type="number"
          inputMode="decimal"
          aria-label={label ?? k}
          min={toStored ? undefined : lo}
          max={toStored ? undefined : hi}
          step={step}
          value={shown}
          aria-invalid={!!error}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === 'Enter' && commit()}
          className="h-9 w-28 text-right tabular"
        />
        <span className="w-24 text-sm text-muted">{unit}</span>
      </div>
      {error ? <div className="text-xs text-danger">{toStored ? 'Out of range' : error}</div> : null}
    </div>
  )
}

type VehicleChoice = 'auto' | 'custom' | VehicleClassId

function vehicleChoice(s: InsightSettings): VehicleChoice {
  if (s.vehicle_mode === 'custom') return 'custom'
  if (s.vehicle_mode === 'class' && s.vehicle_class) return s.vehicle_class
  return 'auto'
}

const shortDay = (d: string) => shortDate(`${d}T12:00:00Z`)

/** EIA key: never shown; status only unless APERTURE_ALLOW_UI_SECRETS (same pattern as the DCFC key). */
function EiaKey({ f }: { f: FuelStatus }) {
  const update = useUpdateFuel()
  const uiSecrets = useUiSecrets()
  const env = isExternal(f.eia.key.source)
  const readOnly = env
    ? externalReason(f.eia.key.source, 'APERTURE_EIA_API_KEY')
    : !f.eia.key.writable
      ? `Mount a volume at ${f.eia.key.state_dir || '/data/state'} to save keys from Settings, or set APERTURE_EIA_API_KEY.`
      : null
  return (
    <Row
      sid="fuel.eia"
      label="EIA API key"
      hint={
        f.eia.key.configured ? (
          uiSecrets ? sourceLabel(f.eia.key) : envOnlyHint('APERTURE_EIA_API_KEY', f.eia.key)
        ) : (
          <>
            Free key from{' '}
            <a href="https://www.eia.gov/opendata/register.php" target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
              eia.gov/opendata
            </a>
            {uiSecrets ? null : <span className="block">{envOnlyHint('APERTURE_EIA_API_KEY')}</span>}
          </>
        )
      }
    >
      <KeyField
        configured={f.eia.key.configured}
        last4={f.eia.key.last4}
        source={f.eia.key.source}
        readOnly={env ? null : readOnly}
        placeholder="Your EIA API key"
        ariaLabel="EIA API key"
        validate={(v) => (v.trim() !== '' && !/^[A-Za-z0-9_-]{8,128}$/.test(v.trim()) ? 'An EIA key is 8–128 letters, digits, - or _.' : null)}
        pending={update.isPending}
        onSave={(v, done) => update.mutate({ eia_api_key: v }, { onSuccess: done })}
        onRemove={() => update.mutate({ clear_eia_key: true })}
      />
      {update.isError ? <div className="mt-1 text-xs text-danger">{saveErrorMessage(update.error)}</div> : null}
    </Row>
  )
}

/** "This week: $3.01/gal · U.S. average · week of 23 Nov" or why "My price" is used. */
function priceLine(f: FuelStatus, u: LengthUnit): { text: string; warn: boolean } {
  const p = f.price
  const unit = fuelUnit(u)
  const price = `${money(pricePerUnit(p.per_l, u), f.currency, { digits: u === 'mi' ? 2 : 3 })}/${unit}`
  if (p.source === 'eia' && p.fallback_reason) return { text: `${FALLBACK_TEXT[p.fallback_reason]} Now: ${price}`, warn: true }
  if (p.source === 'eia') {
    const area = f.areas.find((a) => a.id === f.eia.area)?.label ?? f.eia.area
    const fx = p.fx_date ? ` · converted at ECB rate of ${shortDay(p.fx_date)}` : ''
    return { text: `This week: ${price} ${f.eia.grade} · ${area}${p.week ? ` · week of ${shortDay(p.week)}` : ''}${fx}`, warn: false }
  }
  return { text: `${price}, used for every drive`, warn: false }
}

/** Settings → Insights → "Savings vs. gas": comparison vehicle, fuel price source, EIA and ECB (both opt-in). */
function SavingsCard({ s, save, badge, part }: { s: InsightSettings; save: (p: Partial<InsightSettings>) => void; badge: React.ReactNode; part: Part }) {
  const main = shows(part, false)
  const adv = shows(part, true)
  const blocked = useBlockedLabel('internet')
  const online = s.eia_enabled || s.ecb_enabled
  const { units, carId, car } = useApp()
  const u = units.length
  const fq = useFuel(carId)
  const sync = useSyncFuel()
  const f = fq.data
  const saveNum = (k: NumericInsightKey, v: number) => save({ [k]: v })
  const choice = vehicleChoice(s)
  const vehicle = f?.vehicle
  const autoClass = f && vehicle ? (s.vehicle_mode === 'auto' ? vehicle.label : null) : null
  const classOptions = (f?.classes ?? []).map((c) => ({ value: c.id as VehicleChoice, label: `${c.label} · ${consumptionLabel(c, u)}` }))
  const options: { value: VehicleChoice; label: string }[] = [
    { value: 'auto', label: autoClass ? `Auto · ${autoClass}` : 'Auto (from the car model)' },
    ...classOptions,
    { value: 'custom', label: u === 'mi' ? 'Custom MPG…' : 'Custom L/100 km…' },
  ]
  const onVehicle = (v: VehicleChoice) => {
    if (v === 'auto' || v === 'custom') save({ vehicle_mode: v })
    else save({ vehicle_mode: 'class', vehicle_class: v })
  }
  const line = f ? priceLine(f, u) : null
  const cls = f?.classes.find((c) => c.id === vehicle?.class_id)
  const model = car?.model ? (/^(3|S|X|Y)$/i.test(car.model) ? `Model ${car.model.toUpperCase()}` : car.model) : 'car'
  return (
    <>
    <SettingsGroup
      id="savings"
      data-savings-settings
      title={part === 'advanced' ? 'Comparison' : 'Savings vs. gas'}
      action={badge}
      footer={part === 'advanced' ? null : 'What the same driving would cost in a comparable gas car, priced per week, against what you actually paid to charge. CO₂ avoided = gas burnt − grid CO₂.'}
    >
        {main ? <>
        <Row
          sid="fuel.compared"
          label={
            <span>
              Compared with{' '}
              {vehicle ? <span className="font-semibold text-fg" data-compared-with>{comparedWith(vehicle, u)}</span> : <Skeleton className="inline-block h-4 w-40 align-middle" />}
            </span>
          }
          hint={
            vehicle?.mode === 'custom'
              ? 'Your own consumption figure.'
              : cls
                ? `Your ${model} matches the larger-engine version of this class (e.g. ${cls.examples}). Combined EPA rating, ${cls.grade} fuel.`
                : undefined
          }
        >
          <Select<VehicleChoice> ariaLabel="Comparison vehicle" value={choice} onValueChange={onVehicle} options={options} className="w-full sm:w-[300px]" />
        </Row>
        {s.vehicle_mode === 'custom' ? (
          <Row sid="fuel.compared" label="Custom consumption" hint={u === 'mi' ? 'Combined MPG of the car you compare against (US gallons)' : 'Combined consumption of the car you compare against'}>
            {u === 'mi' ? (
              <NumberField
                k="petrol_l_per_100km"
                label="Custom MPG"
                value={s.petrol_l_per_100km}
                shown={Math.round(l100ToMpg(s.petrol_l_per_100km) * 10) / 10}
                toStored={(mpg) => Math.round(mpgToL100(mpg) * 1000) / 1000}
                unit="MPG"
                step={0.5}
                onSave={saveNum}
              />
            ) : (
              <NumberField k="petrol_l_per_100km" label="Custom L/100 km" value={s.petrol_l_per_100km} unit="L/100 km" step={0.1} onSave={saveNum} />
            )}
          </Row>
        ) : null}
        <Row
          sid="fuel.source"
          label="Fuel price"
          hint={line ? <span className={line.warn ? 'text-warn' : undefined} data-price-line>{line.text}</span> : undefined}
        >
          <Segmented<FuelPriceSource>
            size="sm"
            ariaLabel="Fuel price source"
            value={s.fuel_price_source}
            onChange={(v) => save({ fuel_price_source: v })}
            options={[
              { value: 'eia', label: 'Average price (EIA)' },
              { value: 'manual', label: 'My price' },
            ]}
          />
        </Row>
        <Row sid="fuel.my-price" label="My price" hint={s.fuel_price_source === 'eia' ? `Used for weeks without an EIA price · ${units.currency} per ${u === 'mi' ? 'gallon' : 'litre'}` : `${units.currency} per ${u === 'mi' ? 'gallon' : 'litre'}`}>
          <NumberField
            k="petrol_price_per_l"
            label={u === 'mi' ? 'My price per gallon' : 'My price per litre'}
            value={s.petrol_price_per_l}
            shown={Math.round(pricePerUnit(s.petrol_price_per_l, u) * 1000) / 1000}
            toStored={u === 'mi' ? (v) => Math.round(pricePerLitre(v, u) * 10_000) / 10_000 : undefined}
            unit={`${currencySymbol(units.currency)}/${fuelUnit(u)}`}
            step={0.01}
            onSave={saveNum}
          />
        </Row>
        <Row sid="fuel.co2" label="Grid carbon intensity" hint="CO₂ per kWh drawn from your charger (check your utility’s mix). CO₂ avoided = gas burnt − this.">
          <NumberField k="grid_co2_g_per_kwh" value={s.grid_co2_g_per_kwh} unit="g CO₂/kWh" step={10} onSave={saveNum} />
        </Row>

        </> : null}
        {adv ? (
          <Row sid="fuel.grade" label="Fuel grade" hint={s.fuel_grade === 'auto' && vehicle ? `Auto uses ${vehicle.grade}, the grade this class takes` : 'The EIA price series used for the comparison'}>
            <Segmented<InsightSettings['fuel_grade']>
              size="sm"
              ariaLabel="Fuel grade"
              value={s.fuel_grade}
              onChange={(v) => save({ fuel_grade: v })}
              options={[
                { value: 'auto', label: 'Auto' },
                { value: 'regular', label: 'Regular' },
                { value: 'premium', label: 'Premium' },
              ]}
            />
          </Row>
        ) : null}
    </SettingsGroup>
    {adv ? (
    <SettingsGroup
      title="Online data"
      action={blocked && online ? <BlockedPill label={blocked} /> : null}
      footer="Off unless you turn it on. Both are public data sources and need the internet."
    >
        <BlockedNotice label={online ? blocked : null} />
        <Row sid="fuel.eia" label="Fetch average fuel prices from EIA (api.eia.gov)" hint="Weekly U.S. retail prices, at most once a day, with history back to your first drive. Sends only your EIA key and the region.">
          <Switch aria-label="Fetch average fuel prices from EIA (api.eia.gov)" checked={s.eia_enabled} onCheckedChange={(v) => save({ eia_enabled: v })} />
        </Row>
        {s.eia_enabled && f ? (
          <>
            <EiaKey f={f} />
            <Row label="Region" hint="EIA weekly average for this area">
              <Select<EiaArea> ariaLabel="EIA region" value={s.eia_area} onValueChange={(v) => save({ eia_area: v })} options={f.areas.map((a) => ({ value: a.id, label: a.label }))} className="w-full sm:w-[240px]" />
            </Row>
            <Row
              label="EIA prices"
              hint={
                f.eia.last_error ? (
                  <span className="text-danger">{f.eia.last_error}</span>
                ) : f.eia.weeks > 0 ? (
                  `${f.eia.weeks} weeks cached${f.eia.history_from ? ` since ${shortDay(f.eia.history_from)}` : ''}${f.eia.last_sync ? ` · updated ${relative(f.eia.last_sync)}` : ''}`
                ) : f.eia.key.configured ? (
                  'Not fetched yet'
                ) : (
                  'Add a key to fetch prices'
                )
              }
            >
              <Button size="sm" variant="secondary" disabled={!f.eia.key.configured || sync.isPending || f.eia.running || !!blocked} onClick={() => sync.mutate()}>
                <Refresh className={f.eia.running || sync.isPending ? 'animate-spin' : undefined} /> Refresh now
              </Button>
            </Row>
          </>
        ) : null}
        <Row
          sid="fuel.ecb"
          label="Fetch exchange rates from the ECB (www.ecb.europa.eu)"
          hint={
            f && !f.ecb.needed
              ? `Converts USD prices (EIA, DCFC Tracker) into your currency. Not needed while it is ${f.currency}.`
              : 'Converts USD prices (EIA, DCFC Tracker) into your currency with the ECB reference rate of each day. Sends nothing about you.'
          }
        >
          <Switch aria-label="Fetch exchange rates from the ECB (www.ecb.europa.eu)" checked={s.ecb_enabled} onCheckedChange={(v) => save({ ecb_enabled: v })} />
        </Row>
        {s.ecb_enabled && f?.ecb.needed ? (
          <Row
            label="Exchange rate"
            hint={
              f.ecb.last_error ? (
                <span className="text-danger">{f.ecb.last_error}</span>
              ) : f.ecb.latest ? (
                `1 USD = ${f.ecb.latest.rate.toFixed(4)} ${f.currency} · ECB rate of ${shortDay(f.ecb.latest.date)}${f.ecb.last_sync ? ` · updated ${relative(f.ecb.last_sync)}` : ''}`
              ) : (
                'Not fetched yet'
              )
            }
          />
        ) : null}
        {fq.isError ? <div className="px-4 py-2 text-xs text-danger">{(fq.error as Error).message}</div> : null}
    </SettingsGroup>
    ) : null}
    </>
  )
}

/** Settings → Charging & Prices → Fuel comparison (savings vs. gas, CO₂, EIA/ECB behind Advanced). */
export function FuelSection({ part = 'all' }: { part?: Part }) {
  const q = useInsightSettings()
  const update = useUpdateInsightSettings()
  const s = q.data
  const save = (p: Partial<InsightSettings>) => update.mutate(p)
  const badge = <SaveState pending={update.isPending} success={update.isSuccess} />
  if (q.isError) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  if (!s)
    return (
      <SettingsGroup>
        <LoadingRows n={3} />
      </SettingsGroup>
    )
  return (
    <>
      <SavingsCard s={s} save={save} badge={badge} part={part} />
      {update.isError ? <div className="px-4 text-xs text-danger">{(update.error as Error).message}</div> : null}
    </>
  )
}

/** Settings → General → Advanced: how drives are grouped into trips. */
export function TripsSection() {
  const q = useInsightSettings()
  const update = useUpdateInsightSettings()
  const s = q.data
  const saveNum = (k: NumericInsightKey, v: number) => update.mutate({ [k]: v })
  return (
    <SettingsGroup id="insights" title="Trips" footer="How drives are grouped into trips." action={<SaveState pending={update.isPending} success={update.isSuccess} />}>
      {q.isError ? (
        <div className="p-4">
          <ErrorState error={q.error} onRetry={() => q.refetch()} />
        </div>
      ) : !s ? (
        <LoadingRows />
      ) : (
        <>
          <Row sid="general.trip-gap" label="Trip gap" hint="Drives closer together than this belong to the same trip">
            <NumberField k="trip_gap_hours" value={s.trip_gap_hours} unit="hours" step={0.5} onSave={saveNum} />
          </Row>
          <Row sid="general.trip-min" label="Trip minimum distance" hint="A trip needs a DC charge or more than this distance">
            <NumberField k="trip_min_km" value={s.trip_min_km} unit="km" step={10} onSave={saveNum} />
          </Row>
          {update.isError ? <div className="px-4 py-2 text-xs text-danger">{(update.error as Error).message}</div> : null}
        </>
      )}
    </SettingsGroup>
  )
}

/** Everything on one page (kept for tests and as a single place that lists every fuel/trip setting). */
export function InsightsSection() {
  return (
    <>
      <FuelSection />
      <TripsSection />
    </>
  )
}
