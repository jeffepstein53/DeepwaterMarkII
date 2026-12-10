// One chart: candles + volume + any number of indicators, drawings, compare symbols, replay and live data. Port of
// quant-terminal public/js/chart.js (MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md) with the Qt port's
// additions (src/pages/charts/ChartPane.cpp): chart style settings, countdown to the bar's close, the navigator, live
// feed paused while the page is hidden (reload when a bar closed meanwhile), hole detection, footprint chart type and the
// order flow layers (flow/*). Drawn with Lightweight Charts 5.2.1 (as quant-terminal); indicators computed by dw-charts.
import {
  createChart, CandlestickSeries, LineSeries, AreaSeries, BaselineSeries, HistogramSeries, BarSeries, createSeriesMarkers,
  CrosshairMode, PriceScaleMode, LineStyle, LineType,
  type IChartApi, type ISeriesApi, type SeriesType, type ISeriesMarkersPluginApi, type Time, type MouseEventParams, type LogicalRange,
  type ISeriesPrimitive, type SeriesAttachedParameter, type ISeriesPrimitiveAxisView,
} from 'lightweight-charts'
import * as api from '../../api/charts'
import type { Bar, IndResult } from '../../api/charts'
import { on } from '../../core/ipc'
import { lang } from '../../core/i18n'
import { BY_ID } from './defs'
import { DrawingLayer, TOOL_BY_ID, type Drawing, type Pt } from './drawings'
import { VolumeProfile, SessionVolumeProfile } from './vp'
import { Navigator } from './navigator'
import { v, MONO, argbCss, withAlpha, alphaOf, lumOf } from './style'
import { trc, esc, fmtPrice, fmtPct, ticker, exchange, tr, tx, parseTf, tfSeconds, isIntraday, newUid, periodKey, shortName, bucketStart } from './util'
import { ICON, svg } from './icons'
import { FlowLayers } from './flow/layers'
import type { App } from './app'

export const CHART_TYPES: [string, string][] = [
  ['candles', 'Candles'], ['hollow', 'Hollow candles'], ['bars', 'Bars'], ['heikin', 'Heikin Ashi'], ['line', 'Line'],
  ['linemarkers', 'Line with markers'], ['step', 'Step line'], ['area', 'Area'], ['baseline', 'Baseline'], ['columns', 'Columns'],
  ['renko', 'Renko'], ['linebreak', 'Line break'], ['range', 'Range bars'], ['kagi', 'Kagi'], ['pnf', 'Point & figure'], ['footprint', 'Footprint'],
]
/** Chart types built from price alone, with no meaningful volume per bar. */
const PRICE_ONLY = ['renko', 'linebreak', 'kagi', 'pnf']
const SIMPLE = ['candles', 'hollow', 'bars', 'line', 'linemarkers', 'step', 'area', 'baseline', 'columns', 'footprint']
const ACCENT = '#2962ff'   // quant-terminal's --accent: the main line / area colour (a chart series colour)
const FRESH_BARS = 160, FRESH_PAD = 9
const CLEAR = 'rgba(0,0,0,0)'

export interface IndCfg { uid: string; id: string; params?: Record<string, any>; colors?: Record<string, string>; tf?: string; hidden?: boolean }
export interface PaneCfg { symbol: string; tf: string; type: string; indicators: IndCfg[]; compare: string[]; log: boolean; footprint?: Record<string, any>; [k: string]: any }
export interface Replay { index: number; playing: boolean; speed: number; follower?: boolean }

type Pt2 = { time: Time; value?: number; color?: string }
/** A chart line can't skip a blank point: it joins the neighbours. A segment takes the colour of the point it starts
 *  from, so hiding a gap means making the point before it transparent and parking the gap's points at the next value. */
function lineData(vals: (number | null)[], breaks: boolean[] | undefined, timeAt: (i: number) => number, n: number, colors?: (string | null)[]) {
  const out: Pt2[] = []
  const next = new Array(vals.length)
  let nv = NaN
  for (let i = vals.length - 1; i >= 0; i--) { const x = vals[i]; if (x != null && Number.isFinite(x)) nv = x; next[i] = nv }
  let started = false
  for (let i = 0; i < vals.length; i++) {
    const val = vals[i], time = timeAt(i) as Time
    if (val == null || !Number.isFinite(val)) {
      if (i >= n) continue
      out.push(started && Number.isFinite(next[i]) ? { time, value: next[i], color: CLEAR } : { time })
      continue
    }
    started = true
    const nx = vals[i + 1]
    const gapAhead = i + 1 < vals.length && (nx == null || !Number.isFinite(nx) || breaks?.[i + 1])
    if (gapAhead) out.push({ time, value: val, color: CLEAR })
    else if (colors && colors[i + 1]) out.push({ time, value: val, color: colors[i + 1]! })
    else out.push({ time, value: val })
  }
  return out
}
function histData(vals: (number | null)[], colors: (string | null)[] | undefined, timeAt: (i: number) => number, n: number) {
  const out: Pt2[] = []
  for (let i = 0; i < vals.length; i++) {
    const val = vals[i]
    const ok = val != null && Number.isFinite(val)
    if (i >= n && !ok) continue
    if (!ok) out.push({ time: timeAt(i) as Time })
    else out.push(colors && colors[i] ? { time: timeAt(i) as Time, value: val!, color: colors[i]! } : { time: timeAt(i) as Time, value: val! })
  }
  return out
}
const samePt = (a: Pt2, b: Pt2) => a.time === b.time && a.value === b.value && a.color === b.color
/** New points onto a series that holds `old`: nothing when they are the same, the changed tail through update() when
 *  only the last point changed or points were appended (a live bar), else setData. The series ends up the same. */
function putData(s: ISeriesApi<SeriesType>, old: Pt2[] | undefined, pts: Pt2[]) {
  const m = old?.length ?? 0
  if (old && m && pts.length >= m) {
    let k = 0
    while (k < m && samePt(old[k], pts[k])) k++
    if (k === m && pts.length === m) return
    if (k === m || (k === m - 1 && old[k].time === pts[k].time)) {
      try { for (let i = k; i < pts.length; i++) s.update(pts[i] as any); return } catch { /* below */ }
    }
  }
  s.setData(pts as any)
}

/** Higher-timeframe values onto chart bars: a chart bar sees a higher-timeframe bar only once it has finished, except
 *  inside the newest one, where it shows the still-forming value (as TradingView does in real time). */
function mapToChart(res: IndResult, hb: Bar[], htf: string, cb: Bar[], ctf: string): IndResult {
  const hSec = tfSeconds(htf), cSec = tfSeconds(ctf)
  const end = (j: number) => (j + 1 < hb.length ? hb[j + 1].time : hb[j].time + hSec)
  const idx = new Array(cb.length).fill(-1)
  let j = -1
  for (let i = 0; i < cb.length; i++) {
    const cEnd = cb[i].time + cSec
    while (j + 1 < hb.length && end(j + 1) <= cEnd) j++
    idx[i] = j + 1 === hb.length - 1 && cb[i].time >= hb[hb.length - 1].time ? hb.length - 1 : j
  }
  const out: IndResult = {}
  for (const [k, val] of Object.entries(res)) {
    if (k === 'markers') continue
    out[k] = Array.isArray(val) && val.length >= hb.length ? idx.map((x) => (x >= 0 ? val[x] : null)) : val
  }
  return out
}

/** The countdown to the bar's close under the last price label (TradingView's "countdown to bar close"). */
class Countdown implements ISeriesPrimitive<Time> {
  series: ISeriesApi<SeriesType> | null = null
  req: (() => void) | null = null
  views: ISeriesPrimitiveAxisView[]
  constructor(private pane: ChartPane) {
    const self = this
    this.views = [{
      coordinate() { return self.y() },
      fixedCoordinate() { return self.y() },
      text() { return self.pane.countdownText() },
      textColor() { return self.colors()[1] },
      backColor() { return self.colors()[0] },
      visible() { return !!self.pane.countdownText() && Number.isFinite(self.y()) },
      tickVisible() { return false },
    }]
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  priceAxisViews() { return this.views }
  update() { this.req?.() }
  private y() {
    const s = this.series, b = this.pane.shown.at(-1)
    if (!s || !b) return NaN
    const c = s.priceToCoordinate(b.close)
    const fs = this.pane.fontSize()
    return c == null ? NaN : c + fs + 5
  }
  private colors(): [string, string] {
    const b = this.pane.shown.at(-1), p = this.pane.shown.at(-2)
    const up = !b || b.close >= (['line', 'linemarkers', 'step', 'area', 'baseline', 'kagi'].includes(this.pane.cfg.type) ? (p?.close ?? b.open) : b.open)
    const t = this.pane.cfg.type
    const bg = ['line', 'linemarkers', 'step', 'area', 'kagi'].includes(t) ? ACCENT : up ? this.pane.upC : this.pane.downC
    return [bg, lumOf(bg) > 0.62 ? '#000000' : '#ffffff']   // fmt::textOn: black on a light label, white on a dark one
  }
}

let paneSeq = 0

export class ChartPane {
  app: App
  el: HTMLElement
  cfg: PaneCfg
  id = `pane${++paneSeq}`
  bars: Bar[] = []
  shown: Bar[] = []
  times: number[] = []
  indResults: Record<string, IndResult> = {}
  extraMarkers: any[] = []
  replay: Replay | null = null
  provider = ''
  notes: string[] = []
  /** the market and timeframe the bars were loaded for (cfg names the new one while a switch loads; Qt barsKey) */
  barsSymbol = ''
  barsTf = ''
  /** the market the drawing layer's items belong to, '' while a switch loads or after it failed: drawings are saved
   *  under it and only while it is cfg's, else Delete or Clear during a switch would write the old market's drawings
   *  (or none) over the new one's */
  drawingsSymbol = ''
  chart!: IChartApi
  main!: ISeriesApi<SeriesType>
  volume: ISeriesApi<SeriesType> | null = null
  markers!: ISeriesMarkersPluginApi<Time>
  drawings: DrawingLayer
  nav: Navigator
  mainType = ''
  upC = ''; downC = ''
  private volUp = ''; private volDown = ''
  private chartEl: HTMLElement
  private legendEl: HTMLElement
  private msgEl: HTMLElement
  private indSeries = new Map<string, ISeriesApi<SeriesType>[]>()
  /** what the indicator series are (panes, kinds, options, levels) and the points each holds: the same layout on the next
   *  render (a live bar) keeps the series and only sends what changed; '' = rebuild them (the main series was remade) */
  private indSig = ''
  private indData = new Map<string, Pt2[][]>()
  private markersKey = ''
  private legendHtml = ''
  /** the indicator that opens each pane ('' = the price pane): the heights the user dragged survive a rebuild */
  private paneOwners: string[] = ['']
  private vpPrims: VolumeProfile[] = []
  private compareSeries = new Map<string, ISeriesApi<SeriesType>>()
  /** the compared symbols' chart times (sorted, unique): with the shown bars' times they make the chart's time scale */
  private comparePts: number[] = []
  private scaleCache: { key: string; pts: number[] } | null = null
  private compareData: Record<string, Bar[]> = {}
  private mtf: Record<string, { bars?: Bar[]; error?: string; at: number }> = {}
  private mtfLoading: Record<string, boolean> = {}
  private loadToken = 0
  private renderSeq = 0
  private indSeq = 0
  // the bars Rust keeps for this pane's indicators (charts.computeMany keep): the last ones sent, and their version
  private keptKey = newUid()
  private kept: { ver: number; sent: Bar[] } = { ver: 0, sent: [] }
  private static keptSeq = 0
  private hoverIndex = -1
  private barColorAt = new Map<number, string>()
  private kagiColors: string[] = []
  private countdown: Countdown
  private liveOff: (() => void) | null = null
  private liveRunning = false
  private liveStoppedAt = 0
  private gapReloadBar = 0
  private lastFull = 0
  private fullTimer = 0
  private mtfCheckedAt = 0
  private replayTimer = 0
  private replayStartedAt = 0
  private sizeObs: ResizeObserver | null = null
  private visible = true
  /** the page is shown (the order-flow layers draw nothing while it is hidden) */
  get onScreen() { return this.visible }
  private loadFailed = false
  private loadFailures = 0   // failed loads in a row (retry backoff)
  private retryTimer = 0
  private destroyed = false
  flow: FlowLayers

  constructor(app: App, el: HTMLElement, cfg: Partial<PaneCfg>) {
    this.app = app
    this.el = el
    this.cfg = { symbol: 'BINANCE:BTCUSDT', tf: '1D', type: 'candles', indicators: [], compare: [], log: false, ...structuredClone(cfg) } as PaneCfg
    if (!Array.isArray(this.cfg.indicators)) this.cfg.indicators = []
    if (!Array.isArray(this.cfg.compare)) this.cfg.compare = []
    el.className = 'pane'
    el.innerHTML = '<div class="chart-box"><div class="chart"></div><div class="legend"></div><div class="pane-msg hidden"></div></div><div class="nav"></div>'
    this.chartEl = el.querySelector('.chart')!
    this.legendEl = el.querySelector('.legend')!
    this.msgEl = el.querySelector('.pane-msg')!
    this.drawings = new DrawingLayer(this)
    this.countdown = new Countdown(this)
    this.createChart()
    this.flow = new FlowLayers(this)
    this.nav = new Navigator(el.querySelector('.nav')!, this.chart, () => this.navCloses(), FRESH_PAD)
    el.addEventListener('mousedown', () => app.setActive(this), true)
    el.addEventListener('touchstart', () => app.setActive(this), { capture: true, passive: true })
    this.bindLegend()
  }

  // ---------- chart style (settings › chart style): absent keys follow the theme ----------
  private style() { return (this.app.settings.chartStyle || {}) as Record<string, any> }
  // colours are saved as the Qt app saves them (#AARRGGBB, with an alpha channel)
  private sc(key: string, theme: string) { const c = this.style()[key]; return typeof c === 'string' && c ? argbCss(c) : theme }
  private sf(key: string, theme: boolean) { const x = this.style()[key]; return typeof x === 'boolean' ? x : theme }
  fontSize() { return Math.max(9, Math.min(16, Number(this.style().fontSize) || 11)) }

  // ---------- setup ----------
  private themeOptions() {
    const s = v()
    const cross = this.sc('crosshair', '#9598A1')
    return {
      layout: {
        background: { color: this.sc('background', s.bg) }, textColor: this.sc('scaleText', s.text), fontSize: this.fontSize(), fontFamily: MONO,
        panes: { separatorColor: s.border, separatorHoverColor: s.accentSoft, enableResize: true },
      },
      grid: { vertLines: { color: this.sc('gridV', s.grid), visible: this.sf('gridVVisible', true) }, horzLines: { color: this.sc('gridH', s.grid), visible: this.sf('gridHVisible', true) } },
      crosshair: { vertLine: { color: cross }, horzLine: { color: cross } },
      rightPriceScale: { borderColor: s.border },
      timeScale: { borderColor: s.border },
    }
  }
  private createChart() {
    this.chart = createChart(this.chartEl, {
      autoSize: true,
      ...this.themeOptions(),
      crosshair: { mode: CrosshairMode.Normal },
      timeScale: { borderColor: v().border, rightOffset: 8, timeVisible: true, secondsVisible: false, minBarSpacing: 0.05 },
      // month names in the interface language (the Qt port's fmt::monthShort: "juil.", "sept." in French)
      localization: { priceFormatter: (p: number) => fmtPrice(p), locale: lang() === 'fr' ? 'fr-FR' : 'en-US' },
    } as any)
    // the deepest zoom (wheel, pinch) shows 5 bars, as the navigator's narrowest window (Qt timeScale minVisibleBars = 5)
    this.sizeObs = new ResizeObserver(() => {
      const w = this.chart.timeScale().width()
      if (w > 0) this.chart.applyOptions({ timeScale: { maxBarSpacing: Math.max(1, w / 5) } })
    })
    this.sizeObs.observe(this.chartEl)
    this.chart.subscribeCrosshairMove((p) => this.onCrosshair(p))
    this.chart.subscribeClick((p) => { if (this.app.tool === 'cursor') this.onClick(p) })
    // Lightweight Charts drops a second click that lands within 500ms of the first (it waits for a double-click), so
    // drawing tools read native clicks instead.
    this.chartEl.addEventListener('click', (e) => {
      if (this.app.tool === 'cursor') return
      const r = this.chartEl.getBoundingClientRect()
      const x = e.clientX - r.left, y = e.clientY - r.top
      const inPlot = x >= 0 && x <= this.chart.timeScale().width() && y >= 0 && y <= this.chart.panes()[0].getHeight()
      this.onClick({ point: inPlot ? { x, y } : undefined, logical: inPlot ? this.chart.timeScale().coordinateToLogical(x) : null, paneIndex: 0 } as any)
    })
    this.makeMainSeries()
  }

  applyTheme() {
    this.chart.applyOptions(this.themeOptions() as any)
    this.mainType = ''   // series colours follow the theme and the chart style
    this.nav.schedule()
    void this.render(false)
  }

  private makeMainSeries() {
    for (const vp of this.vpPrims) { try { this.main?.detachPrimitive(vp) } catch { /* gone */ } }
    this.vpPrims = []
    this.flow?.detachMain()
    if (this.main) {
      try { this.main.detachPrimitive(this.drawings) } catch { /* gone */ }
      try { this.main.detachPrimitive(this.countdown) } catch { /* gone */ }
      this.chart.removeSeries(this.main)
    }
    if (this.volume) { this.chart.removeSeries(this.volume); this.volume = null }
    const s = v()
    const up = this.sc('upBody', s.up), down = this.sc('downBody', s.down)
    const upBorder = this.sc('upBorder', up), downBorder = this.sc('downBorder', down)
    const upWick = this.sc('upWick', up), downWick = this.sc('downWick', down)
    this.upC = up; this.downC = down
    const recoloured = 'upBody' in this.style() || 'downBody' in this.style()
    const fade = (c: string) => withAlpha(c, alphaOf(c) * 0.45)
    this.volUp = recoloured ? fade(up) : 'rgba(8,153,129,0.45)'
    this.volDown = recoloured ? fade(down) : 'rgba(242,54,69,0.45)'
    const t = this.cfg.type
    const common = { priceLineVisible: true, lastValueVisible: true }
    if (t === 'bars') this.main = this.chart.addSeries(BarSeries, { ...common, upColor: up, downColor: down })
    else if (['line', 'linemarkers', 'step', 'kagi'].includes(t))
      this.main = this.chart.addSeries(LineSeries, { ...common, color: ACCENT, lineWidth: 2, lineType: t === 'step' || t === 'kagi' ? LineType.WithSteps : LineType.Simple, pointMarkersVisible: t === 'linemarkers' })
    else if (t === 'area') this.main = this.chart.addSeries(AreaSeries, { ...common, lineColor: ACCENT, topColor: 'rgba(41,98,255,0.35)', bottomColor: 'rgba(41,98,255,0.02)', lineWidth: 2 })
    else if (t === 'baseline')
      this.main = this.chart.addSeries(BaselineSeries, { ...common, topLineColor: up, bottomLineColor: down, topFillColor1: 'rgba(8,153,129,0.25)', topFillColor2: 'rgba(8,153,129,0.02)', bottomFillColor1: 'rgba(242,54,69,0.02)', bottomFillColor2: 'rgba(242,54,69,0.25)' })
    else if (t === 'columns') this.main = this.chart.addSeries(HistogramSeries, { ...common })
    else if (t === 'hollow')
      this.main = this.chart.addSeries(CandlestickSeries, { ...common, upColor: 'rgba(0,0,0,0)', downColor: down, borderUpColor: upBorder, borderDownColor: downBorder, wickUpColor: upWick, wickDownColor: downWick, borderVisible: true, wickVisible: this.sf('wicks', true) })
    else
      this.main = this.chart.addSeries(CandlestickSeries, { ...common, upColor: up, downColor: down, borderVisible: this.sf('borders', false), borderUpColor: upBorder, borderDownColor: downBorder, wickVisible: this.sf('wicks', true), wickUpColor: upWick, wickDownColor: downWick })
    this.main.attachPrimitive(this.drawings)
    this.main.attachPrimitive(this.countdown)
    this.markers = createSeriesMarkers(this.main, [])
    this.markersKey = ''
    this.indSig = ''   // the indicator series are drawn over the main one: added again after it
    this.mainType = t
    this.flow?.attachMain()
    if (this.wantVolume()) {
      this.volume = this.chart.addSeries(HistogramSeries, { priceScaleId: 'vol', priceFormat: { type: 'volume' }, lastValueVisible: false, priceLineVisible: false })
      this.chart.priceScale('vol').applyOptions({ scaleMargins: { top: 0.82, bottom: 0 } })
    }
  }
  private wantVolume() { return !PRICE_ONLY.includes(this.cfg.type) && this.app.settings.volume !== false }

  // ---------- time helpers (drawings, legend, markers all go through these) ----------
  get shift() { return isIntraday(this.cfg.tf) && !this.app.settings.utc ? -new Date().getTimezoneOffset() * 60 : 0 }
  get step() { return this.times.length > 1 ? this.times[this.times.length - 1] - this.times[this.times.length - 2] : tfSeconds(this.cfg.tf) }
  toChart(t: number) { return t + this.shift }
  /** The chart's time scale: one point per shown bar, unless a compared symbol on another calendar (AAPL beside BTCUSDT)
   *  added points of its own (Lightweight Charts merges every series' times). A logical index is a position on that
   *  scale, not an index into shown / times (Qt scalePoints). */
  scalePoints(): number[] {
    const T = this.times, C = this.comparePts
    if (!C.length || !T.length) return T
    const key = `${T.length}|${T[0]}|${T[T.length - 1]}|${C.length}|${C[0]}|${C[C.length - 1]}`
    if (this.scaleCache?.key === key) return this.scaleCache.pts
    const pts: number[] = []
    let i = 0, j = 0
    while (i < T.length || j < C.length) {
      const t = j >= C.length || (i < T.length && T[i] <= C[j]) ? T[i++] : C[j++]
      if (!pts.length || pts[pts.length - 1] !== t) pts.push(t)
    }
    this.scaleCache = { key, pts }
    return pts
  }
  /** The logical index of shown bar i. */
  logicalOfBar(i: number): number {
    const P = this.scalePoints(), T = this.times
    if (P.length === T.length || i < 0 || i >= T.length) return i
    let lo = 0, hi = P.length
    while (lo < hi) { const m = (lo + hi) >> 1; if (P[m] < T[i]) lo = m + 1; else hi = m }
    return Math.min(lo, P.length - 1)
  }
  /** The shown bar at a logical index: the main bar in force at that point's time (a point only the compared symbol has:
   *  the bar before it). -1 with no bars. */
  barAtLogical(l: number): number {
    const n = this.shown.length
    if (!n) return -1
    const P = this.scalePoints(), r = Math.round(l)
    if (this.times.length !== n || P.length === n) return Math.max(0, Math.min(n - 1, r))
    const t = P[Math.max(0, Math.min(P.length - 1, r))]
    let lo = 0, hi = this.times.length
    while (lo < hi) { const m = (lo + hi) >> 1; if (this.times[m] <= t) lo = m + 1; else hi = m }
    return Math.max(0, lo - 1)
  }
  /** One close per point of the time scale (the navigator's curve). */
  private navCloses(): number[] {
    const P = this.scalePoints()
    if (P.length === this.shown.length) return this.shown.map((b) => b.close)
    return P.map((_, k) => this.shown[this.barAtLogical(k)]?.close ?? NaN)
  }
  logicalOf(utc: number): number | null {
    const T = this.scalePoints(), t = utc + this.shift, n = T.length
    if (!n) return null
    if (t <= T[0]) return (t - T[0]) / this.step
    if (t >= T[n - 1]) return n - 1 + (t - T[n - 1]) / this.step
    let lo = 0, hi = n - 1
    while (hi - lo > 1) { const m = (lo + hi) >> 1; if (T[m] <= t) lo = m; else hi = m }
    return lo + (t - T[lo]) / (T[hi] - T[lo])
  }
  timeOfLogical(l: number): number | null {
    const T = this.scalePoints(), n = T.length
    if (!n || !Number.isFinite(l)) return null
    let t: number
    if (l <= 0) t = T[0] + l * this.step
    else if (l >= n - 1) t = T[n - 1] + (l - (n - 1)) * this.step
    else { const i = Math.floor(l); t = T[i] + (l - i) * (T[i + 1] - T[i]) }
    return t - this.shift
  }
  timeToX(utc: number): number | null {
    const l = this.logicalOf(utc)
    return l == null ? null : this.lx(l)
  }
  /** A fractional logical position to x (Lightweight Charts' logicalToCoordinate takes whole bars only). */
  lx(l: number): number | null {
    const ts = this.chart.timeScale(), i = Math.floor(l)
    const x0 = ts.logicalToCoordinate(i as any)
    if (x0 == null) return null
    if (l === i) return x0
    const x1 = ts.logicalToCoordinate((i + 1) as any)
    return x1 == null ? x0 : x0 + (l - i) * (x1 - x0)
  }
  formatPrice(val: number) { return fmtPrice(val) }

  // ---------- data ----------
  async load({ keepView = false } = {}) {
    const token = ++this.loadToken
    this.stopLive()
    // another market: the old one's drawings leave at once (not after a success that may never come)
    if (this.drawingsSymbol !== this.cfg.symbol) { this.drawingsSymbol = ''; this.drawings.temp = null; this.drawings.setItems([]) }
    this.showMsg(tr('Loading %1…', ticker(this.cfg.symbol)))
    try {
      const limit = this.app.settings.bars || 3000
      const tf = this.cfg.tf
      const r = await api.candles(this.cfg.symbol, tf, limit)
      if (token !== this.loadToken || this.destroyed) return
      // a chart leading a synced replay leaves it on a reload: its followers must not stay frozen on "Synced replay"
      const ledReplay = !!this.replay && !this.replay.follower
      clearTimeout(this.retryTimer)
      this.loadFailures = 0
      this.cfg.symbol = r.symbol
      this.barsSymbol = r.symbol
      this.barsTf = tf
      this.provider = r.provider
      this.notes = r.notes || []
      this.bars = r.candles
      this.mtf = {}
      this.mtfLoading = {}
      this.loadFailed = false
      if (this.replay) { clearInterval(this.replayTimer); this.replay = null }
      this.el.querySelector('.replay-bar')?.remove()
      if (ledReplay) this.app.onReplayStop(this)
      this.drawings.setItems(this.app.getDrawings(r.symbol))
      this.drawingsSymbol = r.symbol
      this.showMsg(this.bars.length ? '' : tr('No data for this symbol and timeframe.'))
      await this.loadCompare()
      if (token !== this.loadToken || this.destroyed) return
      await this.render(!keepView)
      this.flow.onLoad()
      this.startLive()
      this.app.onPaneLoaded(this)
    } catch (e: any) {
      if (token !== this.loadToken || this.destroyed) return
      const ledReplay = !!this.replay && !this.replay.follower
      const sym = this.cfg.symbol, tf = this.cfg.tf
      this.bars = []
      this.provider = ''   // the legend and the order-flow layers must not keep the previous load's source
      this.notes = []
      if (this.replay) { clearInterval(this.replayTimer); this.replay = null }
      this.el.querySelector('.replay-bar')?.remove()
      this.loadFailed = true
      await this.render(true)
      this.showMsg(tr("Couldn't load %1 on %2.\n%3", sym, tf, tx(String(e?.message ?? e))))
      // asked again (app started offline, network back later): 15 s, 30 s … at most 5 min; a newer load cancels it
      const delayS = Math.min(300, 15 << Math.min(this.loadFailures, 5))
      this.loadFailures++
      clearTimeout(this.retryTimer)
      this.retryTimer = window.setTimeout(() => {
        if (token === this.loadToken && !this.bars.length && this.visible && !this.destroyed) void this.load({ keepView })   // hidden: setVisible reloads
      }, delayS * 1000)
      if (ledReplay) this.app.onReplayStop(this)
    }
  }
  private async loadCompare() {
    this.compareData = {}
    await Promise.all(this.cfg.compare.map(async (sym) => {
      try { this.compareData[sym] = (await api.candles(sym, this.cfg.tf, this.app.settings.bars || 3000)).candles } catch { this.compareData[sym] = [] }
    }))
  }
  showMsg(text: string) {
    this.msgEl.classList.toggle('hidden', !text)
    this.msgEl.innerHTML = esc(text).replace(/\n/g, '<br>')
  }

  private async visibleBars(): Promise<Bar[]> {
    const raw = this.replay ? this.bars.slice(0, this.replay.index + 1) : this.bars
    this.kagiColors = []
    const t = this.cfg.type
    if (!raw.length) return raw
    try {
      switch (t) {
        case 'heikin': return (await api.transform('heikinAshi', raw)).bars
        case 'renko': return (await api.transform('renko', raw)).bars
        case 'linebreak': return (await api.transform('lineBreak', raw)).bars
        case 'range': return (await api.transform('rangeBars', raw)).bars
        case 'kagi': { const k = await api.transform('kagi', raw); this.kagiColors = k.colors || []; return k.bars }
        case 'pnf': return (await api.transform('pointFigure', raw)).bars
        case 'footprint': return this.flow.footprintBars(raw)
        default: return raw
      }
    } catch { return [] }
  }

  private pointFor(b: Bar, i: number): any {
    const time = this.toChart(b.time) as Time
    switch (this.mainType) {
      case 'line': case 'linemarkers': case 'step': case 'area': case 'baseline': return { time, value: b.close }
      case 'kagi': return this.kagiColors[i] ? { time, value: b.close, color: this.kagiColors[i] } : { time, value: b.close }
      case 'columns': return { time, value: b.close, color: b.close >= b.open ? this.upC : this.downC }
      default: {
        const c = this.barColorAt.get(b.time)
        return { time, open: b.open, high: b.high, low: b.low, close: b.close, ...(c ? (this.mainType === 'bars' ? { color: c } : { color: c, borderColor: c, wickColor: c }) : {}) }
      }
    }
  }
  private volPoint(b: Bar) { return { time: this.toChart(b.time) as Time, value: b.volume || 0, color: b.close >= b.open ? this.volUp : this.volDown } }

  async render(resetView: boolean) {
    const seq = ++this.renderSeq
    const shown = await this.visibleBars()
    if (seq !== this.renderSeq || this.destroyed) return
    const ts = this.chart.timeScale()
    const prevRange = ts.getVisibleLogicalRange()
    const atEnd = prevRange && this.shown.length && prevRange.to >= this.logicalOfBar(this.shown.length - 1) + 1 - 3
    if (this.mainType !== this.cfg.type || !!this.volume !== this.wantVolume()) this.makeMainSeries()
    this.shown = shown
    this.times = shown.map((b) => this.toChart(b.time))
    const last = shown.at(-1)?.close || 1
    const precision = last >= 100 ? 2 : last >= 1 ? 4 : last >= 0.01 ? 6 : 8
    this.main.applyOptions({ priceFormat: { type: 'price', precision, minMove: 1 / 10 ** precision } })
    if (this.cfg.type === 'baseline' && shown.length) this.main.applyOptions({ baseValue: { type: 'price', price: shown[Math.max(0, shown.length - 150)].close } } as any)
    this.main.setData(shown.map((b, i) => this.pointFor(b, i)))
    this.volume?.setData(shown.map((b) => this.volPoint(b)))
    this.chart.applyOptions({ timeScale: { timeVisible: isIntraday(this.cfg.tf), secondsVisible: tfSeconds(this.cfg.tf) < 60 } })
    this.chart.priceScale('right').applyOptions({ mode: this.cfg.compare.length ? PriceScaleMode.Percentage : this.cfg.log ? PriceScaleMode.Logarithmic : PriceScaleMode.Normal })
    this.renderCompare()
    this.drawings.update()
    // the view in time-scale points (a compared symbol on another calendar adds some)
    const n = shown.length ? this.logicalOfBar(shown.length - 1) + 1 : 0
    if (resetView && n) {
      const fresh = () => ts.setVisibleLogicalRange({ from: Math.max(0, n - FRESH_BARS), to: n + FRESH_PAD - 1 } as LogicalRange)
      fresh()
      if (!ts.width()) {   // not laid out yet (a page shown later, a phone's hidden pane): the fresh view once it has a size
        const ro = new ResizeObserver(() => { if (ts.width()) { ro.disconnect(); if (this.shown === shown) fresh() } })
        ro.observe(this.chartEl)
      }
    }
    if (!resetView && n && (this.replay || atEnd)) {
      const w = prevRange ? Math.max(20, prevRange.to - prevRange.from) : FRESH_BARS
      ts.setVisibleLogicalRange({ from: n - w + FRESH_PAD - 1, to: n + FRESH_PAD - 1 } as LogicalRange)
    }
    if (resetView) this.hoverIndex = -1
    this.nav.schedule()
    this.updateLegend(this.hoverIndex)
    this.flow.onRender()
    await this.renderIndicators()
  }

  private renderCompare() {
    if (this.compareSeries.size || this.cfg.compare.length) this.indSig = ''   // the indicators stay drawn over the compared lines
    for (const s of this.compareSeries.values()) this.chart.removeSeries(s)
    this.compareSeries.clear()
    const palette = ['#ff9800', '#e91e63', '#00bcd4', '#8bc34a', '#9c27b0']
    const pts = new Set<number>()
    this.cfg.compare.forEach((sym, k) => {
      const lastT = this.shown.at(-1)?.time ?? Infinity
      const data = (this.compareData?.[sym] || []).filter((b) => !this.replay || b.time <= lastT)
      const s = this.chart.addSeries(LineSeries, { color: palette[k % palette.length], lineWidth: 2, priceLineVisible: false, title: ticker(sym) })
      const line = data.map((b) => ({ time: this.toChart(b.time) as Time, value: b.close }))
      s.setData(line)
      for (const x of line) pts.add(x.time as number)
      this.compareSeries.set(sym, s)
    })
    this.comparePts = [...pts].sort((a, b) => a - b)
    this.scaleCache = null
  }

  // Indicator values: on the chart's bars, on another indicator's output (source "ind:<uid>:<output>"), or on a higher
  // timeframe mapped back without look-ahead. Computed by dw-charts; built on others after their source.
  private async computeAll(bars: Bar[]): Promise<Record<string, IndResult>> {
    const out: Record<string, IndResult> = {}
    const inds = this.cfg.indicators
    if (!bars.length) { for (const i of inds) out[i.uid] = {}; return out }
    const byUid = new Map(inds.map((x) => [x.uid, x]))
    const depth = (x: IndCfg, seen = new Set<string>()): number => {
      const src = String(x.params?.source || '')
      if (!src.startsWith('ind:') || seen.has(x.uid)) return 0
      seen.add(x.uid)
      const parent = byUid.get(src.split(':')[1])
      return parent ? 1 + depth(parent, seen) : 0
    }
    const opts = { chart: true, chartSymbol: this.cfg.symbol }
    const levels = new Map<number, IndCfg[]>()
    for (const x of inds) { if (!BY_ID[x.id]) continue; const d = depth(x); levels.set(d, [...(levels.get(d) || []), x]) }
    for (const d of [...levels.keys()].sort((a, b) => a - b)) {
      const plain: IndCfg[] = [], jobs: Promise<void>[] = []
      for (const ind of levels.get(d)!) {
        const src = String(ind.params?.source || '')
        if (ind.tf && ind.tf !== this.cfg.tf) {
          jobs.push((async () => {
            const h = this.mtf[ind.tf!]
            if (!h) { void this.loadMtf(ind.tf!); out[ind.uid] = { pending: true }; return }
            if (h.error) { out[ind.uid] = { error: h.error }; return }
            let hb = h.bars || []
            if (this.replay && bars.length) {
              const cEnd = bars[bars.length - 1].time + tfSeconds(this.cfg.tf), hs = tfSeconds(ind.tf!)
              hb = hb.filter((x, j) => (j + 1 < hb.length ? hb[j + 1].time : x.time + hs) <= cEnd)
            }
            if (!hb.length) { out[ind.uid] = {}; return }
            try {
              const res = await api.compute(ind.id, { bars: hb }, src.startsWith('ind:') ? { ...ind.params, source: 'close' } : ind.params || {}, opts)
              out[ind.uid] = mapToChart(res, hb, ind.tf!, bars, this.cfg.tf)
            } catch (e: any) { out[ind.uid] = { error: String(e?.message ?? e) } }
          })())
        } else if (src.startsWith('ind:')) {
          const [, uid, key] = src.split(':')
          const vals = out[uid]?.[key]
          if (!Array.isArray(vals)) { out[ind.uid] = { error: 'Its source indicator is missing' }; continue }
          const synth = bars.map((x, i) => { const val = vals[i] ?? NaN; return { ...x, open: val, high: val, low: val, close: val } })
          jobs.push(api.compute(ind.id, { bars: synth }, { ...ind.params, source: 'close' }, opts).then((r) => { out[ind.uid] = r }, (e) => { out[ind.uid] = { error: String(e?.message ?? e) } }))
        } else plain.push(ind)
      }
      if (plain.length) {
        jobs.push(this.computeKept(plain.map((x) => ({ key: x.uid, id: x.id, params: x.params || {} })), bars, opts).then((r) => { Object.assign(out, r) }, (e) => {
          for (const x of plain) out[x.uid] = { error: String(e?.message ?? e) }
        }))
      }
      await Promise.all(jobs)
    }
    return out
  }

  /** computeMany on bars Rust keeps from the last call: only those from the first one that changed are sent (a live
   *  tick: the last one or two), not the whole history every 1.5 s. Bars are compared by identity (a tick replaces the
   *  object). Rust answers __resend when its copy is not the one this call builds on: then they are all sent. */
  private async computeKept(items: { key: string; id: string; params: Record<string, any> }[], bars: Bar[], opts: { chart: boolean; chartSymbol: string }) {
    const k = this.kept
    let from = 0
    if (k.ver) { const n = Math.min(k.sent.length, bars.length); while (from < n && k.sent[from] === bars[from]) from++ }
    const send = (from: number, base: number) => {
      const ver = ++ChartPane.keptSeq
      this.kept = { ver, sent: bars.slice() }
      return api.computeMany(items, { bars: from ? bars.slice(from) : bars }, { ...opts, keep: { key: this.keptKey, base, ver, from } })
    }
    let r = await send(from, from ? k.ver : 0)
    if ((r as any).__resend) r = await send(0, 0)
    return r
  }

  private async loadMtf(tf: string) {
    if (this.mtfLoading[tf]) return
    this.mtfLoading[tf] = true
    const symbol = this.cfg.symbol, ctf = this.cfg.tf
    try {
      if (parseTf(tf).seconds < parseTf(ctf).seconds) throw new Error(tr("Pick a timeframe at or above the chart's (%1)", ctf))
      const r = await api.candles(symbol, tf, 2000)
      if (symbol !== this.cfg.symbol || ctf !== this.cfg.tf) return
      this.mtf[tf] = { bars: r.candles, at: Date.now() }
    } catch (e: any) {
      if (symbol !== this.cfg.symbol || ctf !== this.cfg.tf) return
      this.mtf[tf] = { error: String(e?.message ?? e), at: Date.now() }
    } finally { delete this.mtfLoading[tf] }
    void this.renderIndicators()
  }

  /** Recomputes every indicator on the shown bars, then replaces their series (no flicker: old ones stay until then). */
  async renderIndicators() {
    const seq = ++this.indSeq
    const bars = this.shown, n = bars.length
    const results = await this.computeAll(bars)
    if (seq !== this.indSeq || this.destroyed || bars !== this.shown) return
    for (const vp of this.vpPrims) { try { this.main.detachPrimitive(vp) } catch { /* gone */ } }
    this.vpPrims = []
    const owners = ['']
    this.indResults = results
    const timeAt = (i: number) => (i < n ? this.times[i] : this.times[n - 1] + (i - n + 1) * this.step)
    const byUid = new Map(this.cfg.indicators.map((x) => [x.uid, x]))
    const depth = (x: IndCfg, seen = new Set<string>()): number => {
      const src = String(x.params?.source || '')
      if (!src.startsWith('ind:') || seen.has(x.uid)) return 0
      seen.add(x.uid)
      const parent = byUid.get(src.split(':')[1])
      return parent ? 1 + depth(parent, seen) : 0
    }
    const ordered = [...this.cfg.indicators].sort((x, y) => depth(x) - depth(y))
    let paneIdx = 0
    const paneOf: Record<string, number> = {}
    const markers: any[] = []
    const barColorAt = new Map<number, string>()
    const specs: { uid: string; pane: number; noAuto: boolean; levels: number[]; outs: { hist: boolean; opts: any; pts: Pt2[] }[] }[] = []
    this.flow.beginIndicators()
    for (const ind of ordered) {
      const def = BY_ID[ind.id]
      if (!def) continue
      const res = results[ind.uid] || {}
      if (ind.hidden) this.flow.hiddenIndicator(ind)
      if (ind.hidden || !n) continue
      // marker texts (candle patterns, crosses) in the interface language (Qt fmt::tx)
      if (res.markers && !ind.tf) markers.push(...res.markers.map((m: any) => (m?.text ? { ...m, text: tx(String(m.text)) } : m)))
      if (Array.isArray(res.barColors) && !ind.tf) res.barColors.forEach((c, i) => { if (c && i < n) barColorAt.set(bars[i].time, c) })
      if (res.volumeProfile) { const vp = new VolumeProfile(this, res.volumeProfile); this.main.attachPrimitive(vp); this.vpPrims.push(vp) }
      if (res.sessionProfile) {
        const sp = new SessionVolumeProfile(this, res.sessionProfile)
        sp.keyOf = (t: number, period: string) => periodKey(t, period, this.cfg.symbol)
        sp.tfSeconds = tfSeconds(this.cfg.tf)
        this.main.attachPrimitive(sp); this.vpPrims.push(sp)
      }
      this.flow.indicator(ind, def, res)
      const outs = def.outputs.filter((o) => Array.isArray(res[o.key]))
      if (!outs.length) continue
      const src = String(ind.params?.source || '')
      const parentPane = src.startsWith('ind:') ? paneOf[src.split(':')[1]] : undefined
      const pane = parentPane !== undefined ? parentPane : def.overlay ? 0 : ++paneIdx
      if (pane === paneIdx && pane > 0 && parentPane === undefined) owners[pane] = ind.uid
      paneOf[ind.uid] = pane
      const spec = { uid: ind.uid, pane, noAuto: !!def.noAutoscale, levels: parentPane === undefined ? def.levels || [] : [], outs: [] as { hist: boolean; opts: any; pts: Pt2[] }[] }
      for (const out of outs) {
        const color = ind.colors?.[out.key] || out.color || ACCENT
        const hist = out.kind === 'histogram'
        const opts: any = {
          // the axis ticks never step below the format's minMove (default 0.01): an indicator whose values span less
          // than that (ATR or a ratio on a cheap coin) got no ticks. The labels use fmtPrice either way.
          priceFormat: def.volumeFormat ? { type: 'volume' } : { type: 'price', precision: 8, minMove: 1e-8 },
          color, priceLineVisible: false, lastValueVisible: pane > 0, crosshairMarkerVisible: false, title: '',
          ...(hist ? {} : { lineWidth: out.lineWidth || 1, ...(out.dots ? { lineVisible: false, pointMarkersVisible: true, pointMarkersRadius: 1.5 } : {}) }),
        }
        const vals = res[out.key]
        spec.outs.push({ hist, opts, pts: hist ? histData(vals, res.colors, timeAt, n) : lineData(vals, res.breaks, timeAt, n, res.seriesColors?.[out.key]) })
      }
      specs.push(spec)
    }
    this.flow.endIndicators()
    // the same series as last time (a live bar, a legend refresh): they stay and take the points that changed; else they
    // are made again (no flicker: the old ones stay until the new values are there)
    const levelColor = v().muted
    const sig = JSON.stringify([levelColor, specs.map((s) => [s.uid, s.pane, s.noAuto, s.levels, s.outs.map((o) => [o.hist, o.opts])])])
    if (sig === this.indSig && specs.every((s) => this.indSeries.get(s.uid)?.length === s.outs.length)) {
      for (const s of specs) {
        const list = this.indSeries.get(s.uid)!, old = this.indData.get(s.uid)
        s.outs.forEach((o, k) => putData(list[k], old?.[k], o.pts))
        this.indData.set(s.uid, s.outs.map((o) => o.pts))
      }
    } else {
      for (const list of this.indSeries.values()) for (const s of list) { try { this.chart.removeSeries(s) } catch { /* gone */ } }
      this.indSeries.clear()
      this.indData.clear()
      // the heights the user gave the panes (a dragged separator) survive the rebuild, by the indicator that opens each
      // pane; without this every rebuild snapped them back to the defaults
      const stretchOf = new Map<string, number>()
      this.chart.panes().forEach((pn, i) => { if (i < this.paneOwners.length) stretchOf.set(this.paneOwners[i], pn.getStretchFactor()) })
      while (this.chart.panes().length > 1) this.chart.removePane(this.chart.panes().length - 1)
      this.paneOwners = owners
      for (const s of specs) {
        const list: ISeriesApi<SeriesType>[] = []
        for (const o of s.outs) {
          const opts = s.noAuto ? { autoscaleInfoProvider: () => null, ...o.opts } : o.opts
          const ser = o.hist ? this.chart.addSeries(HistogramSeries, opts, s.pane) : this.chart.addSeries(LineSeries, opts, s.pane)
          ser.setData(o.pts as any)
          list.push(ser)
        }
        for (const lv of s.levels) list[0].createPriceLine({ price: lv, color: levelColor, lineWidth: 1, lineStyle: LineStyle.Dashed, axisLabelVisible: false, title: '' })
        this.indSeries.set(s.uid, list)
        this.indData.set(s.uid, s.outs.map((o) => o.pts))
      }
      this.chart.panes().forEach((p, i) => p.setStretchFactor(stretchOf.get(this.paneOwners[i] ?? '') ?? (i === 0 ? 1 : 0.28)))
      this.indSig = sig
    }
    // candle colours from indicators (Pine's barcolor), only on charts drawn from the real bars
    const recolor = ['candles', 'hollow', 'bars'].includes(this.cfg.type) ? barColorAt : new Map<number, string>()
    if (recolor.size || this.barColorAt.size) {
      this.barColorAt = recolor
      this.main.setData(bars.map((b, i) => this.pointFor(b, i)))
    }
    const lastT = this.times[this.times.length - 1]
    const all = [...markers, ...this.extraMarkers]
      .map((m) => ({ ...m, time: this.toChart(m.time) }))
      .filter((m) => !this.replay || m.time <= lastT)
    all.sort((x, y) => x.time - y.time)
    const mk = JSON.stringify(all)
    if (mk !== this.markersKey) { this.markersKey = mk; this.markers.setMarkers(all) }
    this.updateLegend(this.hoverIndex)
  }

  /** "14 on RSI 14 (1D)": the numeric inputs, what it's built on, and its timeframe. */
  indicatorParamsLabel(ind: IndCfg): string {
    const def = BY_ID[ind.id]
    if (!def) return ''
    const val = (k: string) => ind.params?.[k] ?? def.inputs.find((i) => i.key === k)?.default
    const num = (x: any) => String(Number(x))
    if (def.id === 'smcliq') {   // "5 · 1h · close": the pivot window or method, the detection timeframe, a close rule
      const m = val('method'), parts = [m === 'Window' ? num(val('length')) : m === 'Percent' ? `${num(val('percent'))}%` : `${num(val('atrMult'))} ATR`]
      if (val('detectTf') !== 'Chart') parts.push(String(val('detectTf')))
      if (val('sweep') === 'Close') parts.push(tx('Close'))
      return parts.join(' · ')
    }
    if (def.id === 'liqmap') {   // "High (25–125×) longs": only what differs from the defaults
      const parts: string[] = []
      if (val('leverage') !== def.inputs.find((i) => i.key === 'leverage')?.default) parts.push(tx(String(val('leverage'))))
      if (val('side') !== 'Both') parts.push(tx(String(val('side'))))
      if (val('ratio') === '50/50') parts.push('50/50')
      return parts.join(' ')
    }
    if (def.id === 'heatmap') {   // "Spot $5 Σ"
      const parts: string[] = []
      if (val('book') !== 'Chart') parts.push(tx(String(val('book'))))
      if (Number(val('step')) > 0) parts.push(num(val('step')))
      if (val('combine') === 'Sum') parts.push('Σ')
      return parts.join(' ')
    }
    if (def.id === 'bigtrades') {   // "auto p99 30m", "≥ 2", "2–50"
      const mn = Number(val('min')) || 0, mx = Number(val('max')) || 0
      let t = val('mode') === 'Manual' ? (mx > 0 ? `${mn}–${mx}` : `≥ ${mn}`) : tr('auto p%1 %2m', num(val('percentile')), num(val('window')))
      if (val('mode') !== 'Manual' && mx > 0) t += ` ≤ ${mx}`
      return t
    }
    const nums = (def.inputs || []).filter((x) => x.type !== 'source').map((x) => {
      const v0 = ind.params?.[x.key] ?? x.default
      if (x.type !== 'time') return x.type === 'select' ? tx(String(v0)) : v0
      // "Nov 3, 2026", in French "3 nov. 2026" (Qt: d MMM yyyy)
      return v0 ? new Date(v0 * 1000).toLocaleDateString(lang() === 'fr' ? 'fr-FR' : 'en-US', { day: 'numeric', month: 'short', year: 'numeric' }) : tr('pick a bar')
    }).join(' ')
    const src = String(ind.params?.source || '')
    let onTxt = ''
    if (src.startsWith('ind:')) {
      const parent = this.cfg.indicators.find((x) => x.uid === src.split(':')[1])
      const pd = parent && BY_ID[parent.id]
      onTxt = pd ? tr(' on %1 %2', shortName(tr(pd.name)), this.indicatorParamsLabel(parent!)) : tr(' on (missing)')
    }
    return `${nums}${onTxt}${ind.tf && ind.tf !== this.cfg.tf ? ` (${ind.tf})` : ''}`
  }

  // ---------- legend ----------
  private onCrosshair(p: MouseEventParams<Time>) {
    if (this.app.tool !== 'cursor' && this.drawings.temp && p.point) {
      const pt = this.pointAt(p)
      if (pt) { this.drawings.temp.points[this.drawings.temp.points.length - 1] = pt; this.drawings.update() }
    }
    const i = p.logical != null && p.point ? this.barAtLogical(p.logical) : -1   // the union scale's index is not a bar index
    this.hoverIndex = i
    this.updateLegend(i)
    this.flow.onCrosshair(p)
    if (this.app.settings.syncCrosshair) {
      if (p.time && p.point && p.logical != null) this.app.syncCrosshair(this, p.logical)
      else   // the mouse left this chart (or its bars): the synced crosshairs go too instead of staying at the last spot
        for (const o of this.app.panes) if (o !== this) o.clearCrosshair()
    }
  }
  clearCrosshair() { this.chart.clearCrosshairPosition() }
  setCrosshairAtLogical(l: number) {
    const i = this.barAtLogical(l)
    const b = this.shown[i]
    if (b) this.chart.setCrosshairPosition(b.close, this.times[i] as Time, this.main)
  }

  updateLegend(index = -1) {
    const n = this.shown.length
    const i = index >= 0 && index < n ? index : n - 1
    const b = this.shown[i], prev = this.shown[i - 1]
    const chg = b && prev ? ((b.close - prev.close) / prev.close) * 100 : null
    const col = chg == null ? '' : chg >= 0 ? this.upC : this.downC
    const name = `${ticker(this.cfg.symbol)} · ${this.cfg.tf} · ${this.provider ? tx(this.provider) : exchange(this.cfg.symbol)}`
    let html = `<div class="row"><span class="title" data-act="symbol">${esc(name)}</span>`
    if (b)
      html += `<span class="ohlc" style="color:${esc(col)}"><span><b>O</b>${fmtPrice(b.open)}</span><span><b>H</b>${fmtPrice(b.high)}</span><span><b>L</b>${fmtPrice(b.low)}</span><span><b>C</b>${fmtPrice(b.close)}</span><span>${fmtPct(chg)}</span></span>`
    html += '</div>'
    for (const sym of this.cfg.compare)
      html += `<div class="row ind" data-compare="${esc(sym)}"><span class="name">${esc(tr('%1 (compare)', ticker(sym)))}</span><span class="acts"><button data-act="rmcompare" title="${esc(tr('Remove'))}">${svg(ICON.close)}</button></span></div>`
    for (const ind of this.cfg.indicators) {
      const def = BY_ID[ind.id]
      if (!def) continue
      const res = this.indResults[ind.uid] || {}
      const params = this.indicatorParamsLabel(ind)
      const fl = this.flow.legendStatus(ind)
      const vals = res.error ? `<span class="down">${esc(tx(res.error))}</span>`
        : res.pending ? `<span class="muted">${esc(tr('loading…'))}</span>`
        : fl != null ? `<span class="muted">${esc(fl)}</span>`
        : def.outputs.map((o) => {
          const val = res[o.key]?.[i]
          return Number.isFinite(val) ? `<span style="color:${esc(ind.colors?.[o.key] || o.color)}">${fmtPrice(val)}</span>` : ''
        }).join(' ')
      html += `<div class="row ind" data-uid="${esc(ind.uid)}" style="${ind.hidden ? 'opacity:.45' : ''}"><span class="name">${esc(shortName(tr(def.name)))} ${esc(params)}</span><span class="vals">${vals}</span><span class="acts"><button data-act="settings" title="${esc(tr('Settings'))}">${svg(ICON.legendGear)}</button><button data-act="hide" title="${esc(tr('Show/hide'))}">${svg(ICON.eye)}</button><button data-act="remove" title="${esc(tr('Remove'))}">${svg(ICON.close)}</button></span></div>`
    }
    for (const note of [...(this.notes || []), ...this.flow.notes()]) html += `<div class="row note">${esc(tx(note))}</div>`
    if (html !== this.legendHtml) { this.legendHtml = html; this.legendEl.innerHTML = html }   // the same text: no new DOM
  }
  private bindLegend() {
    // over the legend's rows the crosshair goes and the legend shows the last bar (Qt: the legend's hover)
    this.legendEl.addEventListener('mouseover', () => {
      if (this.hoverIndex === -1) return
      this.chart.clearCrosshairPosition()
      this.hoverIndex = -1
      this.updateLegend()
    })
    this.legendEl.onclick = (e) => {
      const btn = (e.target as HTMLElement).closest<HTMLElement>('[data-act]')
      if (!btn) return
      const act = btn.dataset.act
      if (act === 'symbol') return this.app.openSymbolSearch()
      if (act === 'rmcompare') {
        const sym = btn.closest<HTMLElement>('[data-compare]')!.dataset.compare
        this.cfg.compare = this.cfg.compare.filter((s) => s !== sym)
        this.app.persist()
        void this.load({ keepView: true })
        return
      }
      const uid = btn.closest<HTMLElement>('[data-uid]')?.dataset.uid
      const ind = this.cfg.indicators.find((x) => x.uid === uid)
      if (!ind) return
      if (act === 'remove') this.removeIndicator(uid!)
      if (act === 'hide') { ind.hidden = !ind.hidden; void this.render(false); this.app.persist() }
      if (act === 'settings') this.app.openIndicatorSettings(this, ind)
    }
  }

  // ---------- indicators ----------
  addIndicator(id: string, params: Record<string, any> = {}) {
    const uid = newUid()
    this.cfg.indicators.push({ uid, id, params })
    void this.renderIndicators()
    this.app.persist()
    return uid
  }
  removeIndicator(uid: string) {
    this.cfg.indicators = this.cfg.indicators.filter((x) => x.uid !== uid)
    void this.renderIndicators()
    this.app.persist()
  }

  // ---------- drawing tools ----------
  pointAt(p: { point?: { x: number; y: number }; logical?: number | null; paneIndex?: number }): Pt | null {
    if (p.paneIndex) return null   // drawings live on the price pane only
    if (!p.point || p.logical == null) return null
    const logical = (this.chart.timeScale().coordinateToLogical(p.point.x) ?? p.logical) as number
    const price = this.main.coordinateToPrice(p.point.y)
    const time = this.timeOfLogical(logical)
    return price == null || time == null ? null : { time, price }
  }
  private rawIndexAt(t: number) {
    let i = this.bars.findIndex((b) => b.time > t) - 1
    if (i < 0) i = this.bars.length - 1
    return i
  }
  private async onClick(p: any) {
    const tool = this.app.tool
    if (tool === 'anchor-pick') {
      const pick = this.app.pendingAnchor
      const ind = pick?.pane === this && this.cfg.indicators.find((x) => x.uid === pick.uid)
      const pt = this.pointAt(p)
      if (!ind || !pt || !this.bars.length) return
      ind.params = { ...ind.params, [pick!.key]: this.bars[this.rawIndexAt(pt.time)].time }
      this.app.pendingAnchor = null
      this.app.setTool('cursor')
      void this.renderIndicators()
      this.app.persist()
      this.app.toast(tr('Anchored.'))
      return
    }
    if (tool === 'replay-pick') {
      const pt = this.pointAt(p)
      if (!pt || !this.bars.length) return
      const i = this.rawIndexAt(pt.time)
      this.app.setTool('cursor')
      this.startReplay(Math.max(1, i))
      return
    }
    if (tool === 'cursor') {
      if (!p.point) return
      this.drawings.selected = this.drawings.drawingAt(p.point.x, p.point.y)
      this.drawings.update()
      return
    }
    const def = TOOL_BY_ID[tool]
    const pt = this.pointAt(p)
    if (!def || !pt) return
    const d = this.drawings
    if (!d.temp) {
      d.temp = { id: newUid(), type: tool, points: [pt] }
      if ((def.points || 1) > 1) d.temp.points.push({ ...pt })
    } else {
      d.temp.points[d.temp.points.length - 1] = pt
      if (d.temp.points.length < (def.points || 1)) d.temp.points.push({ ...pt })
      else d.temp.done = true
    }
    if (def.points === 1) d.temp.done = true
    if (d.temp.done) {
      const item = d.temp
      delete item.done
      d.temp = null
      const symbol = this.savableDrawings()
      if (!symbol) { d.update(); return }   // the market is switching: its drawings are not loaded yet
      if (item.type === 'text') {
        const text = await this.app.prompt(tr('Note text:'))
        if (this.destroyed || this.savableDrawings() !== symbol || !text) { d.update(); this.app.setTool('cursor'); return }
        item.text = text
      }
      d.items.push(item)
      d.selected = item
      this.app.saveDrawings(symbol, d.items)
      if (!this.app.settings.stayInDrawMode) this.app.setTool('cursor')
    }
    d.update()
  }
  /** The market whose drawings the layer holds, if it is the one shown; '' while a switch loads or after it failed. */
  savableDrawings() { return this.drawingsSymbol === this.cfg.symbol ? this.drawingsSymbol : '' }
  deleteSelectedDrawing() {
    const d = this.drawings, symbol = this.savableDrawings()
    if (!d.selected || !symbol) return false
    d.items = d.items.filter((x) => x !== d.selected)
    d.selected = null
    d.update()
    this.app.saveDrawings(symbol, d.items)
    return true
  }
  clearDrawings() {
    const symbol = this.savableDrawings()
    if (!symbol) return
    this.drawings.items = []
    this.drawings.selected = null
    this.drawings.temp = null
    this.drawings.update()
    this.app.saveDrawings(symbol, [])
  }
  setInteractive(onOff: boolean) {
    this.chart.applyOptions({ handleScroll: onOff, handleScale: onOff })
    if (onOff && this.drawings.temp) { this.drawings.temp = null; this.drawings.update() }
  }
  setDrawingItems(items: Drawing[]) { this.drawings.setItems(items) }

  // ---------- countdown to the forming bar's close ----------
  /** Seconds left, or -1: only charts drawn in time, out of replay, while the last bar is forming. Crypto: every
   *  timeframe; forex: intraday only; stocks, indices and the rest: up to 30 minutes (sessions not known here). */
  private secondsToClose() {
    if (this.replay || !this.bars.length) return -1
    const type = this.cfg.type
    if (PRICE_ONLY.includes(type) || type === 'range') return -1
    const sec = tfSeconds(this.cfg.tf)
    const kind = kindOf(this.cfg.symbol)
    if (kind === 'fx' && !isIntraday(this.cfg.tf)) return -1
    if (kind !== 'crypto' && kind !== 'fx' && sec > 1800) return -1
    const start = this.bars[this.bars.length - 1].time
    let end = start + sec
    try {
      let t = end
      for (let i = 0; i < 4 && bucketStart(t, this.cfg.tf) === bucketStart(start, this.cfg.tf); ++i) t += 86400
      end = bucketStart(t, this.cfg.tf)
    } catch { /* plain length */ }
    const now = Math.floor(Date.now() / 1000)
    if (now < start || now >= end) return -1
    return end - now
  }
  countdownText(): string {
    if (this.app.settings.countdown === false) return ''
    const s = this.secondsToClose()
    if (s < 0) return ''
    if (s >= 86400) return trc('%1d %2h', "days and hours to the bar's close", Math.floor(s / 86400), String(Math.floor((s % 86400) / 3600)).padStart(2, '0'))
    const hh = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60
    const two = (k: number) => String(k).padStart(2, '0')
    return hh ? `${two(hh)}:${two(m)}:${two(x)}` : `${two(m)}:${two(x)}`
  }
  /** Each second while visible (the app's timer). */
  tick() { if (this.visible && this.app.settings.countdown !== false) this.countdown.update() }

  // ---------- live updates (dw-charts pushes 'charts.live'; a socket for Binance, polling otherwise) ----------
  startLive() {
    this.stopLive()
    if (this.replay || !this.bars.length) return
    if (!this.visible) { if (!this.liveStoppedAt) this.liveStoppedAt = Date.now(); return }
    this.liveStoppedAt = 0
    this.liveOff = on<{ id: string; bars: Bar[] }>('charts.live', (e) => { if (e.id === this.id) this.merge(e.bars) })
    this.liveRunning = true
    api.liveStart(this.id, this.cfg.symbol, this.cfg.tf, this.provider).catch(() => {})
  }
  stopLive() {
    this.liveOff?.(); this.liveOff = null
    if (this.liveRunning) { this.liveRunning = false; api.liveStop(this.id).catch(() => {}) }
  }
  merge(newBars: Bar[]) {
    if (!this.bars.length || this.replay) return
    // a hole between the loaded bars and the live ones: reload rather than draw across it (once per hole)
    for (const b of newBars) {
      const lastT = this.bars[this.bars.length - 1].time
      if (b.time <= lastT) continue
      if (b.time - lastT > 1.5 * tfSeconds(this.cfg.tf) && b.time !== this.gapReloadBar) { this.gapReloadBar = b.time; void this.load({ keepView: true }); return }
      break
    }
    let changed = false, same = false, first = this.bars.length
    for (const b of newBars) {
      const last = this.bars[this.bars.length - 1]
      if (b.time === last.time) {
        // a poll or a quiet socket repeats the forming bar as it was: nothing to draw or compute again
        if (b.open === last.open && b.high === last.high && b.low === last.low && b.close === last.close && b.volume === last.volume) { same = true; continue }
        this.bars[this.bars.length - 1] = b; first = Math.min(first, this.bars.length - 1); changed = true
      } else if (b.time > last.time) { first = Math.min(first, this.bars.length); this.bars.push(b); changed = true }
    }
    const last = this.bars[this.bars.length - 1]
    if (!changed) { if (same) this.app.onPrice(this.cfg.symbol, last.close); return }
    this.app.onPrice(this.cfg.symbol, last.close)
    const simple = SIMPLE.includes(this.cfg.type)
    if (simple) {
      this.shown = this.cfg.type === 'footprint' ? this.flow.footprintBars(this.bars) : this.bars
      const from = Math.min(first, this.times.length)
      this.times.length = from
      for (let i = from; i < this.shown.length; i++) {
        this.times.push(this.toChart(this.shown[i].time))
        this.main.update(this.pointFor(this.shown[i], i))
        this.volume?.update(this.volPoint(this.shown[i]))
      }
      this.nav.schedule()
    }
    const now = Date.now()
    if (now - this.mtfCheckedAt > 60000) {
      this.mtfCheckedAt = now
      for (const [tf, hh] of Object.entries(this.mtf)) if (now - hh.at > 60000) { delete this.mtf[tf]; void this.loadMtf(tf) }
    }
    if (simple && now - this.lastFull > 1500) {
      this.lastFull = now
      void this.renderIndicators(); this.updateLegend(this.hoverIndex)
    } else if (!simple && !this.fullTimer) {
      // a transformed type (Renko, Kagi, Heikin Ashi…) is built again with its indicators: once a second at most, the
      // last tick always drawn (a busy market sends several a second)
      this.fullTimer = window.setTimeout(() => {
        this.fullTimer = 0
        if (this.destroyed) return
        this.lastFull = Date.now()
        void this.render(false)
      }, Math.max(0, this.lastFull + 1000 - now))
    }
    this.flow.onLive()
  }

  /** New OHLC for the same bars (the footprint's trade-made candles): the main series again, the view stays. */
  refreshShown(bars: Bar[]) {
    if (bars.length !== this.shown.length || !this.main) { void this.render(false); return }
    const range = this.chart.timeScale().getVisibleLogicalRange()
    this.shown = bars
    this.main.setData(bars.map((b, i) => this.pointFor(b, i)))
    this.volume?.setData(bars.map((b) => this.volPoint(b)))
    if (range) this.chart.timeScale().setVisibleLogicalRange(range)
    this.nav.schedule()
  }

  /** The page shown or hidden (Deepwater pauses hidden pages): live feed, replay timer and order flow follow. */
  setVisible(on: boolean) {
    if (on === this.visible) return
    this.visible = on
    if (!on) {
      if (this.bars.length && !this.replay && !this.liveStoppedAt) this.liveStoppedAt = Date.now()
      this.stopLive()
      clearInterval(this.replayTimer)
      this.flow.pause(true)
      return
    }
    this.flow.pause(false)
    if (this.bars.length && !this.replay) {
      const stopped = this.liveStoppedAt
      this.liveStoppedAt = 0
      // a bar that closed meanwhile was never merged (a socket only sends the forming bar): reload, keeping the view
      const sec = tfSeconds(this.cfg.tf)
      const closed = stopped && this.bars.length && Date.now() / 1000 >= this.bars[this.bars.length - 1].time + sec
      if (closed) void this.load({ keepView: true })
      else this.startLive()
    } else if (!this.bars.length && this.loadFailed) void this.load({ keepView: true })
    if (this.replay?.playing) this.replayTimer = window.setInterval(() => this.replayStep(1), 1000 / this.replay.speed)
  }

  // ---------- bar replay ----------
  startReplay(index: number) {
    this.stopLive()
    if (!this.bars.length) return
    if (!this.replay) this.replayStartedAt = Date.now()
    this.replay = { index: Math.max(1, Math.min(index, this.bars.length - 1)), playing: false, speed: 2 }
    clearInterval(this.replayTimer)
    let bar = this.el.querySelector<HTMLElement>('.replay-bar')
    if (bar?.classList.contains('follower')) { bar.remove(); bar = null }
    // "Jump to…" while playing: the new replay starts paused
    const play = bar?.querySelector('[data-r="play"]')
    if (play) play.innerHTML = '&#9654;'
    if (!bar) {
      bar = document.createElement('div')
      bar.className = 'replay-bar'
      bar.innerHTML = `<span class="hint">${esc(tr('Replay'))}</span>
        <button data-r="back" title="${esc(tr('Step back'))}">&#9664;&#9664;</button>
        <button data-r="play" title="${esc(tr('Play / pause'))}">&#9654;</button>
        <button data-r="fwd" title="${esc(tr('Step forward'))}">&#9654;&#9654;</button>
        <select data-r="speed" title="${esc(tr('Speed'))}"><option value="0.5">0.5x</option><option value="1">1x</option><option value="2" selected>2x</option><option value="5">5x</option><option value="10">10x</option></select>
        <button data-r="pick" title="${esc(tr('Pick a new start bar'))}">${esc(tr('Jump to…'))}</button>
        ${this.app.panes.length > 1 ? `<label class="hint" title="${esc(tr('Replay every chart in the layout to the same moment'))}"><input type="checkbox" data-r="sync" ${this.app.settings.syncReplay ? 'checked' : ''}> ${esc(tr('All charts'))}</label>` : ''}
        <button data-r="exit" title="${esc(tr('Back to live'))}">${esc(tr('Exit'))}</button>`
      this.el.querySelector('.chart-box')!.appendChild(bar)
      bar.addEventListener('click', (e) => {
        const r = (e.target as HTMLElement).closest<HTMLElement>('[data-r]')?.dataset.r
        if (r === 'back') this.replayStep(-1)
        if (r === 'fwd') this.replayStep(1)
        if (r === 'play') this.toggleReplay()
        if (r === 'pick') this.app.setTool('replay-pick')
        if (r === 'exit') this.stopReplay()
      })
      const sync = bar.querySelector<HTMLInputElement>('[data-r="sync"]')
      if (sync) sync.onchange = () => {
        this.app.settings.syncReplay = sync.checked
        this.app.persist()
        if (sync.checked) this.app.onReplayStart(this)
        else this.app.onReplayStop(this)
      }
      bar.querySelector<HTMLSelectElement>('[data-r="speed"]')!.onchange = (e) => {
        if (!this.replay) return
        this.replay.speed = Number((e.target as HTMLSelectElement).value)
        if (this.replay.playing) { this.toggleReplay(); this.toggleReplay() }
      }
    }
    void this.render(false)
    this.app.onReplayStart(this)
  }
  /** Follow another chart's replay: show only the bars that had finished by `endTime`. */
  replayTo(endTime: number) {
    const sec = tfSeconds(this.cfg.tf)
    let i = this.bars.length - 1
    while (i > 0 && this.bars[i].time + sec > endTime) i--
    if (!this.replay) {
      this.stopLive()
      this.replayStartedAt = Date.now()
      this.replay = { index: i, playing: false, speed: 2, follower: true }
      this.el.querySelector('.replay-bar')?.remove()
      const tag = document.createElement('div')
      tag.className = 'replay-bar follower'
      tag.innerHTML = `<span class="hint">${esc(tr('Synced replay'))}</span>`
      this.el.querySelector('.chart-box')!.appendChild(tag)
    } else this.replay.index = i
    void this.render(false)
  }
  replayStep(dir: number) {
    if (!this.replay) return
    const next = this.replay.index + dir
    if (next < 1 || next >= this.bars.length) { if (this.replay.playing) this.toggleReplay(); return }
    this.replay.index = next
    void this.render(false)
    this.app.onReplayBar(this, this.bars[next])
  }
  toggleReplay() {
    if (!this.replay) return
    this.replay.playing = !this.replay.playing
    clearInterval(this.replayTimer)
    if (this.replay.playing && this.visible) this.replayTimer = window.setInterval(() => this.replayStep(1), 1000 / this.replay.speed)
    const btn = this.el.querySelector('[data-r="play"]')
    if (btn) btn.innerHTML = this.replay.playing ? '&#10074;&#10074;' : '&#9654;'
  }
  stopReplay() {
    clearInterval(this.replayTimer)
    const wasFollower = this.replay?.follower
    this.replay = null
    this.el.querySelector('.replay-bar')?.remove()
    // live bars were not merged during the replay: when a bar closed meanwhile, reload (or a hole stays in the chart)
    const closed = this.bars.length > 0 && this.barClosedSince(this.replayStartedAt)
    this.replayStartedAt = 0
    if (closed) void this.load()
    else {
      void this.render(true)
      this.startLive()
    }
    if (!wasFollower) this.app.onReplayStop(this)
  }

  /** A bar of the chart's timeframe closed since `sinceMs`. */
  private barClosedSince(sinceMs: number) {
    if (!sinceMs) return false
    const now = Date.now()
    try { return bucketStart(Math.floor(sinceMs / 1000), this.cfg.tf) !== bucketStart(Math.floor(now / 1000), this.cfg.tf) } catch { return now - sinceMs > tfSeconds(this.cfg.tf) * 1000 }
  }

  // ---------- export ----------
  screenshot(): HTMLCanvasElement {
    const canvas = this.chart.takeScreenshot()
    const ctx = canvas.getContext('2d')!
    ctx.font = `600 14px Inter, system-ui, sans-serif`
    ctx.fillStyle = v().text
    ctx.fillText(`${ticker(this.cfg.symbol)} · ${this.cfg.tf}`, 12, 22)
    return canvas
  }

  destroy() {
    this.destroyed = true
    this.sizeObs?.disconnect()
    clearTimeout(this.retryTimer)
    clearTimeout(this.fullTimer)
    this.stopLive()
    clearInterval(this.replayTimer)
    this.flow.destroy()
    this.nav.destroy()
    this.chart.remove()
    this.el.remove()
  }
}

/** The market kind of a symbol (charts::data::kindOf): crypto, fx, or anything else. */
export function kindOf(symbol: string): string {
  const ex = exchange(symbol)
  return ['BINANCE', 'COINBASE', 'KRAKEN'].includes(ex) ? 'crypto' : ex === 'FX' ? 'fx' : ex === 'US' ? 'stock' : 'global'
}
