// DASHBOARD view (the Qt app's TrDashboard): five KPI cards, the performance score radar, the cumulative P&L, month /
// quarter / last trades bars and the automated read.
import { useState, type ReactNode } from 'react'
import { t, lang } from '../../../core/i18n'
import { useInterval } from '../../../core/page'
import { num } from '../../../core/format'
import { mix, alpha, isDark } from '../../../core/theme'
import { PaintPanel } from '../PaintPanel'
import {
  c, M, mono, chart, cond, setFont, textW, text, textIn, wrap, lineH, rect, A, money, signedMoney, axisMoney, longDate, held, ticks,
  tooltip, drawVBars, smoothPath, roundRect, drawLine, compact, wrapHeight, type R, type TipLine,
} from '../kit'
import { box, datePart, type Box, type TrData } from './data'

let mctx: CanvasRenderingContext2D | null = null
const g0 = () => (mctx ??= document.createElement('canvas').getContext('2d')!)

function chip(g: CanvasRenderingContext2D, cx: number, cy: number, s: string, fg: string, bg: string) {
  const r = rect(cx - 10, cy - 8, 20, 16)
  roundRect(g, r, 2); g.fillStyle = bg; g.fill()
  setFont(g, mono(11, true)); g.fillStyle = fg; textIn(g, r, A.C, s)
}
function scoreColor(s: number): string {
  const a = M('#df5f61'), b = M('#e88a4f'), m = M('#eebc52'), gg = M('#4caf50')
  const tt = Math.max(0, Math.min(1, s / 100))
  if (tt < 0.33) return mix(a, b, tt / 0.33)
  if (tt < 0.66) return mix(b, m, (tt - 0.33) / 0.33)
  return mix(m, gg, (tt - 0.66) / 0.34)
}

export function readLines(d: TrData): string[] {
  const s = d.stats, T = d.trades
  if (!T.length) return []
  const cc = d.currency
  const lines: string[] = []
  const pf = s.profitFactor != null ? num(s.profitFactor, 2) : s.profitFactorInf ? '∞' : '—'
  lines.push(t('account', '%1 over %2 trades, %3 → %4: %5% winners, profit factor %6, average win %7 against an average loss of %8.',
    signedMoney(s.net, cc), s.n, datePart(longDate(T[0].close)), datePart(longDate(T[T.length - 1].close)), num((s.winRate ?? NaN) * 100, 1), pf,
    money(s.avgWin, cc), money(s.avgLoss, cc)))
  if (s.maxDd < 0) {
    let trough = 0
    for (let i = 0; i < s.drawdown.length; i++) if (s.drawdown[i] <= s.maxDd) { trough = i; break }
    let recovered = -1
    for (let i = trough; i < s.drawdown.length; i++) if (s.drawdown[i] >= 0) { recovered = i; break }
    const tail = recovered >= 0 ? t('account', 'recovered %1 trades later, on %2.', recovered - trough, datePart(longDate(T[recovered].close)))
      : t('account', 'not recovered yet (%1 below the peak).', money(s.currentDd, cc))
    lines.push(s.maxDdPct != null
      ? t('account', 'Deepest drawdown %1 (%2%) reached on %3; %4', money(s.maxDd, cc), num(s.maxDdPct * 100, 2), datePart(longDate(T[trough].close)), tail)
      : t('account', 'Deepest drawdown %1 reached on %2; %3', money(s.maxDd, cc), datePart(longDate(T[trough].close)), tail))
  }
  if (s.bySymbol.length >= 2) {
    const f = s.bySymbol[0], l = s.bySymbol[s.bySymbol.length - 1]
    lines.push(t('account', 'Best instrument %1 (%2 over %3 trades); weakest %4 (%5 over %6).', f.label, signedMoney(f.pnl, cc), f.count, l.label, signedMoney(l.pnl, cc), l.count))
  }
  if (s.byWeekday.length >= 2) {
    const best = s.byWeekday.reduce((a, b) => (b.pnl > a.pnl ? b : a))
    const worst = s.byWeekday.reduce((a, b) => (b.pnl < a.pnl ? b : a))
    lines.push(t('account', 'Best day %1 (%2), weakest %3 (%4).', best.label, signedMoney(best.pnl, cc), worst.label, signedMoney(worst.pnl, cc)))
  }
  let hw = 0, hl = 0, nw = 0, nl = 0, run = 0, bestRun = 0, worstRun = 0
  for (const x of T) {
    const h = x.held
    if (x.net > 0) { if (h != null) { hw += h; nw++ } run = run > 0 ? run + 1 : 1 }
    else if (x.net < 0) { if (h != null) { hl += h; nl++ } run = run < 0 ? run - 1 : -1 }
    else run = 0   // a breakeven trade ends a streak (A14)
    bestRun = Math.max(bestRun, run); worstRun = Math.min(worstRun, run)
  }
  let hold = ''
  if (nw && nl) {
    const aw = hw / nw, al = hl / nl
    hold = t('account', 'Winners are held %1 on average, losers %2%3. ', held(aw), held(al),
      al > aw * 1.2 ? t('account', ' — losers stay open longer') : aw > al * 1.2 ? t('account', ' — winners are given room') : '')
  }
  lines.push(hold + t('account', 'Longest winning streak %1, longest losing streak %2.', bestRun, -worstRun))
  return lines
}

export interface DashLayout { kpi: Box[]; score: Box; cum: Box; month: Box; quarter: Box; last: Box; read: Box; height: number; phone: boolean }
export function dashboardLayout(W: number, H: number, d: TrData): DashLayout {
  const phone = compact(W)
  if (phone) {
    const w = W - 20
    let y = 10
    const kpi: Box[] = []
    for (let i = 0; i < 5; i++) { kpi.push(box(10, y, w, 110)); y += 121 }
    const score = box(10, y, w, 420); y += 431
    const cum = box(10, y, w, 300); y += 311
    const month = box(10, y, w, 260); y += 271
    const quarter = box(10, y, w, 260); y += 271
    const last = box(10, y, w, 260); y += 271
    let readH = 50 + 44
    for (const l of readLines(d)) readH += Math.ceil(wrapHeight(g0(), cond(15, false), l, w - 44)) + 6
    return { kpi, score, cum, month, quarter, last, read: box(10, y, w, readH), height: y + readH + 10, phone }
  }
  let y = 10
  const kpi: Box[] = []
  const cw5 = (W - 20 - 4 * 11.5) / 5
  if (cw5 >= 270) { for (let i = 0; i < 5; i++) kpi.push(box(10 + i * (cw5 + 11.5), y, cw5, 110)); y += 121 }
  else {
    const cw3 = (W - 20 - 2 * 11.5) / 3, cw2 = (W - 20 - 11.5) / 2
    for (let i = 0; i < 3; i++) kpi.push(box(10 + i * (cw3 + 11.5), y, cw3, 110))
    for (let i = 0; i < 2; i++) kpi.push(box(10 + i * (cw2 + 11.5), y + 121, cw2, 110))
    y += 242
  }
  const extra = Math.max(0, H - 1077)
  const row2 = 415 + Math.floor(extra * 6 / 10), row3 = 301 + Math.floor(extra * 4 / 10)
  const sw = Math.max(420, Math.min(700, Math.floor((W - 20 - 12) / 3)))
  const score = box(10, y, sw, row2 - 29)
  const cum = box(10 + sw + 12, y, W - 10 - (10 + sw + 12), row2)
  y += row2 + 11
  const bw = (W - 20 - 24) / 3
  const month = box(10, y, bw, row3), quarter = box(10 + bw + 12, y, bw, row3), last = box(10 + 2 * (bw + 12), y, bw, row3)
  y += row3 + 13
  const readH = W - 20 >= 1900 ? 150 : 196
  return { kpi, score, cum, month, quarter, last, read: box(10, y, W - 20, readH), height: y + readH + 10, phone }
}

/** The score panel's pulsing dot (10 fps): only this panel renders again on its ticks, not the page. */
function Pulse({ children }: { children: (phase: number) => ReactNode }) {
  const [tick, setTick] = useState(0)
  useInterval(() => setTick((x) => x + 1), 100)
  return <>{children((tick % 10) / 10)}</>
}

export function DashboardView({ d, L, play }: { d: TrData; L: DashLayout; play: number }) {
  const s = d.stats, cc = d.currency
  const k = c()
  const kt = [t('account', 'NET P&L'), t('account', 'TRADE WIN %'), t('account', 'PROFIT FACTOR'), t('account', 'MAX DRAWDOWN'), t('account', 'AVG WIN / LOSS TRADE')]
  const tips = [
    t('account', 'Sum of the closed trades\' results (profit + commission + swap) in the account currency.'),
    t('account', 'Winning trades ÷ closed trades. Chips: wins · breakeven · losses.'),
    t('account', 'Gross profit ÷ gross loss. Ring: share of gross profit (cyan) and gross loss (red).'),
    t('account', 'Largest fall of the equity curve from a peak, in money and in % of the equity at that peak. "now" is the current distance from the last peak.'),
    t('account', 'Average winning trade ÷ average losing trade.'),
  ]
  const kpiPaint = [
    (g: CanvasRenderingContext2D, r: R) => {
      setFont(g, mono(30, true)); g.fillStyle = s.net < 0 ? k.redBig : k.cyanBig
      text(g, 13, 61, money(s.net, cc))
      const pill = s.n === 1 ? t('account', '%1 closed trade', s.n) : t('account', '%1 closed trades', s.n)
      setFont(g, mono(11))
      const w = textW(g, pill) + 14
      roundRect(g, rect(14.5, 72.5, w, 18), 3); g.strokeStyle = M('#383224'); g.lineWidth = 1; g.stroke()
      g.fillStyle = k.grey; textIn(g, rect(14.5, 72.5, w, 18), A.C, pill)
      void r
    },
    (g: CanvasRenderingContext2D, r: R, anim: number) => {
      setFont(g, mono(28, true)); g.fillStyle = k.white2
      text(g, 13, 74, s.winRate != null ? num(s.winRate * 100, 2) + '%' : '—')
      const cx = r.w - 38, cy = 73
      const wr = s.winRate ?? 0
      g.lineWidth = 8; g.lineCap = 'butt'
      g.strokeStyle = M('#fb867c'); g.beginPath(); g.arc(cx, cy, 34, Math.PI, 2 * Math.PI); g.stroke()
      g.strokeStyle = M('#2fe1f5'); g.beginPath(); g.arc(cx, cy, 34, Math.PI, Math.PI + Math.PI * wr * anim); g.stroke()
      chip(g, r.w - 80, 90, String(s.wins), M('#2fd8ea'), M('#0b2a30'))
      chip(g, r.w - 57, 90, String(s.breakeven), M('#8a8383'), M('#1c1a18'))
      chip(g, r.w - 33, 90, String(s.losses), M('#ff6f66'), M('#2f0b08'))
    },
    (g: CanvasRenderingContext2D, r: R, anim: number) => {
      setFont(g, mono(28, true)); g.fillStyle = s.profitFactor != null && s.profitFactor < 1 ? k.redBig : M('#3ed2e5')
      text(g, 13, 74, s.profitFactorInf ? '∞' : s.profitFactor != null ? num(s.profitFactor, 2) : '—')
      const cx = r.w - 47, cy = 64
      const tot = s.grossProfit + s.grossLoss
      const lossShare = tot > 0 ? s.grossLoss / tot : 0
      g.lineWidth = 8; g.lineCap = 'butt'
      g.strokeStyle = M('#22d8ea'); g.beginPath(); g.arc(cx, cy, 25, 0, Math.PI * 2); g.stroke()
      if (lossShare > 0) {   // counter-clockwise from 12 o'clock
        g.strokeStyle = M('#ff897d'); g.beginPath(); g.arc(cx, cy, 25, -Math.PI / 2, -Math.PI / 2 - Math.PI * 2 * lossShare * anim, true); g.stroke()
      }
    },
    (g: CanvasRenderingContext2D, r: R) => {
      setFont(g, mono(28, true)); g.fillStyle = k.redBig
      text(g, 13, 55, money(s.maxDd, cc, 0))
      setFont(g, mono(11)); g.fillStyle = k.dim
      text(g, 14, 73, t('account', '%1 · now %2', s.maxDdPct != null ? num(s.maxDdPct * 100, 2) + '%' : '—', money(s.currentDd, cc, 0)))
      const sp = rect(185, 32, r.w - 12 - 185, 44)
      if (s.drawdown.length >= 2 && s.maxDd < 0) {
        const n = s.drawdown.length
        const pts = s.drawdown.map((v, i) => ({ x: sp.x + sp.w * i / (n - 1), y: sp.y + v / s.maxDd * sp.h }))
        g.beginPath(); pts.forEach((p2, i) => (i ? g.lineTo(p2.x, p2.y) : g.moveTo(p2.x, p2.y)))
        g.lineTo(sp.x + sp.w, sp.y); g.lineTo(sp.x, sp.y); g.closePath(); g.fillStyle = M('#56200d'); g.fill()
        g.beginPath(); pts.forEach((p2, i) => (i ? g.lineTo(p2.x, p2.y) : g.moveTo(p2.x, p2.y)))
        g.strokeStyle = k.redText; g.lineWidth = 1.5; g.stroke()
      }
      g.strokeStyle = M('#7a3b33'); g.lineWidth = 1; g.setLineDash([3, 3]); drawLine(g, sp.x, sp.y + 0.5, sp.x + sp.w, sp.y + 0.5); g.setLineDash([])
    },
    (g: CanvasRenderingContext2D, r: R, anim: number) => {
      setFont(g, mono(28, true)); g.fillStyle = k.white2
      text(g, 13, 59, s.winLossRatio != null ? num(s.winLossRatio, 2) : '—')
      const bar = rect(94, 35, r.w - 14 - 94, 6)
      const aw = s.avgWin ?? 0, al = s.avgLoss != null ? -s.avgLoss : 0
      const share = aw + al > 0 ? aw / (aw + al) : 0.5
      roundRect(g, bar, 3); g.fillStyle = M('#ff837b'); g.fill()
      g.save(); g.beginPath(); g.rect(bar.x, bar.y - 1, bar.w * share * anim, bar.h + 2); g.clip()
      roundRect(g, bar, 3); g.fillStyle = M('#21dae8'); g.fill(); g.restore()
      g.fillStyle = k.panel; g.fillRect(bar.x + bar.w * share * anim - 1, bar.y, 2, bar.h)
      setFont(g, mono(11, true))
      g.fillStyle = M('#21dae8'); text(g, bar.x, 57, money(s.avgWin, cc, 0))
      const l = money(s.avgLoss, cc, 0)
      g.fillStyle = M('#ff837b'); text(g, bar.x + bar.w - textW(g, l), 57, l)
    },
  ]
  const scoreTip = t('account', 'Deepwater\'s own score, not an industry standard. Each axis is put on a 0–100 scale:\nWin % = win rate · Profit factor = PF ÷ 3 · Avg win/loss = ratio ÷ 2.5 ·\nRecovery factor = net P&L ÷ max drawdown ÷ 5 · Max drawdown = 100 at 0%, 0 at −50% ·\nConsistency = share of profitable months. Score = plain average of the six.\nGreen dots: axes at 70 or more.')
  const bucket = (kind: number) => (g: CanvasRenderingContext2D, r: R, mouse: { x: number; y: number } | null, anim: number) => {
    const plot = rect(74, 43, r.w - 74 - 21, r.h - 43 - 41)
    const labels: string[] = [], values: number[] = [], counts: number[] = [], titles: string[] = []
    let labelEvery = 1, barWidth = 30
    const en = lang() === 'en'
    const from = Math.max(0, d.trades.length - 40)
    if (kind < 2) {
      const src = kind === 0 ? s.byMonth : s.byQuarter
      for (const b of src) { labels.push(b.label); values.push(b.pnl); counts.push(b.count); titles.push(b.label) }
      labelEvery = kind === 0 ? Math.max(1, Math.ceil(src.length / 4)) : Math.max(1, Math.ceil(src.length / 6))
    } else {
      for (let i = from; i < d.trades.length; i++) {
        const x = d.trades[i]
        const dt = new Date(x.close ?? 0)
        const mm = String(dt.getMonth() + 1).padStart(2, '0'), dd = String(dt.getDate()).padStart(2, '0')
        labels.push(en ? `${mm}/${dd}` : `${dd}/${mm}`); values.push(x.net)
        titles.push(`${x.display} · ${x.side === 'long' ? 'LONG' : 'SHORT'}`)
      }
      labelEvery = L.phone ? 10 : 5; barWidth = 0.6
    }
    const h = drawVBars(g, { plot, labels, values, yfmt: (v) => axisMoney(v, cc), labelEvery, barWidth }, anim, mouse)
    if (h >= 0 && mouse) {
      const v = values[h]
      const lines: TipLine[] = [{ text: titles[h], color: k.white, bold: true }]
      if (kind < 2) lines.push({ text: counts[h] === 1 ? t('account', '%1 trade', counts[h]) : t('account', '%1 trades', counts[h]), color: k.white })
      else lines.push({ text: t('account', 'Closed %1', longDate(d.trades[from + h].close)), color: k.white })
      lines.push({ text: money(v, cc), color: v < 0 ? k.redBar : k.cyanBar })
      tooltip(g, mouse, lines, r)
    }
  }
  return (
    <>
      {L.kpi.map((b, i) => (
        <PaintPanel key={i} box={b} title={kt[i]} info={tips[i]} titleColor={k.grey} titlePx={10} titleSp={2.1} play={play}
          deps={[d]} paint={(g, r, _m, anim) => kpiPaint[i](g, r, anim)} />
      ))}
      <Pulse>{(phase) => <PaintPanel box={L.score} highlight play={play} deps={[d, phase]} tip={scoreTip} paint={(g, r0, _m, anim) => {
        const dy = Math.max(0, (r0.h - 386) / 2)
        const r = rect(0, 0, r0.w, 386)
        const a = 0.55 + 0.45 * (0.5 + 0.5 * Math.cos(phase * 2 * Math.PI))
        g.fillStyle = alpha(M('#e0c566'), 255 * a); g.beginPath(); g.arc(15.5, 19.5, 2.5, 0, Math.PI * 2); g.fill()
        setFont(g, mono(10, true, 2)); g.fillStyle = M('#e9d258'); text(g, 22, 23, t('account', 'PERFORMANCE SCORE'))
        g.save(); g.translate(0, dy)
        const cx = r.w / 2, cy = 163, Rr = 91
        const pt = (i: number, f: number) => { const ang = (-90 + 60 * i) * Math.PI / 180; return { x: cx + Math.cos(ang) * Rr * f, y: cy + Math.sin(ang) * Rr * f } }
        g.strokeStyle = M('#2a2414'); g.lineWidth = 1
        for (let gg = 1; gg <= 4; gg++) { g.beginPath(); for (let i = 0; i <= 6; i++) { const q = pt(i % 6, gg / 4); i ? g.lineTo(q.x, q.y) : g.moveTo(q.x, q.y) } g.stroke() }
        for (let i = 0; i < 6; i++) { const q = pt(i, 1); drawLine(g, cx, cy, q.x, q.y) }
        const poly = s.axes.slice(0, 6).map((ax, i) => pt(i, (ax.score != null ? ax.score / 100 : 0) * anim))
        if (poly.length === 6) {
          g.beginPath(); poly.forEach((q, i) => (i ? g.lineTo(q.x, q.y) : g.moveTo(q.x, q.y))); g.closePath()
          g.fillStyle = alpha(M('#dcb84a'), 48); g.fill(); g.strokeStyle = M('#dcb84a'); g.lineWidth = 2; g.stroke()
          poly.forEach((q, i) => { const good = (s.axes[i].score ?? 0) >= 70; g.fillStyle = good ? M('#6aa866') : M('#dcb84a'); g.beginPath(); g.arc(q.x, q.y, 3, 0, Math.PI * 2); g.fill() })
        }
        setFont(g, cond(11, true)); g.fillStyle = M('#d6d0c0')
        s.axes.slice(0, 6).forEach((ax, i) => { const lp = pt(i, 126 / Rr); textIn(g, rect(lp.x - 60, lp.y - 8, 120, 16), A.C, ax.name) })
        g.fillStyle = M('#2a2414'); g.fillRect(12, 305, r.w - 24, 1)
        const sc = s.score != null ? num(s.score, 1) : '—'
        const fs = cond(11, false), fb = mono(26, true)
        const w1 = textW(g, t('account', 'SCORE'), fs), w2 = textW(g, sc, fb), w3 = textW(g, '/ 100', fs)
        let x = r.w / 2 - (w1 + w2 + w3 + 16) / 2
        setFont(g, fs); g.fillStyle = M('#4a463c'); text(g, x, 341, t('account', 'SCORE')); x += w1 + 8
        setFont(g, fb); g.fillStyle = s.score != null ? mix(scoreColor(s.score), M('#f0d080'), 0.35) : k.dim; text(g, x, 341, sc); x += w2 + 8
        setFont(g, fs); g.fillStyle = M('#4a463c'); text(g, x, 341, '/ 100')
        const gb = rect(r.w / 2 - 125, 355, 250, 5)
        const gr = g.createLinearGradient(gb.x, 0, gb.x + gb.w, 0)
        gr.addColorStop(0, M('#df5f61')); gr.addColorStop(0.35, M('#e88a4f')); gr.addColorStop(0.65, M('#eebc52')); gr.addColorStop(1, M('#4caf50'))
        roundRect(g, gb, 2.5); g.fillStyle = gr; g.fill()
        setFont(g, cond(10, false)); g.fillStyle = k.ghost
        textIn(g, rect(10, 362, r.w - 20, L.phone ? 44 : 22), A.H | A.T | A.WRAP, d.demo
          ? t('account', 'This app\'s own average of the six metrics above (sample trades) — not an industry-standard score.')
          : t('account', 'This app\'s own average of the six real metrics above — not an industry-standard score.'))
        g.restore()
      }} />}</Pulse>
      <PaintPanel box={L.cum} hoverable title={t('account', 'TRADE NET CUMULATIVE P&L')} info={t('account', 'Running total of the net P&L, one point per trading day.')}
        titleColor={k.grey} titlePx={10} titleSp={2.1} deps={[d]} paint={(g, r, mouse) => {
          const days = s.days, n = days.length
          if (!n) return
          const pl = rect(84, 45, r.w - 84 - 30, r.h - 45 - 44)
          let lo = 0, hi = 0
          for (const x of days) { lo = Math.min(lo, x.cum); hi = Math.max(hi, x.cum) }
          const tk = ticks(lo, hi, 5)
          const Y = (v: number) => pl.y + pl.h - (v - tk.lo) / (tk.hi - tk.lo) * pl.h
          const X = (i: number) => (n === 1 ? pl.x + pl.w / 2 : pl.x + pl.w * i / (n - 1))
          setFont(g, chart(11)); g.lineWidth = 1
          for (const tv of tk.ticks) {
            const y = Math.round(Y(tv)) + 0.5
            if (tv !== 0) { g.strokeStyle = k.grid; drawLine(g, pl.x, y, pl.x + pl.w, y) }
            g.fillStyle = k.axis; textIn(g, rect(0, y - 8, pl.x - 8, 16), A.R | A.V, axisMoney(tv, cc))
          }
          const pts = days.map((x, i) => ({ x: X(i), y: Y(x.cum) }))
          const y0 = Y(0)
          smoothPath(g, pts); g.lineTo(X(n - 1), y0); g.lineTo(X(0), y0); g.closePath()
          const gr = g.createLinearGradient(0, pl.y, 0, y0); gr.addColorStop(0, M('#0f3131')); gr.addColorStop(1, M('#091814'))
          g.fillStyle = gr; g.fill()
          g.strokeStyle = k.zero; g.setLineDash([4, 3]); drawLine(g, pl.x, Math.round(y0) + 0.5, pl.x + pl.w, Math.round(y0) + 0.5); g.setLineDash([])
          smoothPath(g, pts); g.strokeStyle = k.cyanLine; g.lineWidth = 2; g.lineCap = 'round'; g.lineJoin = 'round'; g.stroke()
          const every = Math.max(1, Math.ceil(n / (L.phone ? 4 : 12)))
          setFont(g, chart(11)); g.fillStyle = k.axis
          const en = lang() === 'en'
          for (let i = 0; i < n; i += every) {
            const [yy, mm, dd] = days[i].date.split('-')
            textIn(g, rect(X(i) - 40, pl.y + pl.h + 8, 80, 16), A.C, en ? `${mm}/${dd}/${yy.slice(2)}` : `${dd}/${mm}/${yy.slice(2)}`)
          }
          if (mouse && mouse.x >= pl.x - 6 && mouse.x <= pl.x + pl.w + 6 && mouse.y >= pl.y - 10 && mouse.y <= pl.y + pl.h + 10) {
            const i = Math.max(0, Math.min(n - 1, Math.round(n === 1 ? 0 : (mouse.x - pl.x) / pl.w * (n - 1))))
            const x = Math.round(X(i)) + 0.5
            g.strokeStyle = k.dim; g.lineWidth = 1; g.setLineDash([4, 3]); drawLine(g, x, pl.y, x, pl.y + pl.h); g.setLineDash([])
            g.beginPath(); g.arc(X(i), Y(days[i].cum), 4, 0, Math.PI * 2); g.fillStyle = M('#dfe7fb'); g.fill(); g.strokeStyle = M('#7183c4'); g.lineWidth = 2; g.stroke()
            const dv = days[i].pnl
            tooltip(g, mouse, [{ text: days[i].date, color: k.dim },
              { text: t('account', 'Day '), color: k.white, value: money(dv, cc), valueColor: dv < 0 ? k.redBar : k.cyanBar },
              { text: t('account', 'Cumulative '), color: k.white, value: money(days[i].cum, cc), valueColor: k.white, valueBold: true }], r)
          }
        }} />
      <PaintPanel box={L.month} hoverable title={t('account', 'MONTH P&L')} info={t('account', 'Net P&L per calendar month (close date, local time).')} titleColor={k.grey} titlePx={10} titleSp={2.1} play={play} deps={[d]} paint={bucket(0)} />
      <PaintPanel box={L.quarter} hoverable title={t('account', 'QUARTER P&L')} info={t('account', 'Net P&L per calendar quarter.')} titleColor={k.grey} titlePx={10} titleSp={2.1} play={play} deps={[d]} paint={bucket(1)} />
      <PaintPanel box={L.last} hoverable title={t('account', 'LAST TRADES P&L')} info={t('account', 'Net P&L of the last 40 trades, oldest on the left.')} titleColor={k.grey} titlePx={10} titleSp={2.1} play={play} deps={[d]} paint={bucket(2)} />
      <PaintPanel box={L.read} highlight deps={[d]} paint={(g, r) => {
        g.fillStyle = M('#e0c566'); g.beginPath(); g.arc(15.5, 19.5, 2.5, 0, Math.PI * 2); g.fill()
        setFont(g, mono(10, true, 2)); g.fillStyle = M('#e9d258'); text(g, 22, 23, t('account', 'AUTOMATED READ'))
        if (!d.trades.length) return
        const lines = readLines(d)
        setFont(g, cond(15, false))
        const cols = r.w >= 1900 ? 2 : 1
        const colW = Math.min(900, (r.w - 44 - (cols - 1) * 60) / cols)
        const perCol = Math.ceil(lines.length / cols)
        for (let col = 0; col < cols; col++) {
          let y = 50
          const x0 = 22 + col * (colW + 60)
          for (let i = col * perCol; i < Math.min(lines.length, (col + 1) * perCol); i++) {
            const wrapped = wrap(g, lines[i], colW)
            g.fillStyle = M('#e6c200'); text(g, x0 - 8, y + 13, '›')
            g.fillStyle = M('#d6d0c0')
            textIn(g, rect(x0, y, colW, 60), A.L | A.T | A.WRAP, lines[i])
            y += wrapped.length * lineH(g) + 6
          }
        }
        setFont(g, cond(10, false)); g.fillStyle = k.ghost
        textIn(g, L.phone ? rect(22, r.h - 36, r.w - 44, 28) : rect(22, r.h - 24, r.w - 44, 14), A.L | A.V | A.WRAP,
          t('account', 'Rule-based read computed by Deepwater from the trades above%1 — not advice.', d.demo ? t('account', ' (invented sample trades)') : ''))
        void isDark
      }} />
    </>
  )
}
