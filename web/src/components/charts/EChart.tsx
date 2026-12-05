import { useEffect, useMemo, useRef } from 'react'
import * as echarts from 'echarts/core'
import { BarChart, LineChart, ScatterChart } from 'echarts/charts'
import {
  AxisPointerComponent, DataZoomInsideComponent, GridComponent, LegendComponent, MarkAreaComponent, MarkLineComponent, TooltipComponent,
} from 'echarts/components'
import { CanvasRenderer } from 'echarts/renderers'
import { LegacyGridContainLabel } from 'echarts/features'
import type { EChartsCoreOption } from 'echarts/core'
import { useApp } from '@/hooks/app'
import { useReducedMotion } from '@/hooks/useMotion'
import { cn } from '@/lib/utils'
import { CHART_MOTION, chartTheme, domTokenReader, type ChartTheme } from './theme'

echarts.use([
  BarChart, LineChart, ScatterChart, GridComponent, TooltipComponent, LegendComponent, AxisPointerComponent,
  DataZoomInsideComponent, MarkLineComponent, MarkAreaComponent, CanvasRenderer, LegacyGridContainLabel,
])

export type EChartOption = EChartsCoreOption
export type { ChartTheme } from './theme'
export { axis, xaxis, baseOption, lineSeries, barSeries, avgMarkLine, areaGradient, tooltipCard, insideZoom } from './theme'

/** The shared chart theme for the current light/dark mode, with colours read from the CSS tokens. */
export function useChartTheme(): ChartTheme {
  const { resolvedTheme } = useApp()
  return useMemo(() => {
    const dark = resolvedTheme === 'dark'
    return chartTheme(dark, domTokenReader(dark))
  }, [resolvedTheme])
}

/**
 * Thin React wrapper over tree-shaken ECharts. Re-applies the option on change (notMerge),
 * resizes with its container (coalesced to one frame, no animation), connects to `group` for
 * synced hover. `focusOnAxis` highlights the hovered column of bar charts so the others dim.
 */
export function EChart({
  option,
  className,
  group,
  onEvents,
  focusOnAxis,
  height = 240,
  ariaLabel,
}: {
  option: EChartOption
  className?: string
  group?: string
  onEvents?: Record<string, (p: unknown) => void>
  focusOnAxis?: boolean
  height?: number | string
  ariaLabel?: string
}) {
  const el = useRef<HTMLDivElement>(null)
  const chart = useRef<echarts.ECharts | null>(null)
  const reduced = useReducedMotion()

  useEffect(() => {
    const node = el.current
    if (!node) return
    const c = echarts.init(node, undefined, { renderer: 'canvas' })
    chart.current = c
    let frame = 0
    let last = { w: node.clientWidth, h: node.clientHeight }
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        const w = node.clientWidth
        const h = node.clientHeight
        if (w === last.w && h === last.h) return
        last = { w, h }
        c.resize({ animation: { duration: 0 } })
      })
    })
    ro.observe(node)
    return () => {
      cancelAnimationFrame(frame)
      ro.disconnect()
      c.dispose()
      chart.current = null
    }
  }, [])

  useEffect(() => {
    const c = chart.current
    if (!c) return
    c.setOption(
      {
        animation: !reduced,
        animationDuration: CHART_MOTION.duration,
        animationEasing: CHART_MOTION.easing,
        animationDurationUpdate: CHART_MOTION.update,
        animationEasingUpdate: CHART_MOTION.easing,
        ...option,
      },
      { notMerge: true },
    )
  }, [option, reduced])

  useEffect(() => {
    const c = chart.current
    if (!c || !group) return
    c.group = group
    echarts.connect(group)
  }, [group])

  useEffect(() => {
    const c = chart.current
    if (!c || !onEvents) return
    for (const [k, fn] of Object.entries(onEvents)) c.on(k, fn)
    return () => {
      for (const [k, fn] of Object.entries(onEvents)) c.off(k, fn)
    }
  }, [onEvents])

  // Bar charts: hovering anywhere in a column highlights that bar and dims the others.
  useEffect(() => {
    const c = chart.current
    if (!c || !focusOnAxis) return
    let current: number | null = null
    let timer = 0
    const bars = () => {
      const series = (c.getOption().series ?? []) as { type?: string }[]
      return series.flatMap((s, i) => (s.type === 'bar' ? [i] : []))
    }
    const clear = () => {
      if (current == null) return
      c.dispatchAction({ type: 'downplay', seriesIndex: bars() })
      current = null
    }
    const onAxis = (e: unknown) => {
      const info = (e as { axesInfo?: { axisDim: string; value: number }[] }).axesInfo?.find((a) => a.axisDim === 'x')
      const idx = info ? Math.round(Number(info.value)) : null
      if (idx === current) return
      clear()
      if (idx == null || !Number.isFinite(idx)) return
      current = idx
      // After the axis pointer's own (non-blurring) highlight pass, so the other bars dim.
      clearTimeout(timer)
      timer = window.setTimeout(() => {
        if (current === idx && !c.isDisposed()) c.dispatchAction({ type: 'highlight', seriesIndex: bars(), dataIndex: idx })
      }, 0)
    }
    c.on('updateAxisPointer', onAxis)
    c.on('globalout', clear)
    return () => {
      clearTimeout(timer)
      c.off('updateAxisPointer', onAxis)
      c.off('globalout', clear)
    }
  }, [focusOnAxis])

  return <div ref={el} role={ariaLabel ? 'img' : undefined} aria-label={ariaLabel} className={cn('w-full min-w-0', className)} style={{ height }} />
}
