import { Link } from '@tanstack/react-router'
import { NavArrowRight } from 'iconoir-react'
import { useSettings } from '@/api/queries'
import type { Schemas } from '@/api/types'

type Feature = Schemas['SchemaFeature']

export const FEATURE_LABEL: Record<Feature, string> = {
  core: 'Everything',
  dashboard: 'Dashboard',
  drives: 'Drives',
  charges: 'Charging',
  costs: 'Charge costs',
  geofences: 'Geofences',
  map: 'Map',
  insights: 'Insights',
}

/** Lists features joined Apple-style: "Drives, Map and Insights". */
export function featureList(f: readonly Feature[]): string {
  const names = f.map((x) => FEATURE_LABEL[x])
  return names.length <= 1 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`
}

/**
 * Ribbon shown when TeslaMate's database lacks something Aperture uses (docs/API.md
 * "TeslaMate schema check"). Details live in Settings → About.
 */
export function SchemaBanner() {
  const r = useSettings().data?.teslamate_schema
  if (r?.status !== 'mismatch') return null
  return (
    <div role="status" className="bg-elev px-5 py-3 text-center text-sm">
      <span className="text-fg">TeslaMate’s database has changed.</span>{' '}
      <span className="text-muted">{featureList(r.affected)} may not load until Aperture is updated.</span>{' '}
      <Link to="/settings/$section" params={{ section: 'about' }} className="inline-flex items-center gap-0.5 font-medium text-link hover:underline">
        Details
        <NavArrowRight className="size-3.5" />
      </Link>
    </div>
  )
}
