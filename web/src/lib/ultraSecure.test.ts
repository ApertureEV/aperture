import { describe, expect, it } from 'vitest'
import type { SecuritySettings } from '@/api/types'
import { BLOCKED_PILL, CONFIRM_OFF, INTERNET_SERVICES, LOCKED_NOTE, blocked, blockedLabel, confirmOffText, toggleUltra, ultraView } from './ultraSecure'

const base: SecuritySettings = {
  ultra_secure: false,
  internet_access: true,
  vehicle_controls: true,
  locked: false,
  effective: { internet: true, vehicle_controls: true },
  car_control: 'enabled',
  car_control_reason: null,
  encryption: { at_rest: true, master_key: 'present', scheme: 'age', plaintext_pending: false, ion_history: true, tesla_raw_json: true },
  view_only: false,
  view_only_locked: false,
  internet_locked: false,
  ui_secrets: true,
}
const on: SecuritySettings = { ...base, ultra_secure: true, effective: { internet: false, vehicle_controls: false } }
const locked: SecuritySettings = { ...on, locked: true }

describe('Ultra Secure Mode flows', () => {
  it('turning on is instant; turning off asks for confirmation; locked does nothing', () => {
    expect(toggleUltra(base, true)).toEqual({ kind: 'put', patch: { ultra_secure: true } })
    expect(toggleUltra(on, false)).toEqual({ kind: 'confirm' })
    expect(CONFIRM_OFF).toEqual({ ultra_secure: false, confirm: true })
    expect(toggleUltra(locked, false)).toEqual({ kind: 'locked' })
    expect(toggleUltra(base, false)).toEqual({ kind: 'none' })
    expect(toggleUltra(undefined, true)).toEqual({ kind: 'none' })
  })

  it('off: three switches enabled, sub-switches show the effective state', () => {
    const v = ultraView(base)
    expect(v.ultra).toEqual({ checked: false, disabled: false })
    expect(v.internet).toEqual({ checked: true, disabled: false })
    expect(v.controls).toMatchObject({ checked: true, disabled: false, available: true })
    expect(v.note).toBeNull()
  })

  it('on: sub-switches are forced off and disabled', () => {
    const v = ultraView(on)
    expect(v.ultra).toEqual({ checked: true, disabled: false })
    expect(v.internet).toEqual({ checked: false, disabled: true })
    expect(v.controls).toMatchObject({ checked: false, disabled: true })
  })

  it('locked by the environment: on, everything disabled, with the lock note', () => {
    const v = ultraView(locked)
    expect(v.ultra).toEqual({ checked: true, disabled: true })
    expect(v.internet.disabled && v.controls.disabled).toBe(true)
    expect(v.note).toBe(LOCKED_NOTE)
    expect(LOCKED_NOTE).toBe('Locked by APERTURE_ULTRA_SECURE')
  })

  it('vehicle controls are unavailable without car control', () => {
    const v = ultraView({ ...base, car_control: 'disabled', car_control_reason: 'not compiled in', effective: { internet: true, vehicle_controls: false } })
    expect(v.controls).toMatchObject({ checked: false, disabled: true, available: false })
  })

  it('lists the blocked services and the pill labels', () => {
    expect(INTERNET_SERVICES.map((s) => s.label)).toEqual(['DCFC Tracker', "Ion's cloud provider", 'NHTSA', 'EIA', 'ECB', 'Tesla Connection'])
    expect(blocked(on)).toEqual({ internet: true, controls: true, ultra: true })
    expect(blockedLabel(on, 'internet')).toBe(BLOCKED_PILL)
    expect(blockedLabel(base, 'internet')).toBeNull()
    expect(blockedLabel({ ...base, internet_access: false, effective: { internet: false, vehicle_controls: true } }, 'internet')).toBe('Internet Access is off')
    expect(blockedLabel({ ...base, vehicle_controls: false, effective: { internet: true, vehicle_controls: false } }, 'controls')).toBe('Vehicle Controls are off')
    expect(confirmOffText(on)).toMatch(/internet/)
    expect(confirmOffText({ ...on, internet_access: false, vehicle_controls: false })).toMatch(/stay off/)
  })
})
