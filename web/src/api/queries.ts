import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query'
import { session } from '@/lib/session'
import { providerOf } from '@/lib/mirror'
import { api, type RangeQuery } from './client'
import type {
  AppSettings, Bucket, CarCommandName, DataSource, MirrorConfigInput, MirrorProvider, MirrorStatus, CommandParams, DcfcSettingsInput, DeparturePlanInput, FuelInput, GeofenceInput, SmartChargePatch, HeatMetric, InsightSettings,
  GeofenceSync, NetworkKey, NotificationSettingsInput, SecurityPatch, TeslaFleetSettingsInput, Geofence, GeofenceTariff, RateSchedule, VehicleSettings, ParkingSettings, RangeRequestQuery,
} from './types'
import type { AiProposal, AiSettingsInput, VehicleProfileInput } from './types'

export const qk = {
  health: ['health'] as const,
  me: ['me'] as const,
  settings: ['settings'] as const,
  security: ['security'] as const,
  mapConfig: ['map-config'] as const,
  cars: ['cars'] as const,
  state: (id: number) => ['car', id, 'state'] as const,
  summary: (id: number) => ['car', id, 'summary'] as const,
  departure: (id: number) => ['car', id, 'departure'] as const,
  smartCharge: (id: number) => ['car', id, 'smart-charge'] as const,
  drives: (id: number, q: object) => ['car', id, 'drives', q] as const,
  driveStats: (id: number, q: object) => ['car', id, 'drive-stats', q] as const,
  drive: (id: number) => ['drive', id] as const,
  charges: (id: number, q: object) => ['car', id, 'charges', q] as const,
  chargeStats: (id: number, q: object) => ['car', id, 'charge-stats', q] as const,
  chargingNetworks: (id: number, q: object) => ['car', id, 'charge-networks', q] as const,
  networkCurve: (id: number, key: string, q: object) => ['car', id, 'charge-networks', key, 'curve', q] as const,
  charge: (id: number) => ['charge', id] as const,
  garageSummary: (ids: number[] | null) => ['garage', 'summary', ids ?? 'all'] as const,
  garageDriveStats: (ids: number[] | null, q: object) => ['garage', 'drive-stats', ids ?? 'all', q] as const,
  garageChargeStats: (ids: number[] | null, q: object) => ['garage', 'charge-stats', ids ?? 'all', q] as const,
  geofences: ['geofences'] as const,
  priceSuggestion: (id: number) => ['charge', id, 'price-suggestion'] as const,
  dcfc: ['dcfc'] as const,
  dcfcStatus: ['dcfc', 'status'] as const,
  mirror: ['mirror'] as const,
  setup: ['setup'] as const,
  tesla: ['tesla'] as const,
  teslaStatus: ['tesla', 'status'] as const,
  connectivity: ['connectivity'] as const,
  teslaSessions: (q: object) => ['tesla', 'sessions', q] as const,
  driveFsd: (id: number) => ['drive', id, 'fsd'] as const,
  fsd: (id: number, q: object) => ['car', id, 'insights', 'fsd', q] as const,
  heatmap: (id: number, q: object) => ['car', id, 'heatmap', q] as const,
  commandLog: ['command-log'] as const,
  insightSettings: ['insight-settings'] as const,
  fuel: (carId: number | undefined) => ['fuel', carId ?? 0] as const,
  battery: (id: number) => ['car', id, 'insights', 'battery'] as const,
  vampire: (id: number, q: object) => ['car', id, 'insights', 'vampire', q] as const,
  energy: (id: number, q: object) => ['car', id, 'insights', 'energy', q] as const,
  savings: (id: number, q: object) => ['car', id, 'insights', 'savings', q] as const,
  recap: (id: number, q: object) => ['car', id, 'insights', 'recap', q] as const,
  trips: (id: number, q: object) => ['car', id, 'trips', q] as const,
  trip: (id: number) => ['trip', id] as const,
  notifications: ['notifications'] as const,
  vehicle: (id: number) => ['car', id, 'vehicle'] as const,
  recalls: (id: number) => ['car', id, 'vehicle', 'recalls'] as const,
  vehicleSettings: ['vehicle-settings'] as const,
  places: (id: number, q: string) => ['car', id, 'places', q] as const,
  range: (id: number, q: object) => ['car', id, 'range', q] as const,
  parkingStays: (id: number, q: object) => ['car', id, 'parking', 'stays', q] as const,
  parkingHeatmap: (id: number, q: object) => ['car', id, 'parking', 'heatmap', q] as const,
  parkingSpots: (id: number, q: object) => ['car', id, 'parking', 'spots', q] as const,
  parkingSettings: ['parking-settings'] as const,
  ai: ['ai'] as const,
  aiConversations: ['ai', 'conversations'] as const,
  aiConversation: (id: string) => ['ai', 'conversation', id] as const,
  aiProposals: (q: object) => ['ai', 'proposals', q] as const,
  mcpClients: ['ai', 'mcp-clients'] as const,
}

export const useHealth = () => useQuery({ queryKey: qk.health, queryFn: api.health, refetchInterval: 60_000 })
export const useMe = () =>
  useQuery({
    queryKey: qk.me,
    queryFn: async () => {
      const me = await api.me()
      session.setAuthMode(me.auth_mode)
      return me
    },
    retry: false,
    staleTime: 5 * 60_000,
  })
export const useSettings = () => useQuery({ queryKey: qk.settings, queryFn: api.settings, staleTime: 5 * 60_000 })
export const useSecurity = () => useQuery({ queryKey: qk.security, queryFn: api.security, staleTime: 30_000 })
export function useUpdateSecurity() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (p: SecurityPatch) => api.updateSecurity(p),
    onSuccess: (data) => {
      qc.setQueryData(qk.security, data)
      // Car-control status, egress and every feature that may now be blocked.
      void qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== 'security' })
    },
  })
}
export const useMapConfig = () => useQuery({ queryKey: qk.mapConfig, queryFn: api.mapConfig, staleTime: Infinity })
export const useCars = () => useQuery({ queryKey: qk.cars, queryFn: api.cars, staleTime: 5 * 60_000 })

/** Nickname + note of one car (Aperture-owned); refreshes the cars list and the garage. */
export function useUpdateCarProfile() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ id, body }: { id: number; body: VehicleProfileInput }) => api.putCarProfile(id, body),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.cars })
      void qc.invalidateQueries({ queryKey: ['garage'] })
    },
  })
}

// Garage: `ids` null = every car (no car_ids param).
export const useGarageSummary = (ids: number[] | null) =>
  useQuery({ queryKey: qk.garageSummary(ids), queryFn: () => api.garageSummary(ids ?? undefined), staleTime: 60_000, placeholderData: keepPreviousData })
export const useGarageDriveStats = (ids: number[] | null, q: RangeQuery & { bucket: Bucket }) =>
  useQuery({ queryKey: qk.garageDriveStats(ids, q), queryFn: () => api.garageDriveStats({ ...q, car_ids: ids ?? undefined }), placeholderData: keepPreviousData })
export const useGarageChargeStats = (ids: number[] | null, q: RangeQuery & { bucket: Bucket }) =>
  useQuery({ queryKey: qk.garageChargeStats(ids, q), queryFn: () => api.garageChargeStats({ ...q, car_ids: ids ?? undefined }), placeholderData: keepPreviousData })

export const useCarState = (id: number | undefined) =>
  useQuery({ queryKey: qk.state(id ?? 0), queryFn: () => api.carState(id!), enabled: id != null, refetchInterval: 60_000 })
export const useCarSummary = (id: number | undefined) =>
  useQuery({ queryKey: qk.summary(id ?? 0), queryFn: () => api.carSummary(id!), enabled: id != null, staleTime: 60_000 })

export function useDrivesInfinite(id: number | undefined, q: RangeQuery & { geofence_id?: number | null; limit?: number }) {
  return useInfiniteQuery({
    queryKey: qk.drives(id ?? 0, q),
    queryFn: ({ pageParam, signal }) => api.drives(id!, { limit: 30, ...q, cursor: pageParam }, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
    enabled: id != null,
  })
}
export const useDriveStats = (id: number | undefined, q: RangeQuery & { bucket: Bucket }) =>
  useQuery({ queryKey: qk.driveStats(id ?? 0, q), queryFn: () => api.driveStats(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useDrive = (id: number) => useQuery({ queryKey: qk.drive(id), queryFn: () => api.drive(id), staleTime: Infinity })

export function useChargesInfinite(
  id: number | undefined,
  q: RangeQuery & { geofence_id?: number | null; kind?: 'ac' | 'dc' | null; network?: NetworkKey | null },
) {
  return useInfiniteQuery({
    queryKey: qk.charges(id ?? 0, q),
    queryFn: ({ pageParam, signal }) => api.charges(id!, { limit: 30, ...q, cursor: pageParam }, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor,
    enabled: id != null,
  })
}
export const useChargeStats = (id: number | undefined, q: RangeQuery & { bucket: Bucket }) =>
  useQuery({ queryKey: qk.chargeStats(id ?? 0, q), queryFn: () => api.chargeStats(id!, q), enabled: id != null, placeholderData: keepPreviousData })
/** Every session in the window grouped by charging network (Supercharger, EVgo, Home, …). */
export const useChargingNetworks = (id: number | undefined, q: RangeQuery & { bucket: Bucket }) =>
  useQuery({ queryKey: qk.chargingNetworks(id ?? 0, q), queryFn: () => api.chargingNetworks(id!, q), enabled: id != null, placeholderData: keepPreviousData })
/** One network's charging curve (power vs SoC per session, typical median) and monthly trend. */
export const useNetworkCurve = (id: number | undefined, key: NetworkKey, q: RangeQuery) =>
  useQuery({ queryKey: qk.networkCurve(id ?? 0, key, q), queryFn: () => api.networkCurve(id!, key, q), enabled: id != null && !!key, placeholderData: keepPreviousData })
export const useCharge = (id: number) => useQuery({ queryKey: qk.charge(id), queryFn: () => api.charge(id) })

export function useUpdateChargeCost(id: number) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (cost: number | null) => api.updateChargeCost(id, cost),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.charge(id) })
      qc.invalidateQueries({ queryKey: ['car'] })
    },
  })
}

export const useGeofences = () => useQuery({ queryKey: qk.geofences, queryFn: api.geofences })

export interface PricingChange {
  mode: 'flat' | 'schedule' | 'free'
  schedule: RateSchedule
  /** the geofence's tariff before saving */
  current: GeofenceTariff | null
}

/** Saves a geofence, then its time-of-use schedule (Schedule / Always free) or turns it off (Flat). */
export async function saveGeofenceWithPricing(id: number | undefined, input: GeofenceInput, pricing?: PricingChange): Promise<Geofence> {
  const g = id != null ? await api.updateGeofence(id, input) : await api.createGeofence(input)
  if (!pricing) return g
  const { mode, schedule, current } = pricing
  if (mode === 'flat') {
    if (!current?.enabled) return g
    return { ...g, tariff: await api.putTariff(g.id, { enabled: false, schedule: current.schedule }) }
  }
  const s: RateSchedule = mode === 'free' ? { timezone: schedule.timezone, default: { type: 'free' }, rules: [], session_fee: null } : schedule
  return { ...g, tariff: await api.putTariff(g.id, { enabled: true, schedule: s }) }
}

export function useSaveGeofence() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ id, input, pricing }: { id?: number; input: GeofenceInput; pricing?: PricingChange }) => saveGeofenceWithPricing(id, input, pricing),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.geofences })
      qc.invalidateQueries({ queryKey: ['car'] })
    },
  })
}
export function useCopyGeofenceToTeslaMate() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: number) => api.copyGeofenceToTeslaMate(id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.geofences })
      qc.invalidateQueries({ queryKey: ['car'] })
    },
  })
}
export function useDeleteGeofence() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: number) => api.deleteGeofence(id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.geofences })
      qc.invalidateQueries({ queryKey: ['car'] })
    },
  })
}

export function useHeatmap(
  id: number | undefined,
  q: RangeQuery & { drive_ids?: number[]; resolution: number; metric: HeatMetric },
) {
  return useQuery({
    queryKey: qk.heatmap(id ?? 0, q),
    queryFn: ({ signal }) => api.heatmap(id!, q, signal),
    enabled: id != null,
    placeholderData: keepPreviousData,
    staleTime: 5 * 60_000,
  })
}

export function useUpdateSettings() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (s: Partial<AppSettings>) => api.updateSettings(s),
    onSuccess: (data) => qc.setQueryData(qk.settings, data),
  })
}

export const useDeparture = (id: number | undefined) =>
  useQuery({ queryKey: qk.departure(id ?? 0), queryFn: () => api.departure(id!), enabled: id != null })

export function useUpdateDeparture(id: number | undefined) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (plan: DeparturePlanInput) => api.updateDeparture(id!, plan),
    onSuccess: (data) => {
      qc.setQueryData(qk.departure(id ?? 0), data)
      // The smart-charging plan depends on the departure plan.
      void qc.invalidateQueries({ queryKey: qk.smartCharge(id ?? 0) })
    },
  })
}

/** Smart-charging plan (re-planned by the server on every request; refreshed every minute). */
export const useSmartCharge = (id: number | undefined) =>
  useQuery({ queryKey: qk.smartCharge(id ?? 0), queryFn: () => api.smartCharge(id!), enabled: id != null, refetchInterval: 60_000 })

export function useUpdateSmartCharge(id: number | undefined) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (patch: SmartChargePatch) => api.updateSmartCharge(id!, patch),
    onSuccess: (data) => qc.setQueryData(qk.smartCharge(id ?? 0), data),
  })
}

// ---------------------------------------------------------------- DCFC Tracker
export const useDcfc = () => useQuery({ queryKey: qk.dcfc, queryFn: api.dcfc })
export const useDcfcStatus = (enabled = true) =>
  useQuery({
    queryKey: qk.dcfcStatus,
    queryFn: api.dcfcStatus,
    enabled,
    // poll faster while a sync runs
    refetchInterval: (q) => (q.state.data?.running ? 2_000 : 60_000),
  })

export function useUpdateDcfc() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: DcfcSettingsInput) => api.updateDcfc(body),
    onSuccess: (data) => {
      qc.setQueryData(qk.dcfc, data)
      qc.invalidateQueries({ queryKey: qk.dcfcStatus })
    },
  })
}
export const useTestDcfc = () => {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.testDcfc, onSuccess: () => qc.invalidateQueries({ queryKey: qk.dcfcStatus }) })
}
export function useSyncDcfc() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.syncDcfc, onSuccess: (data) => qc.setQueryData(qk.dcfcStatus, data) })
}

// ---------------------------------------------------------------- Data source (TeslaMateApi mirror)
/** Health.source; undefined until Health loads. An older backend without the field means TeslaMate. */
export function useDataSource(): DataSource | undefined {
  const h = useHealth().data
  return h ? (h.source ?? 'teslamate') : undefined
}
/** MirrorStatus; polls faster while a sync runs or the history import is still going. */
export const useMirrorStatus = (enabled = true) =>
  useQuery({
    queryKey: qk.mirror,
    queryFn: api.mirror,
    enabled,
    refetchInterval: (q) => {
      const d = q.state.data
      if (!d || d.source !== 'teslamateapi') return false
      return d.syncing ? 3_000 : d.backfill_complete ? 60_000 : 15_000
    },
  })
/** `MirrorStatus.geofences`: null in TeslaMate mode, undefined while loading. */
export function useGeofenceSync(): GeofenceSync | null | undefined {
  const source = useDataSource()
  const m = useMirrorStatus(source === 'teslamateapi').data
  if (source === undefined) return undefined
  if (source !== 'teslamateapi') return null
  return m ? (m.geofences ?? 'aperture_only') : undefined
}
/** The mirror's provider ("myteslamate" | "teslamateapi"), null in TeslaMate mode, undefined while loading. */
export function useMirrorProvider(): MirrorProvider | null | undefined {
  const source = useDataSource()
  const m = useMirrorStatus(source === 'teslamateapi').data
  if (source === undefined) return undefined
  if (source !== 'teslamateapi') return null
  return m ? providerOf(m) : undefined
}
/** "Sync now" (POST /mirror/sync); shared by the hook and its test. */
export function syncMirrorOptions(qc: QueryClient) {
  return {
    mutationFn: () => api.syncMirror(),
    onSuccess: (data: MirrorStatus) => qc.setQueryData(qk.mirror, data),
    // 409 busy: a run is already going; refetch so the page shows it.
    onError: () => qc.invalidateQueries({ queryKey: qk.mirror }),
  }
}
export function useSyncMirror() {
  return useMutation(syncMirrorOptions(useQueryClient()))
}

// ---------------------------------------------------------------- First-run setup (MyTeslaMate)
/** GET /setup; an older backend without it (404) means "configured" to the caller (isError). */
export const useSetup = () => useQuery({ queryKey: qk.setup, queryFn: api.setup, retry: false, staleTime: 30_000 })
/** POST /mirror/test: a dry run, stores nothing. */
export const useTestMirror = () => useMutation({ mutationFn: (body: MirrorConfigInput) => api.testMirror(body) })
/** After the data source changed: everything read from TeslaMate's data is stale. */
function invalidateSourceChange(qc: QueryClient) {
  for (const key of [qk.setup, qk.health, qk.settings, qk.cars, qk.geofences]) qc.invalidateQueries({ queryKey: key })
  qc.invalidateQueries({ predicate: (q) => ['car', 'drive', 'charge', 'trip', 'fuel'].includes(String(q.queryKey[0])) })
}
/** PUT /mirror/config (409 mirror_not_empty: resend with `reset: true` after confirming). */
export function useSaveMirrorConfig() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: MirrorConfigInput) => api.saveMirrorConfig(body),
    onSuccess: (data: MirrorStatus) => {
      qc.setQueryData(qk.mirror, data)
      invalidateSourceChange(qc)
    },
  })
}
/** DELETE /mirror/config (UI-saved config only). */
export function useDeleteMirrorConfig() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: () => api.deleteMirrorConfig(),
    onSuccess: (data: MirrorStatus) => {
      qc.setQueryData(qk.mirror, data)
      invalidateSourceChange(qc)
    },
  })
}

// ---------------------------------------------------------------- Vehicle connectivity
export const useConnectivity = () =>
  useQuery({
    queryKey: qk.connectivity,
    queryFn: api.connectivity,
    // poll faster while a mirror sync runs
    refetchInterval: (q) => (q.state.data?.providers.some((p) => p.syncing) ? 2_000 : 60_000),
  })
export function useSyncRivianMate() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.syncRivianMate, onSuccess: (data) => qc.setQueryData(qk.connectivity, data) })
}

// ---------------------------------------------------------------- Tesla Fleet connection
export const useTeslaFleet = () => useQuery({ queryKey: qk.tesla, queryFn: api.teslaFleet })
export const useTeslaFleetStatus = (enabled = true) =>
  useQuery({
    queryKey: qk.teslaStatus,
    queryFn: api.teslaFleetStatus,
    enabled,
    // poll faster while a sync runs
    refetchInterval: (q) => (q.state.data?.running ? 2_000 : 60_000),
  })
export const useTeslaSessions = (limit = 10, enabled = true) =>
  useQuery({ queryKey: qk.teslaSessions({ limit }), queryFn: () => api.teslaSessions({ limit }), enabled })

/** Costs, FSD numbers and the sessions list may all change after a settings change, a sync or a re-match. */
function invalidateTeslaData(qc: ReturnType<typeof useQueryClient>) {
  qc.invalidateQueries({ queryKey: qk.teslaStatus })
  qc.invalidateQueries({ queryKey: ['tesla', 'sessions'] })
  // charges (list, stats, detail) carry cost / cost_source / tesla_bill
  qc.invalidateQueries({ predicate: (q) => (q.queryKey[0] === 'car' && (q.queryKey[2] === 'charges' || q.queryKey[2] === 'charge-stats' || q.queryKey[2] === 'charge-networks' || q.queryKey[2] === 'insights')) || q.queryKey[0] === 'charge' })
  qc.invalidateQueries({ predicate: (q) => q.queryKey[0] === 'drive' && q.queryKey[2] === 'fsd' })
}

export function useUpdateTeslaFleet() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: TeslaFleetSettingsInput) => api.updateTeslaFleet(body),
    onSuccess: (data) => {
      qc.setQueryData(qk.tesla, data)
      invalidateTeslaData(qc)
      // the selected provider's hosts show up in Health.egress
      qc.invalidateQueries({ queryKey: qk.health })
    },
  })
}
export const useTestTeslaFleet = () => {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.testTeslaFleet, onSettled: () => qc.invalidateQueries({ queryKey: qk.teslaStatus }) })
}
export function useSyncTeslaFleet() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: { backfill?: boolean } = {}) => api.syncTeslaFleet(body),
    onSuccess: (data) => {
      qc.setQueryData(qk.teslaStatus, data)
      invalidateTeslaData(qc)
    },
  })
}
export function useRematchTeslaFleet() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.rematchTeslaFleet, onSuccess: () => invalidateTeslaData(qc) })
}
export const useDriveFsd = (id: number) => useQuery({ queryKey: qk.driveFsd(id), queryFn: () => api.driveFsd(id), staleTime: 60_000, retry: false })
export const useFsdSummary = (id: number | undefined, q: RangeQuery = {}) =>
  useQuery({ queryKey: qk.fsd(id ?? 0, q), queryFn: () => api.fsdSummary(id!, q), enabled: id != null, placeholderData: keepPreviousData })

// ---------------------------------------------------------------- Insights pack
// Trips, recap and savings depend on InsightSettings, so saving them invalidates every car/trip query.
export const useInsightSettings = () => useQuery({ queryKey: qk.insightSettings, queryFn: api.insightSettings, staleTime: 5 * 60_000 })
export function useUpdateInsightSettings() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (s: Partial<InsightSettings>) => api.updateInsightSettings(s),
    onSuccess: (data) => {
      qc.setQueryData(qk.insightSettings, data)
      qc.invalidateQueries({ queryKey: ['car'] })
      qc.invalidateQueries({ queryKey: ['trip'] })
      qc.invalidateQueries({ queryKey: ['fuel'] })
      qc.invalidateQueries({ queryKey: qk.dcfc })
    },
  })
}
/** Comparison vehicle, EIA/ECB status and today's gas price (polls while a fetch runs). */
export const useFuel = (carId: number | undefined) =>
  useQuery({
    queryKey: qk.fuel(carId),
    queryFn: () => api.fuel(carId),
    refetchInterval: (q) => (q.state.data?.eia.running ? 2000 : false),
  })
export function useUpdateFuel() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: FuelInput) => api.updateFuel(body),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ['fuel'] })
      qc.invalidateQueries({ queryKey: ['car'] })
    },
  })
}
export function useSyncFuel() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: api.syncFuel,
    onSuccess: () => {
      // The fetch runs in the background; refresh shortly after.
      setTimeout(() => {
        qc.invalidateQueries({ queryKey: ['fuel'] })
        qc.invalidateQueries({ queryKey: ['car'] })
      }, 1500)
    },
  })
}
export const useBatteryHealth = (id: number | undefined) =>
  useQuery({ queryKey: qk.battery(id ?? 0), queryFn: () => api.battery(id!), enabled: id != null, staleTime: 5 * 60_000 })
export const useVampire = (id: number | undefined, q: RangeQuery) =>
  useQuery({ queryKey: qk.vampire(id ?? 0, q), queryFn: () => api.vampire(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useEnergyBreakdown = (id: number | undefined, q: RangeQuery) =>
  useQuery({ queryKey: qk.energy(id ?? 0, q), queryFn: () => api.energyBreakdown(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useSavings = (id: number | undefined, q: RangeQuery) =>
  useQuery({ queryKey: qk.savings(id ?? 0, q), queryFn: () => api.savings(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useRecap = (id: number | undefined, q: { year: number } | { month: string }) =>
  useQuery({ queryKey: qk.recap(id ?? 0, q), queryFn: () => api.recap(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useTrips = (id: number | undefined, q: RangeQuery) =>
  useQuery({ queryKey: qk.trips(id ?? 0, q), queryFn: () => api.trips(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useTrip = (id: number) => useQuery({ queryKey: qk.trip(id), queryFn: () => api.trip(id) })

// ---------------------------------------------------------------- Notifications (opt-in egress)
export const useNotifications = () => useQuery({ queryKey: qk.notifications, queryFn: api.notifications })
export function useUpdateNotifications() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: NotificationSettingsInput) => api.updateNotifications(body),
    onSuccess: (data) => qc.setQueryData(qk.notifications, data),
  })
}
export function useTestNotifications() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: api.testNotifications, onSettled: () => qc.invalidateQueries({ queryKey: qk.notifications }) })
}

export const usePriceSuggestion = (id: number, enabled: boolean) =>
  useQuery({ queryKey: qk.priceSuggestion(id), queryFn: () => api.priceSuggestion(id), enabled, retry: false })

export function usePriceSuggestionAction(id: number) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (action: 'accept' | 'reject' | 'undo') => api.priceSuggestionAction(id, action),
    onSuccess: (data) => {
      qc.setQueryData(qk.priceSuggestion(id), data)
      qc.invalidateQueries({ queryKey: qk.charge(id) })
      qc.invalidateQueries({ queryKey: ['car'] })
      qc.invalidateQueries({ queryKey: qk.dcfcStatus })
    },
  })
}

// ---------------------------------------------------------------- Car control
/** Car control as reported by Settings: `enabled` only when the backend was built with it AND it is switched on. */
export function useCarControl() {
  const s = useSettings()
  // View-only mode refuses every command, so no command UI is offered.
  const enabled = s.data?.car_control === 'enabled' && s.data?.view_only !== true
  return {
    enabled,
    reason: s.data?.car_control_reason ?? null,
    commands: enabled ? (s.data?.car_commands ?? []) : [],
    loaded: s.data != null,
  }
}

export function useCarCommand(carId: number | undefined) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ command, params }: { command: CarCommandName; params?: CommandParams }) => api.carCommand(carId!, command, params),
    onSettled: () => {
      qc.invalidateQueries({ queryKey: qk.commandLog })
      qc.invalidateQueries({ queryKey: qk.state(carId ?? 0) })
    },
  })
}

export const useCommandLog = (enabled: boolean) =>
  useQuery({ queryKey: qk.commandLog, queryFn: () => api.commandLog({ limit: 50 }), enabled, refetchInterval: enabled ? 30_000 : false })

// ---------------------------------------------------------------- Ion (AI assistant)
export const useAiSettings = () => useQuery({ queryKey: qk.ai, queryFn: api.aiSettings })
export function useUpdateAiSettings() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: (body: AiSettingsInput) => api.updateAiSettings(body), onSuccess: (data) => qc.setQueryData(qk.ai, data) })
}
export const useAiConversations = (enabled = true) =>
  useQuery({ queryKey: qk.aiConversations, queryFn: api.aiConversations, enabled, retry: false })
export const usePendingProposals = (enabled = true) =>
  useQuery({ queryKey: qk.aiProposals({ status: 'pending' }), queryFn: () => api.aiProposals({ status: 'pending' }), enabled, retry: false })

/** Apply / dismiss / undo a proposal; refreshes everything it may have changed. */
export function useProposalAction(onDone?: (p: AiProposal) => void) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ id, action }: { id: string; action: 'apply' | 'dismiss' | 'undo' }) => api.aiProposalAction(id, action),
    onSuccess: (p) => {
      onDone?.(p)
      qc.invalidateQueries({ queryKey: ['ai', 'proposals'] })
      if (p.status === 'applied' || p.status === 'undone') {
        qc.invalidateQueries({ queryKey: ['car'] })
        qc.invalidateQueries({ queryKey: ['charge'] })
        qc.invalidateQueries({ queryKey: qk.geofences })
        qc.invalidateQueries({ queryKey: qk.commandLog })
      }
    },
  })
}

export const useMcpClients = (enabled = true) => useQuery({ queryKey: qk.mcpClients, queryFn: api.mcpClients, enabled })
export function useCreateMcpClient() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: (name: string) => api.createMcpClient(name), onSuccess: () => qc.invalidateQueries({ queryKey: qk.mcpClients }) })
}
export function useRevokeMcpClient() {
  const qc = useQueryClient()
  return useMutation({ mutationFn: (id: string) => api.revokeMcpClient(id), onSuccess: () => qc.invalidateQueries({ queryKey: qk.mcpClients }) })
}

// ---------------------------------------------------------------- Vehicle profile
export const useVehicle = (id: number | undefined) =>
  useQuery({ queryKey: qk.vehicle(id ?? 0), queryFn: () => api.vehicle(id!), enabled: id != null, staleTime: 5 * 60_000 })
export const useRecalls = (id: number | undefined, enabled = true) =>
  useQuery({ queryKey: qk.recalls(id ?? 0), queryFn: () => api.recalls(id!), enabled: id != null && enabled, staleTime: 30 * 60_000 })
export const useVehicleSettings = () => useQuery({ queryKey: qk.vehicleSettings, queryFn: api.vehicleSettings })
export function useUpdateVehicleSettings() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (s: Partial<VehicleSettings>) => api.updateVehicleSettings(s),
    onSuccess: (data) => {
      qc.setQueryData(qk.vehicleSettings, data)
      qc.invalidateQueries({ queryKey: ['car'] })
      qc.invalidateQueries({ queryKey: qk.health })
    },
  })
}
export function useUpdateVehicle(id: number | undefined) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (delivery_date: string | null) => api.updateVehicle(id!, { delivery_date }),
    onSuccess: (data) => {
      qc.setQueryData(qk.vehicle(id ?? 0), data)
      qc.invalidateQueries({ queryKey: qk.battery(id ?? 0) })
    },
  })
}
// ---- "Can I make it?" + parking history
export const usePlaceSearch = (id: number | undefined, q: string, enabled = true) =>
  useQuery({ queryKey: qk.places(id ?? 0, q), queryFn: ({ signal }) => api.placeSearch(id!, q, signal), enabled: id != null && enabled, staleTime: 60_000, placeholderData: keepPreviousData })
export const useRangePrediction = (id: number | undefined, q: RangeRequestQuery | null) =>
  useQuery({ queryKey: qk.range(id ?? 0, q ?? {}), queryFn: ({ signal }) => api.range(id!, q!, signal), enabled: id != null && q != null, staleTime: 30_000, placeholderData: keepPreviousData, retry: false })
export const useParkingStays = (id: number | undefined, q: RangeQuery & { limit?: number }, enabled = true) =>
  useQuery({ queryKey: qk.parkingStays(id ?? 0, q), queryFn: () => api.parkingStays(id!, q), enabled: id != null && enabled })
export const useParkingHeatmap = (id: number | undefined, q: RangeQuery & { resolution?: number }) =>
  useQuery({ queryKey: qk.parkingHeatmap(id ?? 0, q), queryFn: ({ signal }) => api.parkingHeatmap(id!, q, signal), enabled: id != null, placeholderData: keepPreviousData })
export const useParkingSpots = (id: number | undefined, q: RangeQuery & { limit?: number }) =>
  useQuery({ queryKey: qk.parkingSpots(id ?? 0, q), queryFn: () => api.parkingSpots(id!, q), enabled: id != null, placeholderData: keepPreviousData })
export const useParkingSettings = () => useQuery({ queryKey: qk.parkingSettings, queryFn: api.parkingSettings, staleTime: 5 * 60_000 })
export function useUpdateParkingSettings() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (s: Partial<ParkingSettings>) => api.updateParkingSettings(s),
    onSuccess: (data) => {
      qc.setQueryData(qk.parkingSettings, data)
      void qc.invalidateQueries({ predicate: (q) => q.queryKey[2] === 'parking' })
    },
  })
}
