import { NavArrowDown } from 'iconoir-react'
import * as DM from '@radix-ui/react-dropdown-menu'
import { useNavigate, useRouterState } from '@tanstack/react-router'
import { useApp } from '@/hooks/app'
import { carLabelOf } from '@/lib/garage'
import { cn } from '@/lib/utils'
import type { Car } from '@/api/types'

/** Nickname-aware name of a car (the API's `label`). */
export const carLabel = (c: Car | undefined) => (c ? carLabelOf(c) : 'No car')
export const carSub = (c: Car | undefined) => [c?.model ? `Model ${c.model}` : null, c?.trim_badging].filter(Boolean).join(' · ')

export function CarSelector() {
  const { cars, car, setCarId } = useApp()
  const navigate = useNavigate()
  const onGarage = useRouterState({ select: (s) => s.location.pathname.replace(/\/+$/, '') === '/garage' })
  const inner = (
    <span className="flex min-w-0 items-baseline gap-2 text-sm">
      <span className="truncate font-semibold">{onGarage && cars.length > 1 ? 'All vehicles' : carLabel(car)}</span>
      <span className="hidden truncate text-muted lg:inline">{onGarage && cars.length > 1 ? `${cars.length} vehicles` : carSub(car)}</span>
    </span>
  )
  if (cars.length <= 1) return inner
  const item = 'flex cursor-pointer flex-col rounded-[10px] px-3 py-2 outline-none data-[highlighted]:bg-elev'
  return (
    <DM.Root>
      <DM.Trigger className="flex max-w-full items-center gap-1 rounded-full focus:outline-none focus-visible:ring-2 focus-visible:ring-accent/30">
        {inner}
        <NavArrowDown className="size-4 text-muted" />
      </DM.Trigger>
      <DM.Portal>
        <DM.Content align="start" sideOffset={6} className="z-50 min-w-60 max-w-80 rounded-[14px] bg-popover p-1.5 shadow-pop">
          <DM.Item onSelect={() => void navigate({ to: '/garage' })} className={cn(item, onGarage && 'text-accent')}>
            <span className="text-sm font-medium">All vehicles</span>
            <span className="text-xs text-subtle">{cars.length} vehicles</span>
          </DM.Item>
          <DM.Separator className="mx-2 my-1.5 h-px bg-line" />
          {cars.map((c) => (
            <DM.Item
              key={c.id}
              onSelect={() => {
                setCarId(c.id)
                if (onGarage) void navigate({ to: '/' })
              }}
              className={cn(item, !onGarage && c.id === car?.id && 'text-accent')}
            >
              <span className="text-sm font-medium">{carLabel(c)}</span>
              <span className="text-xs text-subtle">{carSub(c)}</span>
              {c.note ? <span className="mt-0.5 max-w-64 truncate text-xs text-subtle">{c.note}</span> : null}
            </DM.Item>
          ))}
        </DM.Content>
      </DM.Portal>
    </DM.Root>
  )
}
