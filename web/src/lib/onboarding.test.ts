import { describe, expect, it } from 'vitest'
import type { SetupStatus } from '@/api/types'
import { nextStep, setupBlocker, showOnboarding, stepLabel } from './onboarding'

const setup = (over: Partial<SetupStatus> = {}): SetupStatus => ({ state: 'unconfigured', can_configure_mirror: true, encryption: true, view_only: false, ...over })

describe('onboarding steps', () => {
  it('MyTeslaMate path: choose → form → API Access → importing', () => {
    let s = nextStep('choose', { type: 'choose', path: 'myteslamate' })
    expect(s).toBe('myteslamate')
    expect(stepLabel(s)).toBe('Step 1 of 2')
    expect(nextStep(s, { type: 'back' })).toBe('choose')
    s = nextStep(s, { type: 'saved' })
    expect(s).toBe('access')
    expect(stepLabel(s)).toBe('Step 2 of 2')
    expect(nextStep(s, { type: 'back' })).toBe('access') // saved: no way back to the form
    s = nextStep(s, { type: 'access-done' })
    expect(s).toBe('importing')
    expect(stepLabel(s)).toBeNull()
  })

  it('self-hosted path and ignored events', () => {
    expect(nextStep('choose', { type: 'choose', path: 'self' })).toBe('self')
    expect(nextStep('self', { type: 'back' })).toBe('choose')
    expect(nextStep('choose', { type: 'saved' })).toBe('choose')
    expect(nextStep('importing', { type: 'choose', path: 'self' })).toBe('importing')
  })

  it('shows only when unconfigured (or latched mid-flow); loading and older backends never block', () => {
    expect(showOnboarding(setup(), false)).toBe(true)
    expect(showOnboarding(setup({ state: 'myteslamate' }), false)).toBe(false)
    expect(showOnboarding(setup({ state: 'myteslamate' }), true)).toBe(true)
    expect(showOnboarding(setup({ state: 'teslamate' }), false)).toBe(false)
    expect(showOnboarding(undefined, false)).toBe(false)
  })

  it('explains what blocks saving', () => {
    expect(setupBlocker(setup())).toBeNull()
    expect(setupBlocker(undefined)).toBeNull()
    expect(setupBlocker(setup({ view_only: true }))?.title).toMatch(/View-only/)
    expect(setupBlocker(setup({ can_configure_mirror: false }))?.body).toMatch(/APERTURE_DB_\*/)
    expect(setupBlocker(setup({ encryption: false }))).toMatchObject({ docs: 'secrets' })
  })
})
