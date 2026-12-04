import type { CarCommandName, EncryptionStatus, SecurityPatch, SecuritySettings, Settings } from '@/api/types'
import { param } from './auth'

/**
 * Mock car-control switch (dev only), remembered for the tab session:
 *   ?mockControl=on           → enabled with every command (default in the mock)
 *   ?mockControl=off          → "disabled by environment" (read-only; no controls anywhere)
 *   ?mockControl=notcompiled  → "not compiled in"
 *   ?mockCommands=a,b         → narrow the allowlist
 */
export const ALL_COMMANDS: CarCommandName[] = [
  'wake_up', 'charge_start', 'charge_stop', 'set_charge_limit', 'set_charging_amps', 'charge_port_door_open',
  'charge_port_door_close', 'auto_conditioning_start', 'auto_conditioning_stop', 'set_temps', 'door_lock',
  'door_unlock', 'honk_horn', 'flash_lights', 'set_scheduled_departure',
]

/** As configured (compile time + env), ignoring the Ultra Secure runtime block. */
export function mockCarControlConfigured(): Pick<Settings, 'car_control' | 'car_control_reason' | 'car_commands'> {
  const v = param('mockControl', 'aperture.mockControl')
  if (v === 'off') return { car_control: 'disabled', car_control_reason: 'disabled by environment', car_commands: [] }
  if (v === 'notcompiled') return { car_control: 'disabled', car_control_reason: 'not compiled in', car_commands: [] }
  const only = param('mockCommands', 'aperture.mockCommands')
  const commands = only ? ALL_COMMANDS.filter((c) => only.split(',').includes(c)) : ALL_COMMANDS
  return { car_control: 'enabled', car_control_reason: null, car_commands: commands }
}

/** What Health / Settings report: configured, but disabled while the runtime gate blocks commands. */
export function mockCarControl(): Pick<Settings, 'car_control' | 'car_control_reason' | 'car_commands'> {
  const c = mockCarControlConfigured()
  const block = mockControlsBlock()
  if (c.car_control === 'enabled' && block) return { car_control: 'disabled', car_control_reason: block, car_commands: [] }
  return c
}

// ---- Ultra Secure Mode (Settings → Privacy & Security), docs/API.md "Ultra Secure Mode".
//   ?mockUltraLocked=1  → as if APERTURE_ULTRA_SECURE=on (the demo controls switch it too)
//   ?mockViewOnlyLocked=1 → as if APERTURE_VIEW_ONLY=on
export const ULTRA_LOCK_KEY = 'aperture.mockUltraLocked'
export const VIEW_ONLY_LOCK_KEY = 'aperture.mockViewOnlyLocked'
const security = { ultra_secure: false, internet_access: true, vehicle_controls: true, view_only: false }

export function mockViewOnlyLocked(): boolean {
  return param('mockViewOnlyLocked', VIEW_ONLY_LOCK_KEY) === '1'
}

/** Effective View-only mode (stored switch or the env lock). */
export function mockViewOnly(): boolean {
  return mockViewOnlyLocked() || security.view_only
}

const VIEW_ONLY_MSG = 'Aperture is in View-only mode; nothing can be changed'

/**
 * Same rule as the backend's router guard: while View-only is on every mutating request is
 * refused with 403 view_only, except sign-in/out and the security turn-off (checked in
 * mockUpdateSecurity). Returns the error tuple, or null to let the request through.
 */
export function mockViewOnlyBlock(method: string, path: string, api: string): [number, string, string] | null {
  if (!mockViewOnly() || ['GET', 'HEAD', 'OPTIONS'].includes(method.toUpperCase())) return null
  if (path === `${api}/auth/login` || path === `${api}/auth/logout`) return null
  if (path === `${api}/security`) return mockViewOnlyLocked() ? [405, 'method_not_allowed', 'not available while APERTURE_VIEW_ONLY is on'] : null
  return [403, 'view_only', VIEW_ONLY_MSG]
}

// ---- #54: API keys and Privacy & Security come from the environment unless
// APERTURE_ALLOW_UI_SECRETS=true. ?mockUiSecrets=1 → as if it were set (tests: setMockUiSecrets).
export const UI_SECRETS_KEY = 'aperture.mockUiSecrets'
let uiSecretsOverride: boolean | null = null

export function mockUiSecrets(): boolean {
  return uiSecretsOverride ?? param('mockUiSecrets', UI_SECRETS_KEY) === '1'
}

/** Test hook: force the opt-in on/off (null = back to the URL/session flag). */
export function setMockUiSecrets(v: boolean | null) {
  uiSecretsOverride = v
}

/** Same rule as the backend: writing a key without the opt-in → 409 env_only naming the variable. */
export function mockEnvOnly(envVar: string): [number, string, string] | null {
  if (mockUiSecrets()) return null
  return [
    409,
    'env_only',
    `API keys come from the server environment: set ${envVar} (or ${envVar}_FILE) and restart Aperture. APERTURE_ALLOW_UI_SECRETS=true allows saving keys in Settings.`,
  ]
}

export function mockUltraLocked(): boolean {
  return param('mockUltraLocked', ULTRA_LOCK_KEY) === '1'
}

export function mockControlsBlock(): 'Ultra Secure Mode' | 'turned off in Settings' | null {
  if (mockUltraLocked() || security.ultra_secure) return 'Ultra Secure Mode'
  return security.vehicle_controls ? null : 'turned off in Settings'
}

export function mockInternet(): boolean {
  return !mockUltraLocked() && !security.ultra_secure && security.internet_access
}

// Encryption at rest (docs/API.md "Secrets & encryption"). ?mockEncryption=off → no master key.
export function mockEncryption(): EncryptionStatus {
  if (param('mockEncryption', 'aperture.mockEncryption') === 'off')
    return { at_rest: false, master_key: 'missing', scheme: 'age', plaintext_pending: false, ion_history: false, tesla_raw_json: false }
  return { at_rest: true, master_key: 'present', scheme: 'age', plaintext_pending: false, ion_history: true, tesla_raw_json: true }
}

export function mockSecurity(): SecuritySettings {
  const c = mockCarControlConfigured()
  const locked = mockUltraLocked()
  return {
    ultra_secure: security.ultra_secure || locked,
    internet_access: security.internet_access,
    vehicle_controls: security.vehicle_controls,
    locked,
    effective: { internet: mockInternet(), vehicle_controls: mockCarControl().car_control === 'enabled' },
    car_control: c.car_control,
    car_control_reason: c.car_control_reason,
    encryption: mockEncryption(),
    view_only: mockViewOnly(),
    view_only_locked: mockViewOnlyLocked(),
    internet_locked: false,
    ui_secrets: mockUiSecrets(),
  }
}

/** Same rules as the backend: 409 ultra_secure_locked, 400 confirmation_required. */
export function mockUpdateSecurity(p: SecurityPatch): { error: [number, string, string] } | { ok: SecuritySettings } {
  if (mockViewOnly()) {
    const keys = Object.keys(p).filter((k) => p[k as keyof SecurityPatch] !== undefined).sort().join(',')
    if (mockViewOnlyLocked()) return { error: [405, 'method_not_allowed', 'not available while APERTURE_VIEW_ONLY is on'] }
    if (keys === 'view_only' && p.view_only === false) return { error: [400, 'confirmation_required', 'turning View-only mode off needs an explicit "confirm": true'] }
    if (keys !== 'confirm,view_only' || p.view_only !== false || p.confirm !== true) return { error: [403, 'view_only', VIEW_ONLY_MSG] }
    security.view_only = false
    return { ok: mockSecurity() }
  }
  if (!mockUiSecrets())
    return {
      error: [
        409,
        'env_only',
        'Privacy & Security comes from the server environment (APERTURE_ULTRA_SECURE, APERTURE_INTERNET_ACCESS, APERTURE_CAR_CONTROL, APERTURE_VIEW_ONLY). APERTURE_ALLOW_UI_SECRETS=true allows changing it in Settings.',
      ],
    }
  if (mockUltraLocked() && (p.ultra_secure === false || p.internet_access === true || p.vehicle_controls === true))
    return { error: [409, 'ultra_secure_locked', "Ultra Secure Mode is locked by APERTURE_ULTRA_SECURE and can't be turned off from Settings"] }
  if (security.ultra_secure && p.ultra_secure === false && p.confirm !== true)
    return { error: [400, 'confirmation_required', 'turning Ultra Secure Mode off needs an explicit "confirm": true'] }
  if (p.ultra_secure != null) security.ultra_secure = p.ultra_secure
  if (p.internet_access != null) security.internet_access = p.internet_access
  if (p.vehicle_controls != null) security.vehicle_controls = p.vehicle_controls
  if (p.view_only != null) security.view_only = p.view_only
  return { ok: mockSecurity() }
}

/** Test hook: back to the defaults. */
export function resetMockSecurity() {
  Object.assign(security, { ultra_secure: false, internet_access: true, vehicle_controls: true, view_only: false })
}
