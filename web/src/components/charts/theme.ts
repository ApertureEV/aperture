/**
 * One shared ECharts theme for every chart in Aperture: colours come from the CSS tokens
 * (light and dark), plus the shared tooltip / axis / grid styling, motion, and the series
 * builders (smooth monotone lines with a faint gradient, rounded bars, avg reference line).
 * Everything here is pure so it can be unit-tested without a canvas.
 */
import type { Bucket } from '@/api/types'

export interface ChartTheme {
  dark: boolean
  font: string
  fg: string
  muted: string
  subtle: string
  /** faint dashed gridlines */
  grid: string
  /** x-axis baseline */
  baseline: string
  tooltipBg: string
  tooltipBorder: string
  tooltipShadow: string
  accent: string
  accent2: string
  charge: string
  dc: string
  regen: string
  warn: string
  danger: string
  /** primary, secondary grey, tertiary light grey */
  series: string[]
}

export const CHART_FONT = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter Variable", system-ui, sans-serif'

/** Entrance / update motion shared by every chart: bars grow, lines draw. */
export const CHART_MOTION = { duration: 500, update: 300, easing: 'cubicOut' } as const

/** Fallbacks mirror `styles.css` so charts render the same before the stylesheet resolves (and in tests). */
const FALLBACK = {
  light: { fg: '#1d1d1f', muted: '#6e6e73', subtle: '#86868b', accent: '#0071e3', popover: '#ffffff', regen: '#93c0ff' },
  dark: { fg: '#f5f5f7', muted: '#86868b', subtle: '#6e6e73', accent: '#2997ff', popover: '#1c1c1e', regen: '#7db4ff' },
}

type TokenReader = (name: string) => string | undefined

/** Read a CSS custom property from :root, but only when the document is already in the requested mode. */
export function domTokenReader(dark: boolean): TokenReader {
  return (name) => {
    if (typeof document === 'undefined') return undefined
    const root = document.documentElement
    if (root.classList.contains('dark') !== dark) return undefined
    const v = getComputedStyle(root).getPropertyValue(name).trim()
    return v || undefined
  }
}

export function chartTheme(dark: boolean, read: TokenReader = () => undefined): ChartTheme {
  const f = dark ? FALLBACK.dark : FALLBACK.light
  const tok = (name: string, fallback: string) => {
    const v = read(name)
    return v && /^#[0-9a-f]{6}$/i.test(v) ? v : fallback
  }
  const accent = tok('--accent', f.accent)
  const fg = tok('--fg', f.fg)
  const muted = tok('--fg-muted', f.muted)
  const subtle = tok('--fg-subtle', f.subtle)
  const grey = '#86868b'
  return {
    dark,
    font: CHART_FONT,
    fg,
    muted,
    subtle,
    grid: dark ? 'rgba(255,255,255,0.10)' : 'rgba(0,0,0,0.08)',
    baseline: dark ? 'rgba(255,255,255,0.16)' : 'rgba(0,0,0,0.12)',
    tooltipBg: tok('--bg-popover', f.popover),
    tooltipBorder: dark ? 'rgba(255,255,255,0.08)' : 'rgba(0,0,0,0.04)',
    tooltipShadow: dark ? '0 8px 24px rgba(0,0,0,.5)' : '0 8px 24px rgba(0,0,0,.10), 0 1px 3px rgba(0,0,0,.06)',
    accent,
    accent2: grey,
    charge: accent,
    dc: grey,
    regen: f.regen,
    warn: dark ? '#ff9f0a' : '#c76b00',
    danger: dark ? '#ff453a' : '#d70015',
    series: [accent, grey, dark ? '#3a3a3c' : '#d2d2d7'],
  }
}

/** `#rrggbb` → `rgba(r,g,b,a)`; other colour strings are returned unchanged. */
export function withAlpha(color: string, a: number): string {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(color)
  if (!m) return color
  return `rgba(${parseInt(m[1], 16)},${parseInt(m[2], 16)},${parseInt(m[3], 16)},${a})`
}

/** Very subtle vertical fade under a line: ~12% at the line to 0 at the baseline. */
export function areaGradient(color: string, top = 0.12) {
  return {
    type: 'linear' as const,
    x: 0,
    y: 0,
    x2: 0,
    y2: 1,
    colorStops: [
      { offset: 0, color: withAlpha(color, top) },
      { offset: 1, color: withAlpha(color, 0) },
    ],
  }
}

// ---------------------------------------------------------------- base pieces

export function tooltipBase(t: ChartTheme) {
  return {
    trigger: 'axis',
    confine: true,
    backgroundColor: t.tooltipBg,
    borderColor: t.tooltipBorder,
    borderWidth: 1,
    padding: [10, 14],
    textStyle: { color: t.fg, fontSize: 13, fontFamily: t.font },
    extraCssText: `border-radius:14px;box-shadow:${t.tooltipShadow};backdrop-filter:saturate(180%) blur(20px);`,
    transitionDuration: 0.2,
    axisPointer: { type: 'line', lineStyle: { color: t.baseline, width: 1 }, shadowStyle: { color: t.dark ? 'rgba(255,255,255,0.04)' : 'rgba(0,0,0,0.03)' } },
  }
}

/** Shared base option (font, grid, tooltip card, legend). */
export function baseOption(t: ChartTheme): Record<string, unknown> {
  return {
    backgroundColor: 'transparent',
    textStyle: { fontFamily: t.font, color: t.muted },
    grid: { left: 4, right: 8, top: 20, bottom: 8, containLabel: true },
    tooltip: tooltipBase(t),
    legend: { bottom: 0, left: 'center', icon: 'circle', itemWidth: 8, itemHeight: 8, itemGap: 16, textStyle: { color: t.muted, fontSize: 12 } },
  }
}

/** Value (y) axis: no axis line or ticks, 12px grey labels, faint dashed gridlines (2–3). */
export function axis(t: ChartTheme, extra: Record<string, unknown> = {}) {
  return {
    axisLine: { show: false },
    axisTick: { show: false },
    axisLabel: { color: t.subtle, fontSize: 12, margin: 10 },
    splitLine: { show: true, lineStyle: { color: t.grid, type: [3, 4], width: 1 } },
    splitNumber: 3,
    nameTextStyle: { color: t.subtle, fontSize: 11 },
    ...extra,
  }
}

/** Category / time (x) axis: a single hairline baseline, no ticks, no gridlines. */
export function xaxis(t: ChartTheme, extra: Record<string, unknown> = {}) {
  return {
    axisLine: { show: true, lineStyle: { color: t.baseline, width: 1 } },
    axisTick: { show: false },
    axisLabel: { color: t.subtle, fontSize: 12, margin: 10, hideOverlap: true },
    splitLine: { show: false },
    ...extra,
  }
}

/**
 * Zoom inside the plot (wheel / pinch). On touch screens a one-finger drag must scroll the page, not
 * pan the chart, or the page gets stuck under the finger (docs/MOBILE.md): pinch still zooms.
 */
export function insideZoom(extra: Record<string, unknown> = {}, coarse: boolean = isCoarsePointer()) {
  return { type: 'inside', ...(coarse ? { moveOnMouseMove: false, preventDefaultMouseMove: false } : {}), ...extra }
}

function isCoarsePointer(): boolean {
  try {
    return typeof window !== 'undefined' && window.matchMedia('(pointer: coarse)').matches
  } catch {
    return false
  }
}

// ---------------------------------------------------------------- series builders

export interface LineOpts {
  name?: string
  color: string
  data: unknown[]
  /** subtle gradient fill under the line (primary series only) */
  area?: boolean
  /** LTTB downsampling for dense series */
  sample?: boolean
  width?: number
  xAxisIndex?: number
  yAxisIndex?: number
  /** show dots on every point (used for very short series) */
  dots?: boolean
  extra?: Record<string, unknown>
}

/** Smooth, monotone (never overshoots), round-capped line; the point shows only on hover; nulls break the line. */
export function lineSeries(t: ChartTheme, o: LineOpts) {
  return {
    name: o.name,
    type: 'line',
    xAxisIndex: o.xAxisIndex,
    yAxisIndex: o.yAxisIndex,
    data: o.data,
    smooth: 0.35,
    smoothMonotone: 'x',
    connectNulls: false,
    sampling: o.sample ? 'lttb' : undefined,
    symbol: 'circle',
    symbolSize: 8,
    showSymbol: !!o.dots,
    lineStyle: { color: o.color, width: o.width ?? 2.25, cap: 'round', join: 'round' },
    itemStyle: { color: o.color, borderColor: t.tooltipBg, borderWidth: 2 },
    areaStyle: o.area ? { color: areaGradient(o.color), origin: 'start' } : undefined,
    emphasis: { focus: 'none', scale: 1.25, lineStyle: { width: o.width ?? 2.25 } },
    ...o.extra,
  }
}

export interface BarOpts {
  name?: string
  color: string
  data: unknown[]
  stack?: string
  radius?: number
  extra?: Record<string, unknown>
}

/** Rounded-top bar with a consistent width/gap; hovering one dims the rest. */
export function barSeries(_t: ChartTheme, o: BarOpts) {
  const r = o.radius ?? 6
  return {
    name: o.name,
    type: 'bar',
    stack: o.stack,
    data: o.data,
    barWidth: '58%',
    barMaxWidth: 32,
    barMinHeight: 0,
    itemStyle: { color: o.color, borderRadius: o.stack ? 0 : [r, r, 0, 0] },
    // blurScope 'series': dim the other bars only, never a line or reference drawn on top
    emphasis: { focus: 'self', blurScope: 'series', itemStyle: { color: o.color } },
    blur: { itemStyle: { opacity: 0.4 } },
    stateAnimation: { duration: 200, easing: 'cubicOut' },
    ...o.extra,
  }
}

/** Dashed horizontal reference line labelled "avg". */
export function avgMarkLine(t: ChartTheme, value: number | null | undefined, label = 'avg') {
  if (value == null || !Number.isFinite(value)) return undefined
  return {
    silent: true,
    symbol: 'none',
    animation: false,
    lineStyle: { color: t.subtle, type: [4, 4], width: 1 },
    label: { color: t.subtle, formatter: label, fontSize: 11, position: 'insideEndTop', distance: [0, 4] },
    data: [{ yAxis: value }],
    emphasis: { disabled: true },
    blur: { lineStyle: { opacity: 1 }, label: { opacity: 1 } },
  }
}

// ---------------------------------------------------------------- scales & labels

/** Round `n` up to 1, 2, 2.5 or 5 × 10^k. */
function niceStep(n: number): number {
  if (!(n > 0)) return 1
  const p = Math.pow(10, Math.floor(Math.log10(n)))
  const f = n / p
  const m = f <= 1 ? 1 : f <= 2 ? 2 : f <= 2.5 ? 2.5 : f <= 5 ? 5 : 10
  return m * p
}

/** Zero-based scale with `ticks` intervals (2 → 0/50/100) and a nice rounded top. */
export function niceScale(max: number, ticks = 2): { min: number; max: number; interval: number } {
  const top = Number.isFinite(max) && max > 0 ? max : 1
  const interval = niceStep(top / ticks)
  return { min: 0, max: interval * Math.ceil(top / interval - 1e-9), interval }
}

/** Short axis numbers: 950, 1.2k, 12k. */
export function compactNumber(v: number): string {
  const a = Math.abs(v)
  if (a >= 10_000) return `${Math.round(v / 1000)}k`
  if (a >= 1000) return `${(v / 1000).toFixed(1).replace(/\.0$/, '')}k`
  if (a > 0 && a < 10 && !Number.isInteger(v)) return v.toFixed(1)
  return String(Math.round(v))
}

const utc = (iso: string) => new Date(iso)
const fmtUTC = (iso: string, o: Intl.DateTimeFormatOptions, locale?: string) => utc(iso).toLocaleDateString(locale, { ...o, timeZone: 'UTC' })

/**
 * Smart x-axis label per bucket: weekdays for a week of days, "Nov 3" for days/weeks,
 * "Jan" for months (the year instead on each January when the range spans years), "2025" for years.
 */
export function bucketAxisLabels(starts: string[], b: Bucket, locale?: string): string[] {
  if (b === 'year') return starts.map((s) => String(utc(s).getUTCFullYear()))
  if (b === 'month') {
    const years = new Set(starts.map((s) => utc(s).getUTCFullYear()))
    return starts.map((s, i) => (years.size > 1 && utc(s).getUTCMonth() === 0 && i > 0 ? String(utc(s).getUTCFullYear()) : fmtUTC(s, { month: 'short' }, locale)))
  }
  if (b === 'day' && starts.length <= 7) return starts.map((s) => fmtUTC(s, { weekday: 'short' }, locale))
  return starts.map((s) => fmtUTC(s, { month: 'short', day: 'numeric' }, locale))
}

/** Full label for the tooltip title: "Mon, Nov 3", "Week of Nov 3", "November 2025", "2025". */
export function bucketTitle(start: string, b: Bucket, locale?: string): string {
  switch (b) {
    case 'day':
      return fmtUTC(start, { weekday: 'short', month: 'short', day: 'numeric' }, locale)
    case 'week':
      return `Week of ${fmtUTC(start, { month: 'short', day: 'numeric' }, locale)}`
    case 'month':
      return fmtUTC(start, { month: 'long', year: 'numeric' }, locale)
    case 'year':
      return String(utc(start).getUTCFullYear())
  }
}

/** Per-bucket noun for captions: "per week". */
export function perBucket(b: Bucket): string {
  return { day: 'per day', week: 'per week', month: 'per month', year: 'per year' }[b]
}

/** "+12% vs avg", "−8% vs avg", "at avg"; null when there is no average. */
export function deltaVsAvg(value: number | null | undefined, avg: number | null | undefined): string | null {
  if (value == null || avg == null || !Number.isFinite(value) || !Number.isFinite(avg) || avg === 0) return null
  const pct = Math.round(((value - avg) / avg) * 100)
  if (pct === 0) return 'at avg'
  return `${pct > 0 ? '+' : '−'}${Math.abs(pct)}% vs avg`
}

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] as string)

export interface TooltipRow {
  label?: string
  value: string
  unit?: string
  color?: string
}

/** Apple-style floating card: small grey title, big value(s), optional grey footnote. Text is HTML-escaped. */
export function tooltipCard(t: ChartTheme, title: string, rows: TooltipRow[], foot?: string | null): string {
  const head = `<div style="font-size:12px;color:${t.muted};margin-bottom:4px">${esc(title)}</div>`
  const big = rows.length === 1 && !rows[0].label
  const body = rows
    .map((r) =>
      big
        ? `<div style="font-size:20px;font-weight:600;letter-spacing:-0.02em;color:${t.fg};font-variant-numeric:tabular-nums">${esc(r.value)}${r.unit ? `<span style="font-size:13px;font-weight:500;margin-left:3px">${esc(r.unit)}</span>` : ''}</div>`
        : `<div style="display:flex;align-items:center;gap:8px;justify-content:space-between;min-width:140px;line-height:1.6">` +
          `<span style="display:inline-flex;align-items:center;gap:6px;color:${t.muted}">${r.color ? `<span style="width:8px;height:8px;border-radius:4px;background:${r.color}"></span>` : ''}${esc(r.label ?? '')}</span>` +
          `<span style="font-weight:600;color:${t.fg};font-variant-numeric:tabular-nums">${esc(r.value)}${r.unit ? `<span style="font-weight:400;color:${t.muted};margin-left:3px">${esc(r.unit)}</span>` : ''}</span></div>`,
    )
    .join('')
  const f = foot ? `<div style="font-size:12px;color:${t.subtle};margin-top:4px">${esc(foot)}</div>` : ''
  return head + body + f
}
