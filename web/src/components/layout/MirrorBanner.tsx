import { Link } from '@tanstack/react-router'
import { NavArrowRight } from 'iconoir-react'
import { useDataSource, useMirrorStatus } from '@/api/queries'
import type { MirrorStatus } from '@/api/types'
import { isImporting, ofLine, percent, providerOf, sourceName } from '@/lib/mirror'

/**
 * Thin ribbon while the mirror's first import is still running (docs/API.md "Data source: MyTeslaMate
 * (TeslaMateApi mirror)"). Details and "Sync now" live in Settings → MyTeslaMate (or Data source).
 */
export function MirrorBanner() {
  const source = useDataSource()
  const mirror = source === 'teslamateapi'
  const s = useMirrorStatus(mirror).data
  return mirror && isImporting(s) ? <MirrorBannerView s={s} /> : null
}

export function MirrorBannerView({ s }: { s: MirrorStatus }) {
  const c = s.counts
  return (
    <div role="status" data-mirror-banner className="relative bg-elev px-5 py-2 text-center text-[13px]">
      <span className="text-fg">Importing your history from {sourceName(s)}…</span>{' '}
      <span className="tabular text-muted">{ofLine(c.drives_with_path, c.drives)} drives</span>{' '}
      <Link to="/settings/$section" params={{ section: providerOf(s) === 'myteslamate' ? 'myteslamate' : 'source' }} className="inline-flex items-center gap-0.5 font-medium text-link hover:underline">
        Details
        <NavArrowRight className="size-3.5" />
      </Link>
      <span aria-hidden className="absolute inset-x-0 bottom-0 h-px bg-line">
        <span className="block h-full bg-fg transition-[width] duration-500" style={{ width: `${percent(c.drives_with_path, c.drives)}%` }} />
      </span>
    </div>
  )
}
