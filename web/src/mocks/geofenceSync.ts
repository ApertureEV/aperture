// Geofence sync in the MSW mocks (docs/API.md "Data source: MyTeslaMate" → Geofences). The mode comes from
// ?mockGeofences (see ./mirror.ts); origins are computed per response, so switching modes needs no reload:
//   "teslamate" mode → every geofence is TeslaMate's; "aperture_only" → every one is Aperture-only;
//   synced modes → the demo's newest geofence (and any created while writes are off) is Aperture-only.
// Nothing here talks to a TeslaMateApi; it only reshapes the demo data.
import type { Geofence, GeofenceOrigin } from '@/api/types'
import { charges, drives, geofences, allocGeofenceId, refreshGeofenceStats } from './data'
import { mockGeofenceSync } from './mirror'

type Err = { error: { code: string; message: string } }
const e = (code: string, message: string): Err => ({ error: { code, message } })

/** Geofence ids that are Aperture-only in the synced modes. */
const apertureOnly = new Set<number>()
let seeded = false
function seed() {
  if (seeded) return
  seeded = true
  const newest = geofences.reduce<Geofence | null>((a, g) => (a == null || g.id > a.id ? g : a), null)
  if (newest) apertureOnly.add(newest.id)
}
/** Test hook: back to the demo's origins. */
export function resetMockGeofenceOrigins() {
  apertureOnly.clear()
  seeded = false
}

export function originOf(id: number): GeofenceOrigin {
  const mode = mockGeofenceSync()
  if (mode == null) return 'teslamate'
  if (mode === 'aperture_only') return 'aperture'
  seed()
  return apertureOnly.has(id) ? 'aperture' : 'teslamate'
}

export const withOrigin = (g: Geofence): Geofence => ({ ...g, origin: originOf(g.id) })

export const READ_ONLY_MESSAGE = 'Geofence editing is off in your TeslaMateApi (ENABLE_GEOFENCE_WRITES); TeslaMate geofences are view-only'

/** Edits of a TeslaMate geofence while writes are off: 409 `geofences_read_only` (null = allowed). */
export function refuseTeslaMateWrite(id: number): Err | null {
  return mockGeofenceSync() === 'synced_read_only' && originOf(id) === 'teslamate' ? e('geofences_read_only', READ_ONLY_MESSAGE) : null
}

/** A new geofence: TeslaMate's when synced with writes on, else Aperture-only. */
export function noteCreated(id: number) {
  const mode = mockGeofenceSync()
  if (mode === 'synced_read_only' || mode === 'aperture_only') {
    seed()
    apertureOnly.add(id)
  }
}

/** POST /geofences/:id/copy-to-teslamate: adopts a new ("TeslaMate's") id and moves every reference. */
export function mockCopyToTeslaMate(id: number): [number, Geofence | Err] {
  const g = geofences.find((f) => f.id === id)
  if (!g) return [404, e('not_found', 'Geofence not found')]
  const mode = mockGeofenceSync()
  if (mode === 'synced_read_only') return [409, e('geofences_read_only', READ_ONLY_MESSAGE)]
  if (mode !== 'synced') return [409, e('geofence_sync_unavailable', 'Your TeslaMateApi doesn’t sync geofences')]
  if (originOf(id) === 'teslamate') return [409, e('already_in_teslamate', 'This geofence is already in TeslaMate')]
  const next = allocGeofenceId()
  const move = (p: { geofence_id: number | null }) => {
    if (p.geofence_id === id) p.geofence_id = next
  }
  for (const d of drives) {
    move(d.summary.start)
    move(d.summary.end)
  }
  for (const c of charges) move(c.summary.place)
  g.id = next
  if (g.tariff) g.tariff.geofence_id = next
  g.updated_at = new Date().toISOString()
  apertureOnly.delete(id)
  refreshGeofenceStats()
  return [200, withOrigin(g)]
}
