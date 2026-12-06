// First-run onboarding (docs/API.md "Data source: MyTeslaMate (TeslaMateApi mirror)", UI): the steps and the
// gate that decides when it shows. Pure, so it is unit-tested.
import type { SetupStatus } from '@/api/types'

/**
 * choose: "Where is your TeslaMate?" · myteslamate: the TeslaMate API form (step 1 of 2) · access: optional
 * API Access (step 2 of 2) · importing: the first import · self: "I host TeslaMate myself".
 */
export type OnboardingStep = 'choose' | 'myteslamate' | 'self' | 'access' | 'importing'

export type OnboardingEvent =
  | { type: 'choose'; path: 'myteslamate' | 'self' }
  | { type: 'back' }
  | { type: 'saved' }
  | { type: 'access-done' }

export function nextStep(step: OnboardingStep, e: OnboardingEvent): OnboardingStep {
  switch (e.type) {
    case 'choose':
      return step === 'choose' ? e.path : step
    case 'back':
      // Once the config is saved there is no going back to the form: the import is running.
      return step === 'myteslamate' || step === 'self' ? 'choose' : step
    case 'saved':
      return step === 'myteslamate' ? 'access' : step
    case 'access-done':
      return step === 'access' ? 'importing' : step
  }
}

/** "Step 1 of 2" on the MyTeslaMate path, null elsewhere. */
export function stepLabel(step: OnboardingStep): string | null {
  if (step === 'myteslamate') return 'Step 1 of 2'
  if (step === 'access') return 'Step 2 of 2'
  return null
}

/**
 * Show the onboarding instead of the app: while GET /setup says "unconfigured", and (latched) until the
 * flow finishes, since saving flips the state to "myteslamate" before steps 2 and 3. An older backend
 * without /setup (error) or a still-loading request never blocks the app.
 */
export function showOnboarding(setup: SetupStatus | undefined, latched: boolean): boolean {
  return latched || setup?.state === 'unconfigured'
}

/** What stops saving on this server, as one notice (null: nothing). */
export function setupBlocker(s: SetupStatus | undefined): { title: string; body: string; docs: 'mirror' | 'secrets' } | null {
  if (!s) return null
  if (s.view_only)
    return { title: 'View-only mode is on', body: 'Aperture only displays data right now, so a connection can’t be saved. Turn View-only mode off on the server or in Settings, then come back.', docs: 'mirror' }
  if (!s.can_configure_mirror)
    return {
      title: 'Aperture needs its own database first',
      body: 'MyTeslaMate data is copied into Aperture’s own database. Add it on the server (the aperture-db service, APERTURE_DB_*), restart, and come back.',
      docs: 'mirror',
    }
  if (!s.encryption)
    return {
      title: 'Add a master key to save your password',
      body: 'Aperture stores the password encrypted, so the server needs a master key (encryption at rest). You can still test the connection.',
      docs: 'secrets',
    }
  return null
}
