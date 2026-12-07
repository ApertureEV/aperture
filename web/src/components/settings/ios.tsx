// iOS-style Settings building blocks: grouped inset lists on #F5F5F7 tiles, icon tiles,
// drill-down rows with chevrons, footnotes, the "Advanced" row and write-only key fields.
import { Link } from '@tanstack/react-router'
import { isValidElement, useState, type ReactNode } from 'react'
import { AntennaSignal, Bell, Car, DashboardSpeed, Database, EvPlug, Flash, GasTank, Globe, InfoCircle, Key, MapPin, NavArrowRight, Settings, Shield, ShieldCheck, Sparks, User } from 'iconoir-react'
import type { IconName, SectionId } from '@/lib/settingsNav'
import { sectionPath } from '@/lib/settingsNav'
import { maskedKey } from '@/lib/dcfc'
import { isExternal, sourceBadge, sourceLabel } from '@/lib/secrets'
import type { SecretSource } from '@/api/types'
import { useSettings } from '@/api/queries'
import { cn } from '@/lib/utils'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'

const ICONS: Record<IconName, typeof User> = {
  user: User,
  sliders: Settings,
  car: Car,
  bolt: Flash,
  fuel: GasTank,
  gauge: DashboardSpeed,
  'map-pin': MapPin,
  sparkles: Sparks,
  bell: Bell,
  shield: Shield,
  globe: Globe,
  plug: EvPlug,
  info: InfoCircle,
  database: Database,
  antenna: AntennaSignal,
}

/** Square icon tile like iOS Settings. Blue by default; neutral (black/white) for system pages. */
export function IconTile({ icon, tone = 'accent', className }: { icon: IconName; tone?: 'accent' | 'fg' | 'muted'; className?: string }) {
  const I = ICONS[icon]
  return (
    <span
      aria-hidden
      className={cn(
        'grid size-[30px] shrink-0 place-items-center rounded-[8px] text-white',
        tone === 'accent' ? 'bg-accent' : tone === 'fg' ? 'bg-fg text-bg' : 'bg-subtle',
        className,
      )}
    >
      <I className="size-[18px]" strokeWidth={1.75} />
    </span>
  )
}

/** A grouped inset list: optional header, rows on one rounded tile, grey footnote. */
export function SettingsGroup({
  title,
  footer,
  action,
  children,
  className,
  ...rest
}: { title?: ReactNode; footer?: ReactNode; action?: ReactNode; children: ReactNode; className?: string } & Record<`data-${string}`, unknown> & { id?: string }) {
  return (
    <section data-reveal className={cn('space-y-1.5', className)} {...rest}>
      {title || action ? (
        <div className="flex min-h-6 items-end justify-between gap-3 px-4">
          {title ? <h2 className="text-[13px] font-medium uppercase tracking-[0.02em] text-subtle">{title}</h2> : <span />}
          {action}
        </div>
      ) : null}
      <div className="overflow-hidden rounded-[14px] bg-elev [&>*+*]:border-t [&>*+*]:border-line">{children}</div>
      {footer ? <div className="px-4 pt-0.5 text-[13px] leading-[1.4] text-subtle">{footer}</div> : null}
    </section>
  )
}

/**
 * One row: label + optional hint on the left, the control on the right (stacked on phones when
 * the control is wide). `sid` ("<section>.<row>") is what search jumps to.
 */
export function SettingsRow({
  label,
  hint,
  children,
  sid,
  icon,
  stack,
  className,
}: {
  label: ReactNode
  hint?: ReactNode
  children?: ReactNode
  sid?: string
  icon?: ReactNode
  /** always put the control under the label (wide forms) */
  stack?: boolean
  className?: string
}) {
  // Switches stay on the right even on phones, like iOS; wider controls stack under the label.
  const inline = !stack && isValidElement(children) && children.type === Switch
  return (
    <div
      data-setting={sid}
      className={cn(
        'flex min-h-[48px] gap-2 px-4 py-3 transition-colors duration-700',
        inline ? 'flex-row items-center justify-between gap-4' : 'flex-col',
        !stack && !inline && 'sm:flex-row sm:items-center sm:justify-between sm:gap-6',
        className,
      )}
    >
      <div className="flex min-w-0 items-center gap-3">
        {icon}
        <div className="min-w-0">
          <div className="text-[15px] font-medium">{label}</div>
          {hint ? <div className="mt-0.5 text-[13px] leading-[1.35] text-subtle">{hint}</div> : null}
        </div>
      </div>
      {children != null && children !== false ? <div className={cn('min-w-0', inline && 'shrink-0', !stack && 'sm:max-w-[62%] sm:shrink-0')}>{children}</div> : null}
    </div>
  )
}

/** Drill-down row: icon tile, title, grey detail and a chevron. */
export function NavRow({
  to,
  href,
  icon,
  tone,
  label,
  detail,
  badge,
  sid,
  search,
}: {
  to?: string
  href?: string
  icon?: IconName
  tone?: 'accent' | 'fg' | 'muted'
  label: ReactNode
  detail?: ReactNode
  badge?: ReactNode
  sid?: string
  search?: Record<string, string>
}) {
  const body = (
    <>
      {icon ? <IconTile icon={icon} tone={tone} /> : null}
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[15px] font-medium text-fg">{label}</span>
        {detail ? <span className="block truncate text-[13px] text-subtle">{detail}</span> : null}
      </span>
      {badge}
      <NavArrowRight className="size-4 shrink-0 text-subtle" aria-hidden />
    </>
  )
  const cls = 'flex min-h-[52px] items-center gap-3 px-4 py-2.5 transition-colors hover:bg-elev-hover focus-visible:bg-elev-hover focus-visible:outline-none'
  if (href)
    return (
      <a data-setting={sid} href={href} target="_blank" rel="noopener noreferrer" className={cls}>
        {body}
      </a>
    )
  return (
    <Link data-setting={sid} to={to as '/'} search={search as never} className={cls}>
      {body}
    </Link>
  )
}

/** The "Advanced" row at the end of a detail page. */
export function AdvancedRow({ section, detail }: { section: SectionId; detail?: string }) {
  return (
    <SettingsGroup data-advanced-row>
      <NavRow to={sectionPath(section, true)} label="Advanced" detail={detail} />
    </SettingsGroup>
  )
}

/** Inline pill on sections whose feature is blocked by Ultra Secure Mode (or a sub-switch). */
export function BlockedPill({ label }: { label: string | null }) {
  if (!label) return null
  return (
    <Badge data-blocked-pill className="bg-fg text-bg">
      <ShieldCheck /> {label}
    </Badge>
  )
}

/** A notice row at the top of a group when its feature is blocked. */
export function BlockedNotice({ label, children }: { label: string | null; children?: ReactNode }) {
  if (!label) return null
  return (
    <div data-blocked-notice className="flex items-start gap-3 px-4 py-3 text-[13px] text-muted">
      <ShieldCheck className="mt-0.5 size-4 shrink-0 text-fg" />
      <span>
        <span className="font-medium text-fg">{label}.</span> {children ?? 'Nothing is sent until you turn it off in Privacy & Security.'}
      </span>
    </div>
  )
}

/** Masked chip for a stored secret: ••••last4. */
export function MaskedKey({ last4 }: { last4: string | null }) {
  return (
    <span className="inline-flex h-9 items-center gap-2 rounded-[10px] bg-inset px-3 font-mono text-sm tracking-wider" data-masked-key>
      <Key className="size-3.5 text-muted" />
      {maskedKey(last4)}
    </span>
  )
}

/**
 * #54: API keys and Privacy & Security can be changed in Settings only with
 * APERTURE_ALLOW_UI_SECRETS=true (`Settings.ui_secrets`). False (the default, and while loading):
 * status only, never an input.
 */
export function useUiSecrets(): boolean {
  return useSettings().data?.ui_secrets ?? false
}

/** Status-only key: "Configured via environment" / "Configured by file (_FILE)" / "Not configured"… Never a value. */
export function KeyStatus({ configured, source, uiSecrets = false }: { configured: boolean; source?: SecretSource; uiSecrets?: boolean }) {
  return (
    <Badge tone={configured ? 'ok' : 'neutral'} data-key-status>
      {configured ? <Key /> : null}
      {sourceLabel({ configured, source: source ?? null }, uiSecrets)}
    </Badge>
  )
}

/**
 * A key in Settings. Without the APERTURE_ALLOW_UI_SECRETS opt-in: status only ({@link KeyStatus}).
 * With it: write-only, a •••• chip with Replace / Remove once saved, an input while editing.
 * `readOnly` (set via env or _FILE, or no writable state dir) hides Replace/Remove and shows the reason.
 */
export function KeyField(props: Parameters<typeof EditableKeyField>[0]) {
  const uiSecrets = useUiSecrets()
  if (!uiSecrets) return <KeyStatus configured={props.configured} source={props.source} />
  return <EditableKeyField {...props} />
}

function EditableKeyField({
  configured,
  last4,
  source,
  readOnly,
  placeholder,
  ariaLabel,
  validate,
  pending,
  onSave,
  onRemove,
  chip,
}: {
  configured: boolean
  last4: string | null
  /** env / file → badge, no Replace/Remove */
  source?: SecretSource
  readOnly?: string | null
  placeholder: string
  ariaLabel: string
  validate?: (v: string) => string | null
  pending?: boolean
  onSave: (v: string, done: () => void) => void
  onRemove: () => void
  /** replaces the default ••••last4 chip (e.g. a URL host) */
  chip?: ReactNode
}) {
  const [value, setValue] = useState('')
  const [editing, setEditing] = useState(false)
  const [touched, setTouched] = useState(false)
  const error = touched && validate ? validate(value) : null
  const env = isExternal(source)
  const badge = sourceBadge(source)
  if (configured && !editing) {
    return (
      <div className="flex flex-wrap items-center gap-2">
        {chip ?? <MaskedKey last4={last4} />}
        {badge ? <Badge tone="neutral">{badge}</Badge> : null}
        {!readOnly && !env ? (
          <>
            <Button size="sm" variant="ghost" onClick={() => setEditing(true)}>
              Replace
            </Button>
            <Button size="sm" variant="ghost" className="text-danger" onClick={onRemove}>
              Remove
            </Button>
          </>
        ) : null}
      </div>
    )
  }
  if (readOnly) return <div className="max-w-[340px] text-xs text-warn">{readOnly}</div>
  return (
    <form
      className="flex w-full flex-col gap-2 sm:w-[340px]"
      onSubmit={(e) => {
        e.preventDefault()
        setTouched(true)
        const v = value.trim()
        if (!v || (validate && validate(value))) return
        onSave(v, () => {
          setValue('')
          setTouched(false)
          setEditing(false)
        })
      }}
    >
      <div className="flex gap-2">
        <Input
          type="password"
          autoComplete="off"
          spellCheck={false}
          aria-label={ariaLabel}
          placeholder={placeholder}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onBlur={() => value && setTouched(true)}
          aria-invalid={!!error}
          className="h-9 font-mono text-sm"
        />
        <Button type="submit" size="md" disabled={pending || !value.trim()}>
          Save
        </Button>
      </div>
      {error ? <div className="text-xs text-danger">{error}</div> : null}
      {configured ? (
        <button type="button" className="self-start text-xs text-link hover:underline" onClick={() => setEditing(false)}>
          Cancel
        </button>
      ) : null}
    </form>
  )
}

/** "Saving…" / "Saved" for a group header. */
export function SaveState({ pending, success }: { pending: boolean; success?: boolean }) {
  return pending ? <Badge>Saving…</Badge> : success ? <Badge tone="ok">Saved</Badge> : null
}

/** Loading placeholder rows inside a group. */
export function LoadingRows({ n = 2 }: { n?: number }) {
  return (
    <>
      {Array.from({ length: n }, (_, i) => (
        <div key={i} className="px-4 py-3">
          <div className="h-5 w-2/3 animate-pulse rounded bg-sunken" />
        </div>
      ))}
    </>
  )
}

export type Part = 'all' | 'main' | 'advanced'
/** Whether a row belongs to the part being rendered. */
export const shows = (part: Part, advanced: boolean) => part === 'all' || (part === 'advanced') === advanced
