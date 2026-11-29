import '../market.css'
// Painted widgets of Market › Seasonality (port of the Qt app's SeasonWidgets + SeasonStyle): toolbar, dropdown menu,
// seasonal trend chart (drag to select a period), win-rate pie, bar cards, risk metrics.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { map, alpha, mix, isDark, isDefault, FONT } from '../../../core/theme'
import { t } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { qdash, undash, DASH, DOT } from '../kit/qp'
import { SLOTS, monthAxis, monthFirstSlot, monthLastSlot, monthLong, slotLabel, periodPill, periodRange, isFull, type Period, type Stats } from '../../../api/seasonality'

export const ts = (s: string, ...a: unknown[]) => t('seasonal', s, ...a)
const BASE = {
  page: '#040302', strip: '#0f0a03', stripRule: '#2d2a1a', toolRule: '#2b2814', btnBorder: '#251f12', btnBg: '#0f0a03', btnText: '#cbcab4', open: '#3ec6d8',
  segActiveBg: '#00324a', segActiveText: '#3cc8d8', ring: '#c9b070', ringBright: '#d4b22a', menuBg: '#110b03', menuBorder: '#28281a', menuSel: '#352b05',
  menuSelSoft: '#2a2010', searchFocus: '#d4b020', title: '#e8e6e0', sub: '#8a877e', dim: '#6a665e', hint: '#62605a', label: '#696862', caption: '#96938d',
  gold: '#f2d632', sectionRule: '#1e1d17', card: '#080603', cardBorder: '#232217', rowRule: '#242418', pillBg: '#1f1741', pillText: '#9490a9',
  bandOdd: '#0f0d06', grid: '#14120a', zero: '#656345', cyan: '#3bc8de', fillTop: '#265b63', fillBottom: '#101206', today: '#4f706e', todayText: '#406b6c',
  crosshair: '#8b8b83', tipBg: '#0f0a03', tipBorder: '#2a2518', tipDate: '#a8a49c', selEdge: '#425e59', badgeBg: '#000f11', badgeBorder: '#1c3c40',
  badgeRedBg: '#2a0a05', badgeRedBorder: '#5a2620', clearText: '#afada2', up: '#1acde1', down: '#e4665c', valUp: '#2dd5ee', valDown: '#e9605b',
  barZero: '#3e3a20', barLabel: '#bdbcb8', pieRedTop: '#f96c6b', pieRedSide: '#5a2220', pieCyanTop: '#1cd5ec', pieCyanSide: '#05474e',
  volBg: '#0f0805', volBorder: '#2c2617', volYellow: '#f8da3c', volYellowPillBg: '#3a2d00', volYellowPill: '#c0a030', volCyan: '#26ddee', volCyanPillBg: '#013130',
  volCyanPill: '#4e7174', volRed: '#e97065', volRedPillBg: '#1a0805', volRedPill: '#9c4a40', tileBg: '#040302', tileBorder: '#252118', tileLabel: '#6f6c66',
  tileUp: '#5dc0d0', tileDown: '#e05a50', tileNeutral: '#b8b6b0', compare: '#e3c23a', actual: '#e8e6e0',
}
export type Colors = typeof BASE
/** Measured Deepwater colours mapped onto the current theme (at each call). */
export function col(): Colors {
  if (isDefault()) return BASE
  const o = {} as Colors
  for (const k of Object.keys(BASE) as (keyof Colors)[]) o[k] = map(BASE[k])
  return o
}
const ui = (px: number, w = 500) => `${w} ${px}px ${FONT.condensed}`
const mono = (px: number, w = 400) => `${w} ${px}px ${FONT.mono}`
function lsp(g: CanvasRenderingContext2D, v: number) { (g as any).letterSpacing = `${v}px` }
function txt(g: CanvasRenderingContext2D, s: string, x: number, cy: number, font: string, c: string, align: CanvasTextAlign = 'left', sp = 0) {
  g.font = font; lsp(g, sp); g.fillStyle = c; g.textAlign = align; g.textBaseline = 'middle'; g.fillText(s, align === 'right' ? x + sp : x, cy); lsp(g, 0)
}
function mw(g: CanvasRenderingContext2D, s: string, font: string, sp = 0) { g.font = font; lsp(g, sp); const w = g.measureText(s).width; lsp(g, 0); return w }
function rr(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) { g.beginPath(); (g as any).roundRect ? (g as any).roundRect(x, y, w, h, r) : g.rect(x, y, w, h) }
function wrapLines(g: CanvasRenderingContext2D, s: string, font: string, w: number) {
  g.font = font; const out: string[] = []; let line = ''
  for (const word of s.split(/\s+/)) { const tl = line ? line + ' ' + word : word; if (g.measureText(tl).width > w && line) { out.push(line); line = word } else line = tl }
  if (line) out.push(line)
  return out
}
export function signedPct(v: number | null | undefined, dec = 2): string {
  if (v == null || !Number.isFinite(v)) return '—'
  if (Math.abs(v) < 0.5 * Math.pow(10, -dec)) v = 0
  return (v >= 0 ? '+' : '') + v.toFixed(dec) + '%'
}
function periodPillBox(g: CanvasRenderingContext2D, right: number, top: number, s: string) {
  const c = col(), f = mono(10), w = mw(g, s, f, 1.5) + 12
  g.fillStyle = c.pillBg; rr(g, right - w, top, w, 15, 2); g.fill()
  txt(g, s, right - w / 2 + 0.5, top + 7.5, f, c.pillText, 'center', 1.5)
}
function cardFrame(g: CanvasRenderingContext2D, W: number, H: number) {
  const c = col()
  g.fillStyle = c.card; g.fillRect(0, 0, W, H); g.strokeStyle = c.cardBorder; g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
}
function cardTitle(g: CanvasRenderingContext2D, x: number, cy: number, s: string, maxW?: number) {
  let px = 14, sp = 2.2
  if (maxW != null) for (const [p2, s2] of [[14, 1.2], [13, 0.6], [12, 0.3], [11, 0]] as [number, number][]) {
    if (mw(g, s, mono(px, 700), sp) <= maxW) break
    px = p2; sp = s2
  }
  txt(g, s, x, cy, mono(px, 700), col().title, 'left', sp)
}

// ------------------------------------------------------------------------------------------------ toolbar
export const IT = { Asset: 0, Help: 1, Prev: 2, Next: 3, Years: 4, Filter: 5, Seg: 6, Compare: 13, Actual: 14, Index: 15, Refresh: 16 }
type Rect = [number, number, number, number]
export function toolPlace(W: number, wrap: boolean, texts: { asset: string; years: string; compare: string; actual: string }): { rects: Rect[]; height: number } {
  const g = document.createElement('canvas').getContext('2d')!
  const m = (s: string) => mw(g, s, ui(12))
  const rects: Rect[] = new Array(17).fill([0, 0, 0, 0])
  const h = wrap ? 32 : 26, rowH = 40
  let top = 6, x = 14
  const room = (w: number) => { if (!wrap) return; const right = top === 6 ? W - 44 : W - 10; if (x > 14 && x + w > right) { x = 14; top += rowH } }
  const button = (it: number, s: string, chev: boolean) => { const w = Math.round(m(s)) + (wrap ? 22 : 16) + (chev ? 14 : 0); room(w); rects[it] = [x, top, w, h]; x += w + 7 }
  button(IT.Asset, ts('Seasonality: %1', texts.asset), true)
  if (wrap) { room(2 + 32 + 9 + 64); x += 2; rects[IT.Help] = [x, top, 32, h]; x += 41; rects[IT.Prev] = [x, top, 32, h]; x += 32; rects[IT.Next] = [x, top, 32, h]; x += 39 }
  else { x += 2; rects[IT.Help] = [x, top + 5, 16, 16]; x += 26; x += 9; rects[IT.Prev] = [x - 2, top, 16, h]; x += 22; rects[IT.Next] = [x - 2, top, 16, h]; x += 20 }
  button(IT.Years, texts.years, true)
  button(IT.Filter, ts('Filter'), true)
  const seg = SEG()
  if (wrap) room(seg.reduce((a, s) => a + Math.max(34, m(s) + 14) + 3, 0) + 4)
  let sx = x + 3
  seg.forEach((s, i) => { const w = wrap ? Math.max(34, Math.round(m(s)) + 14) : Math.max(17, Math.round(m(s)) + 7); rects[IT.Seg + i] = [sx, top + 3, w, h - 6]; sx += w + 3 })
  x = sx - 3 + 4 + 7
  button(IT.Compare, texts.compare ? ts('vs %1', texts.compare) : ts('Compare'), true)
  button(IT.Actual, texts.actual, false)
  button(IT.Index, ts('Index (100)'), false)
  rects[IT.Refresh] = wrap ? [W - 40, 6, 32, h] : [W - 30, top + 4, 18, 18]
  return { rects, height: wrap ? top + h + 7 : 39 }
}
const SEG = () => [ts('Full'), ts('H1'), ts('H2'), ts('Q1'), ts('Q2'), ts('Q3'), ts('Q4')]
export function ToolBar({ wrap, texts, open, seg, segClicked, actual, index, onClick, hoverHook }: {
  wrap: boolean; texts: { asset: string; years: string; compare: string; actual: string }; open: number; seg: number; segClicked: boolean
  actual: boolean; index: boolean; onClick: (item: number, rect: Rect) => void; hoverHook?: { x: number; y: number } | null
}) {
  const [hover, setHover] = useState(-1)
  const [W, setW] = useState(0)
  const { rects } = toolPlace(W, wrap, texts)
  const hit = (x: number, y: number) => rects.findIndex((r) => x >= r[0] - 2 && x < r[0] + r[2] + 2 && y >= r[1] - 2 && y < r[1] + r[3] + 2)
  useEffect(() => { if (hoverHook) setHover(hit(hoverHook.x, hoverHook.y)) }, [hoverHook, W])
  const ref = useCanvas((g, w, H) => {
    if (w !== W) setW(w)
    const c = col()
    g.fillStyle = c.strip; g.fillRect(0, 0, w, H); g.fillStyle = c.toolRule; g.fillRect(0, H - 1, w, 1)
    const chev = (cx: number, cy: number, up: boolean, color: string) => {
      const d = up ? -1 : 1
      g.strokeStyle = color; g.lineWidth = 1.1; g.lineCap = 'round'; g.lineJoin = 'round'
      g.beginPath(); g.moveTo(cx - 3, cy - 1.5 * d); g.lineTo(cx, cy + 1.5 * d); g.lineTo(cx + 3, cy - 1.5 * d); g.stroke()
    }
    const boxed = (it: number, s: string, ch: boolean, on: boolean) => {
      const [x, y, bw, bh] = rects[it]
      g.strokeStyle = on ? c.ring : c.btnBorder; g.fillStyle = on ? mix(c.btnBg, c.ring, 0.1) : c.btnBg; g.lineWidth = 1
      rr(g, x + 0.5, y + 0.5, bw - 1, bh - 1, 2); g.fill(); g.stroke()
      const tc = open === it ? c.open : hover === it ? c.title : c.btnText
      txt(g, s, x + 8.5, y + bh / 2, ui(12), tc)
      if (ch) chev(x + bw - 11.5, y + bh / 2 + 0.5, open === it, tc)
    }
    boxed(IT.Asset, ts('Seasonality: %1', texts.asset), true, false)
    {
      const r = rects[IT.Help], cx = r[0] + r[2] / 2, cy = r[1] + r[3] / 2, hc = hover === IT.Help ? c.title : map('#8a877e')
      g.strokeStyle = hc; g.lineWidth = 1; g.beginPath(); g.arc(cx, cy, 6, 0, 7); g.stroke()
      txt(g, '?', cx, cy + 0.5, ui(10, 700), hc, 'center')
      g.fillStyle = c.btnBorder
      if (wrap) g.fillRect(r[0] + r[2] + 4, r[1] + 6, 1, r[3] - 12); else g.fillRect(r[0] + r[2] + 10, 10, 1, 20)
    }
    for (const it of [IT.Prev, IT.Next]) {
      const r = rects[it], mx = r[0] + r[2] / 2, my = r[1] + r[3] / 2 + 0.5, d = it === IT.Prev ? 1 : -1
      g.strokeStyle = hover === it ? c.title : c.btnText; g.lineWidth = 1.1; g.lineCap = 'round'
      g.beginPath(); g.moveTo(mx + 1.5 * d, my - 3.5); g.lineTo(mx - 1.5 * d, my); g.lineTo(mx + 1.5 * d, my + 3.5); g.stroke()
    }
    boxed(IT.Years, texts.years, true, false)
    boxed(IT.Filter, ts('Filter'), true, false)
    {
      const a = rects[IT.Seg], b = rects[IT.Seg + 6]
      g.strokeStyle = c.btnBorder; g.fillStyle = c.btnBg; rr(g, a[0] - 4 + 0.5, a[1] - 3 + 0.5, b[0] + b[2] - a[0] + 8 - 1, a[3] + 6 - 1, 2); g.fill(); g.stroke()
      SEG().forEach((s, i) => {
        const [x, y, w2, h2] = rects[IT.Seg + i], active = seg === i, hov = hover === IT.Seg + i
        if (active && !segClicked) { g.fillStyle = c.segActiveBg; rr(g, x + 0.5, y + 0.5, w2 - 1, h2 - 1, 2); g.fill() }
        if ((active && segClicked) || hov) { g.strokeStyle = active && segClicked ? c.ringBright : c.ring; rr(g, x + 0.5, y + 0.5, w2 - 1, h2 - 1, 4); g.stroke() }
        txt(g, s, x + w2 / 2, y + h2 / 2, ui(12), active ? c.segActiveText : c.btnText, 'center')
      })
    }
    boxed(IT.Compare, texts.compare ? ts('vs %1', texts.compare) : ts('Compare'), true, !!texts.compare)
    boxed(IT.Actual, texts.actual, false, actual)
    boxed(IT.Index, ts('Index (100)'), false, index)
    {
      const r = rects[IT.Refresh], cx = r[0] + r[2] / 2, cy = r[1] + r[3] / 2, rad = 5
      g.strokeStyle = hover === IT.Refresh ? c.title : map('#8a877e'); g.lineWidth = 1.2; g.lineCap = 'round'
      const A = (d: number) => (d * Math.PI) / 180
      g.beginPath(); g.arc(cx, cy, rad, -A(180), -A(30)); g.stroke()
      g.beginPath(); g.arc(cx, cy, rad, -A(360), -A(210)); g.stroke()
      const a1x = cx + rad * Math.cos(A(30)), a1y = cy - rad * Math.sin(A(30))
      g.beginPath(); g.moveTo(a1x, a1y); g.lineTo(a1x, a1y - 3); g.moveTo(a1x, a1y); g.lineTo(a1x - 3, a1y); g.stroke()
      const a2x = cx - rad * Math.cos(A(30)), a2y = cy + rad * Math.sin(A(30))
      g.beginPath(); g.moveTo(a2x, a2y); g.lineTo(a2x, a2y + 3); g.moveTo(a2x, a2y); g.lineTo(a2x + 3, a2y); g.stroke()
    }
  }, [W, wrap, texts.asset, texts.years, texts.compare, texts.actual, open, seg, segClicked, actual, index, hover])
  const tips: Record<number, string> = {
    [IT.Help]: ts("Seasonality: the average path of the calendar year over the chosen number of years, from real daily closes (Yahoo Finance).\nEach year starts at 0% on Jan 1; the curve is the mean of the yearly cumulative returns.\nPick a period (Full, H1…Q4) or drag on the chart: every card recomputes for it."),
    [IT.Prev]: ts('Previous asset'), [IT.Next]: ts('Next asset'), [IT.Actual]: ts("Overlay this year's real path on the seasonal average"),
    [IT.Index]: ts('Show the path rebased to 100 instead of a % return'), [IT.Refresh]: ts('Reload the daily history'), [IT.Compare]: ts('Overlay the seasonal path of another asset'),
  }
  return (
    <Tip text={tips[hover] ?? ''}>
      <canvas ref={ref} className="mk-canvas" style={{ cursor: hover >= 0 ? 'pointer' : 'default' }}
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setHover(hit(e.clientX - r.left, e.clientY - r.top)) }}
        onMouseLeave={() => setHover(-1)}
        onMouseDown={(e) => { const r = e.currentTarget.getBoundingClientRect(), i = hit(e.clientX - r.left, e.clientY - r.top); if (i >= 0 && e.button === 0) { const q = rects[i]; onClick(i, [q[0] + r.left, q[1] + r.top, q[2], q[3]]) } }} />
    </Tip>
  )
}

// ------------------------------------------------------------------------------------------------ menu
export interface MenuRow { text: string; tag: string; key: string; hint: string }
export function Menu({ x, y, width, rows, selected, search, note, rowFont = mono(12), strong = false, onPick, onClose }: {
  x: number; y: number; width: number; rows: MenuRow[]; selected: number; search: boolean; note?: string; rowFont?: string; strong?: boolean
  onPick: (key: string) => void; onClose: () => void
}) {
  const c = col()
  const [q, setQ] = useState('')
  const selKey = rows[selected]?.key
  const shown = rows.filter((r) => !q || [r.text, r.key, r.tag, r.hint].some((s) => s.toLowerCase().includes(q.toLowerCase())))
  const [hover, setHover] = useState(-1)
  const listRef = useRef<HTMLDivElement>(null)
  const [top, setTop] = useState(0)   // list scroll (px), for Qt's thin scroll indicator
  useEffect(() => { setHover(q ? (shown.length ? 0 : -1) : shown.findIndex((r) => r.key === selKey)) }, [q])
  useLayoutEffect(() => {
    const i = shown.findIndex((r) => r.key === selKey)
    if (listRef.current && i > 0 && !q) listRef.current.scrollTop = Math.min(i, Math.max(0, shown.length - 8)) * 25.5
  }, [])
  const rowsEl = shown.map((r, i) => {
    const sel = r.key === selKey, hov = i === hover
    return (
      <div key={r.key} onMouseEnter={() => setHover(i)} onMouseDown={() => onPick(r.key)}
        style={{ height: 25.5, display: 'flex', alignItems: 'center', padding: '0 8px', cursor: 'pointer', boxSizing: 'border-box', borderTop: '1px solid transparent', borderBottom: '1px solid transparent',
          background: sel ? (search || strong ? c.menuSel : c.menuSelSoft) : hov ? mix(c.menuBg, c.menuSel, 0.55) : 'transparent', backgroundClip: 'padding-box' }}>
        <span style={{ font: rowFont, fontWeight: sel && search ? 700 : undefined, color: sel ? c.title : c.btnText, flex: 1, whiteSpace: 'nowrap', overflow: 'hidden' }}>{r.text}</span>
        {r.tag ? <span style={{ font: mono(9), color: c.dim }}>{r.tag}</span> : null}
      </div>
    )
  })
  return (
    <>
      <div style={{ position: 'fixed', inset: 0, zIndex: 40 }} onMouseDown={onClose} />
      <div style={{ position: 'absolute', left: x, top: y, width, zIndex: 41, background: c.menuBg, border: `1px solid ${c.menuBorder}`, boxSizing: 'border-box', padding: '0 0 4px' }}>
        {search ? (
          <div style={{ position: 'relative', margin: '5px 5px 0' }}>
            {/* QLineEdit leading action: the 14 px pixmap shown at the 16 px small-icon size */}
            <svg width="16" height="16" viewBox="0 0 14 14" style={{ position: 'absolute', left: 6, top: 3.5 }}><circle cx="6" cy="6" r="3.8" fill="none" stroke={c.sub} strokeWidth="1.2" /><path d="M8.8 8.8L12 12" stroke={c.sub} strokeWidth="1.2" /></svg>
            <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder={ts('Search assets...')}
              onKeyDown={(e) => {
                if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setHover((h) => Math.max(0, Math.min(shown.length - 1, h + (e.key === 'ArrowDown' ? 1 : -1)))) }
                if (e.key === 'Enter' && shown[hover]) onPick(shown[hover].key)
                if (e.key === 'Escape') onClose()
              }}
              style={{ width: '100%', height: 23, boxSizing: 'border-box', background: c.menuBg, border: `1px solid ${c.searchFocus}`, borderRadius: 2, padding: '2px 4px 2px 32px', color: c.title, font: ui(12) }} />
          </div>
        ) : null}
        <div ref={listRef} className="mk-scroll" onScroll={(e) => setTop(e.currentTarget.scrollTop)} style={{ margin: search ? '7px 3px 0' : '5px 3px 0', height: search ? 258 - 36 - 2 : rows.length * 25.5, overflowY: search ? 'auto' : 'hidden' }}>
          {rowsEl}
          {search && !shown.length ? <div style={{ font: ui(12), color: c.dim, padding: '2px 8px' }}>{ts('No match')}</div> : null}
        </div>
        {search && shown.length > 8 ? (() => {   // thin scroll indicator (Qt: 2 px at width - 4, m_maxRows = 8)
          const lh = 258 - 36 - 2, n = shown.length, rowsTop = top / 25.5
          return <div style={{ position: 'absolute', right: 1, top: 35 + (lh * rowsTop) / n, width: 2, height: (lh * 8) / n, background: map('#3a3528'), pointerEvents: 'none' }} />
        })() : null}
        {note ? <div style={{ font: ui(10), color: c.dim, padding: '8px 12px 0' }}>{note}</div> : null}
      </div>
    </>
  )
}

// ------------------------------------------------------------------------------------------------ trend card
export function TrendCard({ title, sub, status, smooth, raw, today, compare, compareName, actual, actualName, index, period, onDrag, onClear, hoverHook }: {
  title: string; sub: string; status: string; smooth: (number | null)[]; raw: (number | null)[]; today: number; compare: (number | null)[]; compareName: string
  actual: (number | null)[]; actualName: string; index: boolean; period: Period; onDrag: (p: Period) => void; onClear: () => void; hoverHook?: { x: number; y: number } | null
}) {
  const [hv, setHv] = useState<{ x: number; y: number } | null>(null)
  const [drag, setDrag] = useState<{ a: number; b: number } | null>(null)
  const clearRef = useRef<Rect | null>(null)
  const geo = useRef({ W: 0, H: 0 })
  const plot = (W: number, H: number) => ({ l: 50, t: 77, w: W - 70, h: H - (W < 520 ? 126 : 114) })
  const slotAt = (x: number) => { const p = plot(geo.current.W, geo.current.H); return Math.max(0, Math.min(SLOTS - 1, Math.floor(((x - p.l) / p.w) * SLOTS))) }
  const H_ = hv ?? hoverHook ?? null
  const ref = useCanvas((g, W, H) => {
    geo.current = { W, H }
    const c = col(), narrow = W < 520
    cardFrame(g, W, H)
    cardTitle(g, 11, 21, title, narrow ? W - 22 : undefined)
    txt(g, sub, 11, 41, ui(11), c.sub)
    const pr = plot(W, H), pb = pr.t + pr.h, prr = pr.l + pr.w
    const X = (s: number) => pr.l + ((s + 0.5) * pr.w) / SLOTS
    for (let m = 1; m <= 12; m++) {
      const x0 = X(monthFirstSlot(m) - 0.5), x1 = X(monthLastSlot(m) + 0.5)
      if (m % 2 === 1) { g.fillStyle = c.bandOdd; g.fillRect(x0, pr.t, x1 - x0, pr.h + 2) }
      g.fillStyle = map('#17150b'); g.fillRect(Math.floor(x0), pr.t, 1, pr.h + 2)
      txt(g, monthAxis(m), (x0 + x1) / 2, pb + 7, mono(9), c.sub, 'center')
    }
    const foot = ts('Shown as a 3-day Gaussian-weighted moving average of the real cumulative return, for readability.')
    if (narrow) wrapLines(g, foot, ui(11), W - 22).slice(0, 2).forEach((l, k) => txt(g, l, 11, H - 31 + k * 14, ui(11), c.dim))
    else txt(g, foot, 11, H - 19, ui(11), c.dim)
    if (status || !smooth.length) { txt(g, status || ts('No data'), pr.l + pr.w / 2, pr.t + pr.h / 2, mono(11), c.sub, 'center'); return }
    // range
    let lo = 1e9, hi = -1e9
    for (const v of [smooth, compare, actual]) for (const x of v) if (x != null) { lo = Math.min(lo, x); hi = Math.max(hi, x) }
    if (lo > hi) { lo = -1; hi = 1 }
    lo = Math.min(lo, 0); hi = Math.max(hi, 0)
    const span = Math.max(hi - lo, 0.2)
    const L = lo - span * 0.12, Hh = hi + span * 0.12
    const rawStep = span / 4.5, mag = Math.pow(10, Math.floor(Math.log10(rawStep))), rr2 = rawStep / mag
    let step = (rr2 < 1.5 ? 1 : rr2 < 3.5 ? 2.5 : rr2 < 7.5 ? 5 : 10) * mag
    if (Math.abs(step / mag - 2.5) < 1e-9 && mag < 0.1) step = 2 * mag
    const Y = (v: number) => pb - ((v - L) / (Hh - L)) * pr.h
    const valueText = (v: number) => (index ? (100 + v).toFixed(2) : signedPct(v, 2))
    for (let tk = Math.ceil(L / step) * step; tk <= Hh + 1e-9; tk += step) {
      const y = Y(tk)
      if (y < pr.t - 1 || y > pb + 1) continue
      if (Math.abs(tk) > 1e-9) { g.fillStyle = c.grid; g.fillRect(pr.l, Math.round(y), pr.w, 1) }
      txt(g, valueText(tk), pr.l - 4, y, mono(10), c.sub, 'right')
    }
    const band: Period = drag ? { a: Math.min(drag.a, drag.b), b: Math.max(drag.a, drag.b) } : period
    const showBand = !isFull(band) || !!drag
    if (showBand) {
      const x0 = X(band.a - 0.5), x1 = X(band.b + 0.5)
      const gr = g.createLinearGradient(0, pr.t, 0, pb); gr.addColorStop(0, alpha(map('#1b2d2c'), 200)); gr.addColorStop(1, alpha(map('#112524'), 150))
      g.fillStyle = gr; g.fillRect(x0, pr.t, x1 - x0, pr.h)
      qdash(g, c.selEdge, 1, DOT); g.beginPath(); g.moveTo(x0, pr.t); g.lineTo(x0, pb); g.moveTo(x1, pr.t); g.lineTo(x1, pb); g.stroke(); undash(g)
    }
    qdash(g, c.zero, 1, [3, 3]); g.beginPath(); g.moveTo(pr.l, Y(0)); g.lineTo(prr, Y(0)); g.stroke(); undash(g)
    if (today >= 0) {
      const x = X(today)
      qdash(g, c.today, 1, [2, 3]); g.beginPath(); g.moveTo(x, pr.t - 2); g.lineTo(x, pb); g.stroke(); undash(g)
      txt(g, ts('TODAY'), x, pr.t - 10, mono(8), c.todayText, 'center')
    }
    if (isFull(period) && !drag) {
      const hint = ts('DRAG TO SELECT A PERIOD'), hw = mw(g, hint, mono(8))
      let right = prr + 6
      if (today >= 0) { const tx = X(today), half = mw(g, ts('TODAY'), mono(8)) / 2 + 6; if (right - hw < tx + half && right > tx - half) right = tx - half }
      txt(g, hint, right, pr.t - 14, mono(8), c.hint, 'right')
    }
    const line = new Path2D()
    let started = false, minY = pb, firstX = 0, lastX = 0
    smooth.forEach((v, s) => { if (v == null) return; const x = X(s), y = Y(v); minY = Math.min(minY, y); if (!started) { line.moveTo(x, y); firstX = x; started = true } else line.lineTo(x, y); lastX = x })
    if (started) {
      const area = new Path2D(line); area.lineTo(lastX, pb); area.lineTo(firstX, pb); area.closePath()
      const gr = g.createLinearGradient(0, minY, 0, pb)
      gr.addColorStop(0, alpha(c.fillTop, 165)); gr.addColorStop(0.55, alpha(c.fillTop, 70)); gr.addColorStop(1, alpha(c.fillBottom, 30))
      g.fillStyle = gr; g.fill(area)
      g.lineCap = 'round'; g.lineJoin = 'round'
      g.strokeStyle = alpha(c.cyan, 45); g.lineWidth = 4; g.stroke(line)
      g.strokeStyle = c.cyan; g.lineWidth = 1.5; g.stroke(line)
    }
    const overlay = (v: (number | null)[], color: string, dash: boolean) => {
      const p = new Path2D(); let st = false
      v.forEach((x, s) => { if (x == null) return; if (!st) { p.moveTo(X(s), Y(x)); st = true } else p.lineTo(X(s), Y(x)) })
      qdash(g, color, 1.3, dash ? DASH : [], 'round'); g.lineJoin = 'round'; g.stroke(p); undash(g)
    }
    let legendX = pr.l + 8
    const legend = (name: string, color: string) => {
      const w = mw(g, name, mono(9, 700), 1) + 22, cy = pb - 11
      g.strokeStyle = color; g.lineWidth = 1.5; g.beginPath(); g.moveTo(legendX, cy); g.lineTo(legendX + 12, cy); g.stroke()
      txt(g, name, legendX + 16, cy, mono(9, 700), color, 'left', 1); legendX += w + 12
    }
    if (compare.length) overlay(compare, c.compare, false)
    if (actual.length) overlay(actual, c.actual, true)
    if (compare.length || actual.length) {
      legend(ts('SEASONAL AVG'), c.cyan)
      if (compare.length) legend(compareName.toUpperCase(), c.compare)
      if (actual.length) legend(actualName.toUpperCase(), c.actual)
    }
    clearRef.current = null
    let badge: Rect | null = null
    if (!isFull(band) || drag) {
      const chg = pathChange(raw, band.a, band.b)
      const s = ts('%1: %2', periodRange(band), signedPct(chg, 2)), neg = chg != null && chg < 0
      const bw = mw(g, s, mono(11)) + 14, cw = drag ? 0 : 44, cx = (X(band.a - 0.5) + X(band.b + 0.5)) / 2
      const left = Math.max(pr.l + 2, Math.min(cx - (bw + 6 + cw) / 2, prr - bw - cw - 8))
      g.strokeStyle = neg ? c.badgeRedBorder : c.badgeBorder; g.fillStyle = neg ? c.badgeRedBg : c.badgeBg
      g.fillRect(left, pr.t + 4, bw, 18); g.strokeRect(left + 0.5, pr.t + 4.5, bw - 1, 17)
      txt(g, s, left + bw / 2, pr.t + 13, mono(11), neg ? c.valDown : c.cyan, 'center')
      badge = [left, pr.t + 4, bw + cw + 6, 18]
      if (!drag) {
        const cr: Rect = [left + bw + 6, pr.t + 4, cw, 18]
        clearRef.current = cr
        g.strokeStyle = map('#2e2a20'); g.fillStyle = map('#0b0803'); g.fillRect(cr[0], cr[1], cr[2], cr[3]); g.strokeRect(cr[0] + 0.5, cr[1] + 0.5, cr[2] - 1, cr[3] - 1)
        txt(g, ts('× Clear'), cr[0] + cr[2] / 2, cr[1] + 9, ui(11, 600), c.clearText, 'center')
      }
    }
    let smax = -1, smin = -1
    smooth.forEach((v, s) => { if (v == null) return; if (smax < 0 || v > smooth[smax]!) smax = s; if (smin < 0 || v < smooth[smin]!) smin = s })
    if (smax >= 0) {
      const ax = X(smax), ay = Y(smooth[smax]!), bx = X(smin), by = Y(smooth[smin]!)
      g.fillStyle = c.cyan; g.beginPath(); g.arc(ax, ay, 1.8, 0, 7); g.fill()
      g.fillStyle = map('#c8c6c0'); g.beginPath(); g.arc(bx, by, 1.8, 0, 7); g.fill()
      let mlx = ax, mly = ay - 13, al: CanvasTextAlign = 'center'
      if (badge && mlx - 40 < badge[0] + badge[2] + 4 && mlx + 40 > badge[0] - 4 && mly - 6 < badge[1] + badge[3] + 2 && mly + 6 > badge[1] - 2) { mlx = ax + 7; mly = ay; al = 'left' }
      txt(g, valueText(smooth[smax]!), mlx, mly, mono(10), c.cyan, al)
      txt(g, valueText(smooth[smin]!), bx, by + 11, mono(10), map('#c8c6c0'), 'center')
    }
    if (H_ && H_.x >= pr.l && H_.x <= prr && H_.y >= pr.t - 20 && H_.y <= pb && !drag) {
      const s = Math.max(0, Math.min(SLOTS - 1, Math.floor(((H_.x - pr.l) / pr.w) * SLOTS)))
      const v = smooth[s]
      if (v != null) {
        const x = X(s), y = Y(v)
        g.strokeStyle = c.crosshair; g.lineWidth = 1; g.beginPath(); g.moveTo(x, pr.t); g.lineTo(x, pb); g.stroke()
        g.fillStyle = map('#c8c6c0'); g.beginPath(); g.arc(pr.l, y, 2, 0, 7); g.fill()
        g.fillStyle = c.cyan; g.beginPath(); g.arc(x, y, 4, 0, 7); g.fill()
        g.fillStyle = map('#ffffff'); g.beginPath(); g.arc(x, y, 1.6, 0, 7); g.fill()
        const extra: string[] = []
        if (compare.length && compare[s] != null) extra.push(compareName + ' ' + valueText(compare[s]!))
        if (actual.length && actual[s] != null) extra.push(actualName + ' ' + valueText(actual[s]!))
        const date = slotLabel(s), val = valueText(v)
        let w = Math.max(mw(g, date, ui(11)), mw(g, val, mono(11, 700)))
        for (const e of extra) w = Math.max(w, mw(g, e, mono(10)))
        w += 16
        const h = 38 + extra.length * 14
        let tx = x - w / 2; if (tx + w > prr) tx = x - 6 - w; if (tx < pr.l) tx = x + 6
        let ty = y - 14 - h; if (ty < pr.t) ty = y + 14
        g.strokeStyle = c.tipBorder; g.fillStyle = alpha(c.tipBg, 240); g.fillRect(tx, ty, w, h); g.strokeRect(tx + 0.5, ty + 0.5, w - 1, h - 1)
        txt(g, date, tx + 8, ty + 11, ui(11), c.tipDate)
        txt(g, val, tx + 8, ty + 26, mono(11, 700), c.cyan)
        extra.forEach((e, i) => txt(g, e, tx + 8, ty + 41 + i * 14, mono(10), i === 0 && compare.length ? c.compare : c.actual))
      }
    }
  }, [title, sub, status, smooth, raw, today, compare, actual, index, period, drag, H_?.x, H_?.y, compareName, actualName])
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  return (
    <canvas ref={ref} className="mk-canvas"
      onMouseMove={(e) => {
        const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top
        setHv({ x, y })
        if (drag) setDrag({ a: drag.a, b: slotAt(x) })
        const cr = clearRef.current, p = plot(r.width, r.height)
        e.currentTarget.style.cursor = cr && x >= cr[0] && x < cr[0] + cr[2] && y >= cr[1] && y < cr[1] + cr[3] ? 'pointer' : x >= p.l && x <= p.l + p.w && y >= p.t && y <= p.t + p.h ? 'crosshair' : 'default'
      }}
      onMouseLeave={() => setHv(null)}
      onMouseDown={(e) => {
        if (e.button !== 0) return
        const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top, cr = clearRef.current
        if (cr && x >= cr[0] && x < cr[0] + cr[2] && y >= cr[1] && y < cr[1] + cr[3]) { onClear(); return }
        const p = plot(r.width, r.height)
        if (status || !(x >= p.l && x <= p.l + p.w && y >= p.t && y <= p.t + p.h)) return
        setDrag({ a: slotAt(x), b: slotAt(x) })
      }}
      onMouseUp={(e) => {
        if (!drag) return
        const r = e.currentTarget.getBoundingClientRect(), b = slotAt(e.clientX - r.left)
        if (Math.abs(b - drag.a) >= 2) onDrag({ a: Math.min(drag.a, b), b: Math.max(drag.a, b) })
        setDrag(null)
      }} />
  )
}
function pathChange(p: (number | null)[], a: number, b: number): number | null {
  if (b >= p.length || p[b] == null) return null
  const start = a === 0 ? 0 : p[a - 1]
  if (start == null) return null
  return ((1 + p[b]! / 100) / (1 + start / 100) - 1) * 100
}

// ------------------------------------------------------------------------------------------------ win card
export function WinCard({ s, status }: { s: Stats | null; status: string }) {
  const ref = useCanvas((g, W, H) => {
    const c = col()
    cardFrame(g, W, H)
    const full = !s || isFull(s.period)
    const wide = W >= 760, L = wide ? 430 : W, W2 = wide ? W - 440 : W
    {
      const tt = ts('SEASONAL WIN RATE'), tw = mw(g, tt, mono(14, 700), 2.2)
      const pill = s && !full ? periodPill(s.period) : ''
      const pw = pill ? mw(g, pill, ui(10, 600)) + 16 : 0
      const x = (L - tw - pw) / 2
      txt(g, tt, x, 21, mono(14, 700), c.title, 'left', 2.2)
      if (pill) {
        const w = mw(g, pill, ui(10, 600)) + 10
        g.fillStyle = c.pillBg; rr(g, x + tw + 6, 14, w, 14, 2); g.fill(); txt(g, pill, x + tw + 6 + w / 2, 21, ui(10, 600), c.pillText, 'center')
      }
    }
    g.save()
    if (!wide) g.translate(0, Math.max(0, (H - 493) / 2))
    if (!s || s.yearsCounted === 0) {
      txt(g, status || ts('No complete year for this period yet'), L / 2, 180, mono(11), c.sub, 'center')
      if (!s) { g.restore(); return }
    } else pie(g, L / 2 - 0.5, 156, s.winRate ?? 0, s.positive, s.negative)
    const cap = full ? ts('Years with a positive annual return %1 %2 years', '–', s.yearsCounted) : ts('Years where the selected period was positive %1 %2 years', '–', s.yearsCounted)
    txt(g, cap, L / 2, 300, ui(12), c.caption, 'center')
    if (wide) g.translate(440, (H - 157) / 2 - 322 + 8)
    g.fillStyle = c.rowRule; g.fillRect(11, 322, W2 - 22, 1)
    const vc = (v: number | null | undefined) => (v == null ? c.sub : v < 0 ? c.valDown : c.valUp)
    const rows: [string, string, string][] = [
      [full ? ts('Annual return') : ts('Period return'), signedPct(s.pathReturn), vc(s.pathReturn)],
      [ts('Best month'), s.best.month ? monthLong(s.best.month) + ' ' + signedPct(s.best.mean) : '—', vc(s.best.mean)],
      [ts('Worst month'), s.worst.month ? monthLong(s.worst.month) + ' ' + signedPct(s.worst.mean) : '—', vc(s.worst.mean)]]
    rows.forEach(([l, v, cc], i) => { const y = 327 + i * 20.5 + 8; txt(g, l, 11, y, ui(12), c.label); txt(g, v, W2 - 11, y, mono(11, 600), cc, 'right') })
    const vx = 12, vy = 395, vw = W2 - 23, vh = 84
    const st = s.volState
    const acc = st < 0 ? c.volCyan : st > 0 ? c.volRed : c.volYellow
    const pbg = st < 0 ? c.volCyanPillBg : st > 0 ? c.volRedPillBg : c.volYellowPillBg, pfg = st < 0 ? c.volCyanPill : st > 0 ? c.volRedPill : c.volYellowPill
    g.fillStyle = c.volBg; g.fillRect(vx, vy, vw, vh); g.strokeStyle = c.volBorder; g.lineWidth = 1; g.strokeRect(vx + 0.5, vy + 0.5, vw - 1, vh - 1)
    g.fillStyle = acc; g.fillRect(vx, vy, 2, vh)
    txt(g, ts('VOLATILITY RATIO'), vx + 10, vy + 14, mono(10, 700), c.title, 'left', 2.2)
    {
      const pill = periodPill(s.period), pw = mw(g, pill, ui(10, 600)) + 10
      g.fillStyle = pbg; rr(g, vx + vw - 9 - pw, vy + 7, pw, 14, 2); g.fill(); txt(g, pill, vx + vw - 9 - pw / 2, vy + 14, ui(10, 600), pfg, 'center')
    }
    txt(g, s.volRatio != null ? s.volRatio.toFixed(2) + '×' : '—', vx + 9, vy + 39, mono(26, 700), acc)
    let state = ''
    if (s.volRatio != null) {
      const pc = Math.round(Math.abs(s.volRatio - 1) * 100)
      state = st === 0 ? ts('NORMAL VOLATILITY') : st < 0 ? ts('%1% LESS VOLATILE THAN NORMAL', pc) : ts('%1% MORE VOLATILE THAN NORMAL', pc)
    }
    txt(g, state, vx + vw - 9, vy + 39, mono(8), map('#8e8b83'), 'right', 0.8)
    {
      let x = vx + 10
      const y = vy + 66
      const put = (str: string, f: string, cc: string) => { txt(g, str, x, y, f, cc); x += mw(g, str, f) }
      const sig = (v: number | null) => (v != null ? v.toFixed(2) + '%' : '—')
      put('σ ' + periodPill(s.period) + ' ', mono(11), c.btnText); put(sig(s.sigmaPeriod), mono(11, 700), c.title)
      put(' ÷ ', mono(11), c.dim); put('σ global ', mono(11), c.btnText); put(sig(s.sigmaGlobal), mono(11, 700), c.title)
    }
    g.restore()
  }, [s, status])
  return <canvas ref={ref} className="mk-canvas" />
}
function pie(g: CanvasRenderingContext2D, cx: number, cy: number, share: number, pos: number, neg: number) {
  const k = col(), rx = 140, ry = 84, depth = 22
  const E = (deg: number): [number, number] => [cx + rx * Math.cos((deg * Math.PI) / 180), cy - ry * Math.sin((deg * Math.PI) / 180)]
  {
    const sy = cy + depth + 6, sa = isDark() ? 1 : 3
    g.save(); g.translate(cx, sy); g.scale(1, ry / rx)
    const gr = g.createRadialGradient(0, 0, 0, 0, 0, rx * 1.15)
    gr.addColorStop(0, `rgba(0,0,0,${150 / sa / 255})`); gr.addColorStop(0.7, `rgba(0,0,0,${60 / sa / 255})`); gr.addColorStop(1, 'rgba(0,0,0,0)')
    g.fillStyle = gr; g.beginPath(); g.arc(0, 0, rx * 1.15, 0, 7); g.fill(); g.restore()
  }
  const cs = share * 360
  const darker = (c: string, f: number) => mix(c, '#000000', 1 - 1 / f)
  const lighter = (c: string, f: number) => mix(c, '#ffffff', Math.min(1, f - 1))
  const cyanSide = isDefault() ? k.pieCyanSide : darker(k.pieCyanTop, 2.3), redSide = isDefault() ? k.pieRedSide : darker(k.pieRedTop, 2.3)
  const slices: { start: number; sweep: number; top: string; side: string; red: boolean }[] = []
  if (cs > 0) slices.push({ start: 90 - cs, sweep: cs, top: k.pieCyanTop, side: cyanSide, red: false })
  if (cs < 360) slices.push({ start: 90 - 360, sweep: 360 - cs, top: k.pieRedTop, side: redSide, red: true })
  for (const sl of slices) for (let wr = -1; wr <= 1; wr++) {
    const a0 = Math.max(sl.start + wr * 360, 180), a1 = Math.min(sl.start + sl.sweep + wr * 360, 360)
    if (a1 <= a0) continue
    g.beginPath()
    let p = E(a0); g.moveTo(p[0], p[1])
    for (let a = a0; a <= a1 + 1e-6; a += 2) { p = E(Math.min(a, a1)); g.lineTo(p[0], p[1]) }
    p = E(a1); g.lineTo(p[0], p[1] + depth)
    for (let a = a1; a >= a0 - 1e-6; a -= 2) { p = E(Math.max(a, a0)); g.lineTo(p[0], p[1] + depth) }
    g.closePath()
    const gr = g.createLinearGradient(cx - rx, 0, cx + rx, 0)
    gr.addColorStop(0, darker(sl.side, 1.35)); gr.addColorStop(0.45, lighter(sl.side, 1.18)); gr.addColorStop(1, darker(sl.side, 1.4))
    g.fillStyle = gr; g.fill()
  }
  if (cs > 0 && cs < 360) for (const bd of [90 - cs, 90]) {
    const a = ((bd % 360) + 360) % 360
    if (a > 180 && a < 360) { const q = E(a); g.strokeStyle = 'rgba(0,0,0,0.78)'; g.lineWidth = 2.2; g.beginPath(); g.moveTo(q[0], q[1]); g.lineTo(q[0], q[1] + depth); g.stroke() }
  }
  for (const sl of slices) {
    g.beginPath(); g.moveTo(cx, cy)
    // Qt arcTo: counter-clockwise from start by sweep (canvas y is down: negate)
    g.ellipse(cx, cy, rx, ry, 0, (-sl.start * Math.PI) / 180, (-(sl.start + sl.sweep) * Math.PI) / 180, true)
    g.closePath()
    const gr = g.createLinearGradient(cx - rx, cy - ry, cx + rx, cy + ry)
    gr.addColorStop(0, sl.red ? map('#ff7171') : map('#1fe2f6')); gr.addColorStop(1, sl.red ? map('#e45757') : map('#14b0c4'))
    g.fillStyle = gr; g.fill()
  }
  if (cs > 0 && cs < 360) {
    g.strokeStyle = map('rgba(0,0,0,0.863)'); g.lineWidth = 2.4; g.lineCap = 'butt'   // theme::map(0, 0, 0, 220)
    for (const a of [90, 90 - cs]) { const q = E(a); g.beginPath(); g.moveTo(cx, cy); g.lineTo(q[0], q[1]); g.stroke() }
  }
  const label = (mid: number, pct: number, word: string, years: number) => {
    const ax = cx + rx * 0.55 * Math.cos((mid * Math.PI) / 180), ay = cy - ry * 0.42 * Math.sin((mid * Math.PI) / 180) + 2
    g.fillStyle = '#ffffff'; g.textAlign = 'center'; g.textBaseline = 'alphabetic'
    // Qt: AlignBottom in a rect ending at `ay` puts the text's descent (JetBrains Mono 0.3 em) on that edge
    g.font = mono(28, 800); g.fillText(pct.toFixed(1) + '%', ax, ay - Math.round(28 * 0.3))
    txt(g, word, ax, ay + 6.5, ui(15, 700), '#ffffff', 'center', 1.2)
    const yrs = t('seasonal', '%n year(s)').split('%n').join(String(years))
    txt(g, yrs.includes('(s)') ? yrs.split('(s)').join(years === 1 ? '' : 's') : yrs, ax, ay + 24.5, ui(14, 600), 'rgba(255,255,255,0.84)', 'center')
  }
  if (cs > 0) label(90 - cs / 2, share * 100, ts('POSITIVE'), pos)
  if (cs < 360) label(90 - cs - (360 - cs) / 2, (1 - share) * 100, ts('NEGATIVE'), neg)
}

// ------------------------------------------------------------------------------------------------ bar card
export function BarCard({ title, labels, values, dim = [], tips = [], pill, note, status, gap = 11 }: {
  title: string; labels: string[]; values: (number | null)[]; dim?: boolean[]; tips?: string[]; pill: string; note?: string; status: string; gap?: number
}) {
  const [hover, setHover] = useState(-1)
  const ref = useCanvas((g, W, H) => {
    const c = col()
    cardFrame(g, W, H)
    if (W < 520) cardTitle(g, 11, 21, title, W - 22 - (pill ? mw(g, pill, mono(10), 1.5) + 22 : 0))
    else cardTitle(g, 11, 21, title)
    if (pill) periodPillBox(g, W - 12, 14, pill)
    const pr = { l: 11, t: 44, w: W - 22, h: 232 }
    if (status || !values.length) { txt(g, status || ts('No data'), pr.l + pr.w / 2, pr.t + pr.h / 2, mono(11), c.sub, 'center'); return }
    let mx = 0
    for (const v of values) if (v != null) mx = Math.max(mx, Math.abs(v))
    if (mx <= 0) mx = 1
    const zero = pr.t + 116, half = 106
    g.fillStyle = map('#222111'); for (const k of [-0.575, 0.575]) g.fillRect(pr.l, Math.round(zero - k * half), pr.w, 1)
    const n = values.length, cw = pr.w / n
    values.forEach((v, i) => {
      const x0 = pr.l + i * cw + gap / 2, w = cw - gap
      if (v != null) {
        const h = (Math.abs(v) / mx) * half
        let bc = v >= 0 ? c.up : c.down
        if (dim[i]) bc = alpha(bc, 90)
        if (i === hover) bc = mix(bc, '#ffffff', 0.15)
        g.fillStyle = bc; g.fillRect(x0, v >= 0 ? zero - h : zero, w, Math.max(h, 0.8))
      }
      txt(g, labels[i] ?? '', pr.l + (i + 0.5) * cw, H - 23, mono(10), dim[i] ? c.dim : c.barLabel, 'center')
    })
    g.fillStyle = c.barZero; g.fillRect(pr.l, zero, pr.w, 1)
    if (note) txt(g, note, pr.l + pr.w - 90, 36, ui(10), c.dim, 'right')
    if (hover >= 0 && hover < n) {
      const tip = tips[hover] ?? labels[hover] + '  ' + signedPct(values[hover], 3)
      const w = mw(g, tip, mono(10)) + 14, x = Math.max(pr.l, Math.min(pr.l + (hover + 0.5) * cw - w / 2, pr.l + pr.w - w))
      g.strokeStyle = c.tipBorder; g.fillStyle = c.tipBg; g.fillRect(x, pr.t - 4, w, 18); g.strokeRect(x + 0.5, pr.t - 3.5, w - 1, 17)
      txt(g, tip, x + w / 2, pr.t + 5, mono(10), c.title, 'center')
    }
  }, [title, labels, values, dim, tips, pill, note, status, gap, hover])
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  return <canvas ref={ref} className="mk-canvas" onMouseMove={(e) => {
    const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top, pw = r.width - 22
    setHover(values.length && y > 44 && x >= 11 && x < 11 + pw ? Math.floor((x - 11) / (pw / values.length)) : -1)
  }} onMouseLeave={() => setHover(-1)} />
}

// ------------------------------------------------------------------------------------------------ risk card
export const riskFootnote = (per: string) => ts('Volatility = std. dev. of real %1 period returns. Max drawdown = largest peak-to-trough drop on the real average seasonal path, restricted to this period. Cumulative profit = the %1 return compounded over every complete year. Return/Risk is a plain ratio, not a risk-free-rate-adjusted Sharpe ratio.', per)
export function riskHeight(s: Stats | null, w: number) {
  const g = document.createElement('canvas').getContext('2d')!
  const per = !s || isFull(s.period) ? ts('full-year') : periodPill(s.period)
  return Math.max(315, 264 + wrapLines(g, riskFootnote(per), ui(10), w - 22).length * 12 + 12)
}
export function RiskCard({ s, status }: { s: Stats | null; status: string }) {
  const ref = useCanvas((g, W, H) => {
    const c = col()
    cardFrame(g, W, H)
    const hasPill = !!s && !isFull(s.period)
    if (W < 520) cardTitle(g, 11, 21, ts('RISK METRICS'), W - 22 - (hasPill ? 70 : 0)); else cardTitle(g, 11, 21, ts('RISK METRICS'))
    if (hasPill) periodPillBox(g, W - 12, 14, periodPill(s!.period))
    if (!s) { txt(g, status, W / 2, 155, mono(11), c.sub, 'center'); return }
    const tone = (v: number | null | undefined) => (v == null ? 0 : v < 0 ? -1 : 1)
    const tiles: [string, string, number][] = [
      [ts('CUMULATIVE PROFIT'), signedPct(s.compounded), tone(s.compounded)], [ts('AVG PERIOD RETURN'), signedPct(s.meanReturn), tone(s.meanReturn)],
      [ts('VOLATILITY'), s.stdReturn != null ? s.stdReturn.toFixed(2) + '%' : '—', 0], [ts('MAX DRAWDOWN'), signedPct(s.maxDrawdown), s.maxDrawdown != null && s.maxDrawdown < 0 ? -1 : 0],
      [ts('RETURN / RISK'), s.returnRisk != null ? s.returnRisk.toFixed(2) : '—', tone(s.returnRisk)],
      [ts('BEST PERIOD (%1)', s.bestYear.year || '—'), signedPct(s.bestYear.ret), tone(s.bestYear.ret)],
      [ts('WORST PERIOD (%1)', s.worstYear.year || '—'), signedPct(s.worstYear.ret), tone(s.worstYear.ret)]]
    const tw = (W - 22 - 8) / 2
    tiles.forEach(([l, v, tn], i) => {
      const x = 11 + (i % 2) * (tw + 8), y = 37 + Math.floor(i / 2) * 57
      g.fillStyle = c.tileBg; g.fillRect(x, y, tw, 50); g.strokeStyle = c.tileBorder; g.strokeRect(x + 0.5, y + 0.5, tw - 1, 49)
      txt(g, l, x + 8, y + 13, ui(9, 600), c.tileLabel, 'left', 0.3)
      txt(g, v, x + 8, y + 33, mono(15), tn > 0 ? c.tileUp : tn < 0 ? c.tileDown : c.tileNeutral)
    })
    const per = isFull(s.period) ? ts('full-year') : periodPill(s.period)
    wrapLines(g, riskFootnote(per), ui(10), W - 22).forEach((l, k) => txt(g, l, 11, 270 + k * 12, ui(10), c.dim))
    void H
  }, [s, status])
  return <canvas ref={ref} className="mk-canvas" />
}

export const styles: Record<string, CSSProperties> = {}
