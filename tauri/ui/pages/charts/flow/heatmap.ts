// Liquidity heatmap (the Qt port's src/pages/charts/flow/HeatmapLayer): the Binance order book's resting size by price
// over time, painted behind the candles. dw-charts keeps one depth stream per market and renders the cells
// (charts.heatmap.*); this layer asks for the picture of the area on screen and draws it.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import { call } from '../../../core/ipc'
import type { ChartPane } from '../pane'
import { v, withAlpha } from '../style'
import { tr, fmtPrice, esc } from '../util'
import { cellVolume } from './footprint'

interface HeatFrame {
  ready: boolean; status: string; bid?: number | null; ask?: number | null
  /** columns: [time ms, ...]; cells: per column, rows from priceLo by step: quantity (0 = none) */
  t0: number; dt: number; priceLo: number; step: number; cols: number; rows: number; rgba: string; scaleMax: number
}

export class HeatmapLayer implements ISeriesPrimitive<Time> {
  recording = false
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private frame: HeatFrame | null = null
  private img: HTMLCanvasElement | null = null
  private error = ''
  private timer = 0
  private poll = 0
  private busy = false
  private opened = false
  private onRange = () => this.request()
  /** The book a heatmap reads: the chart's market, or the spot / USD-M perpetual one of the same coin. */
  static bookSymbol(chart: string, book: string): string | null {
    if (!chart.startsWith('BINANCE:')) return null
    const t = chart.slice(8)
    const base = t.replace(/\.P$/, '')
    if (book === 'Spot') return `BINANCE:${base}`
    if (book === 'USD-M perpetual') return `BINANCE:${base}.P`
    return chart
  }
  constructor(private pane: ChartPane, private holdId: string, public symbol: string) {
    this.view = { zOrder: () => 'bottom', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context, mediaSize }) => this.draw(context, mediaSize)) }) }
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>) {
    this.inputs = inputs
    this.recording = inputs.record === 'On'
    if (!this.opened) {
      this.opened = true
      call('charts.heatmap.open', { id: this.holdId, symbol: this.symbol, record: this.recording, keepDays: inputs.keepDays })
        .then(() => this.request(), (e) => { this.error = String(e?.message ?? e); this.pane.updateLegend() })
    } else call('charts.heatmap.open', { id: this.holdId, symbol: this.symbol, record: this.recording, keepDays: inputs.keepDays }).catch(() => {})
    clearInterval(this.poll)
    this.poll = window.setInterval(() => this.request(), 1000)
    this.request()
  }
  request() { if (!this.timer) this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, 100) }
  private async fetch() {
    if (this.busy || !this.series) return
    const ts = this.pane.chart.timeScale(), shown = this.pane.shown, n = shown.length
    const r = ts.getVisibleLogicalRange()
    const H = this.pane.chart.panes()[0]?.getHeight() || 0, W = ts.width()
    if (!n || !r || !H || !W) return
    const first = Math.max(0, Math.floor(r.from)), last = Math.min(n - 1, Math.ceil(r.to))
    const step = n > 1 ? shown[n - 1].time - shown[n - 2].time : 60
    const fromMs = shown[first].time * 1000, toMs = (last >= n - 1 ? Date.now() / 1000 + step : shown[last].time + step) * 1000
    const top = this.series.coordinateToPrice(0), bot = this.series.coordinateToPrice(H)
    if (top == null || bot == null) return
    this.busy = true
    try {
      const f = await call<HeatFrame>('charts.heatmap.frame', { symbol: this.symbol, inputs: this.inputs, fromMs, toMs, priceLo: Math.min(top, bot), priceHi: Math.max(top, bot), width: Math.round(W), height: Math.round(H), dark: !v().light })
      this.frame = f
      this.error = ''
      if (f.rgba && f.cols && f.rows) {
        const bytes = Uint8ClampedArray.from(atob(f.rgba), (c) => c.charCodeAt(0))
        const c = this.img ?? document.createElement('canvas')
        c.width = f.cols; c.height = f.rows
        c.getContext('2d')!.putImageData(new ImageData(bytes, f.cols, f.rows), 0, 0)
        this.img = c
      } else this.img = null
      this.req?.()
      this.pane.updateLegend()
    } catch (e: any) { this.error = String(e?.message ?? e) }
    this.busy = false
  }
  status(): string | null {
    if (this.error) return this.error
    if (!this.frame) return tr('connecting to the order book…')
    return this.frame.status || null
  }
  tipAt(_x: number, _y: number): string | null { return null }
  destroy() {
    clearTimeout(this.timer); clearInterval(this.poll)
    try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ }
    call('charts.heatmap.close', { id: this.holdId }).catch(() => {})
  }
  private draw(p: CanvasRenderingContext2D, size: { width: number; height: number }) {
    const f = this.frame, s = this.series
    if (!f?.ready || !s || !this.img || !f.cols || !f.rows) return
    const ts = this.pane.chart.timeScale(), shown = this.pane.shown, n = shown.length
    if (!n) return
    // the picture covers [t0, t0 + cols*dt) x [priceLo, priceLo + rows*step]: place it by time (bars) and price
    const xOf = (ms: number) => {
      const sec = ms / 1000
      let a = 0, z = n
      while (a < z) { const m = (a + z) >> 1; if (shown[m].time <= sec) a = m + 1; else z = m }
      const i = Math.max(0, a - 1)
      const st = n > 1 ? shown[Math.min(n - 1, i + 1)].time - shown[i].time || shown[n - 1].time - shown[n - 2].time : 60
      const frac = (sec - shown[i].time) / (st || 60)
      return this.pane.lx(i - 0.5 + frac)
    }
    const x0 = xOf(f.t0), x1 = xOf(f.t0 + f.cols * f.dt)
    const y0 = s.priceToCoordinate(f.priceLo + f.rows * f.step), y1 = s.priceToCoordinate(f.priceLo)
    if (x0 == null || x1 == null || y0 == null || y1 == null) return
    p.save()
    p.globalAlpha = Math.min(1, Math.max(0, Number(this.inputs.opacity ?? 100) / 100))
    p.imageSmoothingEnabled = false
    p.drawImage(this.img, x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0))
    p.restore()
    if (this.inputs.lines !== 'Off' && f.bid != null && f.ask != null) {
      const sv = v()
      for (const [px, col] of [[f.bid, sv.up], [f.ask, sv.down]] as [number, string][]) {
        const y = s.priceToCoordinate(px)
        if (y == null) continue
        p.strokeStyle = withAlpha(col, 0.9); p.lineWidth = 1; p.setLineDash([4, 3])
        p.beginPath(); p.moveTo(Math.max(0, x1 - 60), y); p.lineTo(size.width, y); p.stroke(); p.setLineDash([])
      }
    }
  }
}
export { fmtPrice, esc, cellVolume }
