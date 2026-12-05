import { describe, expect, it } from 'vitest'
import {
  areaGradient, avgMarkLine, axis, barSeries, baseOption, bucketAxisLabels, bucketTitle, chartTheme, compactNumber, deltaVsAvg, insideZoom, lineSeries, niceScale, perBucket, tooltipCard, withAlpha, xaxis,
} from './theme'

const light = chartTheme(false)
const dark = chartTheme(true)

describe('chartTheme', () => {
  it('uses the v3 palette: #0071E3 primary in light, greys secondary', () => {
    expect(light.accent).toBe('#0071e3')
    expect(dark.accent).toBe('#2997ff')
    expect(light.series[1]).toBe('#86868b')
    expect(light.font).toContain('-apple-system')
  })

  it('reads colours from CSS tokens and ignores anything that is not a hex colour', () => {
    const t = chartTheme(false, (n) => ({ '--accent': '#123456', '--fg': 'var(--x)' })[n])
    expect(t.accent).toBe('#123456')
    expect(t.series[0]).toBe('#123456')
    expect(t.fg).toBe('#1d1d1f')
  })
})

describe('colour helpers', () => {
  it('withAlpha converts hex to rgba and leaves other strings alone', () => {
    expect(withAlpha('#0071e3', 0.12)).toBe('rgba(0,113,227,0.12)')
    expect(withAlpha('rgba(1,2,3,1)', 0.5)).toBe('rgba(1,2,3,1)')
  })

  it('areaGradient fades from ~12% to 0', () => {
    const g = areaGradient('#0071e3')
    expect(g.colorStops[0].color).toBe('rgba(0,113,227,0.12)')
    expect(g.colorStops[1].color).toBe('rgba(0,113,227,0)')
    expect([g.x, g.y, g.x2, g.y2]).toEqual([0, 0, 0, 1])
  })
})

describe('axes and base option', () => {
  it('value axis: no axis line, faint dashed gridlines, 12px grey labels, at most 3 splits', () => {
    const a = axis(light)
    expect(a.axisLine).toEqual({ show: false })
    expect(a.splitLine.show).toBe(true)
    expect(Array.isArray(a.splitLine.lineStyle.type)).toBe(true)
    expect(a.axisLabel.fontSize).toBe(12)
    expect(a.splitNumber).toBeLessThanOrEqual(3)
  })

  it('x axis: hairline baseline, no gridlines', () => {
    const x = xaxis(light)
    expect(x.axisLine.show).toBe(true)
    expect(x.splitLine.show).toBe(false)
  })

  it('shares one floating tooltip card style', () => {
    const tip = baseOption(light).tooltip as { confine: boolean; extraCssText: string; backgroundColor: string }
    expect(tip.confine).toBe(true)
    expect(tip.extraCssText).toContain('border-radius:14px')
    expect(tip.backgroundColor).toBe('#ffffff')
  })
})

describe('series builders', () => {
  it('lineSeries is smooth + monotone, round-capped, symbols only on hover, gaps break the line', () => {
    const s = lineSeries(light, { color: light.accent, data: [1, null, 3], area: true, sample: true })
    expect(s.smooth).toBeGreaterThan(0)
    expect(s.smoothMonotone).toBe('x')
    expect(s.connectNulls).toBe(false)
    expect(s.showSymbol).toBe(false)
    expect(s.sampling).toBe('lttb')
    expect(s.lineStyle.width).toBeGreaterThanOrEqual(2)
    expect(s.lineStyle.width).toBeLessThanOrEqual(2.5)
    expect(s.lineStyle.cap).toBe('round')
    expect(s.lineStyle.join).toBe('round')
    expect(s.areaStyle?.color.colorStops[0].color).toBe('rgba(0,113,227,0.12)')
  })

  it('lineSeries has no area unless asked and shows dots for very short series', () => {
    const s = lineSeries(light, { color: light.fg, data: [1, 2], dots: true })
    expect(s.areaStyle).toBeUndefined()
    expect(s.showSymbol).toBe(true)
  })

  it('barSeries has rounded tops (6), a fixed relative width, and dims the other bars on hover', () => {
    const b = barSeries(light, { color: light.accent, data: [1, 2] })
    expect(b.itemStyle.borderRadius).toEqual([6, 6, 0, 0])
    expect(b.barWidth).toBe('58%')
    expect(b.emphasis.focus).toBe('self')
    expect(b.blur.itemStyle.opacity).toBeLessThan(1)
    // stacked bars round per datum instead
    expect(barSeries(light, { color: light.accent, data: [], stack: 's' }).itemStyle.borderRadius).toBe(0)
  })

  it('avgMarkLine is dashed and labelled "avg"; skipped without a value', () => {
    const m = avgMarkLine(light, 42)
    expect(m?.label.formatter).toBe('avg')
    expect(m?.data).toEqual([{ yAxis: 42 }])
    expect(m?.lineStyle.type).toEqual([4, 4])
    expect(avgMarkLine(light, null)).toBeUndefined()
  })
})

describe('scales and labels', () => {
  it('niceScale gives rounded zero-based ticks', () => {
    expect(niceScale(87, 2)).toEqual({ min: 0, max: 100, interval: 50 })
    expect(niceScale(448, 2)).toEqual({ min: 0, max: 500, interval: 250 })
    expect(niceScale(12, 2)).toEqual({ min: 0, max: 20, interval: 10 })
    expect(niceScale(0, 2)).toEqual({ min: 0, max: 1, interval: 0.5 })
  })

  it('compactNumber shortens thousands', () => {
    expect(compactNumber(950)).toBe('950')
    expect(compactNumber(1200)).toBe('1.2k')
    expect(compactNumber(2000)).toBe('2k')
    expect(compactNumber(12_400)).toBe('12k')
    expect(compactNumber(2.5)).toBe('2.5')
  })

  it('smart bucket labels: weekdays, dates, months, years (UTC)', () => {
    const days = ['2026-11-23T00:00:00Z', '2026-11-24T00:00:00Z', '2026-11-25T00:00:00Z']
    expect(bucketAxisLabels(days, 'day', 'en-US')).toEqual(['Mon', 'Tue', 'Wed'])
    expect(bucketAxisLabels(['2026-09-28T00:00:00Z'], 'week', 'en-US')).toEqual(['Sep 28'])
    expect(bucketAxisLabels(['2025-11-01T00:00:00Z', '2025-12-01T00:00:00Z', '2026-01-01T00:00:00Z', '2026-02-01T00:00:00Z'], 'month', 'en-US')).toEqual(['Nov', 'Dec', '2026', 'Feb'])
    expect(bucketAxisLabels(['2025-01-01T00:00:00Z', '2026-01-01T00:00:00Z'], 'year')).toEqual(['2025', '2026'])
  })

  it('tooltip titles and captions per bucket', () => {
    expect(bucketTitle('2026-09-28T00:00:00Z', 'week', 'en-US')).toBe('Week of Sep 28')
    expect(bucketTitle('2026-09-01T00:00:00Z', 'month', 'en-US')).toBe('September 2026')
    expect(bucketTitle('2026-11-23T00:00:00Z', 'day', 'en-US')).toBe('Mon, Nov 23')
    expect(perBucket('week')).toBe('per week')
  })

  it('deltaVsAvg', () => {
    expect(deltaVsAvg(112, 100)).toBe('+12% vs avg')
    expect(deltaVsAvg(92, 100)).toBe('−8% vs avg')
    expect(deltaVsAvg(100, 100)).toBe('at avg')
    expect(deltaVsAvg(null, 100)).toBeNull()
    expect(deltaVsAvg(5, 0)).toBeNull()
  })

  it('tooltipCard escapes text and shows unit + footnote', () => {
    const html = tooltipCard(light, 'Week <1>', [{ value: '448', unit: 'km' }], '+12% vs avg')
    expect(html).toContain('Week &lt;1&gt;')
    expect(html).toContain('448')
    expect(html).toContain('km')
    expect(html).toContain('+12% vs avg')
  })
})

describe('insideZoom', () => {
  it('leaves one-finger drags to the page on touch screens, keeps drag-to-pan with a mouse', () => {
    expect(insideZoom({ xAxisIndex: [0, 1] }, true)).toEqual({ type: 'inside', moveOnMouseMove: false, preventDefaultMouseMove: false, xAxisIndex: [0, 1] })
    expect(insideZoom({}, false)).toEqual({ type: 'inside' })
  })
})
