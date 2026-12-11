// Price chart of the instrument sheet (the Qt app's watch::CandleChart, which stands in for the reference's TradingView
// embed): toolbar (timeframes, chart types, compare, indicators, snapshot), drawing bar (crosshair, trend line, fib,
// pattern, position, brush, text, emoji, measure, zoom, magnet), candles / bars / hollow / line / area / Heikin Ashi,
// price and time axes with crosshair labels, OHLC legend, ranges 1D…All, live clock, % / log / auto scale.
// Data: candles.get (Yahoo); the last bar follows the live quote.
import { useEffect, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { candles, type Bar } from '../../../api/market'
import { useQuotes } from '../../../core/quotes'
import { useInterval } from '../../../core/page'
import { locale } from '../../../core/i18n'
import { pct, num, priceDecimals } from '../../../core/format'
import { M, sans, adv, text, textIn, fill, rrect, line, ellipse, poly, brackets, niceTicks, elide, alpha, lighter, AL, R, inR, tc, type Rect, type G } from '../kit/qp'
import { drawFlag, useImages } from '../kit/images'
import { PopupMenu, Prompt, type MenuItem } from '../kit/Menu'
import { find, wt, currencyName, drawIcon, iconWidth, col, display } from './common'
import { aggregate, sma, ema } from './calc'

const kBg = () => M('#0a0a0a'), kBar = () => M('#000000'), kGap = () => M('#1c1e21'), kText = () => M('#d1d4dc'), kDim = () => M('#787b86')
const kActive = () => M('#2a2e39'), kGrid = () => M('#16171a'), kLabel = () => M('#363a45'), kFrame = () => M('#2c2c1b'), kSkel = () => M('#141414'), kCmp = () => M('#f7a21b')
const FAV_TF = ['1m', '30m', '1h', '4h'], ALL_TF = ['1m', '5m', '15m', '30m', '1h', '4h', '1D', '1W', '1M'], RANGES = ['1D', '5D', '1M', '3M', '6M', 'YTD', '1Y', '5Y', 'All']
interface TfDef { iv: string; range: string; sec: number; agg: number }
function tfDef(tf: string): TfDef {
  switch (tf) {
    case '1m': return { iv: '1m', range: '5d', sec: 60, agg: 0 }
    case '5m': return { iv: '5m', range: '1mo', sec: 300, agg: 0 }
    case '15m': return { iv: '15m', range: '1mo', sec: 900, agg: 0 }
    case '30m': return { iv: '30m', range: '1mo', sec: 1800, agg: 0 }
    case '1h': return { iv: '1h', range: '6mo', sec: 3600, agg: 0 }
    case '4h': return { iv: '1h', range: '1y', sec: 14400, agg: 14400 }
    case '1D': return { iv: '1d', range: '5y', sec: 86400, agg: 0 }
    case '1W': return { iv: '1wk', range: 'max', sec: 7 * 86400, agg: 0 }
    default: return { iv: '1mo', range: 'max', sec: 30 * 86400, agg: 0 }
  }
}
const RANGE_TF: Record<string, string> = { '1D': '1m', '5D': '5m', '1M': '30m', '3M': '1h', '6M': '4h', YTD: '1D', '1Y': '1D', '5Y': '1W', All: '1M' }
function rangeStart(r: string, now: number): number {
  const d = new Date(now * 1000)
  const at = (y: number, m: number, dd: number) => Date.UTC(y, m, dd) / 1000
  const addM = (n: number) => { const y = d.getUTCFullYear(), m = d.getUTCMonth() + n; const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate(); return at(y, m, Math.min(d.getUTCDate(), last)) }
  switch (r) {
    case '1D': return now - 86400
    case '5D': return now - 5 * 86400
    case '1M': return addM(-1)
    case '3M': return addM(-3)
    case '6M': return addM(-6)
    case 'YTD': return at(d.getUTCFullYear(), 0, 1)
    case '1Y': return addM(-12)
    case '5Y': return addM(-60)
  }
  return 0
}
const tv = (px: number, w = 400) => sans(px, w)
const TF_NOTE: Record<string, string> = { '1D': 'timeframe: one day', '1W': 'timeframe: one week', '1M': 'timeframe: one month' }
const RANGE_NOTE: Record<string, string> = { '1D': 'range: one day', '5D': 'range: five days', '1Y': 'range: one year', '5Y': 'range: five years', YTD: 'range: year to date', All: 'range: whole history' }
const tfLabel = (tf: string) => (TF_NOTE[tf] ? tc('watch', tf, TF_NOTE[tf]) : tf)
const rangeLabel = (r: string) => (RANGE_NOTE[r] ? tc('watch', r, RANGE_NOTE[r]) : r)

function bucketPhase(b: Bar[], sec: number) {
  if (!b.length || sec <= 0) return 0
  const t = b.length >= 2 ? b[b.length - 2].t : b[b.length - 1].t
  return ((t % sec) + sec) % sec
}
const bucketOf = (t: number, sec: number, ph: number) => t - ((((t - ph) % sec) + sec) % sec)
function foldLivePoint(b: Bar[], sec: number) {
  if (b.length < 2 || sec <= 0 || sec >= 86400) return
  const ph = bucketPhase(b, sec), last = b[b.length - 1], k = bucketOf(last.t, sec, ph)
  if (k === last.t) return
  const prev = b[b.length - 2]
  if (k === prev.t) { prev.h = Math.max(prev.h, last.h); prev.l = Math.min(prev.l, last.l); prev.c = last.c; prev.v += last.v; b.pop() }
  else last.t = k
}
function sessionDay(tz: string, t: number): { y: number; m: number; d: number } {
  try {
    const p = new Intl.DateTimeFormat('en-CA', { timeZone: tz || 'UTC', year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date(t * 1000)).split('-').map(Number)
    return { y: p[0], m: p[1], d: p[2] }
  } catch { const x = new Date(t * 1000); return { y: x.getUTCFullYear(), m: x.getUTCMonth() + 1, d: x.getUTCDate() } }
}
function periodKey(tz: string, t: number, sec: number) {
  const { y, m, d } = sessionDay(tz, t)
  if (sec >= 28 * 86400) return y * 12 + m
  const jd = Math.floor(Date.UTC(y, m - 1, d) / 86400000)
  if (sec >= 7 * 86400) { const dow = (new Date(Date.UTC(y, m - 1, d)).getUTCDay() + 6) % 7; return jd - dow }
  return jd
}
const two = (n: number) => String(n).padStart(2, '0')
const monShort = (d: Date) => new Intl.DateTimeFormat(locale(), { month: 'short' }).format(d)
const dayShort = (d: Date) => new Intl.DateTimeFormat(locale(), { weekday: 'short' }).format(d)

type Kind = 'trend' | 'hline' | 'fib' | 'pattern' | 'position' | 'brush' | 'text' | 'emoji'
interface Drawing { kind: Kind; t: number[]; p: number[]; text?: string }
type Type = 0 | 1 | 2 | 3 | 4 | 5   // Bars, Candles, Hollow, Line, Area, Heikin
type Tool = 'cross' | 'trend' | 'fib' | 'pattern' | 'position' | 'brush' | 'text' | 'emoji' | 'measure' | 'zoom'

export interface ChartApi { hoverAt: (x: number, y: number) => void }
export function CandleChart({ symbol, frozen, onLoaded, apiRef }: { symbol: string; frozen?: boolean; onLoaded: (ok: boolean) => void; apiRef?: (a: ChartApi) => void }) {
  const img = useImages()
  const s = useRef({
    tf: '4h', range: '', bars: [] as Bar[], tz: '', loading: true, error: '', req: 0, type: 1 as Type, tool: 'cross' as Tool,
    log: false, pct: false, auto: true, magnet: false, hide: false, right: 0, barW: 7, lo: 0, hi: 1, pctBase: NaN,
    vol: false, sma20: false, sma50: false, sma200: false, ema21: false, boll: false,
    cmpSym: '', cmp: [] as Bar[], drawings: [] as Drawing[], mouse: { x: -1, y: -1 }, inside: false,
    drag: false, axisDrag: false, dragFrom: { x: 0, y: 0 }, dragRight: 0, dragLo: 0, dragHi: 0,
    placing: false, pending: null as Drawing | null, brushing: false, legendCollapsed: false, legendPill: R(0, 0, 0, 0),
    measuring: false, mFrom: null as { x: number; y: number } | null, mTo: { x: 0, y: 0 }, measureShown: false, hoverHit: '',
    plot: R(0, 0, 0, 0), priceAxis: R(0, 0, 0, 0), timeAxis: R(0, 0, 0, 0), top: R(0, 0, 0, 0), left: R(0, 0, 0, 0), bottom: R(0, 0, 0, 0), clock: R(0, 0, 0, 0),
    hits: [] as { r: Rect; id: string }[], toast: '', heikin: null as Bar[] | null, heikinOf: null as Bar[] | null, ind: new Map<string, number[]>(), indOf: null as Bar[] | null,
    W: 0, H: 0,
  }).current
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[]; pick: (k: string) => void } | null>(null)
  const [prompt, setPrompt] = useState<{ x: number; y: number; done: (v: string | null) => void } | null>(null)
  const [cursor, setCursor] = useState('default')
  const loadedRef = useRef(onLoaded); loadedRef.current = onLoaded
  const cv = useCanvas((g, w, h) => paint(g, w, h), [img])
  // fingers (Qt: the touch's mouse events): a sideways drag on the chart is the mouse's, a vertical swipe scrolls the
  // page, two fingers pinch to zoom (wheel steps)
  useFingerMouse(cv, { pan: 'y', pinch: true })
  const repaint = () => cv.repaint()
  const quotes = useQuotes(symbol ? [symbol] : [])

  // ------------------------------------------------------------------ data
  const load = (range = '') => {
    if (!symbol) return
    s.loading = true; s.error = ''; repaint()
    const req = ++s.req, d = tfDef(s.tf)
    candles(symbol, d.iv, d.range).then((ser) => {
      if (req !== s.req) return
      s.loading = false
      if (ser.error || !ser.bars.length) { s.error = ser.error || wt('No data'); s.bars = []; repaint(); loadedRef.current(false); return }
      let b = ser.bars.map((x) => ({ ...x }))
      b = d.agg ? aggregate(b, d.agg) : b
      if (!d.agg) foldLivePoint(b, d.sec)
      s.bars = b; s.tz = ser.timezone; s.range = range
      fitInitial()
      if (s.cmpSym) loadCompare(s.cmpSym)
      repaint(); loadedRef.current(true)
    }).catch((e) => { if (req === s.req) { s.loading = false; s.error = String(e?.message ?? e); repaint(); loadedRef.current(false) } })
  }
  const loadCompare = (sym: string) => {
    s.cmpSym = sym; s.cmp = []
    const d = tfDef(s.tf), req = s.req
    candles(sym, d.iv, d.range).then((ser) => {
      if (req !== s.req || sym !== s.cmpSym) return
      let b = !ser.error ? ser.bars.map((x) => ({ ...x })) : []
      b = d.agg ? aggregate(b, d.agg) : b
      if (!d.agg) foldLivePoint(b, d.sec)
      s.cmp = b; repaint()
    }).catch(() => {})
  }
  useEffect(() => {
    s.bars = []; s.cmp = []; s.cmpSym = ''; s.drawings = []; s.error = ''; s.range = ''; s.auto = true
    s.placing = false; s.brushing = false; s.pending = null; s.measuring = false; s.measureShown = false; s.mFrom = null
    if (frozen) { s.req++; s.loading = true; repaint(); return }
    load()
  }, [symbol, frozen])
  useEffect(() => { apiRef?.({ hoverAt: (x, y) => { s.mouse = { x, y }; s.inside = true; repaint() } }) })

  // live last bar
  const q = quotes.get(symbol.toUpperCase())
  useEffect(() => {
    if (!q || q.price == null || !Number.isFinite(q.price) || s.loading || !s.bars.length) return
    const d = tfDef(s.tf), last = s.bars[s.bars.length - 1], t = q.time, intraday = d.sec < 86400
    const following = s.right >= s.bars.length - 1.5
    let next = false, stamp = t
    if (intraday) { const ph = bucketPhase(s.bars, d.sec); stamp = bucketOf(t, d.sec, ph); next = stamp > bucketOf(last.t, d.sec, ph) }
    else next = periodKey(s.tz, t, d.sec) > periodKey(s.tz, last.t, d.sec)
    if (next) { s.bars = [...s.bars, { t: stamp, o: q.price, h: q.price, l: q.price, c: q.price, v: 0 }]; if (following) s.right += 1 }
    else if (t >= last.t) { last.c = q.price; last.h = Math.max(last.h, q.price); last.l = Math.min(last.l, q.price); s.bars = [...s.bars] }
    else return
    if (s.auto) autoScale()
    repaint()
  }, [q?.price, q?.time])
  useInterval(() => repaint(), 1000)

  // ------------------------------------------------------------------ view
  const layout = (w: number, h: number) => {
    const tb = w < 560 ? 90 : 45, top = tb + 5
    s.top = R(1, 1, w - 2, tb); s.left = R(1, top, 57, h - top - 1); s.bottom = R(62, h - 46, w - 63, 45)
    const area = R(62, top, w - 62 - 4, h - top - 50)
    s.priceAxis = R(area.x + area.w - 68, area.y, 68, area.h - 30)
    s.timeAxis = R(area.x, area.y + area.h - 30, area.w, 30)
    s.plot = R(area.x, area.y, area.w - 68, area.h - 30)
    s.clock = R(s.bottom.x + s.bottom.w - 250, s.bottom.y, 240, s.bottom.h)
  }
  const pr = () => s.plot.x + s.plot.w, pb = () => s.plot.y + s.plot.h
  const fitInitial = () => {
    const n = s.bars.length
    if (!n) return
    if (s.range && s.range !== 'All') {
      const from = rangeStart(s.range, s.bars[n - 1].t)
      let i0 = 0; while (i0 < n - 1 && s.bars[i0].t < from) i0++
      const count = Math.max(10, n - i0)
      s.barW = Math.max(0.6, Math.min(40, s.plot.w / (count + 3))); s.right = n - 1 + 3
    } else if (s.range === 'All') { s.barW = Math.max(0.6, Math.min(40, s.plot.w / (n + 3))); s.right = n - 1 + 3 }
    else { s.barW = 7.2; s.right = n - 1 + 8 }
    s.auto = true
    clampView(); autoScale()
  }
  const clampView = () => {
    if (!s.bars.length) return
    const vis = s.plot.w / s.barW
    s.right = Math.max(Math.min(vis * 0.2, s.bars.length - 1), Math.min(s.right, s.bars.length - 1 + vis * 0.8))
  }
  const xOf = (i: number) => pr() - (s.right - i) * s.barW - s.barW / 2
  const idxOf = (x: number) => s.right - (pr() - s.barW / 2 - x) / s.barW
  const toScale = (v: number) => (s.log ? Math.log(Math.max(v, 1e-12)) : v)
  const fromScale = (v: number) => (s.log ? Math.exp(v) : v)
  const yOf = (p: number) => { const top = s.plot.y + 8, bot = pb() - 8; return bot - ((toScale(p) - s.lo) / (s.hi - s.lo)) * (bot - top) }
  const priceOf = (y: number) => { const top = s.plot.y + 8, bot = pb() - 8; return fromScale(s.lo + ((bot - y) / (bot - top)) * (s.hi - s.lo)) }
  const timeOf = (idx: number) => {
    const b = s.bars
    if (!b.length) return 0
    const i = Math.round(idx)
    if (i >= 0 && i < b.length) return b[i].t
    const step = tfDef(s.tf).sec
    return i < 0 ? b[0].t + i * step : b[b.length - 1].t + (i - (b.length - 1)) * step
  }
  const idxOfTime = (t: number) => {
    const b = s.bars
    let lo = 0, hi = b.length
    while (lo < hi) { const m = (lo + hi) >> 1; if (b[m].t < t) lo = m + 1; else hi = m }
    if (lo === b.length) return b.length - 1 + (t - b[b.length - 1].t) / tfDef(s.tf).sec
    return lo
  }
  const shown = (): Bar[] => {
    if (s.type !== 5 || !s.bars.length) return s.bars
    if (s.heikinOf === s.bars && s.heikin) return s.heikin
    const h: Bar[] = []
    s.bars.forEach((b, i) => {
      const c = (b.o + b.h + b.l + b.c) / 4, o = i ? (h[i - 1].o + h[i - 1].c) / 2 : (b.o + b.c) / 2
      h.push({ t: b.t, o, h: Math.max(b.h, o, c), l: Math.min(b.l, o, c), c, v: b.v })
    })
    s.heikin = h; s.heikinOf = s.bars
    return h
  }
  const autoScale = () => {
    if (!s.bars.length) return
    const b = shown()
    const i0 = Math.max(0, Math.floor(idxOf(s.plot.x))), i1 = Math.min(b.length - 1, Math.ceil(s.right))
    let lo = Infinity, hi = -Infinity
    for (let i = i0; i <= i1; i++) { lo = Math.min(lo, toScale(b[i].l)); hi = Math.max(hi, toScale(b[i].h)) }
    if (!Number.isFinite(lo)) { lo = toScale(b[b.length - 1].l); hi = toScale(b[b.length - 1].h) }
    if (hi - lo < 1e-12) { const d = Math.abs(lo) * 0.001 + 1e-9; lo -= d; hi += d }
    const pad = (hi - lo) * 0.08
    s.lo = lo - pad; s.hi = hi + pad
    s.pctBase = i0 < b.length ? b[i0].c : NaN
  }
  const ins = find(symbol)
  const priceText = (p: number) => num(p, ins ? ins.decimals : priceDecimals(p, symbol))
  const timeLabel = (t: number) => {
    const d = new Date(t * 1000), intra = tfDef(s.tf).sec < 86400
    const yy = String(d.getFullYear() % 100).padStart(2, '0')
    return intra ? `${two(d.getDate())} ${monShort(d)} '${yy}   ${two(d.getHours())}:${two(d.getMinutes())}` : `${dayShort(d)} ${two(d.getDate())} ${monShort(d)} '${yy}`
  }
  const indicator = (key: string, f: (b: Bar[]) => number[]) => {
    const b = shown()
    if (s.indOf !== b) { s.ind.clear(); s.indOf = b }
    let v = s.ind.get(key)
    if (!v) { v = f(b); s.ind.set(key, v) }
    return v
  }
  const navButtons = (): { r: Rect; id: string }[] => {
    const m = s.mouse
    if (!s.inside || !s.bars.length || !inR(s.plot, m.x, m.y) || m.y < pb() - 110 || s.drag || s.measuring) return []
    const cy = pb() - 46, cx = s.plot.x + s.plot.w / 2
    return ([[-69, 'nav:out'], [-33, 'nav:in'], [13, 'nav:left'], [49, 'nav:right'], [94, 'nav:reset']] as [number, string][]).map(([dx, id]) => ({ r: R(cx + dx - 14, cy - 14, 28, 28), id }))
  }

  // ------------------------------------------------------------------ painting
  function paint(g: G, w: number, h: number) {
    s.W = w; s.H = h
    layout(w, h)
    if (s.bars.length && s.right === 0) fitInitial()
    g.fillStyle = kBar(); g.fillRect(0, 0, w, h)
    s.hits = []
    const skeleton = !s.bars.length && s.loading
    if (skeleton) paintSkeleton(g, w, h)
    else {
      fill(g, R(0, s.top.y + s.top.h, w, 4), kGap())
      fill(g, R(58, s.left.y, 4, h - s.left.y), kGap())
      fill(g, R(62, s.bottom.y - 4, w - 62, 4), kGap())
      fill(g, R(s.plot.x, s.plot.y, s.plot.w + s.priceAxis.w, s.plot.h + s.timeAxis.h), kBg())
      paintToolbar(g); paintLeftBar(g); paintBottom(g); paintPlot(g)
    }
    g.strokeStyle = kFrame(); g.lineWidth = 1; g.strokeRect(0.5, 0.5, w - 1, h - 1)
    brackets(g, R(-1, -1, w + 2, h + 2), M('#6b5f2a'), 5, true, true, true, true)
    paintOverlay(g)
  }
  function paintSkeleton(g: G, w: number, h: number) {
    fill(g, R(0, 0, w, h), M('#070707')); fill(g, R(14, 15, 136, 10), M('#1a1a1a'))
    const hts = [.42, .66, .60, .40, .67, .63, .40, .67, .63, .42, .67, .63, .42, .68, .64, .43, .68, .64, .45, .70, .64, .46, .71, .72, .50, .72, .45]
    const top = 60, bot = h - 14, ww = w - 28, n = 28, pitch = ww / n, bw = pitch * 0.84
    for (let i = 0; i < n; i++) { const hh = (bot - top) * hts[i % 27]; fill(g, R(14 + i * pitch, bot - hh, bw, hh), kSkel()) }
  }
  function paintToolbar(g: G) {
    const twoRows = s.top.h > 60
    const cy0 = twoRows ? s.top.y + 22.5 : s.top.y + s.top.h / 2
    let cy = cy0, x = 10
    const f = tv(15, 500)
    const button = (id: string, w: number, active: boolean) => {
      const r = R(x, cy - 16, w, 32)
      if (active) { rrect(g, r.x, r.y, r.w, r.h, 4); g.fillStyle = kActive(); g.fill() }
      s.hits.push({ r, id }); x += w + 2
      return r
    }
    for (const tf of FAV_TF) { const r = button('tf:' + tf, adv(f, tfLabel(tf)) + 14, tf === s.tf); textIn(g, f, tf === s.tf ? M('#ffffff') : kText(), r, AL.C, tfLabel(tf)) }
    if (!FAV_TF.includes(s.tf)) { const r = button('tf:' + s.tf, adv(f, tfLabel(s.tf)) + 14, true); textIn(g, f, M('#ffffff'), r, AL.C, tfLabel(s.tf)) }
    const pen = (c = kText(), lw = 1.5) => { g.strokeStyle = c; g.lineWidth = lw; g.lineCap = 'butt' }
    const seg = (pts: number[][], cx: number, cyy: number) => { g.beginPath(); for (const [a, b, c2, d] of pts) { g.moveTo(cx + a, cyy + b); g.lineTo(cx + c2, cyy + d) } g.stroke() }
    const chevron = (id: string) => { const r = button(id, 22, false); pen(kText(), 1.4); const c = [r.x + r.w / 2, r.y + r.h / 2]; seg([[-4, -2, 0, 2], [0, 2, 4, -2]], c[0], c[1]) }
    const sep = () => { fill(g, R(x + 7, cy - 13, 1, 26), M('#2a2e39')); x += 16 }
    chevron('tfmenu'); sep()
    {
      let r = button('type:bars', 36, s.type === 0); let cx = r.x + r.w / 2, c2 = r.y + r.h / 2
      pen(); seg([[-4, -8, -4, 7], [-8, -4, -4, -4], [-4, 3, -1, 3], [4, -6, 4, 9], [1, 5, 4, 5], [4, -2, 8, -2]], cx, c2)
      r = button('type:candles', 36, s.type === 1 || s.type === 2 || s.type === 5); cx = r.x + r.w / 2; c2 = r.y + r.h / 2
      pen(); seg([[-4, -9, -4, 9], [5, -9, 5, 9]], cx, c2)
      g.fillStyle = s.type === 1 || s.type === 2 || s.type === 5 ? kActive() : kBg()
      g.fillRect(cx - 7, c2 - 5, 6, 10); g.strokeRect(cx - 7, c2 - 5, 6, 10); g.fillRect(cx + 2, c2 - 4, 6, 7); g.strokeRect(cx + 2, c2 - 4, 6, 7)
      r = button('type:area', 36, s.type === 4 || s.type === 3); cx = r.x + r.w / 2; c2 = r.y + r.h / 2
      poly(g, [[cx - 12, c2 + 8], [cx - 12, c2 + 3], [cx - 5, c2 - 3], [cx, c2 + 1], [cx + 11, c2 - 8], [cx + 11, c2 + 8]])
      g.save(); g.clip(); pen(kText(), 1); g.beginPath()
      for (let k = -24; k < 24; k += 4) { g.moveTo(cx + k, c2 + 10); g.lineTo(cx + k + 20, c2 - 10) }
      g.stroke(); g.restore()
      poly(g, [[cx - 12, c2 + 8], [cx - 12, c2 + 3], [cx - 5, c2 - 3], [cx, c2 + 1], [cx + 11, c2 - 8], [cx + 11, c2 + 8]]); pen(); g.stroke()
    }
    chevron('typemenu')
    if (twoRows) { x = 10; cy += 45 } else sep()
    {
      const r = button('compare', 34, !!s.cmpSym), cx = r.x + r.w / 2, c2 = r.y + r.h / 2
      ellipse(g, cx, c2, 10, 10, null, kText(), 1.5); pen(); seg([[-5, 0, 5, 0], [0, -5, 0, 5]], cx, c2)
    }
    sep()
    {
      const lab = wt('Indicators'), r = button('indicators', 30 + adv(f, lab) + 10, false)
      const ox = r.x + 6, oy = r.y + r.h / 2 + 9
      pen(kText(), 1.4)
      for (let i = 0; i < 4; i++) { const hh = 5 + i * 3.5; g.strokeRect(ox + i * 5.5, oy - hh, 3.5, hh) }
      g.beginPath(); g.moveTo(ox, oy - 12); g.lineTo(ox + 7, oy - 17); g.lineTo(ox + 12, oy - 14); g.lineTo(ox + 21, oy - 20); g.stroke()
      textIn(g, f, kText(), R(r.x + 30, r.y, r.w - 30, r.h), AL.L | AL.VC, lab)
    }
    {
      const r = R(s.top.x + s.top.w - 44, cy0 - 16, 34, 32), cx = r.x + r.w / 2, c2 = r.y + r.h / 2
      s.hits.push({ r, id: 'snapshot' })
      pen(); rrect(g, cx - 11, c2 - 6, 22, 15, 3); g.stroke()
      ellipse(g, cx, c2 + 1.5, 4.5, 4.5, null, kText(), 1.5)
      g.beginPath(); g.moveTo(cx - 4, c2 - 6); g.lineTo(cx - 2, c2 - 9); g.lineTo(cx + 2, c2 - 9); g.lineTo(cx + 4, c2 - 6); g.stroke()
    }
  }
  function paintLeftBar(g: G) {
    const cx = s.left.x + s.left.w / 2
    const slot = (id: string, y: number, active: boolean) => {
      const r = R(cx - 18, y - 18, 36, 36)
      if (active) { rrect(g, r.x, r.y, r.w, r.h, 4); g.fillStyle = kActive(); g.fill() }
      s.hits.push({ r, id })
      g.strokeStyle = kText(); g.lineWidth = 1.5; g.lineCap = 'round'
      return [cx, y] as [number, number]
    }
    const L = (c: [number, number], pts: number[][]) => { g.beginPath(); for (const [a, b, d, e] of pts) { g.moveTo(c[0] + a, c[1] + b); g.lineTo(c[0] + d, c[1] + e) } g.stroke() }
    const O = (c: [number, number], dx: number, dy: number, r: number) => { g.beginPath(); g.ellipse(c[0] + dx, c[1] + dy, r, r, 0, 0, Math.PI * 2); g.stroke() }
    let y = s.left.y + 29
    let c = slot('tool:cross', y, s.tool === 'cross'); L(c, [[-10, 0, -3, 0], [3, 0, 10, 0], [0, -10, 0, -3], [0, 3, 0, 10]])
    y += 43; c = slot('tool:trend', y, s.tool === 'trend'); L(c, [[-8, 8, 8, -8]]); O(c, -10, 10, 2.2); O(c, 10, -10, 2.2)
    y += 43; c = slot('tool:fib', y, s.tool === 'fib'); L(c, [-2, -1, 0, 1, 2].map((i) => [-8, i * 5, 12, i * 5])); O(c, -11, -10, 1.8); O(c, -11, 10, 1.8)
    y += 43; c = slot('tool:pattern', y, s.tool === 'pattern')
    { const z = [[-11, 9], [-6, -9], [0, 4], [6, -9], [11, 9]]
      g.beginPath(); z.forEach(([a, b], i) => (i ? g.lineTo(c[0] + a, c[1] + b) : g.moveTo(c[0] + a, c[1] + b))); g.stroke()
      L(c, [[z[0][0], z[0][1], z[2][0], z[2][1]], [z[2][0], z[2][1], z[4][0], z[4][1]], [z[1][0], z[1][1], z[3][0], z[3][1]]])
      z.forEach(([a, b]) => O(c, a, b, 1.8)) }
    y += 43; c = slot('tool:position', y, s.tool === 'position'); L(c, [[-11, -9, -11, 9], [-7, -8, 11, -8], [-7, 0, 11, 0], [-7, 8, 11, 8], [-3, -4, 7, -4], [-3, 4, 7, 4]])
    y += 43; c = slot('tool:brush', y, s.tool === 'brush')
    g.beginPath(); g.moveTo(c[0] - 11, c[1] + 8); g.bezierCurveTo(c[0] - 6, c[1] - 2, c[0] - 2, c[1] + 10, c[0] + 3, c[1] + 1); g.stroke(); L(c, [[1, 3, 10, -8], [4, 6, 12, -5]])
    y += 43; c = slot('tool:text', y, s.tool === 'text'); L(c, [[-8, -9, 8, -9], [0, -9, 0, 10], [-8, -9, -8, -6], [8, -9, 8, -6]])
    y += 43; c = slot('tool:emoji', y, s.tool === 'emoji'); O(c, 0, 0, 10); O(c, -3.5, -2.5, 0.8); O(c, 3.5, -2.5, 0.8)
    g.beginPath(); g.ellipse(c[0], c[1] + 1.5, 5, 4.5, 0, (20 * Math.PI) / 180, (160 * Math.PI) / 180); g.stroke()
    y += 29; fill(g, R(cx - 14, y, 28, 1), M('#2a2e39'))
    y += 29; c = slot('tool:measure', y, s.tool === 'measure')
    g.save(); g.translate(c[0], c[1]); g.rotate(-Math.PI / 4); g.strokeRect(-12, -4.5, 24, 9)
    g.beginPath(); for (let i = -8; i <= 8; i += 4) { g.moveTo(i, -4.5); g.lineTo(i, i % 8 === 0 ? 0 : -1.5) } g.stroke(); g.restore()
    y += 43; c = slot('tool:zoom', y, s.tool === 'zoom'); O(c, -2, -2, 7.5); L(c, [[3.5, 3.5, 9, 9], [-5.5, -2, 1.5, -2], [-2, -5.5, -2, 1.5]])
    y += 29; fill(g, R(cx - 14, y, 28, 1), M('#2a2e39'))
    y += 29; c = slot('magnet', y, s.magnet)
    g.beginPath(); g.moveTo(c[0] - 7, c[1] + 9); g.lineTo(c[0] - 7, c[1] - 1); g.arc(c[0], c[1] - 1, 7, Math.PI, 0); g.lineTo(c[0] + 7, c[1] + 9); g.stroke()
    L(c, [[-10, 4, -4, 4], [4, 4, 10, 4]])
    g.lineCap = 'butt'
  }
  function paintBottom(g: G) {
    const f = tv(15, 500)
    let x = s.bottom.x + 20
    const cy = s.bottom.y + s.bottom.h / 2
    for (const r of RANGES) {
      const lab = rangeLabel(r), rr = R(x - 6, cy - 14, adv(f, lab) + 12, 28)
      if (r === s.range) { rrect(g, rr.x, rr.y, rr.w, rr.h, 4); g.fillStyle = kActive(); g.fill() }
      textIn(g, f, r === s.range ? M('#ffffff') : kText(), rr, AL.C, lab)
      s.hits.push({ r: rr, id: 'range:' + r })
      x += adv(f, lab) + 13
    }
    const sf = tv(14, 500)
    let rx = s.clock.x - 8
    if (rx - 110 < x) return
    for (const [k, on] of [['auto', s.auto], ['log', s.log], ['%', s.pct]] as [string, boolean][]) {
      const w = adv(sf, k) + 12, rr = R(rx - w, cy - 13, w, 26)
      textIn(g, sf, on ? M('#299ad0') : kDim(), rr, AL.C, k)
      s.hits.push({ r: rr, id: 'scale:' + k }); rx -= w + 2
    }
    fill(g, R(s.clock.x - 2, cy - 12, 1, 24), M('#2a2e39'))
  }
  function paintPlot(g: G) {
    const P = s.plot
    if (!s.bars.length) {
      textIn(g, tv(14), kDim(), P, AL.C, s.loading ? wt('Loading…') : !s.error ? wt('No data') : wt('No data for %1 · %2', tfLabel(s.tf), s.error))
      return
    }
    if (s.auto) autoScale()
    const b = shown(), n = b.length
    const i0 = Math.max(0, Math.floor(idxOf(P.x))), i1 = Math.min(n - 1, Math.ceil(idxOf(pr())))
    const af = tv(13, 500)
    for (const t of niceTicks(fromScale(s.lo), fromScale(s.hi), Math.max(3, Math.floor(P.h / 56)))) {
      const y = yOf(t)
      if (y < P.y + 4 || y > pb() - 4) continue
      line(g, P.x, y, pr(), y, kGrid())
      let tx = priceText(t)
      if (s.pct && Number.isFinite(s.pctBase)) tx = pct((t / s.pctBase - 1) * 100, 2)
      textIn(g, af, kText(), R(s.priceAxis.x, y - 9, s.priceAxis.w - 6, 18), AL.R | AL.VC, tx)
    }
    // time labels: calendar boundaries ranked year > month > day > hours, placed greedily without overlap
    const cands: { i: number; rank: number; text: string }[] = []
    for (let i = Math.max(1, i0); i <= i1; i++) {
      const a = new Date(b[i - 1].t * 1000), c = new Date(b[i].t * 1000)
      if (a.getFullYear() !== c.getFullYear()) cands.push({ i, rank: 6, text: String(c.getFullYear()) })
      else if (a.getMonth() !== c.getMonth()) cands.push({ i, rank: 5, text: monShort(c) })
      else if (a.getDate() !== c.getDate()) cands.push({ i, rank: 4, text: String(c.getDate()) })
      else {
        const ha = a.getHours() * 60 + a.getMinutes(), hc = c.getHours() * 60 + c.getMinutes()
        let rank = 0
        for (const step of [720, 360, 240, 180, 120, 60, 30, 15, 5, 1]) { rank++; if (Math.floor(hc / step) !== Math.floor(ha / step) && hc % step === 0) break }
        cands.push({ i, rank: 3 - Math.floor(rank / 4), text: `${two(c.getHours())}:${two(c.getMinutes())}` })
      }
    }
    const sorted = cands.map((x, k) => [x, k] as const).sort((p, q2) => q2[0].rank - p[0].rank || p[1] - q2[1]).map((x) => x[0])
    const placed: number[] = []
    for (const c of sorted) {
      if (c.rank < 4 && placed.length >= 3 && sorted.length && sorted[0].rank >= 4) break
      const x = xOf(c.i)
      if (x < P.x + 10 || x > pr() - 10) continue
      if (placed.some((q2) => Math.abs(q2 - x) < 72)) continue
      placed.push(x)
      textIn(g, af, kText(), R(x - 40, s.timeAxis.y, 80, s.timeAxis.h), AL.C, c.text)
      line(g, x, P.y, x, pb(), M('#131416'))
    }
    {
      const cx = s.priceAxis.x + s.priceAxis.w / 2 + 8, cy = s.timeAxis.y + s.timeAxis.h / 2
      g.strokeStyle = kText(); g.lineWidth = 1.4
      poly(g, [0, 1, 2, 3, 4, 5].map((k) => [cx + 8 * Math.cos((k * Math.PI) / 3), cy + 8 * Math.sin((k * Math.PI) / 3)] as [number, number])); g.stroke()
      ellipse(g, cx, cy, 3, 3, null, kText(), 1.4)
      s.hits.push({ r: R(cx - 12, cy - 12, 24, 24), id: 'typemenu' })
    }
    g.save(); g.beginPath(); g.rect(P.x, P.y, P.w, P.h); g.clip()
    if (s.vol) {
      let vmax = 0; for (let i = i0; i <= i1; i++) vmax = Math.max(vmax, b[i].v)
      if (vmax > 0) for (let i = i0; i <= i1; i++) {
        const hh = (b[i].v / vmax) * P.h * 0.18, x = xOf(i)
        fill(g, R(x - s.barW * 0.4, pb() - hh, Math.max(1, s.barW * 0.8), hh), alpha(b[i].c >= b[i].o ? col.candleUp() : col.candleDown(), 70))
      }
    }
    const up = col.candleUp(), dn = col.candleDown()
    if (s.type === 3 || s.type === 4) {
      g.beginPath()
      for (let i = i0; i <= i1; i++) { const x = xOf(i), y = yOf(b[i].c); if (i === i0) g.moveTo(x, y); else g.lineTo(x, y) }
      if (s.type === 4) {
        g.save(); g.lineTo(xOf(i1), pb()); g.lineTo(xOf(i0), pb()); g.closePath()
        const gr = g.createLinearGradient(0, P.y, 0, pb()); gr.addColorStop(0, M('rgba(41,98,255,0.353)')); gr.addColorStop(1, M('rgba(41,98,255,0)'))
        g.fillStyle = gr; g.fill(); g.restore()
        g.beginPath(); for (let i = i0; i <= i1; i++) { const x = xOf(i), y = yOf(b[i].c); if (i === i0) g.moveTo(x, y); else g.lineTo(x, y) }
      }
      g.strokeStyle = M('#2962ff'); g.lineWidth = 2; g.stroke()
    } else {
      const bw = Math.max(1, Math.floor(s.barW * 0.72))
      for (let i = i0; i <= i1; i++) {
        const k = b[i], isUp = k.c >= k.o, c = isUp ? up : dn
        const x = Math.round(xOf(i)), yo = yOf(k.o), yc = yOf(k.c), yh = yOf(k.h), yl = yOf(k.l)
        if (s.type === 0) {
          const lw = Math.max(1, s.barW > 8 ? 2 : 1)
          line(g, x, yh, x, yl, c, lw); line(g, x - bw / 2, yo, x, yo, c, lw); line(g, x, yc, x + bw / 2, yc, c, lw)
          continue
        }
        const wc = isUp ? M('#6ce6f2') : M('#dd5c67')
        fill(g, R(x, Math.round(yh), 1, Math.round(Math.min(yo, yc)) - Math.round(yh)), wc)
        fill(g, R(x, Math.round(Math.max(yo, yc)), 1, Math.round(yl) - Math.round(Math.max(yo, yc))), wc)
        const body = R(x - Math.floor(bw / 2), Math.round(Math.min(yo, yc)), bw, Math.max(1, Math.round(Math.abs(yc - yo))))
        if (s.type === 2 && isUp) { g.strokeStyle = c; g.lineWidth = 1; g.strokeRect(body.x + 0.5, body.y + 0.5, body.w - 1, body.h - 1) }
        else fill(g, body, c)
      }
    }
    const ln = (v: number[], c: string, w = 1.3) => {
      g.beginPath(); let st0 = false
      for (let i = i0; i <= i1 && i < v.length; i++) {
        if (!Number.isFinite(v[i])) { st0 = false; continue }
        const x = xOf(i), y = yOf(v[i]); if (!st0) { g.moveTo(x, y); st0 = true } else g.lineTo(x, y)
      }
      g.strokeStyle = c; g.lineWidth = w; g.stroke()
    }
    if (s.sma20) ln(indicator('sma20', (x) => sma(x, 20)), M('#f2b83a'))
    if (s.sma50) ln(indicator('sma50', (x) => sma(x, 50)), M('#b864c6'))
    if (s.sma200) ln(indicator('sma200', (x) => sma(x, 200)), M('#e8e4dc'))
    if (s.ema21) ln(indicator('ema21', (x) => ema(x, 21)), M('#5db963'))
    if (s.boll) {
      const mid = indicator('sma20', (x) => sma(x, 20))
      const bands = (sign: number) => indicator(sign > 0 ? 'bup' : 'blo', (x) => x.map((_, i) => {
        if (i < 19) return NaN
        let sq = 0; for (let k = i - 19; k <= i; k++) sq += (x[k].c - mid[i]) ** 2
        return mid[i] + sign * 2 * Math.sqrt(sq / 20)
      }))
      ln(mid, M('rgba(41,98,255,0.784)'), 1); ln(bands(1), M('#299ad0'), 1); ln(bands(-1), M('#299ad0'), 1)
    }
    if (s.cmp.length && i0 <= i1 && i1 < b.length) {
      const cmpAt = (t: number) => { let lo = 0, hi = s.cmp.length; while (lo < hi) { const m = (lo + hi) >> 1; if (s.cmp[m].t <= t) lo = m + 1; else hi = m } return lo === 0 ? NaN : s.cmp[lo - 1].c }
      const c0 = cmpAt(b[i0].t), m0 = b[i0].c
      if (Number.isFinite(c0) && c0 > 0) {
        const v = new Array(b.length).fill(NaN)
        for (let i = i0; i <= i1; i++) { const c = cmpAt(b[i].t); if (Number.isFinite(c)) v[i] = (m0 * c) / c0 }
        ln(v, kCmp(), 1.6)
      }
    }
    if (!s.hide) for (const d of s.drawings) paintDrawing(g, d, null)
    const last = b[n - 1].c, lc = b[n - 1].c >= b[n - 1].o ? up : dn, ly = yOf(last)
    line(g, P.x, ly, pr(), ly, lc, 1, [1, 2])
    g.restore()
    if (ly >= P.y - 2 && ly <= pb() + 2) {
      const tag = R(s.priceAxis.x + 2, ly - 10, s.priceAxis.w - 4, 20)
      rrect(g, tag.x, tag.y, tag.w, tag.h, 2); g.fillStyle = lc; g.fill()
      textIn(g, tv(13, 600), lc === up ? '#021014' : '#ffffff', R(tag.x, tag.y, tag.w - 4, tag.h), AL.R | AL.VC,
        s.pct && Number.isFinite(s.pctBase) ? pct((last / s.pctBase - 1) * 100) : priceText(last))
    }
  }
  function paintDrawing(g: G, d: Drawing, preview: { x: number; y: number } | null) {
    const blue = '#2962ff'
    const pts = d.t.map((t, i) => ({ x: xOf(idxOfTime(t)), y: yOf(d.p[i]) }))
    if (preview) pts.push(preview)
    if (!pts.length) return
    g.save(); g.strokeStyle = blue; g.lineWidth = 1.6
    const seg = (a: { x: number; y: number }, b: { x: number; y: number }) => { g.beginPath(); g.moveTo(a.x, a.y); g.lineTo(b.x, b.y); g.stroke() }
    switch (d.kind) {
      case 'trend': if (pts.length >= 2) seg(pts[0], pts[1]); break
      case 'hline': line(g, s.plot.x, pts[0].y, pr(), pts[0].y, blue, 1.6); break
      case 'fib': {
        if (pts.length < 2) break
        const lv = [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1], cs = ['#787b86', '#f23645', '#ff9800', '#4caf50', '#089981', '#00bcd4', '#787b86'].map((c) => M(c))
        const p0 = priceOf(pts[0].y), p1 = priceOf(pts[1].y), x0 = Math.min(pts[0].x, pts[1].x), x1 = Math.max(pts[0].x, pts[1].x)
        lv.forEach((l, k) => {
          const p = p1 + (p0 - p1) * l, y = yOf(p)
          line(g, x0, y, x1, y, cs[k], 1.2)
          text(g, tv(11), cs[k], x0 + 2, y - 3, `${l.toFixed(3)} (${priceText(p)})`)
        })
        line(g, pts[0].x, pts[0].y, pts[1].x, pts[1].y, alpha(blue, 160), 1, [4, 2])
        break
      }
      case 'pattern': {
        const names = ['X', 'A', 'B', 'C', 'D']
        g.fillStyle = alpha(blue, 40)
        if (pts.length >= 3) { poly(g, [pts[0], pts[1], pts[2]].map((p) => [p.x, p.y] as [number, number])); g.fill() }
        if (pts.length >= 5) { poly(g, [pts[2], pts[3], pts[4]].map((p) => [p.x, p.y] as [number, number])); g.fill() }
        poly(g, pts.map((p) => [p.x, p.y] as [number, number]), false); g.strokeStyle = blue; g.lineWidth = 1.6; g.stroke()
        pts.slice(0, 5).forEach((p, i) => {
          const r = R(p.x - 9, p.y + (i % 2 ? -26 : 8), 18, 18)
          rrect(g, r.x, r.y, r.w, r.h, 3); g.fillStyle = blue; g.fill()
          textIn(g, tv(12, 600), '#ffffff', r, AL.C, names[i])
        })
        break
      }
      case 'position': {
        if (d.p.length < 3 || d.t.length < 2) break
        const x0 = pts[0].x, x1 = xOf(idxOfTime(d.t[1])), ye = yOf(d.p[0]), yt = yOf(d.p[1]), ys = yOf(d.p[2])
        fill(g, R(Math.min(x0, x1), Math.min(yt, ye), Math.abs(x1 - x0), Math.abs(ye - yt)), M('rgba(8,153,129,0.275)'))
        fill(g, R(Math.min(x0, x1), Math.min(ye, ys), Math.abs(x1 - x0), Math.abs(ys - ye)), M('rgba(242,54,69,0.275)'))
        line(g, x0, ye, x1, ye, M('#d1d4dc'))
        const f = tv(11, 500)
        textIn(g, f, M('#ffffff'), R(x0, yt - 18, x1 - x0, 16), AL.C, wt('Target %1 (%2)', priceText(d.p[1]), pct((d.p[1] / d.p[0] - 1) * 100)))
        textIn(g, f, M('#ffffff'), R(x0, ys + 2, x1 - x0, 16), AL.C, wt('Stop %1 (%2)', priceText(d.p[2]), pct((d.p[2] / d.p[0] - 1) * 100)))
        textIn(g, f, M('#ffffff'), R(x0, ye - 8, x1 - x0, 16), AL.C, wt('Entry %1 · R:R 2.0', priceText(d.p[0])))
        break
      }
      case 'brush': poly(g, pts.map((p) => [p.x, p.y] as [number, number]), false); g.strokeStyle = M('#f7a21b'); g.lineWidth = 2; g.lineCap = 'round'; g.lineJoin = 'round'; g.stroke(); break
      case 'text': text(g, tv(14, 500), lighter(blue, 140), pts[0].x, pts[0].y, d.text ?? ''); break
      case 'emoji': textIn(g, { css: '24px sans-serif', ls: 0, px: 24 }, '#ffffff', R(pts[0].x - 16, pts[0].y - 16, 32, 32), AL.C, d.text ?? ''); break
    }
    g.restore()
  }
  function paintOverlay(g: G) {
    const P = s.plot
    if (!(!s.bars.length && s.loading)) {
      fill(g, R(s.clock.x, s.clock.y + 2, s.clock.w, s.clock.h - 4), kBar())
      const now = new Date(), off = -now.getTimezoneOffset() * 60
      let tz = 'UTC'
      if (off !== 0) tz += (off > 0 ? '+' : '-') + Math.floor(Math.abs(off) / 3600) + (Math.abs(off) % 3600 ? ':' + two(Math.floor((Math.abs(off) % 3600) / 60)) : '')
      textIn(g, tv(15, 500), kText(), R(s.clock.x, s.clock.y, s.clock.w - 6, s.clock.h), AL.R | AL.VC, `${two(now.getHours())}:${two(now.getMinutes())}:${two(now.getSeconds())} ${tz}`)
    }
    if (!s.bars.length) return
    if (s.hoverHit) for (const h of s.hits) if (h.id === s.hoverHit) { rrect(g, h.r.x, h.r.y, h.r.w, h.r.h, 4); g.fillStyle = M('rgba(255,255,255,0.063)'); g.fill() }
    const b = shown(), m = s.mouse
    const inPlot = s.inside && inR(P, m.x, m.y)
    const hi = inPlot ? Math.max(0, Math.min(b.length - 1, Math.round(idxOf(m.x)))) : b.length - 1
    {
      let x = P.x + 14, y = P.y + 19
      if (ins?.category === 'Forex') {
        const roundFlag = (ccy: string, cx: number, cy: number, r: number) => {
          g.save(); g.beginPath(); g.ellipse(cx, cy, r, r, 0, 0, Math.PI * 2); g.clip()
          drawFlag(g, ccy, cx - r * 1.45, cy - r, r * 2.9, r * 2); g.restore()
          ellipse(g, cx, cy, r, r, null, kBg(), 1.2)
        }
        roundFlag(ins.base, x + 7, y + 1, 7); roundFlag(ins.quote, x + 14, y - 3, 6)
        x += 26
      } else { drawIcon(g, symbol, x, y - 8, 15, kBg()); x += iconWidth(symbol, 15) + 6 }
      let name = ins ? ins.name : symbol
      if (ins?.category === 'Forex') name = currencyName(ins.base) + ' / ' + currencyName(ins.quote)
      const tf = tv(17, 500)
      let title = `${name} · ${tfLabel(s.tf)} · YAHOO`
      const narrow = P.w < 420
      if (narrow) title = elide(tf, title, pr() - 8 - 54 - x)
      text(g, tf, M('#ececee'), x, y + 6, title)
      x += adv(tf, title) + 10
      s.legendPill = R(x, y - 7, 40, 20)
      rrect(g, x, y - 7, 40, 20, 5); g.fillStyle = M('#2a2e39'); g.fill()
      rrect(g, x + 20, y - 7, 20, 20, 5); g.fillStyle = M('#4a1c24'); g.fill()
      g.lineCap = 'round'; line(g, x + 6, y + 3, x + 14, y + 3, M('#e6e6e9'), 2.2); g.lineCap = 'butt'
      g.strokeStyle = M('#f25f6a'); g.lineWidth = 1.4
      for (let k = 0; k < 2; k++) { const yy = y + 0.5 + k * 5; g.beginPath(); g.moveTo(x + 24, yy); g.bezierCurveTo(x + 27, yy - 3, x + 30, yy + 3, x + 36, yy - 1); g.stroke() }
      x += 54
      const k = b[hi], c = k.c >= k.o ? M('#22c8d8') : M('#f25f6a')
      let vf = tv(14, 500)
      const prev = hi > 0 ? b[hi - 1].c : k.o
      let chg = `${k.c - prev >= 0 ? '+' : '-'}${priceText(Math.abs(k.c - prev))} (${pct((k.c / prev - 1) * 100)})`
      const vals = [k.o, k.h, k.l, k.c].map(priceText)
      const ohlcW = () => adv(vf, chg) + vals.reduce((a, v) => a + adv(vf, v) + adv(vf, 'O') + 10, 0)
      if (x + ohlcW() > pr() - 8) { x = P.x + 14; y += 22 }
      if (narrow && x + ohlcW() > pr() - 8) { vf = tv(12, 500); if (x + ohlcW() > pr() - 8) chg = '' }
      if (!s.legendCollapsed) {
        ;['O', 'H', 'L', 'C'].forEach((l, i) => { text(g, vf, kText(), x, y + 6, l); x += adv(vf, l) + 1; text(g, vf, c, x, y + 6, vals[i]); x += adv(vf, vals[i]) + 9 })
        text(g, vf, c, x, y + 6, chg)
      }
      let ly = y + 28
      const item = (t: string, cc: string) => { text(g, tv(13), cc, P.x + 14, ly, t); ly += 19 }
      if (s.cmpSym) item(wt('Compare: %1%2', display(s.cmpSym), s.cmp.length ? '' : wt(' (loading)')), kCmp())
      if (s.sma20) item('SMA 20', M('#f2b83a'))
      if (s.sma50) item('SMA 50', M('#b864c6'))
      if (s.sma200) item('SMA 200', M('#e8e4dc'))
      if (s.ema21) item('EMA 21', M('#5db963'))
      if (s.boll) item('BB 20 2', M('#299ad0'))
      if (s.vol) item(wt('Volume'), kDim())
    }
    if (s.loading) textIn(g, tv(13), kDim(), R(P.x, P.y, P.w - 10, P.h - 8), AL.R | AL.B, wt('Loading %1…', tfLabel(s.tf)))
    if (s.mFrom && (s.measuring || ((s.tool === 'measure' || s.measureShown) && (s.mFrom.x !== s.mTo.x || s.mFrom.y !== s.mTo.y))) && s.tool !== 'zoom') {
      const r = R(Math.min(s.mFrom.x, s.mTo.x), Math.min(s.mFrom.y, s.mTo.y), Math.abs(s.mTo.x - s.mFrom.x), Math.abs(s.mTo.y - s.mFrom.y))
      const p0 = priceOf(s.mFrom.y), p1 = priceOf(s.mTo.y), upm = p1 >= p0
      const c = upm ? M('#2962ff') : M('#f25f6a')
      fill(g, r, alpha(c, 50))
      const bars = Math.round(idxOf(s.mTo.x) - idxOf(s.mFrom.x))
      const box = R(r.x + r.w / 2 - 70, upm ? r.y - 46 : r.y + r.h + 6, 140, 40)
      rrect(g, box.x, box.y, box.w, box.h, 4); g.fillStyle = c; g.fill()
      const f = tv(12, 500)
      textIn(g, f, '#ffffff', R(box.x, box.y + 3, box.w, 17), AL.C, `${priceText(p1 - p0)} (${pct((p1 / p0 - 1) * 100)})`)
      textIn(g, f, '#ffffff', R(box.x, box.y + 20, box.w, 17), AL.C, `${bars} bars`)
    }
    if (s.tool === 'zoom' && s.measuring && s.mFrom) fill(g, R(Math.min(s.mFrom.x, s.mTo.x), P.y, Math.abs(s.mTo.x - s.mFrom.x), P.h), M('rgba(41,98,255,0.157)'))
    if ((s.placing || s.brushing) && inPlot && s.pending) {
      g.save(); g.beginPath(); g.rect(P.x, P.y, P.w, P.h); g.clip(); paintDrawing(g, s.pending, s.placing ? m : null); g.restore()
    }
    for (const { r, id } of navButtons()) {
      rrect(g, r.x, r.y, r.w, r.h, 5); g.fillStyle = id === s.hoverHit ? M('rgba(58,62,73,0.941)') : M('rgba(42,46,57,0.882)'); g.fill()
      g.strokeStyle = kText(); g.lineWidth = 1.6; g.lineCap = 'round'
      const cx = r.x + r.w / 2, cy = r.y + r.h / 2
      g.beginPath()
      if (id === 'nav:out' || id === 'nav:in') { g.moveTo(cx - 6, cy); g.lineTo(cx + 6, cy); if (id === 'nav:in') { g.moveTo(cx, cy - 6); g.lineTo(cx, cy + 6) } }
      else if (id === 'nav:left') { g.moveTo(cx + 2, cy - 6); g.lineTo(cx - 3, cy); g.lineTo(cx + 2, cy + 6) }
      else if (id === 'nav:right') { g.moveTo(cx - 2, cy - 6); g.lineTo(cx + 3, cy); g.lineTo(cx - 2, cy + 6) }
      else { g.arc(cx, cy, 6.5, (-100 * Math.PI) / 180, (170 * Math.PI) / 180); g.moveTo(cx - 1, cy - 6.5); g.lineTo(cx - 4.5, cy - 9); g.moveTo(cx - 1, cy - 6.5); g.lineTo(cx - 4, cy - 3.5) }
      g.stroke(); g.lineCap = 'butt'
    }
    if (inPlot) {
      const x = xOf(hi)
      let price = priceOf(m.y), y = m.y
      if (s.magnet) { const k = b[hi]; let best = k.c; for (const v of [k.o, k.h, k.l, k.c]) if (Math.abs(v - price) < Math.abs(best - price)) best = v; price = best; y = yOf(best) }
      line(g, x, P.y, x, pb(), M('#9a9a9a'), 1, [4, 4]); line(g, P.x, y, pr(), y, M('#9a9a9a'), 1, [4, 4])
      const f = tv(13, 600)
      let ps = priceText(price)
      if (s.pct && Number.isFinite(s.pctBase)) ps = pct((price / s.pctBase - 1) * 100)
      const pr2 = R(s.priceAxis.x + 2, y - 10, s.priceAxis.w - 4, 20)
      rrect(g, pr2.x, pr2.y, pr2.w, pr2.h, 2); g.fillStyle = kLabel(); g.fill()
      textIn(g, f, M('#ffffff'), R(pr2.x, pr2.y, pr2.w - 4, pr2.h), AL.R | AL.VC, ps)
      const ts = timeLabel(timeOf(hi)), tw = adv(f, ts) + 20
      const tr = R(Math.max(P.x, Math.min(x - tw / 2, pr() - tw)), s.timeAxis.y + 3, tw, 24)
      rrect(g, tr.x, tr.y, tr.w, tr.h, 2); g.fillStyle = kLabel(); g.fill()
      textIn(g, f, M('#ffffff'), tr, AL.C, ts)
    }
    if (s.toast) {
      const f = tv(13, 500), w = adv(f, s.toast) + 28, r = R(P.x + P.w / 2 - w / 2, P.y + 50, w, 30)
      rrect(g, r.x, r.y, r.w, r.h, 4); g.fillStyle = M('rgba(42,46,57,0.922)'); g.fill()
      textIn(g, f, M('#ffffff'), r, AL.C, s.toast)
    }
  }

  // ------------------------------------------------------------------ interaction
  const hitAt = (x: number, y: number) => { for (const h of s.hits) if (inR(h.r, x, y)) return h.id; return '' }
  const pos = (e: React.MouseEvent) => { const r = cv.current!.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top } }
  const snapPrice = (idx: number, price: number) => {
    if (!s.magnet) return price
    const k = s.bars[Math.max(0, Math.min(s.bars.length - 1, Math.round(idx)))]; let best = k.c
    for (const v of [k.o, k.h, k.l, k.c]) if (Math.abs(v - price) < Math.abs(best - price)) best = v
    return best
  }
  const onMove = (e: React.MouseEvent) => {
    const p = pos(e)
    s.mouse = p; s.inside = true
    if (s.axisDrag) {
      const f = Math.exp((p.y - s.dragFrom.y) / 200), mid = (s.dragLo + s.dragHi) / 2
      const half = Math.max(((s.dragHi - s.dragLo) / 2) * f, Math.max(Math.abs(mid), 1) * 1e-9)
      s.lo = mid - half; s.hi = mid + half; s.auto = false; repaint(); return
    }
    if (s.drag) {
      s.right = s.dragRight - (p.x - s.dragFrom.x) / s.barW
      if (!s.auto) { const d = ((p.y - s.dragFrom.y) / (s.plot.h - 16)) * (s.dragHi - s.dragLo); s.lo = s.dragLo + d; s.hi = s.dragHi + d }
      clampView(); repaint(); return
    }
    if (s.measuring) s.mTo = p
    if (s.brushing && s.pending && inR(s.plot, p.x, p.y)) { s.pending.t.push(timeOf(idxOf(p.x))); s.pending.p.push(priceOf(p.y)) }
    let h = hitAt(p.x, p.y)
    for (const n of navButtons()) if (inR(n.r, p.x, p.y)) h = n.id
    s.hoverHit = h
    setCursor(h ? 'pointer' : inR(s.priceAxis, p.x, p.y) ? 'ns-resize' : inR(s.plot, p.x, p.y) ? 'crosshair' : 'default')
    repaint()
  }
  const onDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return
    const p = pos(e)
    if (s.measureShown) { s.measureShown = false; repaint() }
    for (const n of navButtons()) if (inR(n.r, p.x, p.y)) { click(n.id, e.clientX, e.clientY); return }
    if (inR(s.legendPill, p.x, p.y)) { s.legendCollapsed = !s.legendCollapsed; repaint(); return }
    const h = hitAt(p.x, p.y)
    if (h) { click(h, e.clientX, e.clientY); return }
    if (!s.bars.length) return
    if (inR(s.priceAxis, p.x, p.y)) { s.axisDrag = true; s.dragFrom = p; s.dragLo = s.lo; s.dragHi = s.hi; return }
    if (!inR(s.plot, p.x, p.y)) return
    const idx = idxOf(p.x), price = snapPrice(idx, priceOf(p.y)), t = timeOf(idx)
    switch (s.tool) {
      case 'trend': case 'fib': case 'pattern': {
        if (!s.placing) { s.placing = true; s.pending = { kind: s.tool, t: [], p: [] } }
        s.pending!.t.push(t); s.pending!.p.push(price)
        if (s.pending!.t.length >= (s.tool === 'pattern' ? 5 : 2)) { s.drawings.push(s.pending!); s.placing = false; s.pending = null; s.tool = 'cross' }
        repaint(); return
      }
      case 'position': {
        const span = fromScale(s.hi) - fromScale(s.lo)
        s.drawings.push({ kind: 'position', t: [t, timeOf(idx + Math.max(8, 120 / s.barW))], p: [price, price + span * 0.12, price - span * 0.06] })
        s.tool = 'cross'; repaint(); return
      }
      case 'brush': s.brushing = true; s.pending = { kind: 'brush', t: [t], p: [price] }; repaint(); return
      case 'text':
        setPrompt({ x: e.clientX, y: e.clientY, done: (v) => { setPrompt(null); if (v && v.trim()) s.drawings.push({ kind: 'text', t: [t], p: [price], text: v }); s.tool = 'cross'; repaint() } })
        return
      case 'emoji':
        setMenu({ x: e.clientX, y: e.clientY, items: ['🙂', '👍', '👎', '🚀', '⚠️', '🔥', '❤️', '⭐'].map((k) => ({ label: k, key: k })),
          pick: (k) => { if (k) s.drawings.push({ kind: 'emoji', t: [t], p: [price], text: k }); s.tool = 'cross'; repaint() } })
        s.tool = 'cross'
        return
      case 'measure': case 'zoom': s.measuring = true; s.mFrom = p; s.mTo = p; repaint(); return
    }
    s.drag = true; s.dragFrom = p; s.dragRight = s.right; s.dragLo = s.lo; s.dragHi = s.hi
    setCursor('grabbing')
  }
  const onUp = () => {
    if (s.brushing) { s.brushing = false; if (s.pending && s.pending.t.length > 1) s.drawings.push(s.pending); s.pending = null; s.tool = 'cross' }
    if (s.measuring && s.tool === 'zoom' && s.mFrom) {
      const a = idxOf(Math.min(s.mFrom.x, s.mTo.x)), b = idxOf(Math.max(s.mFrom.x, s.mTo.x))
      if (b - a >= 3) { s.barW = Math.max(0.6, Math.min(60, s.plot.w / (b - a))); s.right = b; s.auto = true; clampView() }
      s.measuring = false; s.tool = 'cross'; s.mFrom = null
    } else if (s.measuring) { s.measuring = false; s.tool = 'cross'; s.measureShown = true }
    s.drag = false; s.axisDrag = false
    repaint()
  }
  const onDouble = (e: React.MouseEvent) => {
    const p = pos(e)
    if (inR(s.priceAxis, p.x, p.y)) { s.auto = true; repaint(); return }
    if (inR(s.plot, p.x, p.y)) { s.range = ''; fitInitial(); s.mFrom = null; repaint() }
  }
  useEffect(() => {
    const c = cv.current
    if (!c) return
    const f = (e: WheelEvent) => {
      const r = c.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top
      if (!s.bars.length || !(inR(s.plot, x, y) || inR(s.timeAxis, x, y))) return
      e.preventDefault()
      const dx = e.deltaX, dy = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY
      if (Math.abs(dx) > Math.abs(dy)) { s.right += (dx / 8 / s.barW) * 2; clampView(); repaint(); return }
      const anchor = idxOf(x)
      s.barW = Math.max(0.6, Math.min(60, s.barW * Math.pow(1.0015, -dy)))
      s.right = anchor + (pr() - s.barW / 2 - x) / s.barW
      s.range = ''
      clampView(); repaint()
    }
    c.addEventListener('wheel', f, { passive: false })
    return () => c.removeEventListener('wheel', f)
  }, [])
  const onContext = (e: React.MouseEvent) => {
    e.preventDefault()
    const p = pos(e)
    if (!inR(s.plot, p.x, p.y) || !s.bars.length) return
    const price = priceOf(p.y)
    setMenu({ x: e.clientX, y: e.clientY, items: [
      { label: wt('Add horizontal line at %1', priceText(price)), key: 'hl' }, { separator: true },
      { label: s.hide ? wt('Show drawings') : wt('Hide drawings'), key: 'hide' },
      { label: wt('Remove all drawings'), key: 'clear', disabled: !s.drawings.length }, { separator: true },
      { label: wt('Reset chart view'), key: 'reset' }],
      pick: (k) => {
        if (k === 'hl') s.drawings.push({ kind: 'hline', t: [0], p: [price] })
        else if (k === 'hide') s.hide = !s.hide
        else if (k === 'clear') s.drawings = []
        else if (k === 'reset') { s.range = ''; fitInitial() }
        repaint()
      } })
  }
  const setTimeframe = (tf: string) => { if (tf === s.tf && s.bars.length) return; s.tf = tf; s.range = ''; load() }
  const applyRange = (r: string) => {
    const tf = RANGE_TF[r] ?? '4h'
    s.range = r
    if (tf !== s.tf || !s.bars.length) { s.tf = tf; load(r) } else { fitInitial(); repaint() }
  }
  const click = (id: string, gx: number, gy: number) => {
    const menuOf = (items: [string, string][], current: string | null, pick: (k: string) => void) =>
      setMenu({ x: gx, y: gy, items: items.map(([label, key]) => (label ? { label, key, checkable: current !== null, checked: key === current } : { separator: true })), pick })
    if (id.startsWith('tf:')) setTimeframe(id.slice(3))
    else if (id === 'tfmenu') menuOf(ALL_TF.map((t) => [tfLabel(t), t]), s.tf, (k) => setTimeframe(k))
    else if (id.startsWith('type:')) { const t = id.slice(5); s.type = t === 'bars' ? 0 : t === 'area' ? 4 : 1 }
    else if (id === 'typemenu') menuOf([[wt('Bars'), '0'], [wt('Candles'), '1'], [wt('Hollow candles'), '2'], [wt('Line'), '3'], [wt('Area'), '4'], [wt('Heikin Ashi'), '5']], String(s.type),
      (k) => { s.type = Number(k) as Type; repaint() })
    else if (id === 'compare') {
      const cands = ins?.category === 'Forex' ? ['EURUSD', 'GBPUSD', 'USDJPY', 'AUDUSD', 'USDCAD', 'USDCHF', 'NZDUSD', 'DXY', 'XAUUSD']
        : ins?.category === 'Crypto' ? ['BTCUSD', 'ETHUSD', 'SOLUSD', 'NDX', 'XAUUSD']
        : ins?.category === 'Commodity' ? ['XAUUSD', 'XAGUSD', 'WTI', 'BRENT', 'COPPER', 'DXY', 'SPX'] : ['SPX', 'NDX', 'DOW', 'RUT', 'DAX', 'NIKKEI', 'DXY', 'XAUUSD', 'US10Y']
      const it: [string, string][] = cands.filter((c) => c !== symbol).map((c) => [display(c) === c && find(c) ? find(c)!.name : display(c), c])
      if (s.cmpSym) it.push(['', ''], [wt('Remove compare'), '-'])
      menuOf(it, s.cmpSym, (k) => { if (k === '-') { s.cmpSym = ''; s.cmp = []; repaint() } else if (k) { loadCompare(k); repaint() } })
    } else if (id === 'indicators') {
      const keys: [string, 'vol' | 'sma20' | 'sma50' | 'sma200' | 'ema21' | 'boll'][] = [[wt('Volume'), 'vol'], ['SMA 20', 'sma20'], ['SMA 50', 'sma50'], ['SMA 200', 'sma200'], ['EMA 21', 'ema21'], [wt('Bollinger Bands 20, 2'), 'boll']]
      setMenu({ x: gx, y: gy, items: keys.map(([l, k]) => ({ label: l, key: k, checkable: true, checked: s[k] })), pick: (k) => { const kk = k as typeof keys[0][1]; s[kk] = !s[kk]; repaint() } })
    } else if (id === 'snapshot') snapshot()
    else if (id.startsWith('range:')) applyRange(id.slice(6))
    else if (id.startsWith('scale:')) { const k = id.slice(6); if (k === 'log') { s.log = !s.log; s.auto = true } else if (k === '%') s.pct = !s.pct; else s.auto = !s.auto }
    else if (id.startsWith('tool:')) { s.tool = id.slice(5) as Tool; s.placing = false; s.pending = null; s.mFrom = null }
    else if (id === 'magnet') s.magnet = !s.magnet
    else if (id.startsWith('nav:') && s.bars.length) {
      const vis = s.plot.w / s.barW
      if (id === 'nav:in' || id === 'nav:out') { const a = s.right; s.barW = Math.max(0.6, Math.min(60, s.barW * (id === 'nav:in' ? 1.25 : 0.8))); s.right = a }
      else if (id === 'nav:left') s.right -= vis * 0.25
      else if (id === 'nav:right') s.right += vis * 0.25
      else { s.range = ''; fitInitial() }
      s.range = ''; clampView()
    }
    repaint()
  }
  const snapshot = () => {
    s.inside = false; repaint()
    const c = cv.current!
    const done = () => { s.toast = wt('Chart image copied to the clipboard'); repaint(); setTimeout(() => { s.toast = ''; repaint() }, 1800) }
    // the write is asked at once, in the click, with the image still to come: WebKit (macOS, iOS) refuses a clipboard
    // write made later, in toBlob's callback (the click no longer counts), and nothing was copied
    const png = new Promise<Blob>((ok, no) => c.toBlob((b) => (b ? ok(b) : no(new Error('no image'))), 'image/png'))
    try { navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]).then(done, () => {}) } catch { /* no clipboard */ }
  }
  return (
    <>
      <canvas ref={cv} style={{ display: 'block', width: '100%', height: '100%', cursor }}
        onMouseMove={onMove} onMouseDown={onDown} onMouseUp={onUp} onDoubleClick={onDouble} onContextMenu={onContext}
        onMouseLeave={() => { s.inside = false; s.hoverHit = ''; repaint() }} />
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={menu.items} onPick={(k) => menu.pick(k)} onClose={() => setMenu(null)} /> : null}
      {prompt ? <Prompt x={prompt.x} y={prompt.y} title={wt('Text')} label={wt('Text on the chart:')} onDone={prompt.done} /> : null}
    </>
  )
}
