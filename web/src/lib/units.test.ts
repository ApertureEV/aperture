import { describe, expect, it } from 'vitest'
import { cToF, distance, efficiency, kmToMi, miToKm, preferredRangeKm, pressure, speed, temperature, unitsFromSettings } from './units'

describe('units', () => {
  it('converts length both ways', () => {
    expect(kmToMi(1.609344)).toBeCloseTo(1)
    expect(miToKm(10)).toBeCloseTo(16.09344)
    expect(distance(100, 'km')).toBe(100)
    expect(distance(100, 'mi')).toBeCloseTo(62.137, 2)
    expect(speed(100, 'mi')).toBeCloseTo(62.137, 2)
  })
  it('converts temperature', () => {
    expect(cToF(0)).toBe(32)
    expect(cToF(100)).toBe(212)
    expect(temperature(20, 'C')).toBe(20)
    expect(temperature(20, 'F')).toBe(68)
  })
  it('converts efficiency Wh/km → Wh/mi (scales up)', () => {
    expect(efficiency(150, 'km')).toBe(150)
    expect(efficiency(150, 'mi')).toBeCloseTo(241.4, 1)
  })
  it('converts pressure bar → psi for imperial', () => {
    expect(pressure(2.9, 'km')).toBe(2.9)
    expect(pressure(2.9, 'mi')).toBeCloseTo(42.06, 1)
  })
  it('picks the preferred range with fallbacks', () => {
    const s = { rated_battery_range_km: 300, ideal_battery_range_km: 320, est_battery_range_km: 250 }
    expect(preferredRangeKm(s, 'rated')).toBe(300)
    expect(preferredRangeKm(s, 'ideal')).toBe(320)
    expect(preferredRangeKm({ ...s, ideal_battery_range_km: null }, 'ideal')).toBe(300)
    expect(preferredRangeKm({ rated_battery_range_km: null, ideal_battery_range_km: null, est_battery_range_km: 250 }, 'rated')).toBe(250)
  })
  it('maps settings to units', () => {
    const u = unitsFromSettings({
      teslamate: { unit_of_length: 'mi', unit_of_temperature: 'F', preferred_range: 'ideal', language: 'en' },
      app: { currency: 'EUR', heatmap_default_resolution: 9, theme: 'dark' },
      car_control: 'disabled',
      car_control_reason: 'disabled by environment',
      car_commands: [],
      view_only: false,
      teslamate_schema: { status: 'ok', checked_at: null, teslamate_schema_version: null, problems: [], affected: [] },
      ui_secrets: false,
    })
    expect(u).toEqual({ length: 'mi', temp: 'F', preferredRange: 'ideal', currency: 'EUR' })
  })
})
