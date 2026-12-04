// Garage ("All vehicles") selection: which cars the combined stats cover. `null` = every car.
// Pure helpers shared by the app context, the garage page and the tests.
import type { Car } from '@/api/types'

export const GARAGE_KEY = 'aperture.garage'

/** What the UI shows for a car: the API's `label`, else nickname, else name, else "Car {id}". */
export function carLabelOf(c: Pick<Car, 'id' | 'name'> & Partial<Pick<Car, 'label' | 'nickname'>>): string {
  return c.label?.trim() || c.nickname?.trim() || c.name?.trim() || `Car ${c.id}`
}

/**
 * Drop ids that are not cars (any more), de-duplicate, keep Car[] order. Never empty: an empty
 * result means "all cars" (null), and so does a selection that covers every car.
 */
export function normalizeGarage(ids: readonly number[] | null | undefined, validIds: readonly number[]): number[] | null {
  if (!ids || !validIds.length) return null
  const set = new Set(ids)
  const kept = validIds.filter((id) => set.has(id))
  if (!kept.length || kept.length === validIds.length) return null
  return kept
}

/** Read the stored value (JSON array of ids, or absent = all). Tolerates garbage. */
export function parseGarage(raw: string | null | undefined): number[] | null {
  if (!raw) return null
  try {
    const v: unknown = JSON.parse(raw)
    if (!Array.isArray(v)) return null
    const ids = v.filter((x): x is number => typeof x === 'number' && Number.isInteger(x) && x > 0)
    return ids.length ? ids : null
  } catch {
    return null
  }
}

export const serializeGarage = (ids: number[] | null): string | null => (ids ? JSON.stringify(ids) : null)

/** The ids a null selection stands for. */
export const effectiveGarage = (sel: number[] | null, validIds: readonly number[]): number[] => normalizeGarage(sel, validIds) ?? [...validIds]

/** Toggle one car in the selection; the last selected car cannot be turned off. */
export function toggleGarageCar(sel: number[] | null, id: number, validIds: readonly number[]): number[] | null {
  const cur = effectiveGarage(sel, validIds)
  const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]
  if (!next.length) return normalizeGarage(cur, validIds)
  return normalizeGarage(next, validIds)
}
