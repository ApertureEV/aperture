import * as D from '@radix-ui/react-dialog'
import { useState } from 'react'
import { NavArrowRight, Navigator, Xmark } from 'iconoir-react'
import { RangePlanner, type RangeDest } from './RangePlanner'

/**
 * "Can I make it?" as an Apple-style sheet: a bottom sheet on phones, a
 * centred card on larger screens.
 */
export function RangeSheet({ open, onOpenChange, initial = null }: { open: boolean; onOpenChange: (o: boolean) => void; initial?: RangeDest | null }) {
  const [dest, setDest] = useState<RangeDest | null>(initial)
  return (
    <D.Root
      open={open}
      onOpenChange={(o) => {
        onOpenChange(o)
        if (!o) setDest(initial)
      }}
    >
      <D.Portal>
        <D.Overlay className="fixed inset-0 z-50 bg-black/40" />
        <D.Content
          className="fixed inset-x-0 bottom-0 z-50 max-h-[92vh] overflow-y-auto rounded-t-[24px] bg-popover px-5 pb-[calc(env(safe-area-inset-bottom)+2rem)] pt-3 shadow-pop focus:outline-none md:inset-x-auto md:bottom-auto md:left-1/2 md:top-1/2 md:max-h-[88vh] md:w-[460px] md:-translate-x-1/2 md:-translate-y-1/2 md:rounded-[24px] md:px-6 md:pt-6"
          aria-describedby={undefined}
        >
          <div className="mx-auto mb-3 h-1.5 w-10 rounded-full bg-sunken md:hidden" aria-hidden />
          <div className="mb-5 flex items-center gap-2 pr-10">
            <Navigator className="size-5 text-accent" />
            <D.Title className="text-[21px] font-semibold tracking-[-0.015em]">Can I make it?</D.Title>
          </div>
          <RangePlanner dest={dest} onDest={setDest} />
          <D.Close className="absolute right-4 top-4 grid size-8 place-items-center rounded-full bg-sunken text-muted hover:text-fg" aria-label="Close">
            <Xmark className="size-4" />
          </D.Close>
        </D.Content>
      </D.Portal>
    </D.Root>
  )
}

/** A calm "Can I make it?" row that opens the sheet (bottom of the overview). */
export function RangeLauncher() {
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="group flex w-full items-center gap-4 rounded-xl bg-elev px-4 py-4 text-left sm:px-5 transition-colors duration-[250ms] hover:bg-elev-hover"
        data-testid="range-launcher"
      >
        <span className="grid size-9 shrink-0 place-items-center rounded-full bg-sunken text-muted transition-colors group-hover:text-accent">
          <Navigator className="size-4" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-[15px] font-medium">Can I make it?</span>
          <span className="block truncate text-[13px] text-muted">Check arrival charge for a trip, from your own driving history.</span>
        </span>
        <NavArrowRight className="size-4 shrink-0 text-subtle" />
      </button>
      {open ? <RangeSheet open={open} onOpenChange={setOpen} /> : null}
    </>
  )
}
