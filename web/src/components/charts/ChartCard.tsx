import type { ReactNode } from 'react'
import { StatsReport } from 'iconoir-react'
import { Card, CardBody, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EmptyState } from '@/components/ui/states'
import { cn } from '@/lib/utils'

export function ChartCard({
  title,
  subtitle,
  loading,
  empty,
  emptyTitle = 'No data in this range',
  emptyHint = 'Try a wider date range.',
  children,
  action,
  height = 240,
  className,
}: {
  title: string
  subtitle?: ReactNode
  loading?: boolean
  empty?: boolean
  emptyTitle?: string
  emptyHint?: ReactNode
  children: ReactNode
  action?: ReactNode
  /** chart height, so the loading and empty states keep the same footprint (no layout jump) */
  height?: number
  className?: string
}) {
  return (
    // min-w-0: a grid item must be able to shrink below its chart's last canvas width (window resize).
    <Card data-reveal className={cn('min-w-0', className)}>
      <CardHeader title={title} subtitle={subtitle} action={action} />
      <CardBody className="pt-1">
        {loading ? (
          <div style={{ height }}>
            <Skeleton className="h-full" />
          </div>
        ) : empty ? (
          <div style={{ height }} className="grid place-items-center">
            <EmptyState icon={<StatsReport />} title={emptyTitle} hint={emptyHint} className="py-0" />
          </div>
        ) : (
          children
        )}
      </CardBody>
    </Card>
  )
}

/** Apple Health-style headline above a chart: big tabular number + unit, grey caption. */
export function ChartHeadline({ items, className }: { items: { value: string; unit?: string; caption: ReactNode }[]; className?: string }) {
  return (
    <div className={cn('mb-4 flex flex-wrap items-end gap-x-6 gap-y-3 sm:gap-x-8', className)}>
      {items.map((it, i) => (
        <div key={i} className="min-w-0">
          <div className="flex items-baseline gap-1">
            <span className={cn('font-semibold leading-none tabular', i === 0 ? 'text-[28px] tracking-[-0.025em] sm:text-[32px]' : 'text-[20px] tracking-[-0.02em] sm:text-[22px]')}>{it.value}</span>
            {it.unit ? <span className={cn('font-medium', i === 0 ? 'text-[15px] text-fg' : 'text-[13px] text-muted')}>{it.unit}</span> : null}
          </div>
          <div className="mt-1.5 truncate text-[13px] text-muted">{it.caption}</div>
        </div>
      ))}
    </div>
  )
}
