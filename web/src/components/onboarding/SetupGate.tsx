// Shows the first-run onboarding instead of the app while GET /setup says "unconfigured" (and until the
// flow finishes: saving flips the state before the optional steps). Loading, or an older backend without
// /setup, never blocks the app.
import { useState, type ReactNode } from 'react'
import { useSetup } from '@/api/queries'
import { showOnboarding } from '@/lib/onboarding'
import { Onboarding } from './Onboarding'

export function SetupGate({ children }: { children: ReactNode }) {
  const setup = useSetup()
  const [latched, setLatched] = useState(false)
  const show = showOnboarding(setup.data, latched)
  if (show && !latched) setLatched(true)
  if (setup.isPending) return null
  if (show) return <Onboarding onDone={() => setLatched(false)} />
  return <>{children}</>
}
