// Geofences page rules for a TeslaMateApi mirror (docs/API.md "Data source: MyTeslaMate" → Geofences).
import type { GeofenceOrigin, GeofenceSync } from '@/api/types'

/** Shown where the editor's controls would be when TeslaMate refuses geofence writes. */
export const READ_ONLY_HINT = 'Turn on geofence editing in your TeslaMateApi (ENABLE_GEOFENCE_WRITES)'

/** A saved TeslaMate geofence that can't be edited because the TeslaMateApi refuses writes. */
export const isLocked = (sync: GeofenceSync | null | undefined, d: { id?: number; origin?: GeofenceOrigin } | null) =>
  sync === 'synced_read_only' && d?.id != null && d.origin === 'teslamate'

/** The small "Aperture only" badge: only meaningful next to TeslaMate geofences (the synced modes). */
export const showApertureOnlyBadge = (sync: GeofenceSync | null | undefined, g: { origin: GeofenceOrigin }) =>
  (sync === 'synced' || sync === 'synced_read_only') && g.origin === 'aperture'
