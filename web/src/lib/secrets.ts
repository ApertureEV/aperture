// Secrets & encryption at rest (docs/API.md "Secrets & encryption"): where a key comes from, the
// 409 encryption_key_missing message and the Privacy & Security "Encryption" row. Pure; shared by
// every Settings section that saves a secret.
import { ApiError } from '@/api/client'
import type { EncryptionStatus, SecretSource } from '@/api/types'

/** Set outside Settings (env var or `<VAR>_FILE`): read-only here. */
export function isExternal(source: SecretSource | undefined): boolean {
  return source === 'env' || source === 'file'
}

/** Badge for a secret set outside Settings, or null. */
export function sourceBadge(source: SecretSource | undefined): string | null {
  return source === 'env' ? 'Configured via environment' : source === 'file' ? 'Configured by file (_FILE)' : null
}

/**
 * "Configured via environment" / "Configured by file (_FILE)" / "Saved in Settings" / "Not configured".
 * Without the APERTURE_ALLOW_UI_SECRETS opt-in (`uiSecrets` false) a `settings` key was saved by an
 * earlier version: "Saved in an earlier version".
 */
export function sourceLabel(key: { configured: boolean; source: SecretSource }, uiSecrets = true): string {
  if (!key.configured) return 'Not configured'
  return sourceBadge(key.source) ?? (uiSecrets ? 'Saved in Settings' : 'Saved in an earlier version')
}

/**
 * #54: API keys come from the environment unless APERTURE_ALLOW_UI_SECRETS=true. The one-line "how to
 * change it" under a status-only key row.
 */
export function envOnlyHint(envVar: string | null | undefined, key?: { configured: boolean; source: SecretSource }): string {
  const v = envVar ?? 'the provider variable'
  const file = envVar ? `${envVar}_FILE` : '_FILE'
  if (key?.configured && key.source === 'settings')
    return `Saved by an earlier version and still used. Move it to ${v} (or ${file}) on the server.`
  return `Set ${v} (or ${file}) on the server and restart Aperture.`
}

/** Why a secret set via env or `_FILE` can't be changed here, or null. */
export function externalReason(source: SecretSource | undefined, envVar: string | null | undefined): string | null {
  const v = envVar ?? 'provider'
  if (source === 'env') return `Set via the ${v} environment variable. Change it there.`
  if (source === 'file') return `Set by the file in ${envVar ? `${envVar}_FILE` : 'the provider _FILE variable'}. Change it there.`
  return null
}

export const ENCRYPTION_KEY_MISSING_MESSAGE =
  'Saving keys needs encryption. Add a master key (Settings → Privacy & Security) or pass the key with an environment variable / _FILE.'

export function isEncryptionKeyMissing(e: unknown): boolean {
  return e instanceof ApiError && e.code === 'encryption_key_missing'
}

/** Message for a failed save: the encryption hint on 409 encryption_key_missing, else the error text. */
export function saveErrorMessage(e: unknown): string {
  if (isEncryptionKeyMissing(e)) return ENCRYPTION_KEY_MISSING_MESSAGE
  return e instanceof Error ? e.message : String(e)
}

export const KEYGEN_COMMAND = 'docker run --rm ghcr.io/apertureev/aperture keygen > secrets/master.key && chmod 600 secrets/master.key'

export interface EncryptionView {
  on: boolean
  label: string
  hint: string
  /** shown when off: how to set it up */
  setup: string[] | null
  /** an old plaintext secrets file is waiting for a key */
  pending: string | null
}

/** The "Encryption" row in Settings → Privacy & Security. */
export function encryptionView(e: EncryptionStatus | undefined): EncryptionView | null {
  if (!e) return null
  const pending = e.plaintext_pending
    ? 'An old unencrypted secrets file was found. It is ignored now and will be encrypted and deleted once a master key is added.'
    : null
  if (e.master_key === 'present')
    return {
      on: true,
      label: `Encryption: On (${e.scheme})`,
      hint: 'Saved keys, Ion history and Tesla charging data are encrypted at rest.',
      setup: null,
      pending,
    }
  return {
    on: false,
    label: 'Encryption: Off',
    hint: 'No master key. Keys can only come from environment variables or _FILE, Ion history is not saved and raw Tesla charging JSON is skipped.',
    setup: [
      'Generate a master key on the server:',
      KEYGEN_COMMAND,
      'Mount it as the aperture_master_key Docker secret, then restart Aperture.',
    ],
    pending,
  }
}
