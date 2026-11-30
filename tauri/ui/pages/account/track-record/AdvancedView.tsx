// ADVANCED DETAILS view (the Qt app's TrAdvanced): drawdown curve, open-time and duration scatters, weekday, top /
// bottom trades and symbol bars, with a $ / % BALANCE switch.
import { useMemo } from 'react'
import { t } from '../../../core/i18n'
import { num } from '../../../core/format'
import { PaintPanel } from '../PaintPanel'
import {
  c, M, mono, chart, setFont, text, textIn, rect, A, money, axisMoney, longDate, held, ticks, tooltip, drawHBars, drawLine, trimNum,
  localeMonth, compact, type R, type TipLine,
} from '../kit'
import type { Trade } from '../../../api/account'
import { box, type Box, type TrData } from './data'

const pctAxis = (v: number) => { const a = Math.abs(v); return (v < -1e-9 ? '−' : '') + num(a, a < 10 ? 1 : 0) + '%' }

export interface AdvLayout { head: Box; charts: Box[]; padB: number[]; height: number; phone: boolean }
export function advancedLayout(W: number, H: number): AdvLayout {
  const phone = compact(W)
  if (phone) {
    const charts: Box[] = [], padB: number[] = []
    let y = 10 + 69 + 10
    for (let i = 0; i < 9; i++) { charts.push(box(10, y, W - 20, 280)); padB.push(39); y += 291 }
    return { head: box(10, 10, W - 20, 69), charts, padB, height: y - 11 + 10, phone }
  }
  const cols = W >= 1200 ? 3 : 2
  const cw = (W - 20 - (cols - 1) * 10) / cols
  const base = [302, 279, 290]
  const rows = Math.ceil(9 / cols)
  const need = 47 + (cols === 3 ? 302 + 11 + 279 + 11 + 290 : rows * 300 + (rows - 1) * 11) + 10
  const extra = cols === 3 ? Math.floor(Math.max(0, H - need) / 3) : 0
  const charts: Box[] = [], padB: number[] = []
  let y = 47
  for (let row = 0; row < rows; row++) {
    const h = cols === 3 ? base[row] + extra : 300
    for (let col = 0; col < cols; col++) {
      const i = row * cols + col
      if (i >= 9) break
      const span = cols === 2 && i === 8
      charts.push(box(10 + col * (cw + 10), y, span ? W - 20 : cw, h))
      padB.push(cols === 3 && row === 2 ? 50 : 39)
    }
    y += h + (row + 1 < rows ? 11 : 0)
  }
  return { head: box(10, 10, W - 20, 27), charts, padB, height: y + 10, phone }
}

export function AdvancedView({ d, L, play, pct, setPct }: { d: TrData; L: AdvLayout; play: number; pct: boolean; setPct: (b: boolean) => void }) {
  const k = c(), s = d.stats, T = d.trades, cc = d.currency
  const usePct = pct && d.balance > 0
  const conv = (v: number) => (usePct ? v / d.balance * 100 : v)
  const axisFmt = (v: number) => (usePct ? pctAxis(v) : axisMoney(v, cc))
  const valueText = (m: number) => money(m, cc) + (d.balance > 0 ? ' · ' + num(m / d.balance * 100, 2) + '%' : '')
  const tradeTip = (tr: Trade): TipLine[] => [
    { text: tr.display, color: k.white, bold: true, value: ` · ${tr.side === 'long' ? 'LONG' : 'SHORT'} ${trimNum(tr.lots, 2)}`, valueColor: k.white },
    { text: t('account', 'Opened %1', longDate(tr.open)), color: k.white },
    { text: t('account', 'Held %1', held(tr.held)), color: k.white },
    { text: valueText(tr.net), color: tr.net < 0 ? k.redBar : k.cyanBar },
  ]
  // the five best and worst trades (newest first for ties)
  const [top5, bottom5] = useMemo(() => {
    const pick = (bottom: boolean) => {
      const list = T.slice().reverse()
      list.sort((a, b) => (bottom ? a.net - b.net : b.net - a.net))
      return list.filter((x) => (bottom ? x.net < 0 : x.net > 0)).slice(0, 5)
    }
    return [pick(false), pick(true)]
  }, [T])
  const titles = [t('account', 'DRAWDOWN · MAX %1', usePct ? num(s.maxDd / d.balance * 100, 2) + '%' : money(s.maxDd, cc)), t('account', 'TRADE TIME PERFORMANCE'),
    t('account', 'TRADE DURATION PERFORMANCE'), t('account', 'P&L BY WEEKDAY'), t('account', 'TOP 5 TRADES'), t('account', 'TOP 5 SYMBOLS P&L'),
    t('account', 'NUMBER OF TRADES BY WEEKDAY'), t('account', 'BOTTOM 5 TRADES'), t('account', 'NUMBER OF TRADES · TOP 5 SYMBOLS')]
  const tips = [t('account', 'Distance of the equity curve below its previous peak after each trade.'),
    t('account', 'Each dot is a trade: open hour (local time) against its net P&L.'),
    t('account', 'Each dot is a trade: time held (log scale) against its net P&L.'),
    t('account', 'Net P&L by weekday of the close (local time). Days without trades are left out.'),
    t('account', 'The five best trades by net P&L, with their close date.'),
    t('account', 'The five instruments with the highest total net P&L.'),
    t('account', 'Number of closed trades by weekday of the close.'),
    t('account', 'The five worst trades by net P&L, with their close date.'),
    t('account', 'Number of trades of the five instruments with the highest P&L.')]
  const toggleRect = (w: number) => (L.phone ? rect(w - 170, 35, 170, 34) : rect(w - 118, 1, 118, 25))

  const drawdown = (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null) => {
    if (!T.length) return
    const pl = rect(78, 40, r.w - 78 - 28, r.h - 40 - 42)
    const tk = ticks(conv(s.maxDd), 0, 5)
    const t0 = T[0].open != null ? Math.min(T[0].open, T[0].close ?? T[0].open) : T[0].close ?? 0
    const t1 = Math.max(t0 + 3600e3, T[T.length - 1].close ?? 0)
    const X = (tt: number) => pl.x + (tt - t0) / (t1 - t0) * pl.w
    const Y = (v: number) => pl.y + (tk.hi - v) / (tk.hi - tk.lo) * pl.h
    setFont(g, chart(11)); g.lineWidth = 1
    for (const tv of tk.ticks) { const y = Math.round(Y(tv)) + 0.5; g.fillStyle = k.axis; textIn(g, rect(0, y - 8, pl.x - 8, 16), A.R | A.V, axisFmt(tv)) }
    const sd = new Date(t0), ed = new Date(t1)
    let m = new Date(sd.getFullYear(), sd.getMonth() + 1, 1)
    const multiYear = sd.getFullYear() !== ed.getFullYear()
    let months = 0
    for (let q = new Date(m); q <= ed; q = new Date(q.getFullYear(), q.getMonth() + 1, 1)) months++
    const every = Math.max(1, Math.ceil(months / (L.phone ? 4 : 7)))
    let kk = 0
    for (; m <= ed; m = new Date(m.getFullYear(), m.getMonth() + 1, 1), kk++) {
      if (kk % every) continue
      const x = Math.round(X(m.getTime())) + 0.5
      g.strokeStyle = k.grid; drawLine(g, x, pl.y, x, pl.y + pl.h)
      g.fillStyle = k.axis
      textIn(g, rect(x - 30, pl.y + pl.h + 8, 60, 16), A.C, localeMonth(m.getMonth() + 1) + (multiYear ? ' ' + String(m.getFullYear() % 100).padStart(2, '0') : ''))
    }
    g.beginPath(); g.moveTo(X(t0), Y(0))
    T.forEach((x, i) => g.lineTo(X(x.close ?? 0), Y(conv(s.drawdown[i]))))
    const path = new Path2D()
    path.moveTo(X(t0), Y(0)); T.forEach((x, i) => path.lineTo(X(x.close ?? 0), Y(conv(s.drawdown[i]))))
    const area = new Path2D(path); area.lineTo(X(T[T.length - 1].close ?? 0), Y(0)); area.closePath()
    const gr = g.createLinearGradient(0, Y(0), 0, Y(conv(s.maxDd))); gr.addColorStop(0, M('#34170f')); gr.addColorStop(1, M('#6f3331'))
    g.fillStyle = gr; g.fill(area)
    g.strokeStyle = M('#e8c020'); g.lineWidth = 1.5; g.lineCap = 'round'; g.lineJoin = 'round'; g.stroke(path)
    g.lineWidth = 1; g.strokeStyle = k.axisLine; drawLine(g, pl.x - 0.5, pl.y, pl.x - 0.5, pl.y + pl.h)
    if (mouse && mouse.x >= pl.x - 4 && mouse.x <= pl.x + pl.w + 4 && mouse.y >= pl.y - 4 && mouse.y <= pl.y + pl.h + 4) {
      let best = 0, bd = 1e9
      T.forEach((x, i) => { const dd = Math.abs(X(x.close ?? 0) - mouse.x); if (dd < bd) { bd = dd; best = i } })
      const x = Math.round(X(T[best].close ?? 0)) + 0.5, y = Y(conv(s.drawdown[best]))
      g.strokeStyle = k.dim; g.setLineDash([4, 3]); drawLine(g, x, pl.y, x, pl.y + pl.h); g.setLineDash([])
      g.beginPath(); g.arc(x, y, 4, 0, Math.PI * 2); g.fillStyle = M('#f3d860'); g.fill(); g.strokeStyle = M('#ffffff'); g.lineWidth = 2; g.stroke()
      const dd = s.drawdown[best]
      let v = money(dd, cc)
      if (d.balance > 0) v += ' · ' + num(dd / d.balance * 100, 2) + '%'
      tooltip(g, mouse, [{ text: longDate(T[best].close), color: k.dim }, { text: t('account', 'Drawdown '), color: k.white, value: v, valueColor: dd < 0 ? k.redBar : k.white, valueBold: true }], r)
    }
  }
  const scatter = (duration: boolean) => (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null) => {
    if (!T.length) return
    const pl = rect(80, 40, r.w - 80 - 29, r.h - 40 - 47)
    let lo = 0, hi = 0
    for (const x of T) { lo = Math.min(lo, conv(x.net)); hi = Math.max(hi, conv(x.net)) }
    const tk = ticks(lo, hi, 5)
    const Y = (v: number) => pl.y + (tk.hi - v) / (tk.hi - tk.lo) * pl.h
    let x0 = 0, x1 = 24
    if (duration) {
      x0 = -1; x1 = 1
      for (const x of T) { const h = x.held ?? NaN; if (h > 0) { x0 = Math.min(x0, Math.floor(Math.log10(h))); x1 = Math.max(x1, Math.ceil(Math.log10(h))) } }
    }
    const xOf = (x: Trade) => {
      if (duration) return Math.log10(Math.max(1 / 60, x.held ?? 0))
      const dt = new Date(x.open ?? 0); return dt.getHours() + dt.getMinutes() / 60
    }
    const X = (v: number) => pl.x + (v - x0) / (x1 - x0) * pl.w
    setFont(g, chart(11)); g.lineWidth = 1
    for (const tv of tk.ticks) {
      const y = Math.round(Y(tv)) + 0.5
      g.strokeStyle = k.axisLine; drawLine(g, pl.x - 4, y, pl.x, y)
      g.fillStyle = k.axis; textIn(g, rect(0, y - 8, pl.x - 8, 16), A.R | A.V, axisFmt(tv))
    }
    g.fillStyle = k.axis
    if (duration) {
      for (let e = Math.trunc(x0); e <= Math.trunc(x1); e++) {
        const x = Math.round(X(e)) + 0.5, h = Math.pow(10, e)
        textIn(g, rect(x - 30, pl.y + pl.h + 8, 60, 16), A.C, h < 1 ? `${Math.round(h * 60)}m` : num(h, 1) + 'h')
      }
    } else {
      const hs = pl.w / 12 < 33.5 ? 4 : 2
      for (let h = hs; h <= 22; h += hs) { const x = Math.round(X(h)) + 0.5; textIn(g, rect(x - 30, pl.y + pl.h + 8, 60, 16), A.C, `${String(h).padStart(2, '0')}:00`) }
    }
    g.strokeStyle = k.axisLine; drawLine(g, pl.x - 0.5, pl.y, pl.x - 0.5, pl.y + pl.h)
    g.strokeStyle = M('#605c55'); g.setLineDash([4, 3]); const yz = Math.round(Y(0)) + 0.5; drawLine(g, pl.x, yz, pl.x + pl.w, yz); g.setLineDash([])
    let hov = -1, hd = 10
    T.forEach((x, i) => {
      const qx = X(xOf(x)), qy = Y(conv(x.net))
      if (mouse) { const dd = Math.hypot(qx - mouse.x, qy - mouse.y); if (dd < hd) { hd = dd; hov = i } }
      g.fillStyle = x.net < 0 ? k.redDot : k.cyanDot; g.beginPath(); g.arc(qx, qy, 4, 0, Math.PI * 2); g.fill()
    })
    if (hov >= 0 && mouse) {
      const qx = X(xOf(T[hov])), qy = Y(conv(T[hov].net))
      g.strokeStyle = M('#ffffff'); g.lineWidth = 1.5; g.beginPath(); g.arc(qx, qy, 6, 0, Math.PI * 2); g.stroke()
      tooltip(g, mouse, tradeTip(T[hov]), r)
    }
  }
  const tipBounds = (r: R, plot: R) => rect(r.x, plot.y, r.w, plot.h + 4)
  const weekday = (idx: number, counts: boolean) => (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null, anim: number) => {
    const plot = rect(107, 36, r.w - 107 - 32, r.h - 36 - L.padB[idx])
    const wd = s.byWeekday
    const h = drawHBars(g, {
      plot, labels: wd.map((w) => w.label), values: wd.map((w) => (counts ? w.count : conv(w.pnl))), colors: counts ? wd.map(() => k.neutralBar) : undefined,
      countAxis: counts, xfmt: counts ? (v) => String(Math.trunc(v)) : axisFmt, nticks: L.phone ? 4 : 6,
    }, anim, mouse)
    if (h >= 0 && mouse) {
      const w = wd[h]
      const lines: TipLine[] = [{ text: w.label, color: k.white, bold: true }, { text: w.count === 1 ? t('account', '%1 trade', w.count) : t('account', '%1 trades', w.count), color: k.white }]
      if (!counts) lines.push({ text: valueText(w.pnl), color: w.pnl < 0 ? k.redBar : k.cyanBar })
      tooltip(g, mouse, lines, tipBounds(r, plot))
    }
  }
  const trades = (idx: number, bottom: boolean) => (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null, anim: number) => {
    const pick = bottom ? bottom5 : top5
    const plot = rect(115, 36, r.w - 115 - 32, r.h - 36 - L.padB[idx])
    if (!pick.length) { setFont(g, chart(12)); g.fillStyle = k.faint; textIn(g, r, A.C, bottom ? t('account', 'No losing trade') : t('account', 'No winning trade')); return }
    const dmy = (ms: number | null) => { const dt = new Date(ms ?? 0); return `${String(dt.getDate()).padStart(2, '0')}/${String(dt.getMonth() + 1).padStart(2, '0')}/${dt.getFullYear()}` }
    const h = drawHBars(g, { plot, labels: pick.map((x) => x.display), sub: pick.map((x) => dmy(x.close)), values: pick.map((x) => conv(x.net)), anchorRight: bottom,
      nticks: L.phone ? 4 : bottom ? 5 : 6, xfmt: axisFmt }, anim, mouse)
    if (h >= 0 && mouse) tooltip(g, mouse, tradeTip(pick[h]), tipBounds(r, plot))
  }
  const symbols = (idx: number, counts: boolean) => (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null, anim: number) => {
    const plot = rect(107, 36, r.w - 107 - 32, r.h - 36 - L.padB[idx])
    const top = s.bySymbol.slice(0, 5)
    const h = drawHBars(g, { plot, labels: top.map((x) => x.label), values: top.map((x) => (counts ? x.count : conv(x.pnl))), colors: counts ? top.map(() => k.neutralBar) : undefined,
      countAxis: counts, xfmt: counts ? (v) => String(Math.trunc(v)) : axisFmt, nticks: L.phone ? 4 : 6 }, anim, mouse)
    if (h >= 0 && mouse) {
      const x = top[h]
      tooltip(g, mouse, [{ text: x.label, color: k.white, bold: true }, { text: x.count === 1 ? t('account', '%1 trade', x.count) : t('account', '%1 trades', x.count), color: k.white },
        { text: valueText(x.pnl), color: x.pnl < 0 ? k.redBar : k.cyanBar }], tipBounds(r, plot))
    }
  }
  const paints = [drawdown, scatter(false), scatter(true), weekday(3, false), trades(4, false), symbols(5, false), weekday(6, true), trades(7, true), symbols(8, true)]
  return (
    <>
      <PaintPanel box={L.head} frame={false} deps={[d, usePct]}
        tip={(p) => (p.x >= toggleRect(L.head.w).x && d.balance <= 0 ? t('account', 'Set the account\'s starting balance (account box › Edit account) to see % of balance.') : '')}
        onClick={(p) => {
          const b = toggleRect(L.head.w)
          if (p.x < b.x || (L.phone && !(p.y >= b.y && p.y < b.y + b.h))) return
          const want = p.x > b.x + (L.phone ? 45 : 27)
          if (want === usePct || (want && d.balance <= 0)) return
          setPct(want)
        }}
        paint={(g, r) => {
          setFont(g, mono(10, false, 2.3)); g.fillStyle = M('#4a463c')
          textIn(g, L.phone ? rect(0, 0, r.w, 27) : rect(0, 0, r.w - 140, r.h), A.V | A.L,
            s.n === 1 ? t('account', 'ADVANCED DETAILS · %1 CLOSED TRADE', s.n) : t('account', 'ADVANCED DETAILS · %1 CLOSED TRADES', s.n))
          const b = toggleRect(r.w)
          g.strokeStyle = M('#2a2618'); g.lineWidth = 1; g.strokeRect(b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1)
          const a = rect(b.x + 1, b.y + 1, L.phone ? 44 : 26, b.h - 2), bb = rect(a.x + a.w, a.y, b.x + b.w - 1 - (a.x + a.w), a.h)
          g.fillStyle = M('#2e2808'); const on = usePct ? bb : a; g.fillRect(on.x, on.y, on.w, on.h)
          setFont(g, mono(11, true, 2))
          g.fillStyle = usePct ? k.dim : M('#eed882'); textIn(g, rect(a.x + 1, a.y, a.w, a.h), A.C, '$')
          g.fillStyle = usePct ? M('#eed882') : k.dim; textIn(g, rect(bb.x + 1, bb.y, bb.w, bb.h), A.C, t('account', '% BALANCE'))
          void text
        }} />
      {L.charts.map((b, i) => (
        <PaintPanel key={i} box={b} title={titles[i]} info={tips[i]} hoverable play={i >= 3 ? play : undefined} deps={[d, usePct, L.padB[i]]} paint={paints[i]} />
      ))}
    </>
  )
}
