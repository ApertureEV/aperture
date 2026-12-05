import type { HTMLAttributes, ReactNode } from 'react'
import { cn } from '@/lib/utils'

/** Borderless tile: soft grey fill, 20px radius, background tint on hover. */
export function Card({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('rounded-xl bg-elev transition-colors duration-[250ms] ease-out', className)} {...props} />
}

/** Tile heading: optional 12px eyebrow, 19/21px title (wraps, never clipped), optional caption; actions on the right. */
export function CardHeader({
  title,
  eyebrow,
  action,
  className,
  subtitle,
}: {
  title: ReactNode
  /** @deprecated icons are no longer shown in tile headers */
  icon?: ReactNode
  eyebrow?: ReactNode
  action?: ReactNode
  subtitle?: ReactNode
  className?: string
}) {
  return (
    <div className={cn('flex items-start justify-between gap-3 px-tile pt-[var(--tile-py)] sm:gap-4', className)}>
      <div className="min-w-0">
        {eyebrow ? <div className="mb-1 text-xs font-semibold uppercase tracking-[0.02em] text-muted">{eyebrow}</div> : null}
        <div className="text-[19px] font-semibold leading-tight tracking-[-0.015em] text-pretty break-words sm:text-[21px]">{title}</div>
        {subtitle ? <div className="mt-1 text-sm text-muted">{subtitle}</div> : null}
      </div>
      {action ? <div className="shrink-0 pt-0.5">{action}</div> : null}
    </div>
  )
}

export function CardBody({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('px-tile pb-[calc(var(--tile-py)+0.25rem)] pt-4', className)} {...props} />
}
