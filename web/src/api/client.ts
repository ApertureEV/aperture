import { isSsoMode, session } from '@/lib/session'
import { withBase } from '@/lib/base'
import type { SecuritySettings, SecurityPatch,
  ApiErrorBody, AuthMode, Bucket, Car, CarSummary, ChargeDetail, ChargeStats, ChargeSummary, ChargingNetworks, DriveDetail, DriveStats, NetworkCurve, NetworkKey,
  DeparturePlan, DeparturePlanInput, SmartCharge, SmartChargePatch, DriveSummary, Geofence, GeofenceImpact, GeofenceInput, Health, MirrorStatus, MirrorConfigInput, MirrorTestResult, SetupStatus, Heatmap, HeatMetric, LiveState, MapConfig, Me,
  Page, RecalcResult, Settings, DcfcSettings, DcfcSettingsInput, DcfcStatus, DcfcTestResult, PriceSuggestion,
  CarCommandName, CarCommandRequest, CommandLogEntry, CommandParams, CommandResult,
  BatteryHealth, EnergyBreakdown, FuelInput, FuelStatus, InsightSettings, NotificationSettings, NotificationSettingsInput, NotificationTestResult, Recap, Savings,
  TripDetail, TripSummary, VampireDrain, GeofenceTariff, TariffPreview,
  VehicleReport, VehicleSettings, RecallList,
  ParkingHeatmap, ParkingSettings, ParkingSpot, ParkingStay, PlaceHit, RangePrediction, RangeRequestQuery,
  TeslaFleetSettings, TeslaFleetSettingsInput, TeslaFleetStatus, TeslaFleetTestResult, TeslaChargingSession, TeslaRematchResult, TeslaSessionStatus,
  Connectivity,
  DriveFsd, FsdSummary,
  AiAuditEntry, AiConversation, AiConversationDetail, AiProposal, AiProposalStatus, AiSettings, AiSettingsInput, McpClient, McpClientCreated,
  AppSettingsPatch, LoginBody, ChargeCostPatch, TeslaSyncInput, McpClientInput, RecalcInput, GeofenceTariffInput, TariffPreviewInput,
  InsightSettingsPatch, ParkingSettingsPatch, VehicleInput, VehicleSettingsPatch,
  GarageSummary, GarageDriveStats, GarageChargeStats, VehicleProfileInput,
} from './types'

/** `/api/v1` (under the base path in the Pages demo, where MSW answers it). */
export const API_BASE = withBase('/api/v1')

const isAbort = (e: unknown) => e instanceof DOMException && e.name === 'AbortError'

export class ApiError extends Error {
  readonly status: number
  readonly code: string
  /** present on 401s */
  readonly authMode: AuthMode | undefined
  constructor(status: number, code: string, message: string, authMode?: AuthMode) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
    this.authMode = authMode
  }
}

const MUTATING = new Set(['POST', 'PUT', 'PATCH', 'DELETE'])

type Query = Record<string, string | number | boolean | null | undefined | (string | number)[]>

export function buildQuery(q?: Query): string {
  if (!q) return ''
  const p = new URLSearchParams()
  for (const [k, v] of Object.entries(q)) {
    if (v === undefined || v === null || v === '') continue
    if (Array.isArray(v)) {
      if (v.length) p.set(k, v.join(','))
    } else p.set(k, String(v))
  }
  const s = p.toString()
  return s ? `?${s}` : ''
}

export interface RequestOptions {
  method?: string
  body?: unknown
  query?: Query
  signal?: AbortSignal
}

/**
 * Listeners notified on a 401 that needs Aperture's own login (password mode, or an older
 * backend that doesn't report `auth_mode`). SSO-mode 401s mark the session expired instead.
 */
const unauthorizedListeners = new Set<(err: ApiError) => void>()
export function onUnauthorized(fn: (err: ApiError) => void): () => void {
  unauthorizedListeners.add(fn)
  return () => unauthorizedListeners.delete(fn)
}

function handle401(err: ApiError) {
  if (err.authMode) session.setAuthMode(err.authMode)
  if (isSsoMode(err.authMode)) session.markExpired(err.authMode)
  else if (err.authMode === undefined || err.authMode === 'password') unauthorizedListeners.forEach((fn) => fn(err))
  // tailscale / none: a 401 means "not allowed"; surface it as a normal error.
}

export async function request<T>(path: string, opts: RequestOptions = {}, fetchImpl: typeof fetch = fetch): Promise<T> {
  const method = (opts.method ?? 'GET').toUpperCase()
  const headers: Record<string, string> = { Accept: 'application/json' }
  if (MUTATING.has(method)) headers['X-Aperture'] = '1'
  let body: string | undefined
  if (opts.body !== undefined) {
    headers['Content-Type'] = 'application/json'
    body = JSON.stringify(opts.body)
  }
  const url = `${API_BASE}${path}${buildQuery(opts.query)}`
  const init: RequestInit = { method, headers, body, credentials: 'same-origin', signal: opts.signal }
  let res: Response
  try {
    res = await fetchImpl(url, init)
  } catch (e) {
    if (isAbort(e)) throw e
    // Behind Cloudflare Access an expired session answers XHRs with a cross-origin redirect to the
    // team domain, which fetch reports as a TypeError. Retry once silently, then show the banner.
    if (e instanceof TypeError && session.get().authMode === 'cloudflare_access') {
      try {
        res = await fetchImpl(url, init)
      } catch (e2) {
        if (isAbort(e2)) throw e2
        session.markExpired('cloudflare_access')
        throw new ApiError(0, 'session_expired', 'Your Cloudflare session expired', 'cloudflare_access')
      }
    } else throw new ApiError(0, 'network', e instanceof Error ? e.message : 'Network error')
  }
  if (!res.ok) {
    let code = `http_${res.status}`
    let message = res.statusText || `Request failed (${res.status})`
    let authMode: AuthMode | undefined
    try {
      const j = (await res.json()) as ApiErrorBody
      if (j?.error) {
        code = j.error.code ?? code
        message = j.error.message ?? message
        authMode = j.error.auth_mode
      }
    } catch {
      /* non-JSON error body */
    }
    const err = new ApiError(res.status, code, message, authMode)
    if (res.status === 401) handle401(err)
    throw err
  }
  if (res.status === 204) return undefined as T
  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}

export interface RangeQuery {
  from?: string
  to?: string
}

export const api = {
  health: () => request<Health>('/health'),
  me: () => request<Me>('/auth/me'),
  login: (password: string) => request<Me>('/auth/login', { method: 'POST', body: { password } satisfies LoginBody }),
  logout: () => request<void>('/auth/logout', { method: 'POST' }),
  settings: () => request<Settings>('/settings'),
  updateSettings: (s: AppSettingsPatch) => request<Settings>('/settings', { method: 'PUT', body: s }),
  security: () => request<SecuritySettings>('/security'),
  updateSecurity: (p: SecurityPatch) => request<SecuritySettings>('/security', { method: 'PUT', body: p }),
  mapConfig: () => request<MapConfig>('/map/config'),
  cars: () => request<Car[]>('/cars'),
  putCarProfile: (id: number, body: VehicleProfileInput) => request<Car>(`/cars/${id}/profile`, { method: 'PUT', body }),
  garageSummary: (carIds?: number[]) => request<GarageSummary>('/garage/summary', { query: { car_ids: carIds } }),
  garageDriveStats: (q: RangeQuery & { bucket?: Bucket; car_ids?: number[] }) =>
    request<GarageDriveStats>('/garage/drives/stats', { query: { ...q } }),
  garageChargeStats: (q: RangeQuery & { bucket?: Bucket; car_ids?: number[] }) =>
    request<GarageChargeStats>('/garage/charges/stats', { query: { ...q } }),
  carState: (id: number) => request<LiveState>(`/cars/${id}/state`),
  carSummary: (id: number) => request<CarSummary>(`/cars/${id}/summary`),
  departure: (id: number) => request<DeparturePlan>(`/cars/${id}/departure`),
  updateDeparture: (id: number, plan: DeparturePlanInput) =>
    request<DeparturePlan>(`/cars/${id}/departure`, { method: 'PUT', body: plan }),
  smartCharge: (id: number) => request<SmartCharge>(`/cars/${id}/smart-charge`),
  updateSmartCharge: (id: number, patch: SmartChargePatch) =>
    request<SmartCharge>(`/cars/${id}/smart-charge`, { method: 'PUT', body: patch }),
  drives: (id: number, q: RangeQuery & { limit?: number; cursor?: string | null; geofence_id?: number | null }, signal?: AbortSignal) =>
    request<Page<DriveSummary>>(`/cars/${id}/drives`, { query: { ...q }, signal }),
  driveStats: (id: number, q: RangeQuery & { bucket?: Bucket }) =>
    request<DriveStats>(`/cars/${id}/drives/stats`, { query: { ...q } }),
  drive: (id: number) => request<DriveDetail>(`/drives/${id}`),
  charges: (
    id: number,
    q: RangeQuery & { limit?: number; cursor?: string | null; geofence_id?: number | null; kind?: 'ac' | 'dc' | null; network?: NetworkKey | null },
    signal?: AbortSignal,
  ) => request<Page<ChargeSummary>>(`/cars/${id}/charges`, { query: { ...q }, signal }),
  chargeStats: (id: number, q: RangeQuery & { bucket?: Bucket }) =>
    request<ChargeStats>(`/cars/${id}/charges/stats`, { query: { ...q } }),
  chargingNetworks: (id: number, q: RangeQuery & { bucket?: Bucket }) =>
    request<ChargingNetworks>(`/cars/${id}/charges/networks`, { query: { ...q } }),
  networkCurve: (id: number, key: NetworkKey, q: RangeQuery) =>
    request<NetworkCurve>(`/cars/${id}/charges/networks/${encodeURIComponent(key)}/curve`, { query: { ...q } }),
  charge: (id: number) => request<ChargeDetail>(`/charges/${id}`),
  updateChargeCost: (id: number, cost: number | null) =>
    request<ChargeSummary>(`/charges/${id}`, { method: 'PATCH', body: { cost } satisfies ChargeCostPatch }),
  priceSuggestion: (id: number) => request<PriceSuggestion>(`/charges/${id}/price-suggestion`),
  priceSuggestionAction: (id: number, action: 'accept' | 'reject' | 'undo') =>
    request<PriceSuggestion>(`/charges/${id}/price-suggestion/${action}`, { method: 'POST' }),
  dcfc: () => request<DcfcSettings>('/integrations/dcfc'),
  updateDcfc: (body: DcfcSettingsInput) => request<DcfcSettings>('/integrations/dcfc', { method: 'PUT', body }),
  testDcfc: () => request<DcfcTestResult>('/integrations/dcfc/test', { method: 'POST' }),
  dcfcStatus: () => request<DcfcStatus>('/integrations/dcfc/status'),
  syncDcfc: () => request<DcfcStatus>('/integrations/dcfc/sync', { method: 'POST' }),
  // ---- Data source: TeslaMateApi mirror. Sync: 202 MirrorStatus, 409 busy while a run is active, 404 in "teslamate" mode.
  mirror: () => request<MirrorStatus>('/mirror'),
  syncMirror: () => request<MirrorStatus>('/mirror/sync', { method: 'POST' }),
  // First-run setup and the UI-saved mirror config (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)").
  setup: () => request<SetupStatus>('/setup'),
  testMirror: (body: MirrorConfigInput) => request<MirrorTestResult>('/mirror/test', { method: 'POST', body: { ...body, reset: undefined } }),
  saveMirrorConfig: (body: MirrorConfigInput) => request<MirrorStatus>('/mirror/config', { method: 'PUT', body }),
  deleteMirrorConfig: () => request<MirrorStatus>('/mirror/config', { method: 'DELETE' }),
  // ---- Tesla Fleet connection (optional)
  teslaFleet: () => request<TeslaFleetSettings>('/integrations/tesla'),
  updateTeslaFleet: (body: TeslaFleetSettingsInput) => request<TeslaFleetSettings>('/integrations/tesla', { method: 'PUT', body }),
  testTeslaFleet: () => request<TeslaFleetTestResult>('/integrations/tesla/test', { method: 'POST' }),
  teslaFleetStatus: () => request<TeslaFleetStatus>('/integrations/tesla/status'),
  syncTeslaFleet: (body: TeslaSyncInput = {}) => request<TeslaFleetStatus>('/integrations/tesla/sync', { method: 'POST', body }),
  rematchTeslaFleet: () => request<TeslaRematchResult>('/integrations/tesla/rematch', { method: 'POST' }),
  teslaSessions: (q: { status?: TeslaSessionStatus; limit?: number } = {}) =>
    request<{ items: TeslaChargingSession[] }>('/integrations/tesla/sessions', { query: { ...q } }),
  // ---- Vehicle connectivity
  connectivity: () => request<Connectivity>('/connectivity'),
  syncRivianMate: () => request<Connectivity>('/connectivity/rivianmate/sync', { method: 'POST' }),
  driveFsd: (id: number) => request<DriveFsd>(`/drives/${id}/fsd`),
  fsdSummary: (id: number, q: RangeQuery = {}) => request<FsdSummary>(`/cars/${id}/insights/fsd`, { query: { ...q } }),
  /** Only works when Settings.car_control === "enabled" (404 otherwise). Always sends confirm: true. */
  carCommand: (id: number, command: CarCommandName, params?: CommandParams) => {
    const body: CarCommandRequest = params ? { confirm: true, params } : { confirm: true }
    return request<CommandResult>(`/cars/${id}/commands/${command}`, { method: 'POST', body })
  },
  commandLog: (q?: { limit?: number; car_id?: number }) => request<CommandLogEntry[]>('/commands/log', { query: { ...q } }),
  aiSettings: () => request<AiSettings>('/ai/settings'),
  updateAiSettings: (body: AiSettingsInput) => request<AiSettings>('/ai/settings', { method: 'PUT', body }),
  aiConversations: () => request<AiConversation[]>('/ai/conversations'),
  aiConversation: (id: string) => request<AiConversationDetail>(`/ai/conversations/${encodeURIComponent(id)}`),
  deleteAiConversation: (id: string) => request<void>(`/ai/conversations/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  aiProposals: (q: { status?: AiProposalStatus; conversation_id?: string } = {}) => request<AiProposal[]>('/ai/proposals', { query: { ...q } }),
  aiProposalAction: (id: string, action: 'apply' | 'dismiss' | 'undo') =>
    request<AiProposal>(`/ai/proposals/${encodeURIComponent(id)}/${action}`, { method: 'POST' }),
  aiAudit: () => request<AiAuditEntry[]>('/ai/audit'),
  mcpClients: () => request<McpClient[]>('/ai/mcp/clients'),
  createMcpClient: (name: string) => request<McpClientCreated>('/ai/mcp/clients', { method: 'POST', body: { name } satisfies McpClientInput }),
  revokeMcpClient: (id: string) => request<void>(`/ai/mcp/clients/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  geofences: () => request<Geofence[]>('/geofences'),
  createGeofence: (g: GeofenceInput) => request<Geofence>('/geofences', { method: 'POST', body: g }),
  updateGeofence: (id: number, g: GeofenceInput) => request<Geofence>(`/geofences/${id}`, { method: 'PUT', body: g }),
  deleteGeofence: (id: number) => request<void>(`/geofences/${id}`, { method: 'DELETE' }),
  /** Synced mirror: creates an Aperture-only geofence in TeslaMate; the returned id may differ. */
  copyGeofenceToTeslaMate: (id: number) => request<Geofence>(`/geofences/${id}/copy-to-teslamate`, { method: 'POST' }),
  geofenceImpact: (g: GeofenceInput & { id?: number }, signal?: AbortSignal) =>
    request<GeofenceImpact>('/geofences/impact', { method: 'POST', body: g, signal }),
  recalculateCosts: (id: number, body: RecalcInput) =>
    request<RecalcResult>(`/geofences/${id}/recalculate-costs`, { method: 'POST', body }),
  putTariff: (id: number, body: GeofenceTariffInput) =>
    request<GeofenceTariff>(`/geofences/${id}/tariff`, { method: 'PUT', body }),
  deleteTariff: (id: number) => request<void>(`/geofences/${id}/tariff`, { method: 'DELETE' }),
  previewTariff: (body: TariffPreviewInput, signal?: AbortSignal) =>
    request<TariffPreview>('/tariffs/preview', { method: 'POST', body, signal }),
  heatmap: (
    id: number,
    q: RangeQuery & { drive_ids?: number[]; resolution: number; metric: HeatMetric },
    signal?: AbortSignal,
  ) => request<Heatmap>(`/cars/${id}/heatmap`, { query: { ...q }, signal }),
  // ---- Insights pack
  insightSettings: () => request<InsightSettings>('/insights/settings'),
  updateInsightSettings: (s: InsightSettingsPatch) => request<InsightSettings>('/insights/settings', { method: 'PUT', body: s }),
  fuel: (carId?: number) => request<FuelStatus>('/insights/fuel', { query: carId != null ? { car_id: carId } : {} }),
  updateFuel: (body: FuelInput) => request<FuelStatus>('/insights/fuel', { method: 'PUT', body }),
  syncFuel: () => request<FuelStatus>('/insights/fuel/sync', { method: 'POST' }),
  battery: (id: number) => request<BatteryHealth>(`/cars/${id}/insights/battery`),
  vampire: (id: number, q: RangeQuery) => request<VampireDrain>(`/cars/${id}/insights/vampire`, { query: { ...q } }),
  energyBreakdown: (id: number, q: RangeQuery) => request<EnergyBreakdown>(`/cars/${id}/insights/energy`, { query: { ...q } }),
  savings: (id: number, q: RangeQuery) => request<Savings>(`/cars/${id}/insights/savings`, { query: { ...q } }),
  recap: (id: number, q: { year: number } | { month: string }) => request<Recap>(`/cars/${id}/insights/recap`, { query: { ...q } }),
  trips: (id: number, q: RangeQuery) => request<{ items: TripSummary[] }>(`/cars/${id}/trips`, { query: { ...q } }),
  trip: (id: number) => request<TripDetail>(`/trips/${id}`),
  // ---- "Can I make it?" + parking history (offline; computed from the user's own data)
  placeSearch: (id: number, q: string, signal?: AbortSignal) => request<PlaceHit[]>(`/cars/${id}/places/search`, { query: { q }, signal }),
  range: (id: number, q: RangeRequestQuery, signal?: AbortSignal) => request<RangePrediction>(`/cars/${id}/range`, { query: { ...q }, signal }),
  parkingStays: (id: number, q: RangeQuery & { limit?: number }) => request<{ items: ParkingStay[] }>(`/cars/${id}/parking/stays`, { query: { ...q } }),
  parkingHeatmap: (id: number, q: RangeQuery & { resolution?: number }, signal?: AbortSignal) =>
    request<ParkingHeatmap>(`/cars/${id}/parking/heatmap`, { query: { ...q }, signal }),
  parkingSpots: (id: number, q: RangeQuery & { limit?: number }) => request<{ items: ParkingSpot[] }>(`/cars/${id}/parking/spots`, { query: { ...q } }),
  parkingSettings: () => request<ParkingSettings>('/parking/settings'),
  updateParkingSettings: (s: ParkingSettingsPatch) => request<ParkingSettings>('/parking/settings', { method: 'PUT', body: s }),
  notifications: () => request<NotificationSettings>('/integrations/notifications'),
  updateNotifications: (body: NotificationSettingsInput) =>
    request<NotificationSettings>('/integrations/notifications', { method: 'PUT', body }),
  testNotifications: () => request<NotificationTestResult>('/integrations/notifications/test', { method: 'POST' }),
  // ---- Vehicle profile
  vehicle: (id: number) => request<VehicleReport>(`/cars/${id}/vehicle`),
  updateVehicle: (id: number, body: VehicleInput) => request<VehicleReport>(`/cars/${id}/vehicle`, { method: 'PUT', body }),
  recalls: (id: number) => request<RecallList>(`/cars/${id}/vehicle/recalls`),
  vehicleSettings: () => request<VehicleSettings>('/vehicle/settings'),
  updateVehicleSettings: (s: VehicleSettingsPatch) => request<VehicleSettings>('/vehicle/settings', { method: 'PUT', body: s }),
}
