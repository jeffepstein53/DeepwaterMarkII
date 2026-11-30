// The footprint chart type (the Qt port's src/pages/charts/flow/FootprintLayer + FootprintFeed): every candle with
// complete Binance trades becomes a column of price rows (bid x ask, delta or a volume profile), with imbalances, stacked
// imbalances, the POC and the candle's delta and volume under it. dw-charts folds the trades (charts.flow.footprint); the
// rows per level follow the zoom (1-2-5 x 10^k ticks, numbers from 14 px rows) when "Price rows" is Auto.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import * as api from '../../../api/charts'
import type { Bar } from '../../../api/charts'
import type { ChartPane } from '../pane'
import { v, withAlpha, MONO } from '../style'
import { tr } from '../util'

export function cellVolume(x: number): string {
  if (!(x > 0)) return ''
  if (x < 0.001) return '<.001'
  if (x < 1) return x.toFixed(3)
  if (x < 10) return x.toFixed(2)
  if (x < 100) return x.toFixed(1)
  if (x < 1000) return x.toFixed(0)
  if (x < 1e4) return (x / 1e3).toFixed(2) + 'K'
  if (x < 1e5) return (x / 1e3).toFixed(1) + 'K'
  if (x < 1e6) return (x / 1e3).toFixed(0) + 'K'
  if (x < 1e7) return (x / 1e6).toFixed(2) + 'M'
  if (x < 1e8) return (x / 1e6).toFixed(1) + 'M'
  return (x / 1e6).toFixed(0) + 'M'
}
const signedVolume = (x: number) => (x === 0 ? '0' : (x > 0 ? '+' : '−') + cellVolume(Math.abs(x)))

/** Smallest 1-2-5 x 10^k grouping whose rows are at least minPx tall; the current one stays while within [lo, hi]. */
function pickGroup(pxPerTick: number, minPx: number, lo: number, hi: number, last: { g: number }) {
  if (last.g > 0) { const px = pxPerTick * last.g; if (px >= lo && px <= hi) return last.g }
  for (let mag = 1; mag <= 1e9; mag *= 10) for (const s of [1, 2, 5]) { const g = s * mag; if (pxPerTick * g >= minPx) return (last.g = g) }
  return (last.g = 1e9)
}

export class FootprintLayer implements ISeriesPrimitive<Time> {
  symbol: string
  tf: string
  tick: number | null = null
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private settings: Record<string, any> = {}
  private candles = new Map<number, api.FootprintBar>()
  private group = 0
  private status: api.FlowStatus | null = null
  private storedFrom = 0
  private ready = false
  private gText = { g: 0 }
  private gColour = { g: 0 }
  private timer = 0
  private busy = false
  private again = false
  private opened = false
  private onRange = () => this.request()
  constructor(private pane: ChartPane, private holdId: string) {
    this.symbol = pane.cfg.symbol
    this.tf = pane.cfg.tf
    this.view = { zOrder: () => 'normal', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context, mediaSize }) => this.draw(context, mediaSize)) }) }
    api.flowOpen(holdId, this.symbol).then((s) => { this.status = s; this.opened = true; this.request() }).catch(() => {})
    pane.chart.timeScale().subscribeVisibleLogicalRangeChange(this.onRange)
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setSettings(s: Record<string, any>) {
    if (Number(s.rows || 0) !== Number(this.settings.rows || 0)) { this.gText.g = 0; this.gColour.g = 0 }
    this.settings = s
  }
  onFlow() { this.request() }
  /** Ask dw-charts for the candles on screen (at most every 100 ms). */
  request() {
    if (this.timer) return
    this.timer = window.setTimeout(() => { this.timer = 0; void this.fetch() }, 100)
  }
  private groupFor(): number {
    const rows = Number(this.settings.rows || 0)
    if (rows >= 1) return Math.floor(rows)
    if (!this.series || !this.tick) return 1
    const H = this.pane.chart.panes()[0]?.getHeight() || 400
    const mid = this.series.coordinateToPrice(H / 2)
    if (mid == null) return 1
    const ya = this.series.priceToCoordinate(mid), yb = this.series.priceToCoordinate(mid + this.tick)
    if (ya == null || yb == null) return 1
    const pxPerTick = Math.abs(yb - ya)
    const gText = pickGroup(pxPerTick, 14, 11, 34, this.gText)
    const spacing = this.pane.chart.timeScale().options().barSpacing
    const slotW = Math.floor(spacing * 0.9), candleW = slotW >= 24 ? 3 : 1, cellsW = slotW - candleW - 2
    const mode = this.settings.mode || 'bidask'
    const need = mode === 'bidask' ? 2 * 38 + 10 : mode === 'delta' ? 46 + 8 : 38 + 24
    if (pxPerTick * gText >= 11 && cellsW >= need) return gText
    return pickGroup(pxPerTick, 4, 3, 10, this.gColour)
  }
  private async fetch() {
    if (!this.opened || !this.pane.onScreen) return   // hidden page: asked again when shown (FlowLayers.pause)
    if (this.busy) { this.again = true; return }
    const shown = this.pane.shown, n = shown.length
    const r = this.pane.chart.timeScale().getVisibleLogicalRange()
    if (!n || !r) return
    const from = shown[Math.max(0, Math.floor(r.from))]?.time ?? shown[0].time
    const lastIdx = Math.min(n - 1, Math.ceil(r.to))
    const to = lastIdx >= n - 1 ? 0 : shown[lastIdx].time
    const g = this.groupFor()
    const H = this.pane.chart.panes()[0]?.getHeight() || 400
    const mid = this.series?.coordinateToPrice(H / 2) ?? undefined
    this.busy = true
    try {
      const res = await api.flowFootprint(this.symbol, this.tf, from, to, this.settings, g, mid ?? undefined)
      this.status = res.status
      this.ready = res.ready
      this.storedFrom = res.storedFrom ?? 0
      if (res.storedPending) this.again = true   // more stored days to read
      if (res.tick) {
        const first = this.tick == null
        this.tick = res.tick
        if (first) { this.busy = false; this.again = false; return void this.fetch() }   // the zoom's rows need the tick
      }
      this.group = res.rowPrice && res.tick ? Math.round(res.rowPrice / res.tick) : g
      let changed = false
      for (const c of res.candles) {
        const old = this.candles.get(c.time)
        if (!old || old.close !== c.close || old.volume !== c.volume || old.partial !== c.partial) changed = true
        this.candles.set(c.time, c)
      }
      if (this.candles.size > 6000) { const keep = [...this.candles.keys()].sort((a, b) => a - b).slice(-4000); const m = new Map<number, api.FootprintBar>(); for (const k of keep) m.set(k, this.candles.get(k)!); this.candles = m }
      if (changed) this.pane.flow.refreshBars()
      this.req?.()
    } catch { /* the stream is not there yet */ }
    this.busy = false
    if (this.again) { this.again = false; this.request() }
  }
  private complete(t: number) { const c = this.candles.get(t); return c && !c.partial && c.rows.length ? c : null }
  /** A chart bar with the open/high/low/close and volume of its trades, when its footprint is complete. */
  mapBars(raw: Bar[]): Bar[] {
    if (!this.candles.size) return raw
    return raw.map((b) => { const c = this.complete(b.time); return c ? { ...b, open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume } : b })
  }
  note(): string {
    const st = this.status
    if (!this.ready || !st) return tr('Footprint: connecting to Binance trades…')
    const since = st.coveredFromMs
    const d = new Date(since), today = new Date()
    const two = (k: number) => String(k).padStart(2, '0')
    const when = d.toDateString() === today.toDateString() ? `${two(d.getHours())}:${two(d.getMinutes())}` : `${d.getDate()} ${d.toLocaleString('en-US', { month: 'short' })} ${two(d.getHours())}:${two(d.getMinutes())}`
    // the footprint history of Data › Technical data
    const storedDay = this.storedFrom ? new Date(this.storedFrom * 1000).toISOString().slice(0, 10) : ''
    let s = since === 0 ? tr('Footprint: waiting for trades…')
      : st.historyDone ? (storedDay ? tr('Footprint live from %1, stored history from %2 (1 bp levels)', when, storedDay) : tr('Footprint from %1 (older bars: plain candles)', when))
        : tr('Footprint: loading trade history, back to %1 so far…', when)
    if (since !== 0 && !st.historyDone && storedDay) s += tr(' · stored history from %1', storedDay)
    if (st.feed !== 'open') s += tr(' · live trades reconnecting')
    if (st.approximate) s += tr(' · aggressor sides estimated (tick rule)')
    return s
  }
  destroy() {
    clearTimeout(this.timer)
    try { this.pane.chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.onRange) } catch { /* gone */ }
    api.flowClose(this.holdId).catch(() => {})
  }

  private draw(p: CanvasRenderingContext2D, size: { width: number; height: number }) {
    const s = this.series, tick = this.tick
    if (!this.ready || !s || !tick || !this.candles.size) return
    const bars = this.pane.shown, n = bars.length
    const ts = this.pane.chart.timeScale()
    const range = ts.getVisibleLogicalRange()
    if (!range || !n) return
    const H = size.height
    const mid = s.coordinateToPrice(H / 2)
    if (mid == null) return
    const ya = s.priceToCoordinate(mid), yb = s.priceToCoordinate(mid + tick)
    if (ya == null || yb == null) return
    const pxPerTick = Math.abs(yb - ya)
    if (!(pxPerTick > 0)) return
    const mode = this.settings.mode || 'bidask'
    const spacing = ts.options().barSpacing
    const slotW = Math.floor(spacing * 0.9), candleW = slotW >= 24 ? 3 : 1, cellsW = slotW - candleW - 2
    const g = this.group || 1
    const rowPx = pxPerTick * g
    const fontPx = Math.max(8, Math.min(12, Math.round(rowPx * 0.62)))
    const font = `${fontPx}px ${MONO}`, bold = `700 ${fontPx}px ${MONO}`, totalsFont = `10px ${MONO}`
    p.font = font
    const w5 = p.measureText('88.8K').width, w6 = p.measureText('−88.8K').width
    const needText = mode === 'bidask' ? 2 * w5 + 10 : mode === 'delta' ? w6 + 8 : w5 + 24
    let numbers = false
    if (rowPx >= 11 && cellsW >= needText) numbers = true
    else if (cellsW < 3 || rowPx < 1.5) return
    p.font = totalsFont
    const totals = this.settings.totals !== false && spacing >= p.measureText('Δ+88.8K').width + 4
    const sv = v()
    const bg = this.pane.chart.options().layout.background as any
    const bgColor = typeof bg?.color === 'string' ? bg.color : sv.bg
    const buy = this.settings.buyColor || sv.up, sell = this.settings.sellColor || sv.down, poc = this.settings.pocColor || sv.warn
    const text = sv.text, muted = sv.muted
    const yOf = (price: number) => s.priceToCoordinate(price)
    const rowSpan = (price: number): [number, number] | null => {
      const a = yOf(price + (g - 0.5) * tick), b = yOf(price - 0.5 * tick)
      if (a == null || b == null) return null
      return [Math.min(a, b), Math.max(a, b)]
    }
    const from = Math.max(0, Math.floor(range.from)), to = Math.min(n - 1, Math.ceil(range.to))
    for (let i = from; i <= to; i++) {
      const cd = this.complete(bars[i].time)
      if (!cd) continue
      const xo = ts.logicalToCoordinate(i as any)
      if (xo == null) continue
      const rows = cd.rows
      const tspan = rowSpan(rows[rows.length - 1][0]), bspan = rowSpan(rows[0][0])
      if (!tspan || !bspan) continue
      const top = tspan[0], bot = bspan[1]
      if (bot < -40 || top > H) continue
      const left = Math.round(xo - slotW / 2)
      p.fillStyle = bgColor
      p.fillRect(left - 1, top - 1, slotW + 2, bot - top + 2)
      const yO = yOf(cd.open), yC = yOf(cd.close), yH = yOf(cd.high), yL = yOf(cd.low)
      if (yO != null && yC != null && yH != null && yL != null) {
        p.fillStyle = cd.close >= cd.open ? buy : sell
        p.fillRect(left + Math.floor(candleW / 2), yH, 1, Math.max(1, yL - yH))
        p.fillRect(left, Math.min(yO, yC), candleW, Math.max(1, Math.abs(yC - yO)))
      }
      const cx = left + candleW + 2, midX = Math.round(cx + cellsW / 2), right = cx + cellsW
      const maxV = cd.maxRowVolume > 0 ? cd.maxRowVolume : 1, maxD = cd.maxAbsRowDelta > 0 ? cd.maxAbsRowDelta : 1
      const mark = cellsW >= 12 ? 3 : 1
      p.textBaseline = 'middle'
      rows.forEach((r, k) => {
        const sp = rowSpan(r[0])
        if (!sp || sp[1] < 0 || sp[0] > H) return
        const [rT, rB] = sp
        const hh = rB - rT > 3 ? rB - rT - 1 : rB - rT
        const bid = r[1], ask = r[2], flags = r[3]
        const sellImb = (flags & 2) !== 0, buyImb = (flags & 1) !== 0
        const isPoc = this.settings.poc !== false && k === cd.poc
        if (mode === 'bidask') {
          if (bid > 0) { p.fillStyle = withAlpha(sell, sellImb ? (numbers ? 0.62 : 0.9) : numbers ? 0.08 + (0.32 * bid) / maxV : 0.15 + (0.6 * bid) / maxV); p.fillRect(cx, rT, midX - cx, hh) }
          if (ask > 0) { p.fillStyle = withAlpha(buy, buyImb ? (numbers ? 0.62 : 0.9) : numbers ? 0.08 + (0.32 * ask) / maxV : 0.15 + (0.6 * ask) / maxV); p.fillRect(midX, rT, right - midX, hh) }
          if (numbers && (bid > 0 || ask > 0)) {
            p.font = sellImb ? bold : font; p.fillStyle = bid > 0 ? text : muted; p.textAlign = 'right'
            p.fillText(bid > 0 ? cellVolume(bid) : '0', midX - 3, rT + hh / 2)
            p.font = buyImb ? bold : font; p.fillStyle = ask > 0 ? text : muted; p.textAlign = 'left'
            p.fillText(ask > 0 ? cellVolume(ask) : '0', midX + 3, rT + hh / 2)
          }
        } else if (mode === 'delta') {
          const dlt = ask - bid
          if (dlt !== 0) { p.fillStyle = withAlpha(dlt > 0 ? buy : sell, ((numbers ? 0.6 : 0.9) * Math.abs(dlt)) / maxD + (numbers ? 0 : 0.05)); p.fillRect(cx, rT, cellsW, hh) }
          if (numbers && bid + ask > 0) { p.font = font; p.fillStyle = text; p.textAlign = 'center'; p.fillText(signedVolume(dlt), cx + cellsW / 2, rT + hh / 2) }
        } else {
          const lb = (cellsW * bid) / maxV, la = (cellsW * ask) / maxV
          const a = isPoc ? 1 : numbers ? 0.55 : 0.8
          if (lb > 0) { p.fillStyle = withAlpha(sell, a); p.fillRect(cx, rT, lb, hh) }
          if (la > 0) { p.fillStyle = withAlpha(buy, a); p.fillRect(cx + lb, rT, la, hh) }
          if (numbers && bid + ask > 0) { p.font = isPoc ? bold : font; p.fillStyle = text; p.textAlign = 'left'; p.fillText(cellVolume(bid + ask), cx + mark + 2, rT + hh / 2) }
        }
        if (mode !== 'bidask') {
          if (sellImb) { p.fillStyle = sell; p.fillRect(cx, rT, mark, hh) }
          if (buyImb) { p.fillStyle = buy; p.fillRect(right - mark, rT, mark, hh) }
        }
      })
      if (numbers && mode === 'bidask') { p.fillStyle = withAlpha(muted, 0.35); p.fillRect(midX, top, 1, bot - top) }
      if (this.settings.poc !== false && cd.poc >= 0 && rows[cd.poc]) {
        const sp = rowSpan(rows[cd.poc][0])
        if (sp) { p.strokeStyle = poc; p.lineWidth = numbers ? 1.5 : 1; p.strokeRect(cx - 0.5, sp[0] - 0.5, cellsW + 1, sp[1] - sp[0]) }
      }
      for (const st of cd.stacks) {
        const a = rowSpan(rows[st.toRow]?.[0]), b = rowSpan(rows[st.fromRow]?.[0])
        if (!a || !b) continue
        p.fillStyle = st.side === 'buy' ? buy : sell
        p.fillRect(right + 1, a[0], 2, b[1] - a[0])
      }
      if (totals && bot + 4 < H) {
        p.font = totalsFont; p.textAlign = 'center'; p.textBaseline = 'top'
        p.fillStyle = cd.delta > 0 ? buy : cd.delta < 0 ? sell : muted
        p.fillText('Δ' + signedVolume(cd.delta), left + slotW / 2, bot + 3)
        p.fillStyle = muted
        p.fillText(cellVolume(cd.volume), left + slotW / 2, bot + 3 + 13)
        p.textBaseline = 'middle'
      }
    }
  }
}
