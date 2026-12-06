import { useLayoutEffect, useRef, type ReactNode } from 'react'
import { gsap, useReducedMotion } from '@/hooks/useMotion'
import { cn } from '@/lib/utils'

/**
 * Aceternity-style animated tabs: a soft pill glides behind the active option
 * (adapted to GSAP instead of `motion` layoutId to keep one animation engine).
 */
export function AnimatedTabs<T extends string>({
  value,
  onChange,
  options,
  size = 'md',
  className,
  ariaLabel,
}: {
  value: T
  onChange: (v: T) => void
  options: { value: T; label: ReactNode }[]
  size?: 'sm' | 'md'
  className?: string
  ariaLabel?: string
}) {
  const root = useRef<HTMLDivElement>(null)
  const pill = useRef<HTMLSpanElement>(null)
  const first = useRef(true)
  const reduced = useReducedMotion()

  useLayoutEffect(() => {
    const r = root.current
    const p = pill.current
    if (!r || !p) return
    const place = (animate: boolean) => {
      const el = r.querySelector<HTMLElement>(`[data-value="${CSS.escape(value)}"]`)
      if (!el) return
      const props = { x: el.offsetLeft, width: el.offsetWidth, opacity: 1 }
      // A strip wider than the screen scrolls inside itself: keep the active tab in view (never scrolls the page).
      if (r.scrollWidth > r.clientWidth) {
        const left = el.offsetLeft - (r.clientWidth - el.offsetWidth) / 2
        if (typeof r.scrollTo === 'function') r.scrollTo({ left, behavior: animate && !reduced ? 'smooth' : 'auto' })
      }
      if (!animate || reduced) gsap.set(p, props)
      else gsap.to(p, { ...props, duration: 0.3, ease: 'power2.out' })
    }
    place(!first.current)
    first.current = false
    const ro = new ResizeObserver(() => place(false))
    ro.observe(r)
    return () => ro.disconnect()
  }, [value, reduced, options.length])

  return (
    <div
      ref={root}
      role="tablist"
      aria-label={ariaLabel}
      className={cn('relative inline-flex max-w-full items-center overflow-x-auto rounded-full bg-sunken p-[3px] scrollbar-none', className)}
    >
      <span
        ref={pill}
        aria-hidden
        className="pointer-events-none absolute left-0 top-[3px] bottom-[3px] rounded-full bg-white opacity-0 shadow-[0_1px_3px_rgba(0,0,0,0.12),0_1px_1px_rgba(0,0,0,0.04)] dark:bg-[#3a3a3c]"
      />
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="tab"
          data-value={o.value}
          aria-selected={o.value === value}
          onClick={() => onChange(o.value)}
          className={cn(
            'relative z-10 shrink-0 rounded-full font-medium transition-colors duration-200',
            size === 'sm' ? 'px-3 py-1 text-[13px]' : 'px-4 py-1.5 text-sm',
            o.value === value ? 'text-fg' : 'text-muted hover:text-fg',
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}
