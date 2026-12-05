import { AirConditioner, AppWindow, BatteryCharging, Cpu, EvPlug, Eye, Flash, HomeSimpleDoor, Lock, LockSlash, Package, TemperatureHigh } from 'iconoir-react'
import type { ReactNode } from 'react'
import type { LiveState } from '@/api/types'
import { Card, CardHeader } from '@/components/ui/card'
import { Badge } from '@/components/ui/badge'
import { clockTime, duration, fmt, num } from '@/lib/format'
import { pressure, pressureLabel, type Units } from '@/lib/units'
import { cn } from '@/lib/utils'
import { useNow } from '@/hooks/useNow'

type Dot = 'ok' | 'warn' | 'danger' | 'off' | 'info'
const DOT: Record<Dot, string> = { ok: 'bg-ok', warn: 'bg-warn', danger: 'bg-danger', off: 'bg-line-strong', info: 'bg-accent' }

/** UniFi-style status row: icon · label · value · status dot. */
export function StatusRow({ icon, label, value, dot }: { icon: ReactNode; label: string; value: ReactNode; dot?: Dot }) {
  return (
    <div className="flex min-h-11 items-center gap-3 py-2.5 text-[15px]" data-icon={icon ? '' : undefined}>
      <span className="text-muted">{label}</span>
      <span className="ml-auto truncate text-right font-medium tabular">{value}</span>
      {dot ? <span className={cn('size-2 shrink-0 rounded-full', DOT[dot])} aria-hidden /> : <span className="w-2" />}
    </div>
  )
}

const openDot = (v: boolean | null): Dot => (v == null ? 'off' : v ? 'warn' : 'ok')
const openText = (v: boolean | null) => (v == null ? '—' : v ? 'Open' : 'Closed')

export function VehicleStatusCard({ s, units }: { s: LiveState; units: Units }) {
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Vehicle" title="Status" />
      <div className="divide-y divide-line px-tile pb-3 pt-2">
        <StatusRow icon={s.locked === false ? <LockSlash /> : <Lock />} label="Locks" value={s.locked == null ? '—' : s.locked ? 'Locked' : 'Unlocked'} dot={s.locked == null ? 'off' : s.locked ? 'ok' : 'warn'} />
        <StatusRow icon={<HomeSimpleDoor />} label="Doors" value={openText(s.doors_open)} dot={openDot(s.doors_open)} />
        <StatusRow icon={<AppWindow />} label="Windows" value={openText(s.windows_open)} dot={openDot(s.windows_open)} />
        <StatusRow icon={<Package />} label="Trunk · Frunk" value={`${openText(s.trunk_open)} · ${openText(s.frunk_open)}`} dot={s.trunk_open || s.frunk_open ? 'warn' : s.trunk_open == null && s.frunk_open == null ? 'off' : 'ok'} />
        <StatusRow icon={<Eye />} label="Sentry mode" value={s.sentry_mode == null ? '—' : s.sentry_mode ? 'On' : 'Off'} dot={s.sentry_mode ? 'danger' : 'off'} />
        <StatusRow icon={<AirConditioner />} label="Climate" value={s.is_preconditioning ? 'Preconditioning' : s.is_climate_on ? 'On' : 'Off'} dot={s.is_climate_on || s.is_preconditioning ? 'info' : 'off'} />
        <StatusRow icon={<TemperatureHigh />} label="Inside · Outside" value={`${fmt.temp(s.inside_temp, units)} · ${fmt.temp(s.outside_temp, units)}`} />
        <StatusRow icon={<Cpu />} label="Software" value={s.update_available ? <span className="text-accent">{s.version ?? '—'} → {s.update_version ?? 'update'}</span> : (s.version ?? '—')} dot={s.update_available ? 'info' : s.version ? 'ok' : 'off'} />
      </div>
    </Card>
  )
}

export function TpmsCard({ s, units }: { s: LiveState; units: Units }) {
  const cells: [string, number | null][] = [
    ['Front left', s.tpms_pressure_fl],
    ['Front right', s.tpms_pressure_fr],
    ['Rear left', s.tpms_pressure_rl],
    ['Rear right', s.tpms_pressure_rr],
  ]
  return (
    <Card data-reveal>
      <CardHeader eyebrow="Tyres" title={`Pressure · ${pressureLabel(units.length)}`} />
      <div className="grid grid-cols-2 gap-2 p-4 pt-4">
        {cells.map(([label, bar]) => {
          const low = bar != null && (bar < 2.6 || bar > 3.3)
          return (
            <div key={label} className="rounded-lg bg-inset px-4 py-3">
              <div className="text-[13px] text-muted">{label}</div>
              <div className={cn('mt-0.5 text-[24px] font-semibold tracking-[-0.02em] tabular', low && 'text-warn')}>{bar == null ? '—' : num(pressure(bar, units.length), units.length === 'mi' ? 0 : 1)}</div>
            </div>
          )
        })}
      </div>
    </Card>
  )
}

export function ChargingCard({ s }: { s: LiveState }) {
  const now = useNow(30_000)
  const charging = s.state === 'charging' || (s.charger_power ?? 0) > 0
  return (
    <Card data-reveal>
      <CardHeader
        eyebrow="Energy"
        title="Charging"
        action={charging ? <Badge tone="ok">Charging</Badge> : s.plugged_in ? <Badge tone="accent">Plugged in</Badge> : <Badge>Unplugged</Badge>}
      />
      <div className="divide-y divide-line px-tile pb-3 pt-2">
        <StatusRow icon={<Flash />} label="Power" value={`${num(s.charger_power ?? 0)} kW${s.charger_phases ? ` · ${s.charger_phases}φ` : ''}`} dot={charging ? 'ok' : 'off'} />
        <StatusRow icon={<EvPlug />} label="Voltage · Current" value={`${num(s.charger_voltage)} V · ${num(s.charger_actual_current)} A`} />
        <StatusRow icon={<BatteryCharging />} label="Energy added" value={fmt.kwh(s.charge_energy_added, 2)} />
        <StatusRow icon={<BatteryCharging />} label="Charge limit" value={fmt.pct(s.charge_limit_soc)} />
        <StatusRow icon={<BatteryCharging />} label="Time to full" value={s.time_to_full_charge ? `${duration(s.time_to_full_charge * 60)} · ${clockTime(now + s.time_to_full_charge * 3600_000)}` : '—'} />
      </div>
    </Card>
  )
}
