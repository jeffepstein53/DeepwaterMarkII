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
import { v, MONO } from './style'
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
    const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(bg)
    const lum = m ? (0.299 * parseInt(m[1], 16) + 0.587 * parseInt(m[2], 16) + 0.114 * parseInt(m[3], 16)) / 255 : 0
    return [bg, lum > 0.62 ? '#000000' : '#ffffff']   // fmt::textOn: black on a light label, white on a dark one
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
  private vpPrims: VolumeProfile[] = []
  private compareSeries = new Map<string, ISeriesApi<SeriesType>>()
  private compareData: Record<string, Bar[]> = {}
  private mtf: Record<string, { bars?: Bar[]; error?: string; at: number }> = {}
  private mtfLoading: Record<string, boolean> = {}
  private loadToken = 0
  private renderSeq = 0
  private indSeq = 0
  private hoverIndex = -1
  private barColorAt = new Map<number, string>()
  private kagiColors: string[] = []
  private countdown: Countdown
  private liveOff: (() => void) | null = null
  private liveRunning = false
  private liveStoppedAt = 0
  private gapReloadBar = 0
  private lastFull = 0
  private mtfCheckedAt = 0
  private replayTimer = 0
  private visible = true
  private loadFailed = false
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
    this.nav = new Navigator(el.querySelector('.nav')!, this.chart, () => this.shown.map((b) => b.close), FRESH_PAD)
    el.addEventListener('mousedown', () => app.setActive(this), true)
    el.addEventListener('touchstart', () => app.setActive(this), { capture: true, passive: true })
    this.bindLegend()
  }

  // ---------- chart style (settings › chart style): absent keys follow the theme ----------
  private style() { return (this.app.settings.chartStyle || {}) as Record<string, any> }
  private sc(key: string, theme: string) { const c = this.style()[key]; return typeof c === 'string' && c ? c : theme }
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
    const fade = (c: string) => { const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(c); if (!m) return c; const a = m[2] ? parseInt(m[2], 16) / 255 : 1; return `rgba(${parseInt(m[1].slice(0, 2), 16)},${parseInt(m[1].slice(2, 4), 16)},${parseInt(m[1].slice(4, 6), 16)},${(a * 0.45).toFixed(3)})` }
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
  logicalOf(utc: number): number | null {
    const T = this.times, t = utc + this.shift, n = T.length
    if (!n) return null
    if (t <= T[0]) return (t - T[0]) / this.step
    if (t >= T[n - 1]) return n - 1 + (t - T[n - 1]) / this.step
    let lo = 0, hi = n - 1
    while (hi - lo > 1) { const m = (lo + hi) >> 1; if (T[m] <= t) lo = m; else hi = m }
    return lo + (t - T[lo]) / (T[hi] - T[lo])
  }
  timeOfLogical(l: number): number | null {
    const T = this.times, n = T.length
    if (!n) return null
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
    this.showMsg(tr('Loading %1…', ticker(this.cfg.symbol)))
    try {
      const limit = this.app.settings.bars || 3000
      const r = await api.candles(this.cfg.symbol, this.cfg.tf, limit)
      if (token !== this.loadToken || this.destroyed) return
      this.cfg.symbol = r.symbol
      this.provider = r.provider
      this.notes = r.notes || []
      this.bars = r.candles
      this.mtf = {}
      this.mtfLoading = {}
      this.loadFailed = false
      if (this.replay) { clearInterval(this.replayTimer); this.replay = null }
      this.el.querySelector('.replay-bar')?.remove()
      this.drawings.setItems(this.app.getDrawings(r.symbol))
      this.showMsg(this.bars.length ? '' : tr('No data for this symbol and timeframe.'))
      await this.loadCompare()
      if (token !== this.loadToken || this.destroyed) return
      await this.render(!keepView)
      this.flow.onLoad()
      this.startLive()
      this.app.onPaneLoaded(this)
    } catch (e: any) {
      if (token !== this.loadToken || this.destroyed) return
      this.bars = []
      this.loadFailed = true
      await this.render(true)
      this.showMsg(tr("Couldn't load %1 on %2.\n%3", this.cfg.symbol, this.cfg.tf, tx(String(e?.message ?? e))))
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
    const atEnd = prevRange && this.shown.length && prevRange.to >= this.shown.length - 3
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
    const n = shown.length
    if (resetView && n) {
      const fresh = () => ts.setVisibleLogicalRange({ from: Math.max(0, n - FRESH_BARS), to: n + FRESH_PAD - 1 } as LogicalRange)
      fresh()
      if (!ts.width()) {   // not laid out yet (a page shown later, a phone's hidden pane): the fresh view once it has a size
        const ro = new ResizeObserver(() => { if (ts.width()) { ro.disconnect(); if (this.shown.length === n) fresh() } })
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
    for (const s of this.compareSeries.values()) this.chart.removeSeries(s)
    this.compareSeries.clear()
    const palette = ['#ff9800', '#e91e63', '#00bcd4', '#8bc34a', '#9c27b0']
    this.cfg.compare.forEach((sym, k) => {
      const lastT = this.shown.at(-1)?.time ?? Infinity
      const data = (this.compareData?.[sym] || []).filter((b) => !this.replay || b.time <= lastT)
      const s = this.chart.addSeries(LineSeries, { color: palette[k % palette.length], lineWidth: 2, priceLineVisible: false, title: ticker(sym) })
      s.setData(data.map((b) => ({ time: this.toChart(b.time) as Time, value: b.close })))
      this.compareSeries.set(sym, s)
    })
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
        jobs.push(api.computeMany(plain.map((x) => ({ key: x.uid, id: x.id, params: x.params || {} })), { bars }, opts).then((r) => { Object.assign(out, r) }, (e) => {
          for (const x of plain) out[x.uid] = { error: String(e?.message ?? e) }
        }))
      }
      await Promise.all(jobs)
    }
    return out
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
    for (const list of this.indSeries.values()) for (const s of list) { try { this.chart.removeSeries(s) } catch { /* gone */ } }
    this.indSeries.clear()
    for (const vp of this.vpPrims) { try { this.main.detachPrimitive(vp) } catch { /* gone */ } }
    this.vpPrims = []
    while (this.chart.panes().length > 1) this.chart.removePane(this.chart.panes().length - 1)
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
    this.flow.beginIndicators()
    for (const ind of ordered) {
      const def = BY_ID[ind.id]
      if (!def) continue
      const res = results[ind.uid] || {}
      if (ind.hidden || !n) continue
      if (res.markers && !ind.tf) markers.push(...res.markers)
      if (Array.isArray(res.barColors) && !ind.tf) res.barColors.forEach((c, i) => { if (c && i < n) barColorAt.set(bars[i].time, c) })
      if (res.volumeProfile) { const vp = new VolumeProfile(this, res.volumeProfile); this.main.attachPrimitive(vp); this.vpPrims.push(vp) }
      if (res.sessionProfile) {
        const sp = new SessionVolumeProfile(this, res.sessionProfile)
        sp.keyOf = periodKey
        sp.tfSeconds = tfSeconds(this.cfg.tf)
        this.main.attachPrimitive(sp); this.vpPrims.push(sp)
      }
      this.flow.indicator(ind, def, res)
      const outs = def.outputs.filter((o) => Array.isArray(res[o.key]))
      if (!outs.length) continue
      const src = String(ind.params?.source || '')
      const parentPane = src.startsWith('ind:') ? paneOf[src.split(':')[1]] : undefined
      const pane = parentPane !== undefined ? parentPane : def.overlay ? 0 : ++paneIdx
      paneOf[ind.uid] = pane
      const list: ISeriesApi<SeriesType>[] = []
      for (const out of outs) {
        const color = ind.colors?.[out.key] || out.color || ACCENT
        const opts: any = {
          ...(def.noAutoscale ? { autoscaleInfoProvider: () => null } : {}),
          ...(def.volumeFormat ? { priceFormat: { type: 'volume' } } : {}),
          color, priceLineVisible: false, lastValueVisible: pane > 0, crosshairMarkerVisible: false, title: '',
        }
        const s = out.kind === 'histogram'
          ? this.chart.addSeries(HistogramSeries, opts, pane)
          : this.chart.addSeries(LineSeries, { ...opts, lineWidth: out.lineWidth || 1, ...(out.dots ? { lineVisible: false, pointMarkersVisible: true, pointMarkersRadius: 1.5 } : {}) }, pane)
        const vals = res[out.key]
        s.setData((out.kind === 'histogram' ? histData(vals, res.colors, timeAt, n) : lineData(vals, res.breaks, timeAt, n, res.seriesColors?.[out.key])) as any)
        list.push(s)
      }
      if (parentPane === undefined)
        for (const lv of def.levels || []) list[0].createPriceLine({ price: lv, color: v().muted, lineWidth: 1, lineStyle: LineStyle.Dashed, axisLabelVisible: false, title: '' })
      this.indSeries.set(ind.uid, list)
    }
    this.flow.endIndicators()
    // candle colours from indicators (Pine's barcolor), only on charts drawn from the real bars
    const recolor = ['candles', 'hollow', 'bars'].includes(this.cfg.type) ? barColorAt : new Map<number, string>()
    if (recolor.size || this.barColorAt.size) {
      this.barColorAt = recolor
      this.main.setData(bars.map((b, i) => this.pointFor(b, i)))
    }
    this.chart.panes().forEach((p, i) => p.setStretchFactor(i === 0 ? 1 : 0.28))
    const lastT = this.times[this.times.length - 1]
    const all = [...markers, ...this.extraMarkers]
      .map((m) => ({ ...m, time: this.toChart(m.time) }))
      .filter((m) => !this.replay || m.time <= lastT)
    all.sort((x, y) => x.time - y.time)
    this.markers.setMarkers(all)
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
      return v0 ? new Date(v0 * 1000).toLocaleDateString('en-US', { day: 'numeric', month: 'short', year: 'numeric' }) : tr('pick a bar')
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
    const i = p.logical != null && p.point ? Math.max(0, Math.min(this.shown.length - 1, Math.round(p.logical))) : -1
    this.hoverIndex = i
    this.updateLegend(i)
    this.flow.onCrosshair(p)
    if (this.app.settings.syncCrosshair && p.time && p.point && p.logical != null) this.app.syncCrosshair(this, p.logical)
  }
  setCrosshairAtLogical(l: number) {
    const i = Math.max(0, Math.min(this.shown.length - 1, Math.round(l)))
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
      html += `<span class="ohlc" style="color:${col}"><span><b>O</b>${fmtPrice(b.open)}</span><span><b>H</b>${fmtPrice(b.high)}</span><span><b>L</b>${fmtPrice(b.low)}</span><span><b>C</b>${fmtPrice(b.close)}</span><span>${fmtPct(chg)}</span></span>`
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
          return Number.isFinite(val) ? `<span style="color:${ind.colors?.[o.key] || o.color}">${fmtPrice(val)}</span>` : ''
        }).join(' ')
      html += `<div class="row ind" data-uid="${ind.uid}" style="${ind.hidden ? 'opacity:.45' : ''}"><span class="name">${esc(shortName(tr(def.name)))} ${esc(params)}</span><span class="vals">${vals}</span><span class="acts"><button data-act="settings" title="${esc(tr('Settings'))}">${svg(ICON.legendGear)}</button><button data-act="hide" title="${esc(tr('Show/hide'))}">${svg(ICON.eye)}</button><button data-act="remove" title="${esc(tr('Remove'))}">${svg(ICON.close)}</button></span></div>`
    }
    for (const note of [...(this.notes || []), ...this.flow.notes()]) html += `<div class="row note">${esc(tx(note))}</div>`
    this.legendEl.innerHTML = html
  }
  private bindLegend() {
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
      if (item.type === 'text') {
        const symbol = this.cfg.symbol
        const text = await this.app.prompt(tr('Note text:'))
        if (this.destroyed || this.cfg.symbol !== symbol || !text) { d.update(); this.app.setTool('cursor'); return }
        item.text = text
      }
      d.items.push(item)
      d.selected = item
      this.app.saveDrawings(this.cfg.symbol, d.items)
      if (!this.app.settings.stayInDrawMode) this.app.setTool('cursor')
    }
    d.update()
  }
  deleteSelectedDrawing() {
    const d = this.drawings
    if (!d.selected) return false
    d.items = d.items.filter((x) => x !== d.selected)
    d.selected = null
    d.update()
    this.app.saveDrawings(this.cfg.symbol, d.items)
    return true
  }
  clearDrawings() {
    this.drawings.items = []
    this.drawings.selected = null
    this.drawings.temp = null
    this.drawings.update()
    this.app.saveDrawings(this.cfg.symbol, [])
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
    let changed = false, first = this.bars.length
    for (const b of newBars) {
      const last = this.bars[this.bars.length - 1]
      if (b.time === last.time) { this.bars[this.bars.length - 1] = b; first = Math.min(first, this.bars.length - 1); changed = true }
      else if (b.time > last.time) { first = Math.min(first, this.bars.length); this.bars.push(b); changed = true }
    }
    if (!changed) return
    const last = this.bars[this.bars.length - 1]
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
    if (!simple || now - this.lastFull > 1500) {
      this.lastFull = now
      if (simple) { void this.renderIndicators(); this.updateLegend(this.hoverIndex) }
      else void this.render(false)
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
    this.replay = { index: Math.max(1, Math.min(index, this.bars.length - 1)), playing: false, speed: 2 }
    let bar = this.el.querySelector<HTMLElement>('.replay-bar')
    if (bar?.classList.contains('follower')) { bar.remove(); bar = null }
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
    void this.render(true)
    this.startLive()
    if (!wasFollower) this.app.onReplayStop(this)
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
