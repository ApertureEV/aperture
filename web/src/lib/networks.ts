// Charging networks (docs/API.md "Charging networks"): small display helpers shared by the charging pages.
import type { ChargeSummary, NetworkRef } from '@/api/types'

/** Short label for a session badge: "Supercharger", "EVgo", …; plain "DC" / "AC" for the kind fallbacks. */
export function networkBadge(c: Pick<ChargeSummary, 'kind' | 'network'>): string | null {
  const n = c.network
  if (c.kind === 'dc' && n && n.key !== 'other_dc') return n.key === 'tesla' ? 'Supercharger' : n.name
  return c.kind ? c.kind.toUpperCase() : null
}

/** A network whose key is valid in a URL (`^[a-z0-9_]{1,40}$`), so its page can be linked. */
export const networkLink = <T extends Pick<NetworkRef, 'key'>>(n: T | null | undefined): n is T => !!n && /^[a-z0-9_]{1,40}$/.test(n.key)
