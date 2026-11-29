// Volume profile for the visible range (TradingView's VPVR) and per session (SVP). Port of quant-terminal
// public/js/volume-profile.js (MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md).
import type { IChartApi, ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import type { Bar } from '../../api/charts'
import { SANS } from './style'

export interface VpHost { shown: Bar[]; chart: IChartApi; barAtLogical(l: number): number; logicalOfBar(i: number): number }
interface Profile { lo: number; step: number; up: number[]; down: number[]; total: number[]; poc: number; vaLow: number; vaHigh: number; max: number }

export class VolumeProfile implements ISeriesPrimitive<Time> {
  p: Record<string, any>
  series: ISeriesApi<SeriesType> | null = null
  requestUpdate: (() => void) | null = null
  view: IPrimitivePaneView
  constructor(public pane: VpHost, params: Record<string, any> = {}, defaults: Record<string, any> = { rows: 24, width: 30, valueArea: 70 }) {
    this.p = { ...defaults, ...params }
    this.view = {
      zOrder: () => 'bottom',
      renderer: () => ({ draw: (target) => target.useMediaCoordinateSpace(({ context, mediaSize }) => this.draw(context, mediaSize)) }),
    }
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.requestUpdate = p.requestUpdate }
  detached() { this.series = null }
  updateAllViews() {}
  paneViews() { return [this.view] }

  static profile(bars: Bar[], rows: number, valueAreaPct: number): Profile | null {
    let hi = -Infinity, lo = Infinity
    for (const b of bars) { hi = Math.max(hi, b.high); lo = Math.min(lo, b.low) }
    if (!Number.isFinite(hi) || hi <= lo) return null
    const step = (hi - lo) / rows
    const up = new Array(rows).fill(0), down = new Array(rows).fill(0)
    for (const b of bars) {
      const v = b.volume || 0
      if (!v) continue
      const a = Math.min(rows - 1, Math.floor((b.low - lo) / step))
      const z = Math.min(rows - 1, Math.floor((b.high - lo) / step))
      const share = v / (z - a + 1)
      for (let k = a; k <= z; k++) (b.close >= b.open ? up : down)[k] += share
    }
    const total = up.map((u, k) => u + down[k])
    const sum = total.reduce((s, x) => s + x, 0)
    if (!sum) return null
    let poc = 0
    total.forEach((t, k) => { if (t > total[poc]) poc = k })
    let inside = total[poc], a = poc, z = poc
    while (inside < (sum * valueAreaPct) / 100 && (a > 0 || z < rows - 1)) {
      const below = a > 0 ? total[a - 1] : -1, above = z < rows - 1 ? total[z + 1] : -1
      if (above >= below) inside += total[++z]
      else inside += total[--a]
    }
    return { lo, step, up, down, total, poc, vaLow: a, vaHigh: z, max: Math.max(...total) }
  }

  draw(ctx: CanvasRenderingContext2D, size: { width: number; height: number }) {
    const bars = this.pane.shown
    const range = this.pane.chart.timeScale().getVisibleLogicalRange()
    if (!bars?.length || !range || !this.series) return
    // logical indexes are on the time scale (a compared symbol on another calendar adds points): bars through the pane
    let from = Math.max(0, this.pane.barAtLogical(Math.floor(range.from)))
    if (from + 1 < bars.length && this.pane.logicalOfBar(from) < Math.floor(range.from)) ++from
    const to = Math.min(bars.length - 1, this.pane.barAtLogical(Math.ceil(range.to)))
    if (to <= from) return
    const prof = VolumeProfile.profile(bars.slice(from, to + 1), Math.max(4, Math.min(200, this.p.rows | 0)), this.p.valueArea)
    if (!prof) return
    const W = (size.width * Math.max(5, Math.min(80, this.p.width))) / 100
    const x0 = size.width - W
    for (let k = 0; k < prof.total.length; k++) {
      const yTop = this.series.priceToCoordinate(prof.lo + (k + 1) * prof.step)
      const yBot = this.series.priceToCoordinate(prof.lo + k * prof.step)
      if (yTop == null || yBot == null) continue
      const h = Math.max(1, yBot - yTop - 1)
      const inVa = k >= prof.vaLow && k <= prof.vaHigh
      const uw = (prof.up[k] / prof.max) * W, dw = (prof.down[k] / prof.max) * W
      ctx.fillStyle = inVa ? 'rgba(8,153,129,0.45)' : 'rgba(8,153,129,0.2)'
      ctx.fillRect(x0 + W - uw - dw, yTop, uw, h)
      ctx.fillStyle = inVa ? 'rgba(242,54,69,0.45)' : 'rgba(242,54,69,0.2)'
      ctx.fillRect(x0 + W - dw, yTop, dw, h)
    }
    const yPoc = this.series.priceToCoordinate(prof.lo + (prof.poc + 0.5) * prof.step)
    if (yPoc != null) {
      ctx.strokeStyle = '#ff9800'; ctx.lineWidth = 1; ctx.setLineDash([4, 3])
      ctx.beginPath(); ctx.moveTo(0, yPoc); ctx.lineTo(size.width, yPoc); ctx.stroke(); ctx.setLineDash([])
      ctx.fillStyle = '#ff9800'; ctx.font = `10px ${SANS}`; ctx.textAlign = 'right'
      ctx.fillText('POC', size.width - 4, yPoc - 4)
    }
  }
}

/** Session volume profile: one profile per session (days intraday; "Auto" = months, then years, on daily and slower). */
export class SessionVolumeProfile extends VolumeProfile {
  keyOf: ((t: number, period: string) => string) | null = null
  tfSeconds = 86400
  constructor(pane: VpHost, params: Record<string, any> = {}) { super(pane, params, { period: 'Auto', rows: 24, width: 70, valueArea: 70 }) }
  static periodFor(choice: string, tfSeconds: number) {
    if (choice && choice !== 'Auto') return choice.toLowerCase()
    if (tfSeconds < 86400) return 'day'
    if (tfSeconds < 7 * 86400) return 'month'
    return 'year'
  }
  static sessions(bars: Bar[], period: string, keyOf: (t: number, p: string) => string) {
    const out: { from: number; to: number }[] = []
    let key: string | null = null
    bars.forEach((b, i) => {
      const k = keyOf(b.time, period)
      if (k !== key) { out.push({ from: i, to: i }); key = k } else out[out.length - 1].to = i
    })
    return out
  }
  draw(ctx: CanvasRenderingContext2D) {
    const bars = this.pane.shown, ts = this.pane.chart.timeScale()
    const range = ts.getVisibleLogicalRange()
    if (!bars?.length || !range || !this.series || !this.keyOf) return
    const period = SessionVolumeProfile.periodFor(this.p.period, this.tfSeconds || 86400)
    const rows = Math.max(4, Math.min(200, this.p.rows | 0))
    const spacing = ts.options().barSpacing || 6
    for (const s of SessionVolumeProfile.sessions(bars, period, this.keyOf)) {
      const la = this.pane.logicalOfBar(s.from), lz = this.pane.logicalOfBar(s.to)
      if (lz < range.from - 1 || la > range.to + 1) continue
      const prof = VolumeProfile.profile(bars.slice(s.from, s.to + 1), rows, this.p.valueArea)
      const xa = ts.logicalToCoordinate(la as any), xz = ts.logicalToCoordinate(lz as any)
      if (!prof || xa == null || xz == null) continue
      const x0 = xa - spacing / 2, span = Math.max(spacing, xz - xa + spacing)
      const W = (span * Math.max(5, Math.min(100, this.p.width))) / 100
      for (let k = 0; k < prof.total.length; k++) {
        const yTop = this.series.priceToCoordinate(prof.lo + (k + 1) * prof.step)
        const yBot = this.series.priceToCoordinate(prof.lo + k * prof.step)
        if (yTop == null || yBot == null) continue
        const h = Math.max(1, yBot - yTop - 1)
        const inVa = k >= prof.vaLow && k <= prof.vaHigh
        const uw = (prof.up[k] / prof.max) * W, dw = (prof.down[k] / prof.max) * W
        ctx.fillStyle = inVa ? 'rgba(8,153,129,0.4)' : 'rgba(8,153,129,0.16)'
        ctx.fillRect(x0, yTop, uw, h)
        ctx.fillStyle = inVa ? 'rgba(242,54,69,0.4)' : 'rgba(242,54,69,0.16)'
        ctx.fillRect(x0 + uw, yTop, dw, h)
      }
      const yPoc = this.series.priceToCoordinate(prof.lo + (prof.poc + 0.5) * prof.step)
      if (yPoc != null) {
        ctx.strokeStyle = '#ff9800'; ctx.lineWidth = 1.5
        ctx.beginPath(); ctx.moveTo(x0, yPoc); ctx.lineTo(x0 + span, yPoc); ctx.stroke()
      }
    }
  }
}
