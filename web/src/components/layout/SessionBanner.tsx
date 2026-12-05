import { NavArrowRight } from 'iconoir-react'
import { useSession } from '@/lib/session'

/**
 * Apple-style ribbon shown when the SSO proxy session expired. Reload does a full page load so the
 * proxy (Cloudflare Access / Pangolin) can run its own sign-in redirect.
 */
export function SessionBanner({ reload = () => window.location.reload() }: { reload?: () => void }) {
  const { expired, authMode } = useSession()
  if (!expired) return null
  const msg = authMode === 'cloudflare_access' ? 'Your Cloudflare session expired.' : 'Your session expired.'
  return (
    <div role="alert" className="bg-elev px-gutter py-3 text-center text-sm">
      <span className="text-fg">{msg}</span>{' '}
      <span className="text-muted">Sign in again to keep things up to date.</span>{' '}
      <button type="button" onClick={reload} className="inline-flex items-center gap-0.5 font-medium text-link hover:underline">
        Reload
        <NavArrowRight className="size-3.5" />
      </button>
    </div>
  )
}
