import { describe, expect, it } from 'vitest'
import { createElement, type ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { CarCommandName, LiveState, Settings } from '@/api/types'
import { qk } from '@/api/queries'
import { ControlsCard, ControlsTile } from './ControlsCard'
import { CommandSheetBody } from './CommandSheet'
import { CarControlSection } from '@/components/settings/CarControlSection'

const ALL: CarCommandName[] = [
  'wake_up', 'charge_start', 'charge_stop', 'set_charge_limit', 'set_charging_amps', 'charge_port_door_open', 'charge_port_door_close',
  'auto_conditioning_start', 'auto_conditioning_stop', 'set_temps', 'door_lock', 'door_unlock', 'honk_horn', 'flash_lights', 'set_scheduled_departure',
]

const live = {
  car_id: 1, state: 'online', locked: true, is_climate_on: false, inside_temp: 20, plugged_in: true, charger_power: 0,
  charge_port_door_open: false, charge_limit_soc: 80, charge_current_request: 32, charge_current_request_max: 48,
} as unknown as LiveState

const baseSettings: Settings = {
  teslamate: { unit_of_length: 'km', unit_of_temperature: 'C', preferred_range: 'rated', language: 'en' },
  app: { currency: 'USD', heatmap_default_resolution: 9, theme: 'light' },
  car_control: 'disabled',
  car_control_reason: 'disabled by environment',
  car_commands: [],
  view_only: false,
  teslamate_schema: { status: 'ok', checked_at: null, teslamate_schema_version: null, problems: [], affected: [] },
  ui_secrets: false,
}

function render(node: ReactNode, settings?: Settings) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  if (settings) qc.setQueryData(qk.settings, settings)
  return renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, node))
}

describe('Controls tile', () => {
  it('renders nothing when car control is disabled (or settings not loaded)', () => {
    expect(render(createElement(ControlsTile, { state: live, carId: 1 }), baseSettings)).toBe('')
    expect(render(createElement(ControlsTile, { state: live, carId: 1 }), { ...baseSettings, car_control_reason: 'not compiled in' })).toBe('')
    expect(render(createElement(ControlsTile, { state: live, carId: 1 }))).toBe('')
  })

  it('shows Charge, Climate, Lock, charge limit and amps when enabled', () => {
    const html = render(createElement(ControlsTile, { state: live, carId: 1, carName: 'Demo' }), {
      ...baseSettings, car_control: 'enabled', car_control_reason: null, car_commands: ALL,
    })
    for (const t of ['data-controls', 'Charging', 'Climate', 'Locked', 'Charge port', 'Charge limit', 'Charging current', 'Wake', 'Flash', 'Honk']) {
      expect(html).toContain(t)
    }
    expect(html).toContain('role="switch"')
  })

  it('only shows allowlisted commands', () => {
    const html = render(createElement(ControlsCard, { commands: ['charge_start', 'charge_stop'], state: live, carId: 1 }))
    expect(html).toContain('Charging')
    for (const t of ['Climate', 'Locked', 'Charge port', 'Charge limit', 'Honk']) expect(html).not.toContain(t)
    expect(render(createElement(ControlsCard, { commands: [], state: live, carId: 1 }))).toBe('')
  })
})

describe('confirmation sheet', () => {
  const noop = () => {}
  it('step 1 explains; unlock is marked destructive', () => {
    const html = renderToStaticMarkup(createElement(CommandSheetBody, { state: { step: 'confirm', pending: { command: 'door_unlock' } }, carName: 'Demo', onConfirm: noop, onCancel: noop }))
    expect(html).toContain('data-step="confirm"')
    expect(html).toContain('Anyone near the car')
    expect(html).toContain('bg-danger')
    expect(html).toContain('Continue')
  })
  it('step 2 requires a second explicit confirmation', () => {
    const html = renderToStaticMarkup(createElement(CommandSheetBody, { state: { step: 'confirm2', pending: { command: 'charge_port_door_open' } }, onConfirm: noop, onCancel: noop }))
    expect(html).toContain('Second confirmation required')
    expect(html).toContain('Open now')
  })
  it('shows the car’s refusal', () => {
    const html = renderToStaticMarkup(createElement(CommandSheetBody, {
      state: { step: 'done', pending: { command: 'charge_start' }, result: { id: 1, car_id: 1, command: 'charge_start', ok: false, reason: 'not_plugged_in', at: '2026-11-30T10:00:00Z' } },
      onConfirm: noop, onCancel: noop,
    }))
    expect(html).toContain('not plugged in')
  })
})

describe('Settings', () => {
  it('shows a subtle read-only note when disabled', () => {
    const html = render(createElement(CarControlSection), baseSettings)
    expect(html).toContain('Read-only mode.')
    expect(html).toContain('disabled by environment')
    expect(html).not.toContain('audit')
  })
  it('shows commands and the audit log heading when enabled', () => {
    const html = render(createElement(CarControlSection), { ...baseSettings, car_control: 'enabled', car_control_reason: null, car_commands: ['door_lock'] })
    expect(html).toContain('Commands &amp; audit log')
    expect(html).toContain('Lock')
    expect(html).not.toContain('Read-only mode')
  })
})
