// Liquidation heatmap (the Qt port's src/pages/charts/flow/LiqMapLayer + LiqMapModel): where leveraged positions opened
// on the chart's history would be liquidated, estimated from Binance USD-M open interest, the long / short ratio and the
// price path (charts.liqmap.frame in dw-charts: the model over the chart's closed bars, the cells on screen as one byte
// each and a 256-colour table), painted behind the candles. Recomputed when the view or the bars change, and every
// 30 s while open interest arrives.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import { call } from '../../../core/ipc'
import type { ChartPane } from '../pane'
import { tr, tx, tfSeconds } from '../util'

interface LiqFrame { ready: boolean; status: string; t0: number; t1: number; priceLo: number; priceHi: number; cols: number; rows: number; idx: string; colours: number[] }

export class LiqMapLayer implements ISeriesPrimitive<Time> {
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private frame: LiqFrame | null = null
  private canvas = document.createElement('canvas')
  private status_ = ''
  private error = ''
  private timer = 0
  private poll = 0
  private busy = false
  private again = false
  private onRange = () => this.request(250)
  constructor(private pane: ChartPane, public symbol: string) {
    this.view = { zOrder: () => 'bottom', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context }) => this.draw(context)) }) }
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
    this.poll = window.setInterval(() => this.request(0), 30000)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>) { this.inputs = inputs; this.request(0) }
  request(ms = 150) { if (!this.timer) this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, ms) }
  private async fetch() {
    if (!this.series) return
    if (this.busy) { this.again = true; return }
    const p = this.pane, shown = p.shown, n = shown.length
    const H = Math.floor(p.chart.panes()[0]?.getHeight() || 0)
    const r = p.chart.timeScale().getVisibleLogicalRange()
    if (!n || !H || !r) return
    const top = this.series.coordinateToPrice(0), bot = this.series.coordinateToPrice(H)
    if (top == null || bot == null) return
    const bars = p.replay ? p.bars.slice(0, p.replay.index + 1) : p.bars
    const from = shown[Math.max(0, Math.floor(r.from))]?.time ?? shown[0].time
    const to = shown[Math.min(n - 1, Math.max(0, Math.ceil(r.to)))]?.time ?? shown[n - 1].time
    this.busy = true
    try {
      const f = await call<LiqFrame>('charts.liqmap.frame', { symbol: this.symbol, tfSeconds: tfSeconds(p.cfg.tf), bars, inputs: this.inputs,
        fromTime: from, toTime: to, priceLo: Math.min(top, bot), priceHi: Math.max(top, bot), rowsOut: Math.max(10, Math.round(H / 2)) })
      this.status_ = f.status || ''
      this.error = ''
      if (f.ready && f.cols && f.rows) {
        const bytes = Uint8Array.from(atob(f.idx), (c) => c.charCodeAt(0))
        const img = new ImageData(f.cols, f.rows), d = img.data
        for (let i = 0; i < bytes.length; i++) {
          const c = f.colours[bytes[i]], o = i * 4
          d[o] = (c >>> 16) & 255; d[o + 1] = (c >>> 8) & 255; d[o + 2] = c & 255; d[o + 3] = (c >>> 24) & 255
        }
        this.canvas.width = f.cols; this.canvas.height = f.rows
        this.canvas.getContext('2d')!.putImageData(img, 0, 0)
        this.frame = f
      } else if (!f.ready) this.frame = null
      this.req?.()
      p.updateLegend()
    } catch (e: any) { this.error = String(e?.message ?? e) }
    this.busy = false
    if (this.again) { this.again = false; this.request() }
  }
  status(): string | null {
    if (this.error) return tx(this.error)
    if (!this.status_) return this.frame ? null : tr('loading open interest…')
    return this.status_.split(' · ').map((s) => { const m = /^open interest on (\d+) of (\d+) bars$/.exec(s); return m ? tr('open interest on %1 of %2 bars', m[1], m[2]) : tx(s) }).join(' · ')
  }
  destroy() { clearTimeout(this.timer); clearInterval(this.poll); try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ } }
  private draw(p: CanvasRenderingContext2D) {
    const f = this.frame, s = this.series
    if (!f?.ready || !s) return
    const shown = this.pane.shown, n = shown.length
    const idx = (t: number) => { let a = 0, z = n; while (a < z) { const m = (a + z) >> 1; if (shown[m].time <= t) a = m + 1; else z = m } return Math.max(0, a - 1) }
    const x0 = this.pane.lx(idx(f.t0) - 0.5), x1 = this.pane.lx(idx(f.t1) + 0.5)
    const y0 = s.priceToCoordinate(f.priceHi), y1 = s.priceToCoordinate(f.priceLo)
    if (x0 == null || x1 == null || y0 == null || y1 == null) return
    p.save()
    p.globalAlpha = Math.min(1, Math.max(0.05, Number(this.inputs.opacity ?? 85) / 100))
    p.imageSmoothingEnabled = false
    p.drawImage(this.canvas, x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0))
    p.restore()
  }
}
