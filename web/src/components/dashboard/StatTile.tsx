import type { ReactNode } from 'react'
import { CountUp } from '@/components/fx/count-up'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'

/**
 * Tesla-style spec block: big tight number, small unit beside it, grey caption below.
 * `tile` wraps it in a grey tile; `size="hero"` is the 56–64px dashboard variant.
 */
export function SpecBlock({
  value,
  format,
  unit,
  caption,
  loading,
  size = 'md',
  className,
  text,
}: {
  value?: number | null
  format?: (v: number) => string
  /** static text instead of an animated number */
  text?: string
  unit?: string
  caption: ReactNode
  loading?: boolean
  size?: 'md' | 'hero'
  className?: string
}) {
  const num = size === 'hero' ? 'text-[40px] sm:text-[48px] lg:text-[60px] leading-none tracking-[-0.035em]' : 'text-[28px] sm:text-[32px] leading-none tracking-[-0.025em]'
  return (
    <div className={cn('min-w-0', className)} data-reveal>
      {loading ? (
        <Skeleton className={size === 'hero' ? 'h-14 w-32' : 'h-8 w-24'} />
      ) : (
        <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
          {text != null ? (
            <span className={cn('font-semibold tabular', num)}>{text}</span>
          ) : (
            <CountUp value={value} format={format ?? ((v) => String(Math.round(v)))} className={cn('font-semibold tabular', num)} />
          )}
          {unit && (text != null || value != null) ? <span className="text-[15px] font-medium text-fg">{unit}</span> : null}
        </div>
      )}
      <div className="mt-2 truncate text-[13px] text-muted">{caption}</div>
    </div>
  )
}

/** KPI tile: spec block on a grey tile. */
export function StatTile({
  label,
  value,
  format,
  unit,
  sub,
  loading,
  className,
}: {
  label: string
  value: number | null | undefined
  format: (v: number) => string
  unit?: string
  /** @deprecated icons are not shown */
  icon?: ReactNode
  sub?: ReactNode
  loading?: boolean
  className?: string
  /** @deprecated */
  glow?: string
}) {
  return (
    <div className={cn('min-w-0 rounded-xl bg-elev p-tile transition-colors duration-[250ms] hover:bg-elev-hover', className)} data-reveal>
      <SpecBlock value={value} format={format} unit={unit} caption={label} loading={loading} />
      {sub ? <div className="mt-0.5 truncate text-[13px] text-subtle">{sub}</div> : null}
    </div>
  )
}
