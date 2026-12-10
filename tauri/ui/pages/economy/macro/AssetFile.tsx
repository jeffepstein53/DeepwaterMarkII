// Economy › Macro "Asset File" (the Qt app's economy::AssetFile, painted by hand as there): dashboard (policy rate,
// sovereign curve, indicator table by tab, long-run cards) and the per-indicator detail view (history bars or area,
// compare, standard deviations, zoom by drag, caption, recorded history). One canvas in the page's scroll area, at the
// Qt geometry: the reference positions on desktop, one stacked column on phones (width < 700).
// Hooks: DW_MACRO_TAB (0–3), DW_MACRO_DETAIL, DW_MACRO_SCROLL (px), DW_MACRO_HOVER (x,y page coordinates).
import { useEffect, useMemo, useRef, useState } from 'react'
import { t, locale } from '../../../core/i18n'
import { hook, useInterval, usePageActive, usePageFocused, useRpc } from '../../../core/page'
import { useCanvas } from '../../../core/canvas'
import { onAccent } from '../../../core/theme'
import { TipBox } from '../../../kit'
import { measureCtx } from '../../global/look'
import { macroSeries, type Curve, type Economy, type EconomySheet, type Freq, type Ind, type IndicatorSheet, type MacroPoint, type MacroSeries } from '../../../api/macro'
import { bank as getBank, type Bank } from '../../../api/centralbanks'
import { eco } from '../eco'
import {
  adjust, bottom, bracket, button, C, cond, display, drawImage, drawIn, drawWrapped, elide, inside, micro, mono, R, rgba, right,
  sans, sectionHeading, sparkline, strokeRect, text, tooltip, width, wrappedHeight, type Rect, type TipRow,
} from '../paint'

const condF = (px: number, w = 600, sp = 0) => cond(px, w, sp)
interface Row { ind: Ind; fallback: Ind; label: string }
function rows(tab: number): Row[] {
  const r = (ind: Ind, fallback: Ind, label: string): Row => ({ ind, fallback, label: t('economy', label) })
  switch (tab) {
    case 1: return [r('Inflation', 'InflationAnnual', 'Inflation Rate (Annual)'), r('CoreInflation', 'CoreInflation', 'Core Inflation Rate (Annual)'),
      r('InflationAnnual', 'InflationAnnual', 'Inflation (Annual Average)'), r('Rate3m', 'Rate3m', '3M Interbank Rate'), r('Yield10y', 'Yield10y', '10Y Government Yield')]
    case 2: return [r('GdpQoq', 'GdpQoq', 'GDP (Quarter q/q)'), r('GdpYoy', 'GdpYoy', 'GDP (Annual y/y)'), r('RealGrowth', 'RealGrowth', 'Real GDP Growth (Annual)'),
      r('RetailSalesYoy', 'RetailSalesYoy', 'Retail Sales (Annual y/y)'), r('BusinessConf', 'BusinessConf', 'Business Confidence (OECD)'), r('ConsumerConf', 'ConsumerConf', 'Consumer Confidence (OECD)')]
    case 3: return [r('Unemployment', 'UnemploymentAnnual', 'Unemployment Rate'), r('UnemploymentAnnual', 'UnemploymentAnnual', 'Unemployment (ILO, Annual)'), r('Population', 'Population', 'Population')]
    default: return [r('PolicyRate', 'PolicyRate', 'Interest Rate'), r('GdpQoq', 'RealGrowth', 'GDP (Quarter q/q)'), r('Inflation', 'InflationAnnual', 'Inflation Rate (Annual)'),
      r('Unemployment', 'UnemploymentAnnual', 'Unemployment Rate'), r('BusinessConf', 'BusinessConf', 'Business Confidence (OECD)')]
  }
}
const tabLabels = () => [t('economy', 'MAIN INDICATOR'), t('economy', 'PRICES'), t('economy', 'GROWTH'), t('economy', 'LABOUR')]
const CARDS: Ind[] = ['GdpUsd', 'GdpPerCapita', 'Population', 'RealGrowth', 'Inflation', 'UnemploymentAnnual', 'CurrentAccount', 'GovDebt', 'FxReserves', 'Yield10y']
const FOOTNOTE = () => t('economy', 'LATEST REAL RECORDED VALUE PER INDICATOR FROM OFFICIAL AGENCIES (BIS · OECD · WORLD BANK · CENTRAL BANKS; ANNUAL WHERE TAGGED). PERIOD = REFERENCE PERIOD OF THE VALUE. NEVER ESTIMATED. CLICK A ROW FOR ITS FULL HISTORY.')
const ADV_NOTE = () => t('economy', 'OFFICIAL SOURCES ONLY — WORLD BANK · BIS · OECD. USE THE RANGE BUTTONS TO CHANGE THE WINDOW.')
const tenor = (l: string) => { let s = l.replace(' Mo', t('economy', ' Mo')).replace(' Yr', t('economy', ' Yr')); if (s === 'Long') s = t('economy', 'Long'); return s }
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const val = (p: MacroPoint | undefined) => (p && fin(p.value) ? p.value : NaN)

// ------------------------------------------------------------------------------------------------ formats (MacroStore)
const grouped = (v: number, d: number) => v.toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d })
/** formatValue of the Qt app (store.rs format_value). */
export function fmtValue(info: IndicatorSheet['info'] | undefined, v: number | null | undefined): string {
  if (!info || !fin(v)) return '—'
  const { unit, decimals, ind } = info
  if (ind === 'GdpPerCapita') return (v < 0 ? '-$' : '$') + grouped(Math.abs(v), 0)
  if (unit === 'USD') { const a = Math.abs(v), s = v < 0 ? '-$' : '$'; return a >= 1e12 ? `${s}${(a / 1e12).toFixed(2)}T` : a >= 1e9 ? `${s}${(a / 1e9).toFixed(2)}B` : a >= 1e6 ? `${s}${(a / 1e6).toFixed(2)}M` : `${s}${grouped(a, 0)}` }
  if (ind === 'Population') return v >= 1e9 ? `${(v / 1e9).toFixed(2)}B` : v >= 1e6 ? `${(v / 1e6).toFixed(1)}M` : `${grouped(v / 1e3, 1)}K`
  const x = Math.abs(v) * 10 ** decimals < 0.5 ? 0 : v
  return x.toFixed(decimals) + (unit === '%' ? '%' : '')
}
const dt = (d: string) => new Date(d.slice(0, 10) + 'T12:00:00Z')
const loc = (d: string, o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), { ...o, timeZone: 'UTC' }).format(dt(d))
/** i18n::locale().toString(d, "MMM yyyy") / "MMMM yyyy" / "MMM yy" */
const monYear = (d: string) => `${loc(d, { month: 'short' })} ${d.slice(0, 4)}`
const monthYearLong = (d: string) => `${loc(d, { month: 'long' })} ${d.slice(0, 4)}`
const monYY = (d: string) => `${loc(d, { month: 'short' })} ${d.slice(2, 4)}`
/** formatPeriod: "Sep 2026", "Q3 2026", "2025", "12 Nov 2026". */
function formatPeriod(d: string | undefined, freq: Freq): string {
  if (!d) return '—'
  const y = Number(d.slice(0, 4)), m = Number(d.slice(5, 7))
  if (freq === 'A') return String(y)
  if (freq === 'Q') return t('economy', 'Q%1 %2', Math.floor((m - 1) / 3) + 1, y)
  if (freq === 'D') return `${Number(d.slice(8, 10))} ${loc(d, { month: 'short' })} ${y}`
  return monYear(d)
}
/** periodShort: "2026", "2026-Q3", "2026-10-28", "2026-09". */
function periodShort(p: MacroPoint | undefined, freq: Freq): string {
  if (!p) return '—'
  const y = p.date.slice(0, 4), m = Number(p.date.slice(5, 7))
  if (freq === 'A') return y
  if (freq === 'Q') return `${y}-Q${Math.floor((m - 1) / 3) + 1}`
  if (freq === 'D') return p.date.slice(0, 10)
  return p.date.slice(0, 7)
}
function lastYears(pts: MacroPoint[], years: number): MacroPoint[] {
  if (!pts.length || years >= 999) return pts
  const end = pts[pts.length - 1].date
  const from = `${Number(end.slice(0, 4)) - years}${end.slice(4, 10)}`
  return pts.filter((p) => p.date > from)
}
/** Direction of the recent trend: the last value against the mean of the 3 before. */
function trendDir(pts: MacroPoint[]): number {
  if (pts.length < 3) return 0
  const n = pts.length
  let m = 0, k = 0
  for (let i = Math.max(0, n - 4); i < n - 1; ++i) { m += val(pts[i]); ++k }
  m /= k
  const d = val(pts[n - 1]) - m
  return Math.abs(d) < 1e-9 ? 0 : d > 0 ? 1 : -1
}
function niceStep(span: number, target: number): number {
  const raw = span / Math.max(1, target)
  const mag = 10 ** Math.floor(Math.log10(Math.max(raw, 1e-9)))
  for (const m of [1, 2, 2.5, 5, 10]) if (m * mag >= raw) return m * mag
  return 10 * mag
}
function axisPct(v: number, step: number): string {
  const dec = step >= 1 ? 0 : step >= 0.1 ? (Math.abs(step * 2 - Math.round(step * 2)) < 1e-9 && step >= 0.5 ? 1 : 2) : 2
  let s = v.toFixed(dec)
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '')
  return s
}
function pctTrim(v: number, maxDec: number): string {
  if (!Number.isFinite(v)) return '—'
  let s = v.toFixed(maxDec)
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '')
  if (s === '-0') s = '0'
  return s + '%'
}
const arrow = (dir: number) => (dir >= 0 ? t('economy', '↗') : t('economy', '↘'))

// view state kept across economies, as the Qt widget (one AssetFile reused)
const keep = { tab: 0, cardRange: 1, detRange: 1, area: false, std: false }

// ------------------------------------------------------------------------------------------------ geometry (relayout)
interface Geo {
  phone: boolean; x: number; w: number; h: number
  close: Rect; summary: Rect; curvePlot: Rect; table: Rect; backBtn: Rect; headBox: Rect; chartBox: Rect; plot: Rect; caption: Rect; cal: Rect; frame: Rect
  tabRects: Rect[]; rowRects: Rect[]; cardRects: Rect[]; rangeRects: Rect[]; detRangeRects: Rect[]; typeRects: Rect[]
  stdRect: Rect; fcRect: Rect; compareRect: Rect
  dashY: number; advY: number; fnH: number; advTextH: number; hintY: number
}
const Z = R(0, 0, 0, 0)
function relayout(W: number, viewH: number, detail: boolean, tab: number, nPts: number, caption: string): Geo {
  const g = measureCtx()
  const phone = W < 700
  const w = phone ? W - 24 : W <= 1600 ? Math.min(1318, W - 64) : Math.min(W * 0.824, 2400)
  const x = Math.floor((W - w) / 2)
  const o: Geo = { phone, x, w, h: 0, close: phone ? R(W - 44, 10, 34, 34) : R(W - 37, 17, 20, 20), summary: Z, curvePlot: Z, table: Z, backBtn: Z, headBox: Z,
    chartBox: Z, plot: Z, caption: Z, cal: Z, frame: Z, tabRects: [], rowRects: [], cardRects: [], rangeRects: [], detRangeRects: [], typeRects: [Z, Z],
    stdRect: Z, fcRect: Z, compareRect: Z, dashY: 427, advY: 0, fnH: 30, advTextH: 0, hintY: 275 }
  if (!detail) {
    o.summary = R(x, 166, w, phone ? 396 : 231)
    o.curvePlot = phone ? R(o.summary.x + 70, o.summary.y + 150 + 64, o.summary.w - 70 - 19, 130) : R(o.summary.x + 509, o.summary.y + 51, o.summary.w - 509 - 19, 137)
    const tf = mono(12, 700, 1.2)
    if (phone) {
      o.dashY = bottom(o.summary) + 30
      let tx = x, ty = o.dashY + 12
      for (const lab of tabLabels()) {
        const tw = Math.ceil(width(g, lab, tf)) + 18
        if (tx > x && tx + tw > x + w) { tx = x; ty += 36 }
        o.tabRects.push(R(tx, ty, tw, 30)); tx += tw + 6
      }
    } else {
      o.dashY = 427
      let tx = x + Math.max(136, Math.ceil(width(g, t('economy', 'MACRO DASHBOARD'), mono(10, 400, 2.2))) + 14)
      for (const lab of tabLabels()) { const tw = Math.ceil(width(g, lab, tf)) + 18; o.tabRects.push(R(tx, 411, tw, 24)); tx += tw + 6 }
    }
    const n = rows(tab).length
    const rh = phone ? 56 : 36.5
    o.table = R(x, phone ? bottom(o.tabRects[o.tabRects.length - 1]) + 12 : 447, w, 26 + rh * n)
    for (let i = 0; i < n; ++i) o.rowRects.push(R(x, o.table.y + 26 + rh * i, w, rh))
    if (phone) {
      o.fnH = Math.ceil(wrappedHeight(g, FOOTNOTE(), mono(9, 400, 0.6), w)) + 4
      o.advY = bottom(o.table) + 8 + o.fnH + 22
    } else { o.fnH = 30; o.advY = bottom(o.table) + 57 }
    const af = mono(9, 400, 1.2)
    o.advTextH = phone || width(g, ADV_NOTE(), af) > w - 160 ? Math.ceil(wrappedHeight(g, ADV_NOTE(), af, w)) : 0
    const bw = phone ? [40, 46, 46, 46] : [28, 34, 34, 34]
    const ry = o.advTextH > 0 ? o.advY + 22 + o.advTextH + 8 : o.advY + 20, rH = phone ? 30 : 22
    let rx = x + w - 4
    const tmp: Rect[] = []
    for (let i = 3; i >= 0; --i) { tmp.unshift(R(rx - bw[i], ry, bw[i], rH)); rx -= bw[i] + 2 }
    o.rangeRects = tmp
    const cardsTop = o.advTextH > 0 ? ry + rH + 12 : o.advY + 54
    const cols = phone ? (w < 600 ? 1 : 2) : w >= 1150 ? 5 : 4
    const cw = (w - (cols - 1) * 7) / cols
    for (let i = 0; i < 10; ++i) o.cardRects.push(R(x + (i % cols) * (cw + 7), cardsTop + Math.floor(i / cols) * 88, cw, 80))
    o.h = Math.floor(bottom(o.cardRects[9]) + 34)
    return o
  }
  {
    const bw = width(g, t('economy', '← BACK TO DASHBOARD'), mono(11, 400, 1.5)) + 22
    o.backBtn = R(x, phone ? 130 : 132, bw - 18 > 165 ? Math.ceil(bw) : 165, phone ? 34 : 28)
  }
  o.headBox = R(x, phone ? 172 : 168, w, phone ? 84 : 36)
  const bf = mono(11, 700, 0.6)
  const tw = (s: string, minW: number) => { const v = Math.ceil(width(g, t('economy', s), bf)); return v + 4 > minW ? v + 14 : minW }
  const vh = viewH > 0 ? viewH : 930
  if (phone) {
    const T = bottom(o.headBox) + 10
    let xx = x + 14
    for (const wd of [38, 40, 46, 46]) { o.detRangeRects.push(R(xx, T + 12, wd, 30)); xx += wd + 1 }
    const bw1 = tw('BAR', 46), bw2 = tw('AREA', 52)
    o.typeRects = [R(x + w - 14 - bw2 - 1 - bw1, T + 12, bw1, 30), R(x + w - 14 - bw2, T + 12, bw2, 30)]
    o.stdRect = R(x + 10, T + 50, tw('STANDARD DEVIATIONS', 148), 32)
    o.fcRect = R(right(o.stdRect) + 5, T + 50, tw('FORECAST', 74), 32)
    o.compareRect = R(x + 10, T + 90, w - 20, 32)
    o.hintY = -1
    const ph = Math.max(220, Math.min(360, vh * 0.42))
    o.plot = R(x + 24, T + 150, w - 24 - 74, ph)
    o.chartBox = R(x, T, w, bottom(o.plot) + 37 - T)
    o.frame = R(x + 10, T + 132, w - 20, bottom(o.chartBox) - 7 - (T + 132))
    const capH = Math.ceil(wrappedHeight(g, caption, condF(14, 500), w - 20))
    o.caption = R(x, bottom(o.chartBox) + 10, w, capH + 34)
  } else {
    const ch = vh < 930 ? Math.max(380, Math.min(602, vh - 40)) : Math.max(602, Math.min(1000, 602 + vh - 930))
    o.chartBox = R(x, 214, w, ch)
    o.plot = R(x + 24, 307, w - 24 - 74, ch - 130)
    o.frame = R(x + 10, 289, w - 20, ch - 82)
    o.caption = R(x, bottom(o.chartBox) + 10, w, 36)
    let xx = x + 14
    for (const wd of [26, 28, 34, 34]) { o.detRangeRects.push(R(xx, 226, wd, 22)); xx += wd + 1 }
    o.stdRect = R(x + 147, 224, tw('STANDARD DEVIATIONS', 148), 26)
    o.fcRect = R(right(o.stdRect) + 5, 224, tw('FORECAST', 74), 26)
    const bw1 = tw('BAR', 34), bw2 = tw('AREA', 40)
    o.typeRects = [R(right(o.fcRect) + 10, 226, bw1, 22), R(right(o.fcRect) + 11 + bw1, 226, bw2, 22)]
    o.compareRect = R(x + w - 303, 224, 292, 25)
    o.hintY = 275
  }
  const nCal = Math.min(8, nPts)
  o.cal = R(x, bottom(o.caption) + 8, w, 26 + 26 + 27 * Math.max(1, nCal) + 3)
  o.h = Math.floor(bottom(o.cal) + 23)
  return o
}

// ------------------------------------------------------------------------------------------------ component
export function AssetFile({ iso, onClose, rev, top = 36 }: { iso: string; onClose: () => void; rev: number; top?: number }) {
  const active = usePageActive()
  const focused = usePageFocused()   // the keys: the split view's other pane keeps its own
  const sheet = useRpc<EconomySheet | null>('macro.sheet', { iso2: iso }, [iso, rev])
  const curve = useRpc<Curve>('macro.yieldCurve', { iso2: iso }, [iso, rev])
  const all = useRpc<Economy[]>('macro.economies', {}, [])
  const sh = sheet.data
  const [bankData, setBank] = useState<Bank | null>(null)
  useEffect(() => {
    const id = sh?.economy.bank
    if (!id) { setBank(null); return }
    let live = true // another country's bank, asked before a switch, is dropped
    getBank(id).then((b) => { if (live) setBank(b) }).catch(() => { if (live) setBank(null) })
    return () => { live = false }
  }, [sh?.economy.bank, rev])
  const [, force] = useState(0)
  const redraw = () => force((n) => n + 1)
  const [tab, setTabS] = useState(() => { const h = hook('DW_MACRO_TAB'); if (h != null) keep.tab = Math.max(0, Math.min(3, Number(h) || 0)); return keep.tab })
  const setTab = (v: number) => { keep.tab = v; setTabS(v) }
  const [detail, setDetail] = useState<Ind | null>(() => {
    const d = hook('DW_MACRO_DETAIL')
    const m: Record<string, Ind> = { inflation: 'Inflation', rate: 'PolicyRate', gdp: 'GdpQoq', unemployment: 'Unemployment', confidence: 'BusinessConf' }
    return d ? m[d] ?? 'Inflation' : null
  })
  const [win, setWin] = useState<[number, number] | null>(null)   // zoom window (indices into the range's points)
  const [cmpText, setCmpText] = useState('')
  const [cmpIso, setCmpIso] = useState<string | null>(null)
  const [cmp, setCmp] = useState<MacroSeries | null>(null)
  const [focus, setFocus] = useState(false)
  const [mouse, setMouse] = useState<[number, number]>([-1, -1])
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  const drag = useRef<{ x0: number; x1: number } | null>(null)
  const [, setDragRev] = useState(0)
  const scroller = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  useEffect(() => {
    const el = scroller.current
    if (!el) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el); setSize({ w: el.clientWidth, h: el.clientHeight })
    return () => ro.disconnect()
  }, [])
  // a new economy: dashboard, no compare (Qt setEconomy)
  const first = useRef(true)
  useEffect(() => {
    if (first.current) { first.current = false; return }
    setDetail(null); setCmpIso(null); setCmp(null); setCmpText(''); if (scroller.current) scroller.current.scrollTop = 0
  }, [iso])
  useEffect(() => { setWin(null) }, [detail, iso])
  // hooks: scroll and hover once data had time to arrive
  useEffect(() => {
    const delay = Number(hook('DW_MACRO_HOOK_DELAY') ?? 3000)
    const sc = Number(hook('DW_MACRO_SCROLL') ?? 0), hv = hook('DW_MACRO_HOVER')
    if (!sc && !hv) return
    const id = window.setTimeout(() => {
      if (sc > 0 && scroller.current) scroller.current.scrollTop = sc
      const p = hv?.split(',').map(Number)
      if (p && p.length === 2) setMouse([p[0], p[1] - top + (scroller.current?.scrollTop ?? 0)])
    }, delay)
    return () => clearTimeout(id)
  }, [])
  // blink of the caret after ASSET FILE: only its square is painted again (below), not the whole file twice a second
  const blink = useRef(0)
  const caretX = useRef(-1)

  const info = (i: Ind) => sh?.indicators.find((x) => x.info.ind === i)
  const series = (i: Ind): MacroSeries | undefined => { const s = info(i)?.series; return s && s.pts.length ? s : undefined }
  const rowSeries = (r: Row): { s: MacroSeries | undefined; fell: boolean } => {
    const s = series(r.ind)
    const stale = s && new Date(s.pts[s.pts.length - 1].date) < new Date(Date.now() - 2 * 365.25 * 86400e3)
    if ((!s || stale) && r.fallback !== r.ind) {
      const f = series(r.fallback)
      if (f && (!s || f.pts[f.pts.length - 1].date > s.pts[s.pts.length - 1].date)) return { s: f, fell: true }
    }
    return { s, fell: false }
  }
  // detail series
  const detRow = detail ? rows(tab).find((r) => r.ind === detail) : undefined
  const ser: MacroSeries | undefined = detail ? (detRow ? rowSeries(detRow).s : undefined) ?? series(detail) : undefined
  const serInfo = info(ser?.ind ?? detail ?? 'Inflation')?.info
  const detName = detRow?.label ?? serInfo?.name ?? ''
  useEffect(() => {
    if (!cmpIso || cmpIso === iso || !ser) { setCmp(null); return }
    // dropped once the comparison is cleared or changed: a late answer would bring a cleared series back
    let live = true
    macroSeries(cmpIso, ser.ind).then((c) => { if (live) setCmp(c) }).catch(() => { if (live) setCmp(null) })
    return () => { live = false }
  }, [cmpIso, ser?.ind, iso, rev])
  const detRangeYears = [3, 5, 10, 999][keep.detRange]
  const window_ = useMemo(() => {
    let w = lastYears(ser?.pts ?? [], detRangeYears)
    if (win && win[1] < w.length && win[0] <= win[1]) w = w.slice(win[0], win[1] + 1)
    return w
  }, [ser, detRangeYears, win])
  const econ = sh?.economy
  const captionText = (() => {
    if (ser && econ) {
      const n = ser.pts.length, cur = val(ser.pts[n - 1]), pri = val(ser.pts[n - 2])
      const dir = !Number.isFinite(pri) ? '' : cur > pri ? t('economy', 'up from') : cur < pri ? t('economy', 'down from') : t('economy', 'unchanged from')
      let s = t('economy', 'Latest %1 for %2: %3, for %4', detName, econ.displayName, fmtValue(serInfo, cur),
        ser.freq === 'M' ? monthYearLong(ser.pts[n - 1].date) : formatPeriod(ser.pts[n - 1].date, ser.freq))
      if (dir) s += t('economy', ', %1 %2 previously', dir, fmtValue(serInfo, pri))
      if (window_.length) {
        const vs = window_.map(val)
        s += t('economy', '. Real range over the visible window: %1 to %2, averaging %3.', fmtValue(serInfo, Math.min(...vs)), fmtValue(serInfo, Math.max(...vs)),
          (vs.reduce((a, b) => a + b, 0) / vs.length).toFixed(2))
      }
      return s
    }
    return sh?.loading ? t('economy', 'Loading the series…') : t('economy', 'No official series for this indicator and economy.')
  })()
  const geo = useMemo(() => relayout(size.w, size.h, !!detail, tab, ser?.pts.length ?? 0, captionText),
    [size.w, size.h, detail, tab, ser?.pts.length, captionText])

  // keys: Escape (detail → dashboard → globe), Ctrl+K (compare)
  useEffect(() => {
    if (!focused) return
    const k = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { if (detail) setDetail(null); else onClose() }
      else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && detail) { e.preventDefault(); input.current?.focus(); input.current?.select() }
    }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [focused, detail, onClose])

  // ---------------------------------------------------------------------------------------------- paint
  const ref = useCanvas((g) => {
    const o = geo
    if (!o.w) return
    g.fillStyle = eco.pageBg(); g.fillRect(0, 0, size.w, o.h)
    const [mx, my] = mouse
    // header
    const adv = micro(g, o.x - 1, 33, t('economy', 'ASSET FILE'), C('#58554d'), 10, 4)
    caretX.current = o.x + adv + 3
    if (blink.current % 2 === 0) { g.fillStyle = eco.amber(); g.fillRect(caretX.current, 24, 6, 11) }
    if (econ) {
      drawImage(g, econ.flag, o.x, 60, 44, 28, redraw)
      const name = econ.displayLongName.toUpperCase()
      const room = o.phone ? o.w - 55 : o.w - 100, minPx = o.phone ? 18 : 30
      let px = 52
      while (px > minPx && width(g, name, condF(px, 700, 2.4)) > room) px -= 2
      const f = condF(px, 700, 2.4)
      text(g, o.x + 55, o.phone ? 74 + px * 0.36 : 93, o.phone ? elide(g, name, f, room) : name, f, C('#f5f4ef'))
    }
    {
      const gr = g.createLinearGradient(o.x, 0, o.x + o.w, 0)
      gr.addColorStop(0, C('#8a7a2a')); gr.addColorStop(0.5, C('#3a3214')); gr.addColorStop(1, rgba(40, 34, 14, 0))
      g.fillStyle = gr; g.fillRect(o.x, 121, o.w, 1)
    }
    {
      const hc = inside(o.close, mx, my), cx = o.close.x + o.close.w / 2, cy = o.close.y + o.close.h / 2
      g.strokeStyle = hc ? eco.amber() : C('#8a877e'); g.lineWidth = 1.3
      g.beginPath(); g.moveTo(cx - 4.5, cy - 4.5); g.lineTo(cx + 4.5, cy + 4.5); g.moveTo(cx + 4.5, cy - 4.5); g.lineTo(cx - 4.5, cy + 4.5); g.stroke()
    }
    if (detail) paintDetail(g, o, mx, my); else paintDashboard(g, o, mx, my)
  }, [geo, sh, curve.data, bankData, mouse, detail, tab, cmp, window_, focus, keep.cardRange, keep.detRange, keep.area, keep.std, drag.current?.x1])
  useInterval(() => {
    blink.current += 1
    if (caretX.current < 0) return
    ref.repaintRect(caretX.current, 24, 6, 11, (g) => {
      g.fillStyle = eco.pageBg(); g.fillRect(caretX.current - 1, 23, 8, 13)
      if (blink.current % 2 === 0) { g.fillStyle = eco.amber(); g.fillRect(caretX.current, 24, 6, 11) }
    })
  }, 500)

  function paintDashboard(g: CanvasRenderingContext2D, o: Geo, mx: number, my: number) {
    sectionHeading(g, o.x, 148, o.x + o.w, t('economy', 'SUMMARY'))
    paintSummary(g, o, mx, my)
    micro(g, o.x, o.dashY, t('economy', 'MACRO DASHBOARD'), C('#5b5851'), 10, 2.2)
    tabLabels().forEach((lab, i) => {
      const r = o.tabRects[i]
      if (i === tab) { g.beginPath(); g.roundRect(r.x, r.y, r.w, r.h, 2); g.fillStyle = C('#ffda00'); g.fill() }
      else { g.beginPath(); g.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.strokeStyle = inside(r, mx, my) ? C('#6b6343') : C('#2e2a1e'); g.lineWidth = 1; g.stroke() }
      drawIn(g, r, lab, mono(12, 700, 1.2), i === tab ? onAccent() : C('#edece9'), 'center')
    })
    paintTable(g, o, mx, my)
    drawWrapped(g, R(o.x, bottom(o.table) + 8, o.w, o.fnH), FOOTNOTE(), mono(9, 400, 0.6), C('#77746d'))
    sectionHeading(g, o.x, o.advY, o.x + o.w, t('economy', 'ADVANCED'))
    if (o.advTextH > 0) drawWrapped(g, R(o.x, o.advY + 22, o.w, o.advTextH + 2), ADV_NOTE(), mono(9, 400, 1.2), C('#534f47'))
    else micro(g, o.x, o.advY + 35, ADV_NOTE(), C('#534f47'), 9, 1.2)
    const rl = [t('economy', '5Y'), t('economy', '10Y'), t('economy', '20Y'), t('economy', 'MAX')]
    for (let i = 0; i < 4; ++i) button(g, o.rangeRects[i], rl[i], i === keep.cardRange, inside(o.rangeRects[i], mx, my), 11)
    paintCards(g, o)
  }

  function paintSummary(g: CanvasRenderingContext2D, o: Geo, mx: number, my: number) {
    const box = o.summary
    strokeRect(g, box, eco.boxBorder())
    bracket(g, box, C('#6b6343'))
    const pr = sh?.policy
    const lx = box.x + 17
    const who = econ && econ.bankName ? t('economy', '%1 · POLICY RATE', econ.displayBankName.toUpperCase()) : t('economy', 'POLICY RATE')
    micro(g, lx, box.y + 27, who, C('#5f5b54'), 9, 3)
    if (pr && fin(pr.rate)) {
      const big = mono(64, 700, 1)
      const v = pr.rate.toFixed(2)
      text(g, lx - 2, box.y + 95, v, big, eco.amberPale())
      text(g, lx + width(g, v, big) + 2, box.y + 95, '%', mono(20), C('#9b968e'))
      const tm = pr.fetched ? new Date(pr.fetched).toLocaleTimeString('en-GB', { hour12: false }) : '—'
      micro(g, lx, box.y + 120, pr.badge === 'BIS' ? t('economy', 'BIS FEED · %1', tm) : t('economy', 'PUBLIC FEED · %1', tm), C('#5e5b54'), 9, 1.5)
      micro(g, lx, box.y + 136, t('economy', 'AS OF %1 · %2', pr.asOf ?? '', pr.sourceName.split(' (')[0].toUpperCase()), C('#46433c'), 8, 1)
    } else {
      text(g, lx - 2, box.y + 95, '—', mono(56, 700), C('#5e5b54'))
      micro(g, lx, box.y + 120, econ && !econ.hasPolicyRate ? t('economy', 'NO POLICY-RATE SERIES (WORLD BANK DATA ONLY)') : t('economy', 'LOADING…'), C('#5e5b54'), 9, 1.5)
    }
    // sovereign curve (phones: under the policy rate, its date on the line below its title)
    const cv = curve.data
    const cx = o.phone ? box.x + 17 : box.x + 456, cy = o.phone ? box.y + 150 : box.y
    if (o.phone) { g.fillStyle = eco.hair(); g.fillRect(box.x + 17, cy, box.w - 34, 1) }
    micro(g, cx, cy + 27, cv?.monthly ? t('economy', 'SOVEREIGN RATES (OECD MONTHLY)') : t('economy', 'SOVEREIGN YIELD CURVE'), C('#5a574f'), 9, o.phone ? 1.5 : 3)
    if (cv?.asOf) {
      const s = cv.monthly ? t('economy', 'avg %1', monYear(cv.asOf)) : t('economy', 'as of %1', cv.asOf)
      if (o.phone) drawIn(g, R(cx, cy + 32, box.w - 34, 16), s, mono(10), C('#5a574f'))
      else drawIn(g, R(box.x, box.y + 16, box.w - 18, 16), s, mono(10), C('#5a574f'), 'right')
    }
    const pl = o.curvePlot
    if (!cv || !cv.pts.length) {
      drawIn(g, pl, curve.loading || cv?.pending ? t('economy', 'Loading curve…') : t('economy', 'No sovereign curve published for this economy'), mono(10), C('#5a574f'), 'center')
      return
    }
    const ys = cv.pts.map((p) => p.yield)
    const lo = Math.min(...ys), hi = Math.max(...ys), span = Math.max(0.2, hi - lo)
    let step = 0.05
    for (const c of [0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.75, 1.0, 2.0]) { step = c; if (span / c <= 5) break }
    let ylo = Math.floor((lo - step * 0.8) / step) * step
    const yhi = Math.ceil((hi + step * 0.3) / step) * step
    if (lo >= 0 && ylo < 0) ylo = 0
    const Y = (v: number) => bottom(pl) - ((v - ylo) / (yhi - ylo)) * pl.h
    for (let tk = ylo; tk <= yhi + 1e-9; tk += step) {
      const y = Y(tk)
      g.fillStyle = C('#1b1709'); g.fillRect(pl.x, Math.round(y), pl.w, 1)
      drawIn(g, R(pl.x - 60, y - 7, 54, 14), tk.toFixed(2) + '%', mono(10), C('#807d76'), 'right')
    }
    const n = cv.pts.length, slot = pl.w / n, bw = slot * 0.68
    let hov = -1
    if (inside(adjust(pl, 0, -10, 0, 0), mx, my)) hov = Math.max(0, Math.min(n - 1, Math.floor((mx - pl.x) / slot)))
    cv.pts.forEach((p, i) => {
      const x = pl.x + i * slot + (slot - bw) / 2, y = Y(p.yield)
      if (i === hov) { g.fillStyle = rgba(51, 38, 9, 200); g.fillRect(pl.x + i * slot, pl.y, slot, pl.h) }
      if (i === hov) g.fillStyle = C('#ffe455')
      else { const gr = g.createLinearGradient(0, y, 0, bottom(pl)); gr.addColorStop(0, C('#fdd50d')); gr.addColorStop(1, C('#88741a')); g.fillStyle = gr }
      g.fillRect(x, y, bw, bottom(pl) - y)
      if (i % 2 === 0 || n <= 7) drawIn(g, R(pl.x + i * slot - 20, bottom(pl) + 10, slot + 40, 14), tenor(p.label), sans(10), C('#7b7870'), 'center')
    })
    if (hov >= 0) tooltip(g, mx, my, tenor(cv.pts[hov].label), [{ swatch: eco.amber(), label: '', value: cv.pts[hov].yield.toFixed(3) + '%' }], box, false, [55, -87])
    drawIn(g, R(pl.x, bottom(box) - 16, pl.w, 12), cv.source.toUpperCase(), mono(8), C('#3e3b34'), 'right')
  }

  function rowLatest(r: Row): { s?: MacroSeries; fell: boolean; dir: number; lv: string; pv: string; per: string } {
    const { s, fell } = rowSeries(r)
    if (!s) return { fell, dir: 0, lv: '—', pv: '—', per: '' }
    const sInfo = info(s.ind)
    const n = s.pts.length
    let value = val(s.pts[n - 1]), prior = val(s.pts[n - 2])
    if (s.ind === 'PolicyRate') { const l = sInfo?.latest; value = l && fin(l.value) ? l.value : NaN; prior = l && fin(l.prior) ? l.prior : NaN }
    let per = periodShort(s.pts[n - 1], s.freq)
    if (s.ind === 'PolicyRate') {
      if (bankData && bankData.decisions.length && bankData.decisions[0].date) per = bankData.decisions[0].date.slice(0, 10)
      else if (sInfo?.latest.period) per = sInfo.latest.period.slice(0, 10)
    }
    return { s, fell, dir: trendDir(s.pts), lv: fmtValue(sInfo?.info, value), pv: fmtValue(sInfo?.info, prior), per }
  }

  function annualTag(g: CanvasRenderingContext2D, r: Rect) {
    g.beginPath(); g.roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.strokeStyle = C('#46c3d7'); g.lineWidth = 1; g.stroke()
    drawIn(g, r, t('economy', 'ANNUAL'), mono(8, 700, 0.8), C('#46c3d7'), 'center')
  }

  function paintTable(g: CanvasRenderingContext2D, o: Geo, mx: number, my: number) {
    const T = o.table, s = o.w / 1318
    g.fillStyle = C('#170d02'); g.fillRect(T.x, T.y, T.w, 26)
    strokeRect(g, T, eco.boxBorder())
    drawIn(g, R(T.x + 7, T.y, 300, 26), tabLabels()[tab], mono(9, 700, 1), C('#c8a921'))
    const rs = rows(tab)
    const loadingText = sh?.loading ? t('economy', 'loading…') : t('economy', 'no free official series')
    if (o.phone) {
      drawIn(g, R(T.x, T.y, T.w - 8, 26), t('economy', 'LATEST'), mono(9, 400, 1), C('#87837a'), 'right')
      rs.forEach((row, i) => {
        const r = o.rowRects[i]
        if (inside(r, mx, my)) { g.fillStyle = C('#1a1710'); g.fillRect(r.x + 1, r.y, r.w - 2, r.h) }
        g.fillStyle = eco.hair(); g.fillRect(r.x + 1, bottom(r) - 0.5, r.w - 2, 1)
        const L = rowLatest(row)
        const l1 = R(r.x + 8, r.y + 4, r.w - 16, 26), l2 = R(r.x + 8, r.y + 30, r.w - 16, 22)
        const tc = L.dir >= 0 ? C('#2cb1bf') : C('#e36062')
        const vf = mono(14, 700)
        const lw = width(g, L.lv, vf)
        drawIn(g, l1, L.lv, vf, L.s ? C('#f4edb9') : C('#5e5b54'), 'right')
        if (L.s) drawIn(g, R(right(l1) - lw - 18, l1.y, 16, l1.h), arrow(L.dir), sans(12, 700), tc, 'center')
        const nf = condF(15, 500)
        drawIn(g, l1, elide(g, row.label, nf, l1.w - lw - 28), nf, C('#e0dcd9'))
        if (!L.s) { drawIn(g, l2, loadingText, mono(9), C('#46433c'), 'right'); return }
        sparkline(g, R(l2.x, l2.y + 3, 64, l2.h - 6), L.s.pts.slice(-24).map(val), tc, 1.3)
        if (L.fell || L.s.freq === 'A') annualTag(g, R(l2.x + 72, l2.y + l2.h / 2 - 8, 50, 16))
        drawIn(g, l2, L.per, mono(11), C('#7a7770'), 'right')
        let x = right(l2) - width(g, L.per, mono(11)) - 16
        drawIn(g, R(x - 200, l2.y, 200, l2.h), L.pv, mono(13), C('#dddad6'), 'right')
        x -= width(g, L.pv, mono(13)) + 6
        drawIn(g, R(x - 200, l2.y, 200, l2.h), t('economy', 'PRIOR'), mono(9, 400, 1), C('#87837a'), 'right')
      })
      return
    }
    const hf = mono(9, 400, 1), hc = C('#87837a')
    const xTrend = T.x + 646 * s, xLatest = T.x + 922 * s, xPrior = T.x + 1080 * s, xRel = right(T) - 8
    drawIn(g, R(xTrend, T.y, 72 * s, 26), t('economy', 'TREND'), hf, hc, 'center')
    drawIn(g, R(xLatest - 120, T.y, 120, 26), t('economy', 'LATEST'), hf, hc, 'right')
    drawIn(g, R(xPrior - 120, T.y, 120, 26), t('economy', 'PRIOR'), hf, hc, 'right')
    drawIn(g, R(xRel - 120, T.y, 120, 26), t('economy', 'PERIOD'), hf, hc, 'right')
    rs.forEach((row, i) => {
      const r = o.rowRects[i]
      if (inside(r, mx, my)) { g.fillStyle = C('#1a1710'); g.fillRect(r.x + 1, r.y, r.w - 2, r.h) }
      g.fillStyle = eco.hair(); g.fillRect(r.x + 1, bottom(r) - 0.5, r.w - 2, 1)
      const L = rowLatest(row)
      const nf = condF(16, 500)
      drawIn(g, R(r.x + 7, r.y, 500, r.h), row.label, nf, C('#e0dcd9'))
      if (L.fell || L.s?.freq === 'A') annualTag(g, R(r.x + 7 + width(g, row.label, nf) + 10, r.y + r.h / 2 - 8, 50, 16))
      if (!L.s) {
        drawIn(g, R(xLatest - 200, r.y, 200, r.h), '—', mono(13), C('#5e5b54'), 'right')
        drawIn(g, R(xRel - 300, r.y, 300, r.h), loadingText, mono(9), C('#46433c'), 'right')
        return
      }
      const tc = L.dir >= 0 ? C('#2cb1bf') : C('#e36062')
      sparkline(g, R(xTrend, r.y + 6, 72 * s, r.h - 12), L.s.pts.slice(-24).map(val), tc, 1.3)
      drawIn(g, R(xLatest - 200, r.y, 200, r.h), L.lv, mono(14, 700), C('#f4edb9'), 'right')
      const lw = width(g, L.lv, mono(14, 700))
      drawIn(g, R(xLatest - lw - 18, r.y, 16, r.h), arrow(L.dir), sans(12, 700), tc, 'center')
      drawIn(g, R(xPrior - 200, r.y, 200, r.h), L.pv, mono(13), C('#dddad6'), 'right')
      drawIn(g, R(xRel - 200, r.y, 200, r.h), L.per, mono(11), C('#7a7770'), 'right')
    })
  }

  function paintCards(g: CanvasRenderingContext2D, o: Geo) {
    const yrs = [5, 10, 20, 999]
    CARDS.forEach((ci, i) => {
      const r = o.cardRects[i]
      strokeRect(g, r, eco.boxBorder())
      let ind = ci
      let s = series(ind)
      if (!s && ind === 'Inflation') { ind = 'InflationAnnual'; s = series(ind) }
      if (!s && ind === 'UnemploymentAnnual') { ind = 'Unemployment'; s = series(ind) }
      const inf = info(ci)?.info
      micro(g, r.x + 11, r.y + 19, inf?.shortName ?? '', C('#75726b'), 9, 2)
      if (s) drawIn(g, R(r.x, r.y + 10, r.w - 11, 12), s.freq === 'A' ? s.pts[s.pts.length - 1].date.slice(0, 4) : monYear(s.pts[s.pts.length - 1].date), mono(9), C('#5a564c'), 'right')
      if (!s) {
        text(g, r.x + 11, r.y + 50, '—', display(22, 700), C('#5e5b54'))
        text(g, r.x + 11, r.y + 69, sh?.loading ? t('economy', 'loading…') : t('economy', 'not published for this economy'), mono(9), C('#4d4942'))
        return
      }
      const sInf = info(ind)?.info
      const n = s.pts.length
      text(g, r.x + 11, r.y + 51, fmtValue(sInf, val(s.pts[n - 1])), condF(27, 700), C('#faf9f6'))
      const v = lastYears(s.pts, yrs[keep.cardRange]).map(val)
      if (v.length >= 2) {
        const sr = R(r.x + r.w * 0.62, r.y + 27, r.w * 0.38 - 12, 26)
        let lo = Infinity, hi = -Infinity
        for (const x of v) if (Number.isFinite(x)) { lo = Math.min(lo, x); hi = Math.max(hi, x) }
        if (hi === lo) { const d = Math.abs(lo) * 0.01 + 1e-9; lo -= d; hi += d }
        const m = (hi - lo) * 0.08; lo -= m; hi += m
        g.beginPath()
        let px = 0, py = 0
        v.forEach((x, k) => { px = sr.x + (sr.w * k) / (v.length - 1); py = bottom(sr) - ((x - lo) / Math.max(1e-12, hi - lo)) * sr.h; if (k) g.lineTo(px, py); else g.moveTo(px, py) })
        const gr = g.createLinearGradient(sr.x, 0, right(sr), 0); gr.addColorStop(0, C('#97892f')); gr.addColorStop(1, C('#f2e6c2'))
        g.strokeStyle = gr; g.lineWidth = 1.3; g.stroke()
        g.fillStyle = C('#f8eecb'); g.beginPath(); g.ellipse(px, py, 2.2, 2.2, 0, 0, Math.PI * 2); g.fill()
      }
      const cur = val(s.pts[n - 1]), pri = val(s.pts[n - 2])
      let chg = '', d = NaN
      if (Number.isFinite(pri)) {
        if (inf?.level && pri !== 0) { d = (cur / pri - 1) * 100; chg = (d >= 0 ? '+' : '') + d.toFixed(1) + '%' }
        else { d = cur - pri; chg = (d >= 0 ? '+' : '') + d.toFixed(2) + 'pp' }
      }
      const sc = eco.semantic(sInf?.goodWhenUp ?? 0, d)
      let x = r.x + 11
      const yb = r.y + 69
      if (Number.isFinite(d)) {
        g.fillStyle = sc; g.beginPath()
        if (d >= 0) { g.moveTo(x, yb); g.lineTo(x + 8, yb); g.lineTo(x + 4, yb - 8) } else { g.moveTo(x, yb - 8); g.lineTo(x + 8, yb - 8); g.lineTo(x + 4, yb) }
        g.fill()
        x += 12
        x += text(g, x, yb, chg, mono(9), sc)
      }
      text(g, x, yb, t('economy', ' vs prior · %1', s.source), mono(9), C('#4d4942'))
    })
  }

  function paintDetail(g: CanvasRenderingContext2D, o: Geo, mx: number, my: number) {
    {
      const h = inside(o.backBtn, mx, my)
      g.fillStyle = C('#1b1501'); g.fillRect(o.backBtn.x, o.backBtn.y, o.backBtn.w, o.backBtn.h)
      strokeRect(g, o.backBtn, h ? C('#6b6343') : C('#3f3824'))
      drawIn(g, o.backBtn, t('economy', '← BACK TO DASHBOARD'), mono(11, 400, 1.5), h ? eco.amber() : C('#898475'), 'center')
    }
    const n = ser?.pts.length ?? 0
    const last = ser ? val(ser.pts[n - 1]) : NaN, prior = ser ? val(ser.pts[n - 2]) : NaN
    {
      const b = o.headBox
      strokeRect(g, b, C('#45412f'))
      const nf = condF(17, 700)
      const periodLine = ser ? t('economy', 'Period %1   ·   Next release —', formatPeriod(ser.pts[n - 1].date, ser.freq)) : ''
      if (o.phone) {
        drawIn(g, R(b.x + 10, b.y + 4, b.w - 20, 26), elide(g, detName, nf, b.w - 20), nf, C('#efece8'))
        if (ser) {
          const l2 = R(b.x + 10, b.y + 30, b.w - 20, 26)
          const dir = trendDir(ser.pts)
          drawIn(g, R(l2.x, l2.y, 14, l2.h), arrow(dir), sans(12, 700), dir >= 0 ? C('#6ab8bb') : C('#e36062'), 'center')
          const v = fmtValue(serInfo, last)
          drawIn(g, R(l2.x + 18, l2.y, 200, l2.h), v, mono(13, 700), C('#fef4d9'))
          drawIn(g, R(l2.x + 28 + width(g, v, mono(13, 700)), l2.y, 300, l2.h), t('economy', 'Prior %1', fmtValue(serInfo, prior)), mono(12), C('#7f7c75'))
          drawIn(g, R(l2.x, b.y + 56, l2.w, 24), elide(g, periodLine, mono(10), l2.w), mono(10), C('#79766f'))
        }
      } else {
        drawIn(g, R(b.x + 10, b.y, 600, b.h), detName, nf, C('#efece8'))
        if (ser) {
          let x = b.x + 10 + width(g, detName, nf) + 10
          const dir = trendDir(ser.pts)
          drawIn(g, R(x, b.y, 14, b.h), arrow(dir), sans(12, 700), dir >= 0 ? C('#6ab8bb') : C('#e36062'), 'center')
          x += 15
          const v = fmtValue(serInfo, last)
          drawIn(g, R(x, b.y, 200, b.h), v, mono(13, 700), C('#fef4d9'))
          x += width(g, v, mono(13, 700)) + 10
          drawIn(g, R(x, b.y, 300, b.h), t('economy', 'Prior %1', fmtValue(serInfo, prior)), mono(12), C('#7f7c75'))
          drawIn(g, R(b.x, b.y, b.w - 12, b.h), periodLine, mono(10), C('#79766f'), 'right')
        }
      }
    }
    {
      const b = o.chartBox
      strokeRect(g, b, eco.boxBorderHi())
      const d0 = o.detRangeRects[0], d3 = o.detRangeRects[3]
      strokeRect(g, R(d0.x - 4, d0.y - 2, right(d3) - d0.x + 8, d0.h + 4), C('#2a2418'))
      const rl = [t('economy', '3Y'), t('economy', '5Y'), t('economy', '10Y'), t('economy', 'MAX')]
      for (let i = 0; i < 4; ++i) button(g, o.detRangeRects[i], rl[i], i === keep.detRange && !win, inside(o.detRangeRects[i], mx, my), 11)
      if (keep.std) { g.fillStyle = eco.amberDimFill(); g.fillRect(o.stdRect.x, o.stdRect.y, o.stdRect.w, o.stdRect.h) }
      strokeRect(g, o.stdRect, keep.std ? eco.amber() : C('#2a2418'))
      drawIn(g, o.stdRect, t('economy', 'STANDARD DEVIATIONS'), mono(11, 700, 0.6), keep.std || inside(o.stdRect, mx, my) ? eco.amber() : C('#8a8781'), 'center')
      strokeRect(g, o.fcRect, C('#2a2418'))
      drawIn(g, o.fcRect, t('economy', 'FORECAST'), mono(11, 700, 0.6), C('#4e4b45'), 'center')
      const [t0, t1] = o.typeRects
      strokeRect(g, R(t0.x - 4, t0.y - 2, right(t1) - t0.x + 8, t0.h + 4), C('#2a2418'))
      button(g, t0, t('economy', 'BAR'), !keep.area, inside(t0, mx, my), 11)
      button(g, t1, t('economy', 'AREA'), keep.area, inside(t1, mx, my), 11)
      const cr = o.compareRect
      g.fillStyle = C('#030200'); g.fillRect(cr.x, cr.y, cr.w, cr.h)
      strokeRect(g, cr, focus ? C('#6b6343') : C('#2a2418'))
      const mcx = cr.x + 13, mcy = cr.y + cr.h / 2 - 1
      g.strokeStyle = C('#8a877e'); g.lineWidth = 1.2
      g.beginPath(); g.ellipse(mcx, mcy, 4, 4, 0, 0, Math.PI * 2); g.moveTo(mcx + 3, mcy + 3); g.lineTo(mcx + 6, mcy + 6); g.stroke()
      const kc = R(right(cr) - 48, cr.y + 5, 40, 15)
      g.beginPath(); g.roundRect(kc.x, kc.y, kc.w, kc.h, 2); g.strokeStyle = C('#2e2b25'); g.lineWidth = 1; g.stroke()
      drawIn(g, kc, 'Ctrl K', mono(9), C('#494844'), 'center')
      if (o.hintY > 0) micro(g, b.x + 9, o.hintY, t('economy', 'DRAG ACROSS THE CHART TO ZOOM INTO A PERIOD · DOUBLE-CLICK TO RESET'), C('#56524b'), 10, 1.6)
      strokeRect(g, o.frame, C('#1b170d'))
      paintChart(g, o, o.plot, mx, my)
    }
    {
      const b = o.caption
      strokeRect(g, b, C('#3f3824'))
      const cf = condF(14, 500)
      const src = t('economy', '— SOURCE: %1 · %2', (ser?.source ?? '').toUpperCase(), (ser?.dataset ?? '').toUpperCase())
      if (o.phone) {
        drawWrapped(g, R(b.x + 10, b.y + 6, b.w - 20, b.h - 30), captionText, cf, C('#c6c4be'))
        micro(g, b.x + 10, bottom(b) - 10, src, C('#78756e'), 9, 0.6)
      } else {
        const el = elide(g, captionText, cf, b.w - 360)
        drawIn(g, R(b.x + 10, b.y, b.w, b.h), el, cf, C('#c6c4be'))
        micro(g, b.x + 10 + width(g, el, cf) + 4, b.y + b.h / 2 + 3, src, C('#78756e'), 9, 1.2)
      }
    }
    {
      const b = o.cal
      strokeRect(g, b, eco.boxBorder())
      micro(g, b.x + 9, b.y + 17, t('economy', 'RECORDED HISTORY (REAL OFFICIAL VALUES)'), C('#59564e'), o.phone ? 9 : 10, o.phone ? 1.2 : 4)
      const hd = R(b.x + 1, b.y + 26, b.w - 2, 26)
      g.fillStyle = C('#0f0a03'); g.fillRect(hd.x, hd.y, hd.w, hd.h)
      const hf = mono(9, 400, 1), hc = C('#85837d')
      const xa = b.x + b.w * 0.677, xc = right(b) - 10
      drawIn(g, R(b.x + 9, hd.y, 200, 26), t('economy', 'PERIOD'), hf, hc)
      drawIn(g, R(xa - 200, hd.y, 200, 26), t('economy', 'ACTUAL'), hf, hc, 'right')
      drawIn(g, R(xc - 300, hd.y, 300, 26), t('economy', 'CHANGE'), hf, hc, 'right')
      const cnt = Math.min(8, n)
      for (let i = 0; i < cnt; ++i) {
        const k = n - 1 - i
        const r = R(b.x + 1, bottom(hd) + i * 27, b.w - 2, 27)
        if (i > 0) { g.fillStyle = eco.hair(); g.fillRect(r.x, r.y, r.w, 1) }
        drawIn(g, R(r.x + 8, r.y, 300, r.h), periodShort(ser!.pts[k], ser!.freq), mono(12, 700), C('#fffdf9'))
        drawIn(g, R(xa - 200, r.y, 200, r.h), fmtValue(serInfo, val(ser!.pts[k])), mono(12, 700), C('#f8f3d3'), 'right')
        let ch = '—'
        if (k > 0) {
          const a = val(ser!.pts[k]), p = val(ser!.pts[k - 1]), d = a - p
          ch = serInfo?.level ? (d >= 0 ? '+' : '') + ((a / p - 1) * 100).toFixed(1) + '%' : (d >= 0 ? '+' : '') + d.toFixed(2)
        }
        drawIn(g, R(xc - 300, r.y, 300, r.h), ch, mono(12), C('#9a9790'), 'right')
      }
      if (!cnt) drawIn(g, R(b.x + 9, bottom(hd), 500, 27), '—', mono(11), C('#5e5b54'))
    }
  }

  function paintChart(g: CanvasRenderingContext2D, o: Geo, pl: Rect, mx: number, my: number) {
    const w = window_
    if (!w.length) {
      drawIn(g, pl, sh?.loading ? t('economy', 'Loading…') : t('economy', 'No official series for this indicator'), mono(11), C('#5e5b54'), 'center')
      return
    }
    const cmpMap = new Map<string, number>()
    for (const p of cmp?.pts ?? []) if (fin(p.value)) cmpMap.set(p.date, p.value)
    let lo = 1e18, hi = -1e18, sum = 0, sq = 0
    for (const p of w) { const v = val(p); lo = Math.min(lo, v); hi = Math.max(hi, v); sum += v }
    for (const p of w) { const c = cmpMap.get(p.date); if (c != null) { lo = Math.min(lo, c); hi = Math.max(hi, c) } }
    const mean = sum / w.length
    for (const p of w) sq += (val(p) - mean) ** 2
    const sd = w.length > 1 ? Math.sqrt(sq / (w.length - 1)) : 0
    if (keep.std) { lo = Math.min(lo, mean - 2 * sd); hi = Math.max(hi, mean + 2 * sd) }
    const isPct = serInfo?.unit === '%'
    const big = Math.abs(hi) >= 1e6
    const span = Math.max(hi - lo, Math.abs(hi) * 0.02 + 1e-9)
    const step = niceStep(span * 1.1, 17)
    let ylo = Math.floor(lo / step) * step - step
    if (lo >= 0 && ylo < 0) ylo = 0
    if (lo < 0 && hi > 0) ylo = Math.floor(lo / step) * step
    const yhi = Math.ceil(hi / step) * step + step
    const Y = (v: number) => bottom(pl) - ((v - ylo) / (yhi - ylo)) * pl.h
    for (let k = 0; ; ++k) {
      const tk = ylo + k * step
      if (tk > yhi + step * 1e-6 || k > 400) break
      const y = Math.round(Y(tk))
      g.fillStyle = C('#16130a'); g.fillRect(pl.x, y, pl.w, 1)
      drawIn(g, R(right(pl) + 7, y - 8, 70, 16), big ? fmtValue(serInfo, tk) : axisPct(tk, step) + (isPct ? '%' : ''), sans(11), C('#959391'))
    }
    const n = w.length, slot = pl.w / n, bw = Math.max(1, slot * 0.76)
    const base = ylo < 0 && yhi > 0 ? 0 : ylo
    const dragging = drag.current
    let hov = -1
    if (inside(adjust(pl, 0, -8, 0, 0), mx, my) && !dragging) hov = Math.max(0, Math.min(n - 1, Math.floor((mx - pl.x) / slot)))
    if (hov >= 0) { g.fillStyle = rgba(51, 38, 9, 220); g.fillRect(pl.x + hov * slot, pl.y, slot, pl.h) }
    if (!keep.area) {
      w.forEach((p, i) => {
        const x = pl.x + i * slot + (slot - bw) / 2, y0 = Y(base), y1 = Y(val(p))
        const top = Math.min(y0, y1), hgt = Math.abs(y1 - y0)
        if (i === hov) g.fillStyle = C('#ffe455')
        else if (val(p) < base) g.fillStyle = C('#f46a5d')
        else { const gr = g.createLinearGradient(0, y1, 0, bottom(pl)); gr.addColorStop(0, C('#fad615')); gr.addColorStop(1, C('#88780d')); g.fillStyle = gr }
        g.fillRect(x, top, bw, hgt)
      })
    } else {
      const line = new Path2D(), fill = new Path2D()
      w.forEach((p, i) => {
        const x = pl.x + (i + 0.5) * slot, y = Y(val(p))
        if (i === 0) { line.moveTo(x, y); fill.moveTo(x, Y(base)); fill.lineTo(x, y) } else { line.lineTo(x, y); fill.lineTo(x, y) }
      })
      fill.lineTo(pl.x + (n - 0.5) * slot, Y(base)); fill.closePath()
      const gr = g.createLinearGradient(0, pl.y, 0, bottom(pl)); gr.addColorStop(0, rgba(250, 214, 21, 110)); gr.addColorStop(1, rgba(136, 120, 13, 10))
      g.fillStyle = gr; g.fill(fill)
      g.strokeStyle = C('#fad615'); g.lineWidth = 1.6; g.stroke(line)
      if (hov >= 0) {
        g.beginPath(); g.ellipse(pl.x + (hov + 0.5) * slot, Y(val(w[hov])), 4, 4, 0, 0, Math.PI * 2)
        g.fillStyle = C('#ffe455'); g.fill(); g.strokeStyle = C('#0a0600'); g.lineWidth = 1.5; g.stroke()
      }
    }
    if (ylo < 0 && yhi > 0) { g.fillStyle = C('#5a5440'); g.fillRect(pl.x, Math.round(Y(0)), pl.w, 1) }
    const cmpName = all.data?.find((e) => e.iso2 === cmpIso)?.displayName ?? cmpIso ?? ''
    if (cmpMap.size) {
      g.beginPath()
      let open = false
      w.forEach((p, i) => {
        const c = cmpMap.get(p.date)
        if (c == null) { open = false; return }
        const x = pl.x + (i + 0.5) * slot, y = Y(c)
        if (!open) { g.moveTo(x, y); open = true } else g.lineTo(x, y)
      })
      g.strokeStyle = eco.cyan(); g.lineWidth = 1.6; g.stroke()
      drawIn(g, R(pl.x + 6, pl.y - 2, 400, 14), t('economy', '— ') + cmpName.toUpperCase() + '   ' + t('economy', '■ ') + (econ?.displayName ?? '').toUpperCase(), mono(10, 700), eco.cyan())
    }
    if (keep.std && sd > 0) {
      const mu = t('economy', 'μ')
      for (const [v, lab] of [[mean, mu], [mean + sd, '+1σ'], [mean - sd, '-1σ'], [mean + 2 * sd, '+2σ'], [mean - 2 * sd, '-2σ']] as [number, string][]) {
        const y = Y(v)
        g.strokeStyle = lab === mu ? C('#e9dca1') : C('#8a7e45'); g.lineWidth = 1; g.setLineDash([4, 3])
        g.beginPath(); g.moveTo(pl.x, y); g.lineTo(right(pl), y); g.stroke(); g.setLineDash([])
        drawIn(g, R(pl.x + 4, y - 15, 120, 13), lab + ' ' + fmtValue(serInfo, v), mono(10, 700), C('#e9dca1'))
      }
    }
    {
      const target = Math.max(4, Math.floor(pl.w / 64))
      const f = ser!.freq
      const monthsPer = f === 'A' ? 12 : f === 'Q' ? 3 : 1
      const spanMonths = n * monthsPer
      let every = 1
      for (const c of [1, 2, 3, 6, 12, 24, 36, 60]) { every = c; if (Math.floor(spanMonths / c) <= target) break }
      if (every < monthsPer) every = monthsPer
      const lf = sans(11)
      let lastRight = -1e9
      const everyBars = Math.max(1, Math.floor(every / monthsPer))
      w.forEach((p, i) => {
        if (i % everyBars !== 0) return
        const lab = f === 'A' || every >= 12 ? p.date.slice(0, 4) : monYY(p.date)
        const cx = pl.x + (i + 0.5) * slot, tw = width(g, lab, lf)
        if (cx - tw / 2 < lastRight + 8) return
        drawIn(g, R(cx - 40, bottom(pl) + 9, 80, 14), lab, lf, C('#92908d'), 'center')
        lastRight = cx + tw / 2
      })
    }
    if (dragging && Math.abs(dragging.x1 - dragging.x0) > 2) {
      const sel = R(Math.min(dragging.x0, dragging.x1), pl.y, Math.abs(dragging.x1 - dragging.x0), pl.h)
      g.fillStyle = rgba(245, 197, 24, 40); g.fillRect(sel.x, sel.y, sel.w, sel.h)
      g.strokeStyle = rgba(245, 197, 24, 140); g.lineWidth = 1
      g.beginPath(); g.moveTo(sel.x, sel.y); g.lineTo(sel.x, bottom(sel)); g.moveTo(right(sel), sel.y); g.lineTo(right(sel), bottom(sel)); g.stroke()
    }
    if (hov >= 0) {
      const v = val(w[hov])
      const tr: TipRow[] = [{ swatch: C('#ffd402'), label: econ?.displayName ?? iso, value: isPct ? pctTrim(v, Math.max(1, serInfo?.decimals ?? 1)) : fmtValue(serInfo, v).replace(/\.?0+%$/, '%') }]
      const c = cmpMap.get(w[hov].date)
      if (c != null) tr.push({ swatch: eco.cyan(), label: cmpName, value: fmtValue(serInfo, c) })
      tooltip(g, mx, my, formatPeriod(w[hov].date, ser!.freq), tr, R(0, 0, size.w - 6, o.h), true, [25, 30])
    }
  }

  // ---------------------------------------------------------------------------------------------- input
  const sensitive = (x: number, y: number, o: Geo) => {
    if (inside(o.close, x, y) || inside(o.backBtn, x, y) || inside(o.stdRect, x, y)) return true
    if (inside(adjust(o.curvePlot, 0, -10, 0, 0), x, y) || inside(adjust(o.plot, 0, -8, 0, 0), x, y)) return true
    for (const l of [o.tabRects, o.rowRects, o.rangeRects, o.detRangeRects, o.typeRects]) for (const r of l) if (inside(r, x, y)) return true
    return false
  }
  const local = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return [e.clientX - b.left, e.clientY - b.top] as [number, number] }
  const onMove = (e: React.MouseEvent) => {
    const [x, y] = local(e)
    const o = geo
    const was = sensitive(mouse[0], mouse[1], o)
    if (drag.current) { drag.current.x1 = Math.max(o.plot.x, Math.min(right(o.plot), x)); setDragRev((n) => n + 1) }
    let hand = inside(o.close, x, y)
    if (!detail) { for (const r of [...o.tabRects, ...o.rowRects, ...o.rangeRects]) hand ||= inside(r, x, y) }
    else { hand ||= inside(o.backBtn, x, y) || inside(o.stdRect, x, y); for (const r of [...o.detRangeRects, ...o.typeRects]) hand ||= inside(r, x, y) }
    ;(e.currentTarget as HTMLElement).style.cursor = hand ? 'pointer' : 'default'
    if (detail && inside(o.caption, x, y)) setTip({ x: e.clientX, y: e.clientY, text: captionText })
    else if (detail && inside(o.fcRect, x, y)) setTip({ x: e.clientX, y: e.clientY, text: t('economy', 'No free consensus-forecast source: forecasts are not shown.') })
    else if (tip) setTip(null)
    if (drag.current || was || sensitive(x, y, o)) setMouse([x, y])
  }
  const onDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return
    const [x, y] = local(e)
    const o = geo
    if (inside(o.close, x, y)) { onClose(); return }
    if (!detail) {
      for (let i = 0; i < o.tabRects.length; ++i) if (inside(o.tabRects[i], x, y)) { setTab(i); return }
      for (let i = 0; i < o.rangeRects.length; ++i) if (inside(o.rangeRects[i], x, y)) { keep.cardRange = i; redraw(); return }
      const rs = rows(tab)
      for (let i = 0; i < o.rowRects.length && i < rs.length; ++i) if (inside(o.rowRects[i], x, y)) { setDetail(rs[i].ind); return }
      return
    }
    if (inside(o.backBtn, x, y)) { setDetail(null); return }
    for (let i = 0; i < o.detRangeRects.length; ++i) if (inside(o.detRangeRects[i], x, y)) { keep.detRange = i; setWin(null); redraw(); return }
    if (inside(o.stdRect, x, y)) { keep.std = !keep.std; redraw(); return }
    if (inside(o.typeRects[0], x, y)) { keep.area = false; redraw(); return }
    if (inside(o.typeRects[1], x, y)) { keep.area = true; redraw(); return }
    if (inside(o.plot, x, y)) drag.current = { x0: x, x1: x }
  }
  const onUp = () => {
    const d = drag.current
    if (!d) return
    drag.current = null
    if (Math.abs(d.x1 - d.x0) > 8) {
      const n = window_.length
      if (n > 2) {
        const slot = geo.plot.w / n
        const a = Math.max(0, Math.min(n - 1, Math.floor((Math.min(d.x0, d.x1) - geo.plot.x) / slot)))
        const b = Math.max(0, Math.min(n - 1, Math.floor((Math.max(d.x0, d.x1) - geo.plot.x) / slot)))
        if (b - a >= 1) { const off = win ? win[0] : 0; setWin([off + a, off + b]) }
      }
    }
    redraw()
  }
  // compare: names containing the text (QCompleter, MatchContains)
  const pick = (name: string) => {
    const m = (all.data ?? []).find((e) => e.displayName.toLowerCase() === name.toLowerCase())
    setCmpIso(m && m.iso2 !== iso ? m.iso2 : null)
    if (m) setCmpText(m.displayName)
  }
  const options = focus && cmpText ? (all.data ?? []).filter((e) => e.displayName.toLowerCase().includes(cmpText.toLowerCase()) && e.displayName.toLowerCase() !== cmpText.toLowerCase()).slice(0, 12) : []
  const cr = geo.compareRect
  return (
    <div className="eco-file" ref={scroller}>
      <canvas ref={ref} style={{ display: 'block', width: size.w, height: geo.h }}
        onMouseMove={onMove} onMouseDown={onDown} onMouseUp={onUp}
        onDoubleClick={(e) => { const [x, y] = local(e); if (detail && inside(geo.plot, x, y)) setWin(null) }}
        onMouseLeave={() => { if (hook('DW_MACRO_HOVER')) return; drag.current = null; setMouse([-1, -1]); setTip(null) }} />
      {detail && cr.w > 0 && (
        <>
          <input ref={input} className="eco-cmp-input" placeholder={t('economy', 'Compare with…')} value={cmpText} spellCheck={false}
            style={{ left: cr.x + 24, top: cr.y + 3, width: cr.w - 84, height: cr.h - 6 }}
            onFocus={() => setFocus(true)} onBlur={() => setTimeout(() => setFocus(false), 150)}
            onChange={(e) => { setCmpText(e.target.value); if (!e.target.value) setCmpIso(null) }}
            onKeyDown={(e) => { if (e.key === 'Enter') pick(cmpText); if (e.key === 'Escape') { e.stopPropagation(); input.current?.blur() } }} />
          {cmpText && <button className="eco-cmp-clear" style={{ left: cr.x + cr.w - 60 + 2, top: cr.y + 5 }} onClick={() => { setCmpText(''); setCmpIso(null) }}>✕</button>}
          {options.length > 0 && (
            <div className="eco-cmp-pop" style={{ left: cr.x + 24, top: cr.y + cr.h, width: Math.max(220, cr.w - 84) }}>
              {options.map((e) => <div key={e.iso2} onMouseDown={(ev) => { ev.preventDefault(); pick(e.displayName) }}>{e.displayName}</div>)}
            </div>
          )}
        </>
      )}
      {tip && <TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>}
    </div>
  )
}
