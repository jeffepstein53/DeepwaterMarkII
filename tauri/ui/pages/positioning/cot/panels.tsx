// Panels of the COT page (port of the Qt app's src/pages/positioning/CotPanels): dark COT panel with a 28 px title bar,
// price (candles + open interest strip), weekly long:short split, donut, net charts, report tables, sector donuts,
// stats bars and the automated read (EN / FR).
import { useState, type ReactNode } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { map, alpha, mix, isDark } from '../../../core/theme'
import { num, signedNum, pct, compact, whole } from '../../../core/format'
import { t, locale } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { catLongPct, catNet, catNetPct, rangePosition, type CotCategory, type CotHistory, type CotWeek, type CotPrice } from '../../../api/positioning'
import { F, text, measure, elide, wrap, niceTicks, pie3D, roundRect } from '../kit/draw'
import { Segmented } from '../kit/kit'
import { CandleChart } from '../kit/CandleChart'

const tp = (s: string, ...a: unknown[]) => t('positioning', s, ...a)
const KHEAD = 28
const C = { cyan: '#22d3ee', red: '#ef5f5f', yel: '#f2d86a', pur: '#a78bfa', grn: '#5cc884', pos: '#6fb286', neg: '#e06260', row: '#9e9990', num: '#f3f0e7', dim: '#57544c' }
const n0 = (v: number | null | undefined) => (v != null && Number.isFinite(v) ? num(v, 0) : '—')
const lastWeeks = (h: CotHistory | undefined, n: number) => (h ? h.weeks.slice(Math.max(0, h.weeks.length - n)) : [])
const catTr = (n: string) => tp(n)
const monthShort = (iso: string) => { const s = new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(iso + 'T12:00:00Z')).replace('.', ''); return s.charAt(0).toUpperCase() + s.slice(1) }

function frame(g: CanvasRenderingContext2D, W: number, H: number, title: string, sub = '') {
  g.fillStyle = map('#080603'); g.fillRect(0, 0, W, H)
  g.strokeStyle = map('#242218'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
  g.fillStyle = map('#222112'); g.fillRect(1, KHEAD, W - 2, 1)
  const tf = F.mono(10, 700)
  text(g, title, 9, KHEAD / 2, tf, map('#b2aca1'), 'left', 0.6)
  if (sub) {
    const x = 9 + measure(g, title, tf, 0.6) + 9
    text(g, elide(g, sub, F.mono(9), W - x - 8), x, KHEAD / 2, F.mono(9), map('#45433b'), 'left', 0.8)
  }
}
/** Panel box: canvas painter + children over it, header tooltip. */
function Box({ paint, deps, children, tip, onMove, onLeave }: { paint: (g: CanvasRenderingContext2D, W: number, H: number) => void; deps: unknown[]; children?: ReactNode; tip?: string
  onMove?: (x: number, y: number) => void; onLeave?: () => void }) {
  const ref = useCanvas(paint, deps)
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  return (
    <div style={{ position: 'absolute', inset: 0 }}>
      <canvas ref={ref} className="pk-canvas" onMouseMove={onMove ? (e) => { const r = e.currentTarget.getBoundingClientRect(); onMove(e.clientX - r.left, e.clientY - r.top) } : undefined} onMouseLeave={onLeave} />
      {tip ? <Tip text={tip}><div style={{ position: 'absolute', left: 0, top: 0, right: 0, height: KHEAD }} /></Tip> : null}
      {children}
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ price
export function PricePanel({ h, price, loading, fx, mode, onMode, phone, hover }: { h?: CotHistory; price?: CotPrice; loading: boolean; fx: boolean; mode: number; onMode: (m: number) => void; phone: boolean; hover?: { x: number; y: number } | null }) {
  const bars = price?.bars ?? []
  const note = price?.note ?? ''
  const dec = price?.decimals ?? 2
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, tp('PRICE'))
    const x0 = 9 + measure(g, tp('PRICE'), F.mono(10, 700), 0.6) + 9
    text(g, elide(g, note, F.cond(11, 500), Math.max(0, W - x0 - 160)), x0, KHEAD / 2, F.cond(11, 500), map('#59564f'))
    if (bars.length >= 2) {
      const b = bars[bars.length - 1], prev = bars[bars.length - 2].c, ch = (b.c / prev - 1) * 100
      const v = num(b.c, dec, false)
      g.textBaseline = 'alphabetic'; g.textAlign = 'left'; g.font = F.mono(18, 500); g.fillStyle = map('#fffffc'); g.fillText(v, 8, 52)
      const x = 8 + g.measureText(v).width + 10, c = ch >= 0 ? map(C.cyan) : map(C.red)
      g.fillStyle = c; g.beginPath()
      if (ch >= 0) { g.moveTo(x, 51); g.lineTo(x + 12, 51); g.lineTo(x + 6, 40) } else { g.moveTo(x, 40); g.lineTo(x + 12, 40); g.lineTo(x + 6, 51) }
      g.fill()
      g.font = F.mono(11, 500); g.fillText(pct(ch, 2), x + 19, 51)
    }
    const top = H - 123
    g.fillStyle = map('#29291b'); g.fillRect(1, top, W - 2, 1)
    if (!h?.weeks.length) return
    const w = h.weeks[h.weeks.length - 1]
    let x = 9
    const cy = top + 11
    g.fillStyle = map('#d8bc48'); g.fillRect(x, cy - 3, 6, 6); x += 12
    const run = (s: string, c: string) => { text(g, s, x, cy, F.mono(9), c, 'left', 1); x += measure(g, s, F.mono(9), 1) }
    run(tp('OPEN INTEREST') + ' ', map('#9c9990')); run(n0(w.oi) + ' ', map('#e6e2d6'))
    run(signedNum(w.oiChg, 0), map('#ddcea7')); run('  ·  ' + tp('CFTC WEEKLY') + '  ·  ' + w.date, map('#4d4a43'))
    const from = `${Number(w.date.slice(0, 4)) - 5}${w.date.slice(4)}`
    const ws = h.weeks.filter((q) => q.date > from && q.oi != null)
    if (ws.length < 2) return
    let lo = Infinity, hi = -Infinity
    for (const q of ws) { lo = Math.min(lo, q.oi!); hi = Math.max(hi, q.oi!) }
    const ticks = niceTicks(lo * 0.9, hi * 1.02, 4)
    const alo = ticks.length ? Math.min(lo, ticks[0]) : lo, ahi = ticks.length ? Math.max(hi, ticks[ticks.length - 1]) : hi
    const pl = { l: 22, t: top + 22, w: W - 22 - 75, h: 78 }, pb = pl.t + pl.h
    const bw = pl.w / ws.length
    ws.forEach((q, i) => {
      const hh = ((q.oi! - alo) / (ahi - alo)) * pl.h
      g.fillStyle = mix(map('#9c8830'), map('#c5ba60'), (q.oi! - lo) / Math.max(1, hi - lo)); g.fillRect(pl.l + i * bw, pb - hh, Math.max(1, bw - 0.8), hh)
    })
    for (const tk of ticks) {
      const y = pb - ((tk - alo) / (ahi - alo)) * pl.h
      if (y < pl.t - 4) continue
      text(g, compact(tk, tk >= 1e6 ? 1 : 0), pl.l + pl.w + 10, y, F.mono(11), map('#a6a7a7'))
    }
    let lastX = -1e9
    ws.forEach((q, i) => {
      if (i > 0 && ws[i - 1].date.slice(5, 7) === q.date.slice(5, 7)) return
      const xx = pl.l + i * bw
      if (xx - lastX < 50 || xx > pl.l + pl.w - 10) return
      text(g, q.date.slice(0, 7), xx, pb + 13, F.cond(13, 500), map('#979797'), 'center'); lastX = xx
    })
  }
  return (
    <Box paint={paint} deps={[h, bars, note, dec]} tip={note}>
      {fx ? <Segmented items={[tp('Unweighted'), tp('Futures')]} current={mode} onChange={onMode} kind="gold" font="400 10px var(--mono)" spacing={0} pad={phone ? 8 : 5} itemH={phone ? 24 : 16}
        frame={false} gap={4} inactive="#726f67" style={{ position: 'absolute', right: 9, top: phone ? 2 : 6 }} /> : null}
      <div style={{ position: 'absolute', left: 1, top: 52, right: 13, bottom: 125 }}>
        <CandleChart bars={bars} decimals={dec} intraday={false} timezone={price?.timezone} visible={42} kind="cot" loading={loading}
          message={!loading && !bars.length ? tp('No daily candles (Yahoo Finance)') : undefined} hover={hover} />
      </div>
    </Box>
  )
}

// ------------------------------------------------------------------------------------------------ split
const shortCat = (n: string) => n.startsWith('Dealer') ? tp('Dealer') : n.startsWith('Asset') ? tp('Asset Mgr') : n.startsWith('Leveraged') ? tp('Lev. Funds')
  : n.startsWith('Other') ? tp('Other') : n.startsWith('Producer') ? tp('Producer') : n.startsWith('Managed') ? tp('Mgd Money') : n.startsWith('Nonrep') ? tp('Nonrep.') : catTr(n)
export function SplitPanel({ h, weeks, cat, onCat, phone, width, hover }: { h?: CotHistory; weeks: number; cat: number; onCat: (i: number) => void; phone: boolean; width: number; hover?: { x: number; y: number } | null }) {
  const [m, setM] = useState<{ x: number; y: number } | null>(null)
  const hv = m ?? hover ?? null
  const src = [...(h?.secondNames.slice(0, 4) ?? []), 'Nonreportable']
  const c = document.createElement('canvas').getContext('2d')!
  const fullW = src.reduce((a, n) => a + measure(c, catTr(n), F.cond(11, 500)) + 10 + 1, 0)
  const items = h ? (fullW > width - 12 ? src.map(shortCat) : src.map(catTr)) : []
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, tp('WEEKLY LONG:SHORT SPLIT'), h ? catTr(h.secondName) : '')
    const ws = lastWeeks(h, weeks)
    if (!ws.length) return
    const top = phone ? 75 : 65
    const pl = { l: 8, t: top, w: W - 17, h: H - top - 25 }, pb = pl.t + pl.h
    const n = ws.length, bw = pl.w / n, ci = cat === 4 ? 5 : cat
    for (let i = 0; i < n; i++) {
      const L = catLongPct(ws[i].second[ci])
      if (L == null) continue
      const x = pl.l + i * bw, ly = pb - (L / 100) * pl.h
      g.fillStyle = map('#e8605c'); g.fillRect(x, pl.t, bw - 1, ly - pl.t)
      g.fillStyle = map('#18d8f0'); g.fillRect(x, ly, bw - 1, pb - ly)
    }
    if (!hv || hv.x < pl.l || hv.x > pl.l + pl.w || hv.y < pl.t || hv.y > pb) return
    const i = Math.max(0, Math.min(n - 1, Math.floor((hv.x - pl.l) / bw)))
    const L = catLongPct(ws[i].second[ci])
    if (L == null) return
    g.strokeStyle = 'rgba(255,255,255,0.78)'; g.setLineDash([1, 2]); g.strokeRect(pl.l + i * bw + 0.5, pl.t + 0.5, bw - 2, pl.h - 1); g.setLineDash([])
    let bx = hv.x + 22, by = hv.y + 8
    if (bx + 88 > W - 4) bx = hv.x - 12 - 88
    if (by + 70 > H - 4) by = H - 74
    g.strokeStyle = map('#3a3022'); g.fillStyle = alpha(map('#0c0804'), 245); roundRect(g, bx, by, 88, 70, 3); g.fill(); g.stroke()
    const lines = [ws[i].date, `Long: ${whole(L)}%`, `Short: ${whole(100 - L)}%`]
    lines.forEach((l, k) => { g.font = F.cond(14, 500); g.fillStyle = map('#e0ded8'); g.textAlign = 'left'; g.textBaseline = 'alphabetic'; g.fillText(l, bx + 11, by + 21 + k * 18) })
  }
  return (
    <Box paint={paint} deps={[h, weeks, cat, hv?.x, hv?.y, phone]} tip={h ? `${tp('WEEKLY LONG:SHORT SPLIT')}  ${catTr(h.secondName)}` : ''}
      onMove={(x, y) => setM({ x, y })} onLeave={() => setM(null)}>
      {items.length ? <Segmented items={items} current={cat} onChange={onCat} kind="gold" font="500 11px var(--condensed)" spacing={0} pad={5} itemH={phone ? 26 : 16} frame={false} gap={1}
        inactive="#615f58" style={{ position: 'absolute', top: 27, left: '50%', transform: 'translateX(-50%)' }} /> : null}
    </Box>
  )
}

// ------------------------------------------------------------------------------------------------ donut
export function DonutPanel({ h, cat }: { h?: CotHistory; cat: number }) {
  const w = h?.weeks[h.weeks.length - 1]
  const ci = cat === 4 ? 5 : cat
  const c = w?.second[ci]
  const L = catLongPct(c)
  const sub = c && w ? `${catTr(c.name).toUpperCase()} · ${w.date}` : ''
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, tp('LONG:SHORT'), sub)
    if (L == null) return
    const grow = Math.max(1, Math.min(W / 294, H / 495))
    const rx = Math.min(104 * grow, (W - 40) / 2), ry = rx * 0.53, cx = W / 2, cy = H * 0.47
    pie3D(g, cx, cy, rx, ry, 20, L, 0.47)
    const lng = L >= 50, v = Math.round(lng ? L : 100 - L)
    text(g, `${v}%`, cx, cy - 8, F.mono(Math.floor(21 * Math.min(1.4, rx / 104)), 700), lng ? map('#3ad8ee') : map('#f06666'), 'center')
    text(g, lng ? tp('LONG') : tp('SHORT'), cx, cy + 10, F.mono(8), map('#5d605f'), 'center')
    const f = F.mono(12, 700), a = tp('Long %1%', whole(L)), b = tp('Short %1%', whole(100 - L))
    const tw = 12 + measure(g, a, f) + 16 + 12 + measure(g, b, f)
    let x = (W - tw) / 2
    const y = H * 0.715
    g.fillStyle = map(C.cyan); g.beginPath(); g.arc(x + 4, y, 4, 0, 7); g.fill(); text(g, a, x + 12, y, f, map(C.cyan))
    x += 12 + measure(g, a, f) + 16
    g.fillStyle = map(C.red); g.beginPath(); g.arc(x + 4, y, 4, 0, 7); g.fill(); text(g, b, x + 12, y, f, map(C.red))
  }
  return <Box paint={paint} deps={[L, sub]} tip={sub ? `${tp('LONG:SHORT')}  ${sub}` : ''} />
}

// ------------------------------------------------------------------------------------------------ net chart
export function NetChart({ title, h, weeks, which, phone }: { title: string; h?: CotHistory; weeks: number; which: number; phone: boolean }) {
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, title)
    const ws = lastWeeks(h, weeks)
    if (!h || ws.length < 2) return
    const n2 = h.secondNames
    const ser: [string, string, boolean, number][] = which === 0 ? [['Commercials', C.cyan, false, 0], ['Large Speculators', C.yel, false, 1], ['Small Traders', C.pur, false, 3]]
      : which === 1 ? [[n2[0], C.cyan, true, 0], [n2[1], C.yel, true, 1], [n2[2], C.pur, true, 2], [n2[3], C.grn, true, 3]] : [['Nonreportable', C.cyan, true, 5]]
    const lf = F.cond(13, 500)
    const lines: [number, number][] = [[0, 0]]
    ser.forEach(([nm], k) => {
      const iw = 16 + measure(g, catTr(nm), lf) + 14
      if (phone && lines[lines.length - 1][1] > 0 && lines[lines.length - 1][1] + iw > W - 16) lines.push([k, 0])
      lines[lines.length - 1][1] += iw
    })
    const extra = (lines.length - 1) * 20
    let line = 0, x = (W - lines[0][1]) / 2, ly = KHEAD + 16
    ser.forEach(([nm, col], k) => {
      if (line + 1 < lines.length && lines[line + 1][0] === k) { line++; x = (W - lines[line][1]) / 2; ly += 20 }
      const c = map(col), cx = x + 5
      g.fillStyle = alpha(c, 60); g.beginPath(); g.ellipse(cx, ly, 7, 4.5, 0, 0, 7); g.fill()
      g.fillStyle = c; g.beginPath(); g.moveTo(cx - 5, ly); g.lineTo(cx, ly - 3.5); g.lineTo(cx + 5, ly); g.lineTo(cx, ly + 3.5); g.closePath(); g.fill()
      g.fillStyle = map('#100c06'); g.beginPath(); g.arc(cx, ly, 1.4, 0, 7); g.fill()
      text(g, catTr(nm), x + 15, ly, lf, map('#a7a49e'))
      x += 16 + measure(g, catTr(nm), lf) + 14
    })
    const vals = ser.map(([, , sec, idx]) => ws.map((w) => catNet((sec ? w.second : w.legacy)[idx])))
    let lo = Infinity, hi = -Infinity
    for (const v of vals) for (const d of v) if (d != null) { lo = Math.min(lo, d); hi = Math.max(hi, d) }
    if (!Number.isFinite(lo)) return
    lo = Math.min(lo, 0); hi = Math.max(hi, 0)
    const ticks = niceTicks(lo, hi, 6)
    if (!ticks.length) return
    const step = ticks.length > 1 ? ticks[1] - ticks[0] : 1
    if (ticks[0] > lo) ticks.unshift(ticks[0] - step)
    if (ticks[ticks.length - 1] < hi) ticks.push(ticks[ticks.length - 1] + step)
    lo = ticks[0]; hi = ticks[ticks.length - 1]
    const pl = { l: 72, t: KHEAD + 38 + extra, w: W - 72 - 16, h: H - KHEAD - 38 - 30 - extra }, pb = pl.t + pl.h
    const Y = (v: number) => pb - ((v - lo) / (hi - lo)) * pl.h
    for (const tk of ticks) {
      const y = Math.round(Y(tk))
      g.fillStyle = tk === 0 ? map('#3a3620') : map('#201f14'); g.fillRect(pl.l, y, pl.w, 1)
      text(g, num(tk, 0), pl.l - 8, y, F.cond(13, 500), map('#706d66'), 'right')
    }
    const N = ws.length, X = (i: number) => pl.l + (pl.w * i) / (N - 1)
    let lastLabel = -1e9
    for (let i = 1; i < N; i++) {
      if (ws[i].date.slice(5, 7) === ws[i - 1].date.slice(5, 7)) continue
      if (phone && X(i) - lastLabel < 34) continue
      lastLabel = X(i)
      const jan = ws[i].date.slice(5, 7) === '01'
      g.fillStyle = map('#2a281a'); g.fillRect(Math.round(X(i)), pb, 1, 4)
      text(g, jan ? ws[i].date.slice(0, 4) : monthShort(ws[i].date), X(i), pb + 15, F.cond(13, jan ? 700 : 500), jan ? map('#9a978e') : map('#706d66'), 'center')
    }
    g.lineCap = 'round'; g.lineJoin = 'round'
    ser.forEach(([, col], k) => {
      const p = new Path2D(); let st = false
      vals[k].forEach((v, i) => { if (v == null) return; if (!st) { p.moveTo(X(i), Y(v)); st = true } else p.lineTo(X(i), Y(v)) })
      const c = map(col)
      if (isDark()) { g.strokeStyle = alpha(c, 40); g.lineWidth = 4; g.stroke(p) }
      g.strokeStyle = mix(c, map('#9a9a90'), 0.15); g.lineWidth = 1.4; g.stroke(p)
    })
  }
  return <Box paint={paint} deps={[h, weeks, which, title, phone]} />
}

// ------------------------------------------------------------------------------------------------ report table
export const PHONE_PITCH = 42
export function ReportTable({ h, second, phone }: { h?: CotHistory; second: boolean; phone: boolean }) {
  const title = second ? tp('%1 REPORT COT', h ? catTr(h.secondName) : 'TFF') : tp('LEGACY REPORT COT')
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, title)
    const w = h?.weeks[h.weeks.length - 1]
    if (!w) return
    {
      const f = F.mono(11)
      const rs: [string, string][] = [[tp('OI') + ' ', map('#4c4b45')], [n0(w.oi) + ' ', map('#6c6962')], [signedNum(w.oiChg, 0), (w.oiChg ?? 0) < 0 ? map(C.neg) : map(C.pos)],
        ['  ·  ' + tp('%1 traders', n0(w.traders)), map('#4c4b45')]]
      let x = W - 9 - rs.reduce((a, r) => a + measure(g, r[0], f), 0)
      for (const [s, c] of rs) { text(g, s, x, KHEAD / 2, f, c); x += measure(g, s, f) }
    }
    const cats = second ? w.second : w.legacy
    const chgCol = (v: number | null) => (v == null ? map(C.dim) : v < 0 ? map(C.neg) : map(C.pos))
    const chgTxt = (v: number | null) => (v == null ? '—' : num(v, 0))
    const dimIf = (v: number | null) => (v == null ? map(C.dim) : map(C.num))
    const h1 = F.mono(8, 700), h2 = F.mono(7)
    if (phone) {
      const cw = (W - 18) / 5, E = (i: number) => 9 + cw * (i + 1)
      text(g, tp('CATEGORY'), 9, 37, h1, map('#848076'), 'left', 1)
      text(g, tp('LONG'), E(1), 37, h1, map(C.cyan), 'right', 1); text(g, tp('SHORT'), E(3), 37, h1, map(C.red), 'right', 1); text(g, tp('NET'), E(4), 37, h1, map('#848076'), 'right', 1)
      const pos = tp('POSITIONS'), chg = tp('CHG')
      ;[pos, chg, pos, chg, tp('L-S')].forEach((s, i) => text(g, s, E(i), 57, h2, map(C.dim), 'right', 0.6))
      cats.forEach((c, r) => {
        const y = 66 + r * PHONE_PITCH
        g.fillStyle = map('#242415'); g.fillRect(1, y, W - 2, 1)
        text(g, catTr(c.name), 9, y + 11, F.cond(13, 500), map(C.row))
        const cell = (i: number, s: string, col: string) => text(g, s, E(i), y + 30, F.mono(12), col, 'right')
        cell(0, n0(c.lng.pos), dimIf(c.lng.pos)); cell(1, chgTxt(c.lng.chg), chgCol(c.lng.chg)); cell(2, n0(c.sht.pos), dimIf(c.sht.pos)); cell(3, chgTxt(c.sht.chg), chgCol(c.sht.chg))
        const net = catNet(c); cell(4, chgTxt(net), chgCol(net))
      })
      return
    }
    const EDGES = [198, 271, 326, 376, 449, 522, 577, 627, 698, 781], sx = W / 788, E = (i: number) => EDGES[i] * sx
    text(g, tp('CATEGORY'), 9, 37, h1, map('#848076'), 'left', 1)
    text(g, tp('LONG'), E(3), 37, h1, map(C.cyan), 'right', 1); text(g, tp('SHORT'), E(7), 37, h1, map(C.red), 'right', 1)
    text(g, tp('SPREAD'), E(8), 37, h1, map('#848076'), 'right', 1); text(g, tp('NET'), E(9), 37, h1, map('#848076'), 'right', 1)
    const pos = tp('POSITIONS'), chg = tp('CHG'), poi = tp('%OI'), trd = tp('TRDRS')
    ;[pos, chg, poi, trd, pos, chg, poi, trd, pos, tp('L-S')].forEach((s, i) => text(g, s, E(i), 57, h2, map(C.dim), 'right', 0.6))
    const pitch = 25.7
    const pctT = (v: number | null) => (v == null ? '—' : num(v, 1))
    cats.forEach((c: CotCategory, r) => {
      const y = 66 + r * pitch, cy = y + pitch / 2
      g.fillStyle = map('#242415'); g.fillRect(1, y, W - 2, 1)
      text(g, catTr(c.name), 9, cy, F.cond(13, 500), map(C.row))
      const cell = (i: number, s: string, col: string) => text(g, s, E(i), cy, F.mono(12), col, 'right')
      cell(0, n0(c.lng.pos), dimIf(c.lng.pos)); cell(1, chgTxt(c.lng.chg), chgCol(c.lng.chg)); cell(2, pctT(c.lng.pctOi), dimIf(c.lng.pctOi)); cell(3, n0(c.lng.traders), dimIf(c.lng.traders))
      cell(4, n0(c.sht.pos), dimIf(c.sht.pos)); cell(5, chgTxt(c.sht.chg), chgCol(c.sht.chg)); cell(6, pctT(c.sht.pctOi), dimIf(c.sht.pctOi)); cell(7, n0(c.sht.traders), dimIf(c.sht.traders))
      cell(8, n0(c.spread), dimIf(c.spread))
      const net = catNet(c); cell(9, chgTxt(net), chgCol(net))
    })
  }
  return <Box paint={paint} deps={[h, second, phone, title]} />
}

// ------------------------------------------------------------------------------------------------ sector donuts / stats
const pick = (w: CotWeek | undefined, second: boolean) => (w ? (second ? [0, 1, 2, 3, 5].map((i) => w.second[i]) : [0, 1, 3].map((i) => w.legacy[i])).filter(Boolean) : [])
export function SectorPanel({ h, second }: { h?: CotHistory; second: boolean }) {
  const title = second ? tp('%1 LONG:SHORT SECTOR', h ? catTr(h.secondName) : 'TFF') : tp('LEGACY LONG:SHORT SECTOR')
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, title)
    const cs = pick(h?.weeks[h.weeks.length - 1], second)
    const pitch = 145, rx = Math.min(55 * Math.max(1, Math.min(1.2, W / 391)), W / 7.2), ry = rx * 0.52
    cs.forEach((c, k) => {
      const row = Math.floor(k / 2), last = k === cs.length - 1 && cs.length % 2 === 1
      const cx = last ? W * 0.5 : k % 2 === 0 ? W * 0.256 : W * 0.74, cy = 80 + row * pitch
      const L = catLongPct(c)
      pie3D(g, cx, cy, rx, ry, 12, L, 0.45, 0.8)
      const f = F.mono(12, 700), a = tp('L %1%', whole(L)), b = tp('S %1%', whole(L == null ? null : 100 - L))
      const tw = measure(g, a, f) + 10 + measure(g, b, f)
      text(g, a, cx - tw / 2, cy + 65, f, map(C.cyan)); text(g, b, cx - tw / 2 + measure(g, a, f) + 10, cy + 65, f, map(C.red))
      text(g, catTr(c.name).toUpperCase(), cx, cy + 83, F.mono(9), map('#5d5a54'), 'center', 0.8)
    })
  }
  return <Box paint={paint} deps={[h, second, title]} />
}
export function StatsPanel({ h, second }: { h?: CotHistory; second: boolean }) {
  const title = second ? tp('%1 STATS', h ? catTr(h.secondName) : 'TFF') : tp('LEGACY STATS')
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    frame(g, W, H, title)
    const cs = pick(h?.weeks[h.weeks.length - 1], second)
    const x0 = W * 0.404, x1 = W * 0.823, mid = (x0 + x1) / 2
    cs.forEach((c, k) => {
      const cy = 49 + k * 32.5
      text(g, elide(g, catTr(c.name), F.cond(13, 500), x0 - 14), 10, cy, F.cond(13, 500), map('#615f59'))
      g.fillStyle = map('#1b1a14'); g.fillRect(x0, cy - 7, x1 - x0, 14)
      const v = catNetPct(c)
      if (v == null) return
      const len = ((x1 - x0) / 2) * Math.min(1, Math.abs(v) / 100), col = v < 0 ? map('#ed615e') : map('#29d9ea')
      g.fillStyle = col; g.fillRect(v < 0 ? mid - len : mid, cy - 7, len, 14)
      text(g, `${v >= 0 ? '+' : '-'}${whole(Math.abs(v))}%`, W - 9, cy, F.mono(13, 700), col, 'right')
    })
    void H
  }
  return <Box paint={paint} deps={[h, second, title]} />
}

// ------------------------------------------------------------------------------------------------ automated read
interface Cat { label: string; en: string; fr: string; net: number | null; prev: number | null; p: number | null; L: number | null }
const nm = (v: number | null) => num(Math.abs(v ?? 0), 0)
const cap = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s)
function readCats(h: CotHistory): Cat[] {
  if (h.weeks.length < 2) return []
  const w = h.weeks[h.weeks.length - 1], pw = h.weeks[h.weeks.length - 2]
  const ds: [boolean, number, string, string][] = [[false, 0, 'commercials', 'les commerciaux'], [false, 1, 'large speculators', 'les grands spéculateurs'], [false, 3, 'small traders', 'les petits porteurs']]
  if (h.market.second === 'tff') ds.push([true, 0, 'dealers', 'les dealers'], [true, 1, 'asset managers', "les gérants d'actifs"], [true, 2, 'leveraged funds', 'les fonds à effet de levier'], [true, 3, 'other reportables', 'les autres déclarants'])
  else ds.push([true, 0, 'producers/merchants', 'les producteurs/négociants'], [true, 1, 'swap dealers', 'les swap dealers'], [true, 2, 'managed money', 'la gestion alternative'], [true, 3, 'other reportables', 'les autres déclarants'])
  const out: Cat[] = []
  for (const [sec, idx, en, fr] of ds) {
    const c = (sec ? w.second : w.legacy)[idx], pc = (sec ? pw.second : pw.legacy)[idx]
    if (!c) continue
    out.push({ label: (sec ? (h.secondName === 'TFF' ? 'TFF' : tp('Disagg.')) : tp('Legacy')) + ' · ' + catTr(c.name), en, fr, net: catNet(c), prev: catNet(pc), p: rangePosition(h, sec, idx, 52), L: catLongPct(c) })
  }
  return out
}
function moveEn(c: Cat) {
  const d = c.net != null && c.prev != null ? c.net - c.prev : null
  if (d == null || d === 0) return 'unchanged on the week'
  if (d > 0) return c.net! > 0 ? `added ${nm(d)} net longs` : `cut ${nm(d)} net shorts`
  return c.net! < 0 ? `added ${nm(d)} net shorts` : `cut ${nm(d)} net longs`
}
function moveFr(c: Cat) {
  const d = c.net != null && c.prev != null ? c.net - c.prev : null
  if (d == null || d === 0) return 'stable sur la semaine'
  if (d > 0) return c.net! > 0 ? `+${nm(d)} contrats nets acheteurs` : `${nm(d)} contrats vendeurs nets rachetés`
  return c.net! < 0 ? `+${nm(d)} contrats nets vendeurs` : `${nm(d)} contrats acheteurs nets allégés`
}
export function writeRead(h: CotHistory, lang: number): { headline: string; paragraph: string; bullets: string[] } {
  const cats = readCats(h)
  const r = { headline: '', paragraph: '', bullets: [] as string[] }
  if (!cats.length) return r
  const fr = lang === 1
  const ext = (c: Cat) => Math.abs((c.p ?? 50) - 50)
  const byExt = [...cats].sort((a, b) => ext(b) - ext(a))
  const crowded = byExt.filter((c) => c.p != null && (c.p >= 90 || c.p <= 10))
  const move = (c: Cat) => (c.net != null && c.prev != null ? Math.abs(c.net - c.prev) : -1)
  const mv = [...cats].sort((a, b) => move(b) - move(a))[0]
  const hiLo = (c: Cat) => (c.p! >= 90 ? (fr ? 'plus haut' : 'high') : fr ? 'plus bas' : 'low')
  const name = (c: Cat) => (fr ? c.fr : c.en)
  if (crowded.length >= 2) r.headline = fr ? `${cap(name(crowded[0]))} et ${name(crowded[1])} aux extrêmes sur 52 semaines` : `${cap(name(crowded[0]))} and ${name(crowded[1])} at 52-week extremes`
  else if (crowded.length === 1) r.headline = fr ? `${cap(name(crowded[0]))} au ${hiLo(crowded[0])} de 52 semaines, ${name(mv)} : ${moveFr(mv)}` : `${cap(name(crowded[0]))} at a 52-week ${hiLo(crowded[0])}, ${name(mv)} ${moveEn(mv)}`
  else r.headline = fr ? `${cap(name(mv))} : ${moveFr(mv)}, aucun camp à l'extrême` : `${cap(name(mv))} ${moveEn(mv)}, no camp at an extreme`
  const sent: string[] = []
  for (const c of byExt.slice(0, 2)) {
    const side = fr ? ((c.net ?? 0) >= 0 ? 'acheteurs nets de ' : 'vendeurs nets de ') : (c.net ?? 0) >= 0 ? 'net long ' : 'net short '
    const pos = c.p != null ? whole(c.p) + '%' : '—'
    sent.push(fr ? `${cap(name(c))} sont ${side}${nm(c.net)} contrats, à ${pos} de leur fourchette sur 52 semaines (${moveFr(c)}).`
      : `${cap(name(c))} are ${side}${nm(c.net)} contracts, at ${pos} of their 52-week range (${moveEn(c)}).`)
  }
  const w = h.weeks[h.weeks.length - 1]
  if (w.oiChg != null) sent.push(fr ? `L'open interest ${w.oiChg >= 0 ? 'progresse' : 'recule'} de ${nm(w.oiChg)} à ${num(w.oi, 0)}.` : `Open interest ${w.oiChg >= 0 ? 'rose' : 'fell'} ${nm(w.oiChg)} to ${num(w.oi, 0)}.`)
  r.paragraph = sent.join(' ')
  {
    const c = byExt[0]
    const where = (c.p ?? 50) >= 90 ? (fr ? "proche de son niveau le plus acheteur de l'année" : 'close to its most net-long level of the year')
      : (c.p ?? 50) <= 10 ? (fr ? "proche de son niveau le plus vendeur de l'année" : 'close to its most net-short level of the year') : fr ? 'en milieu de fourchette' : 'mid-range'
    r.bullets.push(fr ? `${cap(name(c))} à ${whole(c.p)}% de la fourchette 52 semaines, ${where}` : `${cap(name(c))} at ${whole(c.p)}% of the 52-week range, ${where}`)
  }
  r.bullets.push(fr ? `Plus gros mouvement de la semaine : ${name(mv)}, ${moveFr(mv)} (net ${num(mv.prev, 0)} → ${num(mv.net, 0)})` : `Biggest weekly move: ${name(mv)} ${moveEn(mv)} (net ${num(mv.prev, 0)} → ${num(mv.net, 0)})`)
  const lev = [...cats].reverse().find((c) => c.en === 'leveraged funds' || c.en === 'managed money')
  if (lev && lev.L != null) r.bullets.push(fr ? `${cap(name(lev))} : ${whole(lev.L)}% de leurs positions à l'achat, ${whole(100 - lev.L)}% à la vente` : `${cap(name(lev))} hold ${whole(lev.L)}% of their positions long, ${whole(100 - lev.L)}% short`)
  return r
}
/** Height the read needs at a width (phone: the range bars go under the texts). */
export function readHeight(h: CotHistory | undefined, lang: number, W: number, phone: boolean): number {
  if (!h || h.weeks.length < 2) return 0
  const g = document.createElement('canvas').getContext('2d')!
  const r = writeRead(h, lang)
  const lw = phone ? W - 18 : W * 0.505 - 9
  let y = KHEAD + 10 + wrap(g, r.headline, F.cond(16, 700), lw).length * 19 + 6
  y += wrap(g, r.paragraph, F.cond(13, 500), lw).length * 17.5 + 6
  for (const b of r.bullets) y += wrap(g, b, F.cond(13, 500), lw - 10).length * 17.5 + 3
  const cats = readCats(h).length
  const endY = phone ? y + 10 + 32 + cats * 21.5 + 8 : y
  return Math.ceil(endY + 10)
}
export function ReadPanel({ h, lang, onLang, phone }: { h?: CotHistory; lang: number; onLang: (l: number) => void; phone: boolean }) {
  const paint = (g: CanvasRenderingContext2D, W: number, H: number) => {
    const title = '    ' + tp('AUTOMATED READ')
    frame(g, W, H, title)
    {
      const cx = 15, cy = 14, y = map('#ecdc90')
      g.fillStyle = y; g.beginPath(); g.moveTo(cx, cy - 6); g.quadraticCurveTo(cx, cy, cx + 6, cy); g.quadraticCurveTo(cx, cy, cx, cy + 6); g.quadraticCurveTo(cx, cy, cx - 6, cy); g.quadraticCurveTo(cx, cy, cx, cy - 6); g.fill()
      g.strokeStyle = y; g.lineWidth = 1; g.beginPath(); g.moveTo(cx + 5, cy - 6); g.lineTo(cx + 8, cy - 6); g.moveTo(cx + 6.5, cy - 7.5); g.lineTo(cx + 6.5, cy - 4.5); g.stroke()
    }
    if (!h || h.weeks.length < 2) return
    const w = h.weeks[h.weeks.length - 1]
    const src = (lang === 1 ? 'RAPPORT DU ' : 'REPORT OF ') + w.date + (lang === 1 ? ' · RÈGLES APPLIQUÉES AUX CHIFFRES CFTC' : ' · RULES APPLIED TO THE CFTC FIGURES')
    const selX = W - 8 - 62
    if (phone) {
      const x0 = 9 + measure(g, title, F.mono(10, 700), 0.6) + 12
      text(g, elide(g, src, F.mono(9), Math.max(0, selX - 10 - x0)), selX - 10, KHEAD / 2, F.mono(9), map('#45433b'), 'right', 0.8)
    } else text(g, src, selX - 10, KHEAD / 2, F.mono(9), map('#45433b'), 'right', 0.8)
    const r = writeRead(h, lang)
    const lw = phone ? W - 18 : W * 0.505 - 9
    let y = KHEAD + 10
    for (const l of wrap(g, r.headline, F.cond(16, 700), lw)) { text(g, l, 9, y + 9.5, F.cond(16, 700), map('#fcfaf3')); y += 19 }
    y += 6
    const para = (s: string, x: number, width: number) => {
      const ls = wrap(g, s, F.cond(13, 500), width)
      ls.forEach((l, k) => text(g, l, x, y + 8.75 + k * 17.5, F.cond(13, 500), map('#8c8881')))
      return ls.length * 17.5
    }
    y += para(r.paragraph, 9, lw) + 6
    for (const b of r.bullets) { const hh = para(b, 19, lw - 10); g.fillStyle = map('#383218'); g.fillRect(9, y, 2, hh); y += hh + 3 }
    const cats = readCats(h)
    const oy = phone ? y + 10 - KHEAD : 0
    const rx = phone ? 9 : W * 0.53, rr = W - 9
    text(g, lang === 1 ? 'POSITION NETTE DANS SA FOURCHETTE 52 SEMAINES' : 'NET POSITION VS ITS 52-WEEK RANGE', rx, oy + KHEAD + 15, F.mono(8), map('#7c7a70'), 'left', 0.6)
    const tx0 = rr - (rr - rx) * 0.33, tx1 = rr
    cats.forEach((c, k) => {
      const cy = oy + KHEAD + 32 + k * 21.5
      text(g, c.label, rx, cy, F.cond(13, 500), map('#8b8881'))
      text(g, signedNum(c.net, 0), tx0 - 10, cy, F.mono(12, 500), (c.net ?? 0) < 0 ? map('#e86260') : map('#3acfe6'), 'right')
      g.fillStyle = map('#202018'); roundRect(g, tx0, cy - 3, tx1 - tx0, 6, 3); g.fill()
      if (c.p != null) {
        const hot = c.p >= 90 || c.p <= 10, x = tx0 + 2 + ((tx1 - tx0 - 4) * c.p) / 100
        if (hot) { g.fillStyle = alpha(map('#efdd7c'), 70); roundRect(g, x - 4, cy - 9, 8, 18, 3); g.fill() }
        g.fillStyle = hot ? map('#efdd7c') : map('#e5e5e6'); roundRect(g, x - 2, cy - 7, 4, 14, 1.5); g.fill()
      }
    })
    const fy = oy + KHEAD + 32 + cats.length * 21.5
    const ff = F.mono(8)
    text(g, lang === 1 ? 'BAS 52 SEM.' : '52-WEEK LOW', rx, fy + 1, ff, map('#3c3a33'), 'left', 0.4)
    text(g, lang === 1 ? 'HAUT 52 SEM.' : '52-WEEK HIGH', rr, fy + 1, ff, map('#3c3a33'), 'right', 0.4)
    text(g, lang === 1 ? '● EXTRÊME (10% HAUT / BAS)' : '● CROWDED (TOP / BOTTOM 10%)', (rx + rr) / 2, fy + 1, ff, map('#ccb880'), 'center', 0.4)
    void H
  }
  return (
    <Box paint={paint} deps={[h, lang, phone]}>
      <Segmented items={['EN', 'FR']} current={lang} onChange={onLang} kind="yellow" font="700 9px var(--mono)" spacing={0} pad={phone ? 8 : 5} itemH={phone ? 22 : 15}
        style={{ position: 'absolute', right: 8, top: phone ? 0 : 3 }} />
    </Box>
  )
}
