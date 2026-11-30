// Liquidity heatmap (the Qt port's src/pages/charts/flow/HeatmapLayer): the Binance order book's resting size by price
// over time, painted behind the candles, with the best bid / ask lines. dw-charts keeps one depth stream per market
// (charts.heatmap.open / close) and rasterises the area on screen (charts.heatmap.frame: one byte per pixel and a
// 256-colour table, the contrast measured on what is drawn); on a live update only the newest pixel columns are asked
// again, with the same contrast. Pixels: one per CSS pixel, in a canvas the size of the price pane.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import { call } from '../../../core/ipc'
import type { ChartPane } from '../pane'
import { v } from '../style'
import { tr, tx } from '../util'

interface HeatFrame {
  ready: boolean; status: string; w: number; h: number; from: number; low: number; high: number; newest: number
  idx: string; colours: number[]; bid: (number | null)[]; ask: (number | null)[]
}

export class HeatmapLayer implements ISeriesPrimitive<Time> {
  recording = false
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private canvas = document.createElement('canvas')
  private img: ImageData | null = null
  private bid: (number | null)[] = []
  private ask: (number | null)[] = []
  private viewKey = ''
  private contrast: { low: number; high: number } | null = null
  private drawnUpTo = 0
  private status_ = ''
  private error = ''
  private timer = 0
  private poll = 0
  private busy = false
  private held = ''
  private onRange = () => this.request()
  /** The book a heatmap reads: the chart's market, or the spot / USD-M perpetual one of the same coin. */
  static bookSymbol(chart: string, book: string): string | null {
    if (!chart.startsWith('BINANCE:')) return null
    const base = chart.slice(8).replace(/\.P$/, '')
    if (book === 'Spot') return `BINANCE:${base}`
    if (book === 'USD-M perpetual') return `BINANCE:${base}.P`
    return chart
  }
  constructor(private pane: ChartPane, private holdId: string, public symbol: string) {
    this.view = { zOrder: () => 'bottom', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context }) => this.draw(context)) }) }
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>) {
    const changed = JSON.stringify(inputs) !== JSON.stringify(this.inputs)
    this.inputs = inputs
    this.recording = inputs.record === 'On'
    // the stream is held until close: asked again only when what it holds changes (each render of the chart came here)
    const hold = JSON.stringify([this.symbol, this.recording, Number(inputs.keepDays) || 7])
    if (hold !== this.held) {
      this.held = hold
      call('charts.heatmap.open', { id: this.holdId, symbol: this.symbol, record: this.recording, keepDays: Number(inputs.keepDays) || 7 })
        .then(() => this.request(), (e) => { this.held = ''; this.error = String(e?.message ?? e); this.pane.updateLegend() })
    } else this.request()
    if (changed) this.viewKey = ''
    if (!this.poll) this.poll = window.setInterval(() => this.request(), 1000)
  }
  request() { if (!this.timer) this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, 100) }
  private async fetch() {
    if (this.busy || !this.series || !this.pane.onScreen) return   // hidden page: drawn again when shown (FlowLayers.pause)
    const p = this.pane, ts = p.chart.timeScale(), bars = p.shown, n = bars.length
    const W = Math.floor(ts.width()), H = Math.floor(p.chart.panes()[0]?.getHeight() || 0)
    if (!n || W < 2 || H < 2) return
    // the time at every pixel column's edge (bar i spans [i − 0.5, i + 0.5))
    const x0 = p.lx(0), x1 = p.lx(1)
    if (x0 == null || x1 == null) return
    const spacing = x1 - x0 || 1
    const step = n > 1 ? bars[n - 1].time - bars[n - 2].time : 60
    const startMs = (i: number) => (i < 0 ? (bars[0].time + i * step) * 1000 : i >= n ? (bars[n - 1].time + (i - n + 1) * step) * 1000 : bars[i].time * 1000)
    const xTimes: number[] = []
    for (let x = 0; x <= W; x++) {
      const l = (x - x0) / spacing, i = Math.floor(l + 0.5), frac = l - (i - 0.5)
      xTimes.push(Math.round(startMs(i) + frac * (startMs(i + 1) - startMs(i))))
    }
    const prices: number[] = []
    for (let y = 0; y <= H; y++) { const pr = this.series.coordinateToPrice(y); if (pr == null) return; prices.push(pr) }
    let cutoff = Number.MAX_SAFE_INTEGER
    if (p.replay) { const ri = p.replay.index; cutoff = ri + 1 < p.bars.length ? p.bars[ri + 1].time * 1000 : (p.bars[ri].time + step) * 1000 }
    const key = `${W}|${H}|${xTimes[0]}|${xTimes[W]}|${prices[0]}|${prices[H]}|${cutoff}|${v().light}`
    const full = key !== this.viewKey || !this.img || !this.contrast
    let from = 0
    if (!full) { from = W; while (from > 0 && xTimes[from] > this.drawnUpTo - 1000) from-- }
    this.busy = true
    try {
      const f = await call<HeatFrame>('charts.heatmap.frame', { symbol: this.symbol, inputs: this.inputs, xTimes, prices, cutoffMs: cutoff, from,
        ...(full ? {} : { low: this.contrast!.low, high: this.contrast!.high }) })
      this.status_ = f.status || ''
      this.error = ''
      if (f.ready && f.w === W && f.h === H) {
        if (full || !this.img) { this.img = new ImageData(W, H); this.bid = new Array(W).fill(null); this.ask = new Array(W).fill(null) }
        const bytes = Uint8Array.from(atob(f.idx), (c) => c.charCodeAt(0))
        const cw = W - f.from, d = this.img.data
        const lut = f.colours
        for (let y = 0; y < H; y++) for (let x = f.from; x < W; x++) {
          const k = bytes[y * cw + (x - f.from)], c = k === 254 ? (((x + y) & 3) === 0 ? 0x40202020 : 0x180c0c0c) : lut[k]
          const o = (y * W + x) * 4
          d[o] = (c >>> 16) & 255; d[o + 1] = (c >>> 8) & 255; d[o + 2] = c & 255; d[o + 3] = (c >>> 24) & 255
        }
        for (let x = f.from; x < W; x++) { this.bid[x] = f.bid[x - f.from]; this.ask[x] = f.ask[x - f.from] }
        this.canvas.width = W; this.canvas.height = H
        this.canvas.getContext('2d')!.putImageData(this.img, 0, 0)
        this.viewKey = key
        this.contrast = { low: f.low, high: f.high }
        this.drawnUpTo = f.newest
        this.req?.()
      }
      this.pane.updateLegend()
    } catch (e: any) { this.error = String(e?.message ?? e) }
    this.busy = false
  }
  status(): string | null {
    if (this.error) return tx(this.error)
    if (!this.img) return tr('connecting…')
    return this.status_ ? tr(this.status_) : null
  }
  tipAt(_x: number, _y: number): string | null { return null }
  destroy() {
    clearTimeout(this.timer); clearInterval(this.poll)
    try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ }
    call('charts.heatmap.close', { id: this.holdId }).catch(() => {})
  }
  private draw(p: CanvasRenderingContext2D) {
    const s = this.series
    if (!s || !this.img) return
    p.save()
    p.globalAlpha = Math.min(1, Math.max(0, Number(this.inputs.opacity ?? 100) / 100))
    p.imageSmoothingEnabled = false
    p.drawImage(this.canvas, 0, 0)
    p.restore()
    if (this.inputs.lines === 'Off') return
    const sv = v()
    for (const [arr, col] of [[this.bid, sv.up], [this.ask, sv.down]] as [(number | null)[], string][]) {
      const path = new Path2D()
      let started = false
      arr.forEach((px, x) => {
        const y = px == null ? null : s.priceToCoordinate(px)
        if (y == null) { started = false; return }
        if (!started) { path.moveTo(x, y); started = true } else path.lineTo(x + 0.5, y)
      })
      p.lineWidth = 3; p.strokeStyle = 'rgba(0,0,0,0.7)'; p.stroke(path)
      p.lineWidth = 1; p.strokeStyle = col; p.stroke(path)
    }
  }
}
