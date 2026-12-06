import { Link, useRouterState } from '@tanstack/react-router'
import { Search } from 'iconoir-react'
import { useState, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { NAV } from './nav'
import { CarSelector } from './CarSelector'
import { ThemeToggle } from './ThemeToggle'
import { CommandPalette } from './CommandPalette'
import { AskProvider } from '@/components/ai/ask-context'
import { AskButton, AskSheet } from '@/components/ai/AskSheet'
import { SchemaBanner } from './SchemaBanner'
import { MirrorBanner } from './MirrorBanner'
import { SessionBanner } from './SessionBanner'
import { UserMenu } from './UserMenu'
import { UltraSecureShield } from '@/components/settings/SettingsPages'
import { ViewOnlyPill } from '@/components/common/ViewOnly'

const navGlass = 'bg-nav backdrop-blur-[20px] backdrop-saturate-[180%]'

export function AppShell({ children }: { children: ReactNode }) {
  const [paletteOpen, setPaletteOpen] = useState(false)
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const isActive = (to: string, also: readonly string[] = []) => (to === '/' ? pathname === '/' : [to, ...also].some((p) => pathname.startsWith(p)))

  return (
    <AskProvider>
    <div className="flex min-h-full flex-col">
      <header data-noprint className={cn('sticky top-0 z-30 h-[52px] border-b border-line', navGlass)}>
        <div className="mx-auto grid h-full max-w-[1200px] grid-cols-[1fr_auto] items-center md:grid-cols-[1fr_auto_1fr] gap-4 px-gutter">
          <div className="min-w-0">
            <CarSelector />
          </div>
          <nav className="hidden items-center gap-1 md:flex" aria-label="Main">
            {NAV.map((n) => (
              <Link
                key={n.to}
                to={n.to}
                className={cn(
                  'rounded-full px-3.5 py-1.5 text-sm font-medium transition-colors duration-200',
                  isActive(n.to, 'also' in n ? n.also : []) ? 'bg-sunken text-fg' : 'text-muted hover:text-fg',
                )}
              >
                {n.label}
              </Link>
            ))}
          </nav>
          <div className="flex items-center justify-end gap-1">
            <button
              type="button"
              onClick={() => setPaletteOpen(true)}
              className="grid size-9 place-items-center rounded-full text-muted transition-colors hover:bg-sunken hover:text-fg"
              aria-label="Search (⌘K)"
              title="Search (⌘K)"
            >
              <Search className="size-[18px]" />
            </button>
            <ViewOnlyPill className="mr-1" />
            <UltraSecureShield />
            <ThemeToggle />
            <div className="ml-1">
              <UserMenu />
            </div>
          </div>
        </div>
      </header>
      {/* One sticky stack under the top bar, so ribbons never overlap; a hairline between two. */}
      <div data-banners className="sticky top-[52px] z-20 empty:hidden [&>*+*]:border-t [&>*+*]:border-line">
        <SessionBanner />
        <SchemaBanner />
        <MirrorBanner />
      </div>

      <main className="mx-auto w-full min-w-0 max-w-[1200px] flex-1 px-gutter pb-island pt-8 md:pb-20 md:pt-12">{children}</main>

      {/* Phone: floating island tab bar (docs/MOBILE.md). The wrapper ignores taps so content beside it stays usable. */}
      <nav
        data-noprint
        data-island-nav
        className="pointer-events-none fixed inset-x-0 bottom-0 z-40 px-3 pb-[calc(env(safe-area-inset-bottom)+var(--island-gap))] md:hidden"
        aria-label="Main"
      >
        <div className={cn('pointer-events-auto mx-auto grid h-[var(--island-h)] max-w-[480px] grid-cols-7 items-stretch gap-0.5 rounded-[30px] border border-line-strong p-1 shadow-[var(--shadow-island)]', navGlass)}>
          {NAV.map((n) => {
            const active = isActive(n.to, 'also' in n ? n.also : [])
            return (
              <Link
                key={n.to}
                to={n.to}
                aria-current={active ? 'page' : undefined}
                className={cn(
                  'flex min-w-0 flex-col items-center justify-center gap-0.5 rounded-[24px] text-[10px] font-medium leading-none transition-colors duration-200',
                  active ? 'bg-sunken/70 text-accent' : 'text-subtle',
                )}
              >
                <n.icon className="size-[22px] shrink-0" strokeWidth={active ? 2 : 1.6} />
                <span className="max-w-full truncate">{n.short}</span>
              </Link>
            )
          })}
        </div>
      </nav>
      <CommandPalette open={paletteOpen} onOpenChange={setPaletteOpen} />
      <AskButton />
      <AskSheet />
    </div>
    </AskProvider>
  )
}
