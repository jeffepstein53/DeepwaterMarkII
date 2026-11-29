// Liquidation heatmap (the Qt port's src/pages/charts/flow/LiqMapLayer + LiqMapModel): where leveraged positions opened
// on the chart's history would be liquidated, estimated from Binance USD-M open interest, the long / short ratio and
// the price path (charts.liqmap.frame in dw-charts), painted behind the candles.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import { call } from '../../../core/ipc'
import type { ChartPane } from '../pane'
import { v } from '../style'
import { tr, tx } from '../util'

interface LiqFrame { ready: boolean; status: string; t0: number; t1: number; priceLo: number; priceHi: number; cols: number; rows: number; rgba: string }

export class LiqMapLayer implements ISeriesPrimitive<Time> {
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private frame: LiqFrame | null = null
  private canvas: HTMLCanvasElement | null = null
  private error = ''
  private timer = 0
  private busy = false
  private onRange = () => this.request()
  constructor(private pane: ChartPane, public symbol: string) {
    this.view = { zOrder: () => 'bottom', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context }) => this.draw(context)) }) }
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>) { this.inputs = inputs; this.request() }
  request() { if (!this.timer) this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, 150) }
  private async fetch() {
    if (this.busy || !this.series) return
    const shown = this.pane.shown, n = shown.length
    const H = this.pane.chart.panes()[0]?.getHeight() || 0
    if (!n || !H) return
    const top = this.series.coordinateToPrice(0), bot = this.series.coordinateToPrice(H)
    if (top == null || bot == null) return
    this.busy = true
    try {
      const f = await call<LiqFrame>('charts.liqmap.frame', { symbol: this.symbol, tf: this.pane.cfg.tf, bars: shown, inputs: this.inputs, priceLo: Math.min(top, bot), priceHi: Math.max(top, bot), dark: !v().light })
      this.frame = f
      this.error = ''
      if (f.rgba && f.cols && f.rows) {
        const bytes = Uint8ClampedArray.from(atob(f.rgba), (c) => c.charCodeAt(0))
        const c = this.canvas ?? document.createElement('canvas')
        c.width = f.cols; c.height = f.rows
        c.getContext('2d')!.putImageData(new ImageData(bytes, f.cols, f.rows), 0, 0)
        this.canvas = c
      }
      this.req?.()
      this.pane.updateLegend()
    } catch (e: any) { this.error = String(e?.message ?? e) }
    this.busy = false
  }
  status(): string | null { return this.error ? tx(this.error) : this.frame ? (this.frame.status ? tx(this.frame.status) : null) : tr('loading open interest…') }
  destroy() { clearTimeout(this.timer); try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ } }
  private draw(p: CanvasRenderingContext2D) {
    const f = this.frame, s = this.series
    if (!f?.ready || !s || !this.canvas) return
    const ts = this.pane.chart.timeScale(), shown = this.pane.shown, n = shown.length
    const idx = (t: number) => { let a = 0, z = n; while (a < z) { const m = (a + z) >> 1; if (shown[m].time <= t) a = m + 1; else z = m } return Math.max(0, a - 1) }
    const x0 = this.pane.lx(idx(f.t0) - 0.5), x1 = this.pane.lx(idx(f.t1) + 0.5)
    const y0 = s.priceToCoordinate(f.priceHi), y1 = s.priceToCoordinate(f.priceLo)
    if (x0 == null || x1 == null || y0 == null || y1 == null) return
    p.save()
    p.globalAlpha = Math.min(1, Math.max(0, Number(this.inputs.opacity ?? 85) / 100))
    p.imageSmoothingEnabled = true
    p.drawImage(this.canvas, x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0))
    p.restore()
  }
}
