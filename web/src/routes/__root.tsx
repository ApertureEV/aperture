import { createRootRouteWithContext, Link, Outlet, useNavigate, useRouterState } from '@tanstack/react-router'
import { onlineManager, type QueryClient } from '@tanstack/react-query'
import { lazy, Suspense, useEffect } from 'react'
import { api, onUnauthorized } from '@/api/client'
import { stripBase } from '@/lib/base'
import { session, useSession } from '@/lib/session'
import { AppProvider } from '@/hooks/app'
import { AppShell } from '@/components/layout/AppShell'
import { SetupGate } from '@/components/onboarding/SetupGate'
import { TooltipProvider } from '@/components/ui/tooltip'
import { EmptyState } from '@/components/ui/states'
import { Button } from '@/components/ui/button'
import { Compass } from 'iconoir-react'
import { configureMotion, useReducedMotion } from '@/hooks/useMotion'

// GitHub Pages demo only; compiled out of the normal build (VITE_DEMO is '' there).
const demoChrome = import.meta.env.VITE_DEMO === '1' ? import('@/demo/DemoChrome') : null
const DemoBanner = demoChrome ? lazy(() => demoChrome.then((m) => ({ default: m.DemoBanner }))) : null
const DemoControls = demoChrome ? lazy(() => demoChrome.then((m) => ({ default: m.DemoControls }))) : null

function Demo({ part }: { part: 'banner' | 'controls' }) {
  const C = part === 'banner' ? DemoBanner : DemoControls
  return C ? (
    <Suspense fallback={null}>
      <C />
    </Suspense>
  ) : null
}

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: Root,
  notFoundComponent: () => (
    <EmptyState
      icon={<Compass />}
      title="Page not found"
      hint="That page doesn’t exist."
      action={
        <Button asChild variant="secondary" size="sm">
          <Link to="/">Go to dashboard</Link>
        </Button>
      }
    />
  ),
})

function Root() {
  const navigate = useNavigate()
  // Decide the layout from the matches being rendered, not the location: during the navigation to
  // /login (e.g. a 401 in password mode) the location changes first while the outlet still renders
  // the previous page, which must stay inside AppProvider ("useApp outside AppProvider").
  const onLogin = useRouterState({ select: (s) => s.matches.some((m) => m.routeId === '/login') })
  const reduced = useReducedMotion()
  const { expired } = useSession()
  useEffect(() => configureMotion(reduced), [reduced])
  // Learn the auth mode early so 401s / network errors are interpreted correctly.
  useEffect(() => {
    api
      .me()
      .then((m) => session.setAuthMode(m.auth_mode))
      .catch(() => undefined)
  }, [])
  // Pause polling and refetches while the proxy session is expired (until the user reloads).
  useEffect(() => {
    if (expired) onlineManager.setOnline(false)
  }, [expired])
  useEffect(
    () =>
      onUnauthorized(() => {
        {
        const here = stripBase(window.location.pathname)
        if (here !== '/login') void navigate({ to: '/login', search: { next: here } })
      }
      }),
    [navigate],
  )
  if (onLogin)
    return (
      <>
        <Demo part="banner" />
        <Outlet />
        <Demo part="controls" />
      </>
    )
  return (
    <SetupGate>
      <AppProvider>
        <TooltipProvider>
          <Demo part="banner" />
          <AppShell>
            <Outlet />
          </AppShell>
          <Demo part="controls" />
        </TooltipProvider>
      </AppProvider>
    </SetupGate>
  )
}
