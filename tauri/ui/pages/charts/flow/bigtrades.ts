// Big Trades (the Qt port's src/pages/charts/flow/BigTradesLayer + BigTradesModel): aggressive orders (trades of one
// side within a short window, at one price or a sweep) at least the threshold — a rolling percentile of the market's
// orders, scaled by volatility, or a fixed minimum — drawn as bubbles where and when they traded, the size and opacity
// following the volume. dw-charts aggregates and detects (charts.flow.bigTrades); a live order of at least alertFactor x
// the threshold sends 'charts.flow.bigTradeAlert' (a toast and a system notification, a beep).
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import * as api from '../../../api/charts'
import type { ChartPane } from '../pane'
import { v, withAlpha, MONO } from '../style'
import { tr, ticker, fmtPrice, fmtNum, esc } from '../util'
import { notify } from '../../../shell/notify'
import { hook } from '../../../core/page'
import { cellVolume } from './footprint'

const bubbleDiameter = (volume: number, ref: number, minD: number, maxD: number) =>
  !(volume > 0) || !(ref > 0) ? minD : Math.min(Math.max(minD * Math.sqrt(volume / ref), minD), Math.max(minD, maxD))
const bubbleOpacity = (d: number, minD: number, maxD: number, minO: number) => {
  if (!(maxD > minD)) return 1
  const t = Math.min(1, Math.max(0, (d - minD) / (maxD - minD)))
  return Math.min(1, Math.max(0, minO + (1 - minO) * t))
}

export class BigTradesLayer implements ISeriesPrimitive<Time> {
  symbol: string
  alerting = false
  private alertVisual = false
  private alertSound = false
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private colors: { buy?: string; sell?: string } = {}
  private res: api.BigTrades | null = null
  private hits: { x: number; y: number; r: number; b: api.Bubble }[] = []
  private timer = 0
  private busy = false
  private again = false
  private opened = false
  private lastAlert = 0
  private heldBack = 0
  private lastStatus = ''
  private onRange = () => this.request()
  constructor(private pane: ChartPane, private holdId: string) {
    this.symbol = pane.cfg.symbol
    this.view = { zOrder: () => 'top', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context, mediaSize }) => this.draw(context, mediaSize)) }) }
    api.flowOpen(holdId, this.symbol).then(() => { this.opened = true; this.request() }).catch(() => {})
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>, colors: { buy?: string; sell?: string }) {
    const changed = JSON.stringify(inputs) !== JSON.stringify(this.inputs)
    this.inputs = inputs
    this.colors = colors
    const a = String(inputs.alert || 'Off')
    this.alertVisual = a === 'Visual' || a === 'Sound and visual'
    this.alertSound = a === 'Sound' || a === 'Sound and visual'
    this.alerting = this.alertVisual || this.alertSound
    if (changed) this.res = null
    this.request()
  }
  /** Hidden with the eye: no alert until it is shown again (setInputs). */
  mute() { this.alertVisual = this.alertSound = this.alerting = false }
  onFlow() { this.request() }
  request() { if (!this.timer) this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, 100) }
  private async fetch() {
    if (!this.opened || !this.pane.onScreen) return   // hidden page: alerts come from dw-charts; drawn again when shown
    if (this.busy) { this.again = true; return }
    const shown = this.pane.shown, n = shown.length
    const r = this.pane.chart.timeScale().getVisibleLogicalRange()
    if (!n || !r) return
    const from = shown[Math.max(0, Math.floor(r.from))]?.time ?? shown[0].time
    this.busy = true
    try {
      this.res = await api.flowBigTrades(this.symbol, this.inputs, from * 1000, 0)
      this.req?.()
      const st = this.status() ?? ''
      if (st !== this.lastStatus) { this.lastStatus = st; this.pane.updateLegend() }
    } catch { /* not there yet */ }
    this.busy = false
    if (this.again) { this.again = false; this.request() }
  }
  /** "> 0.70 (p99 0.63 × 1.12)", "warming up 37/100", "loading trades…": what the filter is right now. */
  status(): string | null {
    const r = this.res
    if (!r || !r.ready) return tr('loading trades…')
    if (this.inputs.mode === 'Manual') return Number(this.inputs.min) > 0 ? null : tr('set a minimum volume')
    const c = r.current
    if (!c) return null
    if (!c.warm) {
      let s = tr('warming up %1/%2', r.samples ?? 0, 100)
      if (c.threshold != null) s += ` · ≥ ${cellVolume(c.threshold)}`
      return s
    }
    let s = `> ${cellVolume(c.threshold ?? 0)} (p${this.inputs.percentile ?? 99} ${cellVolume(c.percentileValue)}`
    if (this.inputs.volatility !== 'Off') s += ` × ${fmtNum(c.factor, 2)}`
    return s + ')'
  }
  onAlert(b: api.Bubble) {
    if (!this.alerting) return
    const now = Date.now()
    if (now - this.lastAlert < 1000) { this.heldBack++; return }
    this.lastAlert = now
    const buy = b.side === 'buy'
    let text = tr('%1 · %2 %3 @ %4 (%5× the threshold)', ticker(this.symbol), buy ? tr('aggressive buy') : tr('aggressive sell'), cellVolume(b.volume), fmtPrice(b.price), fmtNum(b.volume / (b.threshold || 1), 1))
    if (this.heldBack) text += tr(' · +%1 more', this.heldBack)
    this.heldBack = 0
    const app = this.pane.app
    if (hook('DW_CHARTS_STEPS')) console.info(`big alert: ${text}`)   // screenshots and checks
    if (this.alertVisual) { app.toast(tr('<b>Big trade</b><br>%1', esc(text)), 'alert', 8000); void notify(tr('Deepwater · Big trade'), text, 'charts/charts', { sound: this.alertSound }) }
    if (this.alertSound) app.beep()
  }
  tipAt(x: number, y: number): string | null {
    for (let k = this.hits.length - 1; k >= 0; k--) {
      const h = this.hits[k]
      if ((x - h.x) ** 2 + (y - h.y) ** 2 > h.r * h.r) continue
      const b = h.b, sv = v()
      const d = new Date(b.startMs), today = new Date()
      const two = (n: number) => String(n).padStart(2, '0')
      const clock = `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}`
      const when = d.toDateString() === today.toDateString() ? clock : `${d.getDate()} ${d.toLocaleString('en-US', { month: 'short' })} ${clock}`
      const col = b.side === 'buy' ? sv.up : b.side === 'sell' ? sv.down : sv.muted
      const rows: [string, string][] = [[tr('Time'), when], [tr('Volume'), String(Number(b.volume.toFixed(6)))], [tr('Average price'), fmtPrice(b.price)]]
      if (b.minPrice !== b.maxPrice) rows.push([tr('Prices'), `${fmtPrice(b.minPrice)} – ${fmtPrice(b.maxPrice)}`])
      rows.push([tr('Executions'), String(b.executions)])
      return `<b style="color:${col}">${esc(b.side === 'buy' ? tr('Aggressive buy') : b.side === 'sell' ? tr('Aggressive sell') : tr('Unknown side'))}</b><br>${rows.map(([k, val]) => `${esc(k)}&nbsp;&nbsp;<b>${esc(val)}</b>`).join('<br>')}${b.approximate ? `<br><i>${esc(tr('side estimated (tick rule)'))}</i>` : ''}`
    }
    return null
  }
  destroy() {
    clearTimeout(this.timer)
    try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ }
    api.flowClose(this.holdId).catch(() => {})
  }
  private draw(p: CanvasRenderingContext2D, size: { width: number; height: number }) {
    this.hits = []
    const r = this.res, s = this.series
    if (!r?.ready || !s || !r.bubbles.length) return
    const bars = this.pane.shown, n = bars.length
    const ts = this.pane.chart.timeScale()
    const range = ts.getVisibleLogicalRange()
    if (!range || n < 1) return
    const from = Math.max(0, Math.floor(range.from)), to = Math.min(n - 1, Math.ceil(range.to))
    if (from > to) return
    const step = n > 1 ? bars[n - 1].time - bars[n - 2].time : 60
    const barEnd = (i: number) => (i + 1 < n ? bars[i + 1].time : bars[i].time + step) * 1000
    const sv = v()
    const minD = Math.min(200, Math.max(2, Number(this.inputs.minSize ?? 8))), maxD = Math.min(400, Math.max(minD, Number(this.inputs.maxSize ?? 40)))
    const minO = Math.min(1, Math.max(0.05, Number(this.inputs.minOpacity ?? 35) / 100))
    const shape = String(this.inputs.shape || 'Circle'), showVolume = this.inputs.showVolume === 'On'
    const buy = this.colors.buy || sv.up, sell = this.colors.sell || sv.down
    const lo = bars[from].time * 1000, hi = barEnd(to)
    const list = r.bubbles.filter((b) => b.startMs >= lo && b.startMs < hi).sort((a, b) => b.volume - a.volume)
    for (const b of list) {
      const sec = b.startMs / 1000
      let a = from, z = to + 1
      while (a < z) { const m = (a + z) >> 1; if (bars[m].time <= sec) a = m + 1; else z = m }
      const bar = a - 1
      if (bar < from) continue
      const st = bars[bar].time * 1000, en = barEnd(bar)
      const frac = en > st ? Math.min(1, Math.max(0, (b.startMs - st) / (en - st))) : 0.5
      const x = this.pane.lx(bar - 0.5 + frac), y = s.priceToCoordinate(b.price)
      if (x == null || y == null) continue
      const d = bubbleDiameter(b.volume, b.threshold, minD, maxD)
      if (x + d < 0 || x - d > size.width || y + d < 0 || y - d > size.height) continue
      const op = bubbleOpacity(d, minD, maxD, minO)
      const col = b.side === 'buy' ? buy : b.side === 'sell' ? sell : sv.muted
      if (shape === 'Text') {
        p.font = `600 ${Math.min(18, Math.max(9, Math.round(d * 0.42)))}px ${MONO}`
        p.fillStyle = withAlpha(col, Math.min(1, op + 0.25)); p.textAlign = 'center'; p.textBaseline = 'middle'
        p.fillText(cellVolume(b.volume), x, y)
      } else {
        const rr = d / 2
        p.beginPath()
        if (shape === 'Square') p.rect(x - rr * 0.89, y - rr * 0.89, rr * 1.78, rr * 1.78)
        else if (shape === 'Diamond') { const k = rr * 1.25; p.moveTo(x, y - k); p.lineTo(x + k, y); p.lineTo(x, y + k); p.lineTo(x - k, y); p.closePath() }
        else p.arc(x, y, rr, 0, Math.PI * 2)
        p.fillStyle = withAlpha(col, op * 0.75); p.fill()
        p.strokeStyle = withAlpha(col, Math.min(1, op + 0.2)); p.lineWidth = 1.2; p.stroke()
        if (showVolume && d >= 24) {
          p.font = `600 ${Math.min(13, Math.max(8, Math.round(d * 0.3)))}px ${MONO}`
          p.fillStyle = sv.text; p.textAlign = 'center'; p.textBaseline = 'middle'
          p.fillText(cellVolume(b.volume), x, y)
        }
      }
      this.hits.push({ x, y, r: Math.max(d / 2, 5), b })
    }
  }
}
