import { describe, expect, it } from 'vitest'
import { carLabelOf, effectiveGarage, normalizeGarage, parseGarage, serializeGarage, toggleGarageCar } from './garage'

const ALL = [1, 2, 3]

describe('garage selection', () => {
  it('drops ids that are no longer cars and keeps car order', () => {
    expect(normalizeGarage([3, 1, 9], ALL)).toEqual([1, 3])
  })

  it('is never empty: nothing valid, empty or unset means all cars (null)', () => {
    expect(normalizeGarage([9], ALL)).toBeNull()
    expect(normalizeGarage([], ALL)).toBeNull()
    expect(normalizeGarage(null, ALL)).toBeNull()
    expect(effectiveGarage(null, ALL)).toEqual(ALL)
  })

  it('a selection covering every car collapses to null', () => {
    expect(normalizeGarage([3, 2, 1], ALL)).toBeNull()
  })

  it('stays as stored until the car list is known', () => {
    expect(normalizeGarage([2], [])).toBeNull()
  })

  it('parses and serializes the stored value, ignoring garbage', () => {
    expect(parseGarage('[2,1]')).toEqual([2, 1])
    expect(parseGarage('[2,"x",-1,1.5]')).toEqual([2])
    expect(parseGarage('not json')).toBeNull()
    expect(parseGarage('{"a":1}')).toBeNull()
    expect(parseGarage('[]')).toBeNull()
    expect(parseGarage(null)).toBeNull()
    expect(serializeGarage([1, 3])).toBe('[1,3]')
    expect(serializeGarage(null)).toBeNull()
  })

  it('toggles a car off and on, and never lets the last one go', () => {
    let sel = toggleGarageCar(null, 2, ALL)
    expect(sel).toEqual([1, 3])
    sel = toggleGarageCar(sel, 3, ALL)
    expect(sel).toEqual([1])
    expect(toggleGarageCar(sel, 1, ALL)).toEqual([1])
    expect(toggleGarageCar(sel, 3, ALL)).toEqual([1, 3])
    expect(toggleGarageCar([1, 3], 2, ALL)).toBeNull()
  })
})

describe('car label', () => {
  it('prefers the API label, then nickname, name and id', () => {
    expect(carLabelOf({ id: 2, name: 'Juniper', nickname: "Jim's", label: "Jim's" })).toBe("Jim's")
    expect(carLabelOf({ id: 2, name: 'Juniper', nickname: "Jim's" })).toBe("Jim's")
    expect(carLabelOf({ id: 1, name: 'Demo' })).toBe('Demo')
    expect(carLabelOf({ id: 7, name: null })).toBe('Car 7')
    expect(carLabelOf({ id: 7, name: '  ', label: '' })).toBe('Car 7')
  })
})
