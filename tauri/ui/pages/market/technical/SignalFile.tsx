// Right panel of the Technical Heatmap (the Qt app's SignalFile): id line with a blinking cursor, name + price, trend
// pill, six-axis radar (grows from the centre on a selection change: GROW_MS, each axis a little after the one before,
// with a small overshoot that settles), six read rows and the method footnote. A second market (Shift+click in the
// table) lays its radar over the first, in cyan, with a legend at the radar's top left; the rows stay the first's.
import { useEffect, useRef, useState } from 'react'
import { useAnimationFrame, useInterval } from '../../../core/page'
import { pal } from '../../../core/theme'
import type { TechRead } from '../../../api/analytics'
import { Painted } from '../kit/Painted'
import { M, mono, sans, adv, text, textIn, fill, rrect, elide, metrics, wrapLines, lineH, alpha, mix, AL, R } from '../kit/qp'
import { tt } from '../kit/mkit'
import { cell, COLUMNS } from './cells'

const Y = (pageY: number) => pageY - 37
export const footnote = () => tt('Radar: each read on a 0–100 scale where 50 is neutral — trend from the EMA20/EMA50 gap, momentum is RSI(14), ' +
  "volatility and volume against the instrument's own baseline.\n" +
  'Rules (daily candles, computed by Deepwater): trend = (EMA20 − EMA50) / EMA50, ±0.10 % neutral band; ' +
  'RSI ≥ 70 overbought, ≤ 30 oversold; volatility = ATR(14) % percentile over 252 days, ≥ 80 high, ≤ 20 low ' +
  '(detail: 20-day realised vol, annualised); volume = last full day / 20-day mean, ≥ ×1.50 above, < ×0.75 below ' +
  '(ETF proxy where shown); structure = last two 5-bar swing highs and lows; liquidity = equal swing highs/lows ' +
  'clustered within max(0.06 %, ¼ ATR), untested until traded through, near = within 1 ATR, swept = pierced and ' +
  'closed back within the last 3 days.')
/** The radar's growth on a selection change: each axis takes GROW_MS, starting STAGGER_MS after the one before. */
const GROW_MS = 340, STAGGER_MS = 22
/** Ease-out with a small overshoot (about 6 %) that settles back: quick and lively, not a slow start. */
const outBack = (t: number) => { const c = 1.3; return 1 + (c + 1) * Math.pow(t - 1, 3) + c * Math.pow(t - 1, 2) }
export const radius = (w: number) => Math.max(60, Math.min(110, (w - 170) / 2))
export function filePreferredHeight(w: number) {
  const rowsY = 195 + 2 * radius(w) + 69
  return Math.floor(Y(rowsY + 186) + wrapLines(sans(10), footnote(), w).length * lineH(sans(10)) + 16)
}

/** The second market laid over the radar (Shift+click in the table). */
export interface OtherRead { id: string; name: string; read: TechRead }

export function SignalFile({ id, name, price, read, other = null, hint = false }: {
  id: string; name: string; price: string; read: TechRead | null; other?: OtherRead | null
  /** say that Shift+click compares (a computer: no Shift on a phone) */
  hint?: boolean
}) {
  const [cursor, setCursor] = useState(true)
  useInterval(() => setCursor((c) => !c), 1000)
  const grow = useRef(0)
  const [growing, setGrowing] = useState(false)
  const [, bump] = useState(0)
  // grows again when either market changes (the pair's key)
  const pair = `${id}|${other?.id ?? ''}`
  const prev = useRef(pair)
  useEffect(() => { if (id && pair !== prev.current) { grow.current = performance.now(); setGrowing(true) } prev.current = pair }, [pair])
  useAnimationFrame(() => { if (performance.now() - grow.current > GROW_MS + 5 * STAGGER_MS + 20) setGrowing(false); bump((n) => n + 1) }, 60, growing)
  return (
    <Painted deps={[id, name, price, read, other, hint, cursor, growing, growing ? performance.now() : 0]} tip={() => footnote()} paint={(g, W, H) => {
      if (!id || !read) return
      const cells = COLUMNS.map((_, c) => cell(read, c))
      const fid = mono(10, 400, 3), idl = tt('SIGNAL FILE · %1', id.toUpperCase())
      text(g, fid, M('#6b695c'), 0, Y(61), idl)
      if (cursor) fill(g, R(adv(fid, idl) + 1, Y(51), 7, 12), pal().accent)
      let fn = mono(32, 700, 1)
      const nm = name.toUpperCase(), fpr = mono(17)
      let nw = adv(fn, nm)
      if (nw + 14 + adv(fpr, price) > W) { fn = mono(Math.max(16, Math.floor((32 * (W - 14 - adv(fpr, price))) / nw)), 700, 1); nw = adv(fn, nm) }
      text(g, fn, M('#fffffa'), 0, Y(101), nm)
      text(g, fpr, M('#fffffa'), nw + 12, Y(101), price)
      const pc = read.trend === 'Bull' ? M('#67e3eb') : read.trend === 'Bear' ? M('#f59a94') : M('#a3a09a')
      const fpl = mono(11, 700, 2), pill = read.trend === 'Bull' ? tt('TREND BULLISH') : read.trend === 'Bear' ? tt('TREND BEARISH') : tt('TREND NEUTRAL')
      const pr = R(1, Y(114), adv(fpl, pill) - 2 + 18, 21)
      rrect(g, pr.x + 0.5, pr.y + 0.5, pr.w - 1, pr.h - 1, 2); g.fillStyle = mix(M('#050402'), pc, 0.12); g.fill(); g.strokeStyle = alpha(pc, 120); g.lineWidth = 1; g.stroke()
      text(g, fpl, pc, pr.x + 8, pr.y + pr.h / 2 + metrics(fpl).cap / 2, pill)
      const gr = g.createLinearGradient(0, 0, W, 0); gr.addColorStop(0, M('#a19574')); gr.addColorStop(1, M('rgba(161,149,116,0)'))
      fill(g, R(0, Y(146), W, 1), gr)
      const Rr = radius(W), cx = W / 2, cy = Y(195 + Rr), rowsY = 195 + 2 * Rr + 69
      const vtx = (k: number, r: number): [number, number] => { const a = -Math.PI / 2 + (k * Math.PI) / 3; return [cx + r * Math.cos(a), cy + r * Math.sin(a)] }
      const hex = (r: number) => { g.beginPath(); for (let k = 0; k < 6; k++) { const [x, y] = vtx(k, r); if (k) g.lineTo(x, y); else g.moveTo(x, y) } g.closePath() }
      for (let ring = 5; ring >= 1; ring--) {
        hex((Rr * ring) / 5); g.fillStyle = M(`rgba(250,204,21,${(ring % 2 ? 5 : 9) / 255})`); g.fill()
        g.strokeStyle = ring === 5 ? M('#3b3628') : M('#262110'); g.lineWidth = 1; g.stroke()
      }
      g.beginPath(); for (let k = 0; k < 6; k++) { const [x, y] = vtx(k, Rr); g.moveTo(cx, cy); g.lineTo(x, y) } g.strokeStyle = M('#262110'); g.stroke()
      const labels = ['Trend', 'Liquidity', 'Structure', 'Volume', 'Volatility', 'Momentum'], fl = sans(11)
      labels.forEach((l, k) => {
        const [vx, vy] = vtx(k, Rr), lab = tt(l), tw = adv(fl, lab)
        let ax: number, ay: number
        if (k === 0) { ax = cx - tw / 2; ay = cy - Rr - 23 + 4 } else if (k === 3) { ax = cx - tw / 2; ay = cy + Rr + 33 + 4 }
        else if (k < 3) { ax = vx + 20; ay = vy + (k === 1 ? -6 : 16) + 4 } else { ax = vx - 20 - tw; ay = vy + (k === 5 ? -6 : 16) + 4 }
        text(g, fl, M('#b6b5b0'), ax, ay, lab)
      })
      // each axis grows a little after the one before (clockwise from the top), fast at first, then past its value and back
      const sc = (k: number) => (growing ? outBack(Math.min(1, Math.max(0, (performance.now() - grow.current - k * STAGGER_MS) / GROW_MS))) : 1)
      // one market's polygon: its fill, a soft halo, the line and the vertices
      const polygon = (radar: number[], c: { fill: string; halo: string; line: string; dot: string }) => {
        const pts = radar.slice(0, 6).map((v, k) => vtx(k, (Rr * Math.max(0, Math.min(100, v))) / 100 * sc(k)))
        g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))); g.closePath()
        g.fillStyle = c.fill; g.fill()
        g.lineJoin = 'round'; g.lineCap = 'round'
        g.strokeStyle = c.halo; g.lineWidth = 5; g.stroke()
        g.strokeStyle = c.line; g.lineWidth = 2; g.stroke()
        g.lineCap = 'butt'
        for (const [x, y] of pts) { g.beginPath(); g.ellipse(x, y, 2.6, 2.6, 0, 0, Math.PI * 2); g.fillStyle = c.dot; g.fill() }
      }
      // the second market under the first, lighter, so the selected one reads on top
      if (other) polygon(other.read.radar, { fill: M('rgba(103,227,235,0.12)'), halo: M('rgba(103,227,235,0.2)'), line: M('#67e3eb'), dot: M('#8ff0f5') })
      polygon(read.radar, { fill: M(other ? 'rgba(250,204,21,0.14)' : 'rgba(250,204,21,0.18)'), halo: M('rgba(245,221,112,0.235)'), line: M('#f5dd70'), dot: M('#f8e27a') })
      // the legend (two markets) or the hint, at the radar's top left, clear of the axis labels
      const fleg = mono(10, 400, 1)
      if (other) {
        const room = Math.max(40, cx - Rr - 30)
        // the name, or the short id when the name does not fit ("US 13-WEEK YIELD" → "US13W")
        const label = (n: string, short: string) => (adv(fleg, n.toUpperCase()) <= room ? n.toUpperCase() : elide(fleg, short.toUpperCase(), room))
        const legend: [string, string][] = [[label(name, id), M('#f5dd70')], [label(other.name, other.id), M('#67e3eb')]]
        legend.forEach(([n, c], i) => {
          const ly = Y(166 + i * 17)
          fill(g, R(0, ly - 8, 9, 9), c)
          text(g, fleg, i ? M('#a6e9ee') : M('#f3e7b0'), 15, ly, n)
        })
      } else if (hint) {
        const fh = mono(9, 400, 1)
        wrapLines(fh, tt('SHIFT+CLICK A ROW TO COMPARE'), Math.max(60, cx - 50)).slice(0, 3).forEach((l, i) => text(g, fh, M('#56544f'), 0, Y(166 + i * 13), l))
      }
      const flab = mono(10, 400, 3), fval = mono(14, 500), fdet = mono(12)
      cells.forEach((c, k) => {
        const y = Y(rowsY + 32 * k)
        text(g, flab, M('#595854'), 0, y + 4, tt(COLUMNS[k]))
        const dw = adv(fdet, c.fileDetail)
        textIn(g, fdet, M('#aaa9a6'), R(W - dw - 2, y - 10, dw + 2, 20), AL.R | AL.VC, c.fileDetail)
        text(g, fval, c.fileColor || M('#a3a09a'), 105, y + 5, elide(fval, c.fileValue, W - 105 - dw - 10))
        fill(g, R(0, y + 15, W, 1), M('#181714'))
      })
      const ff = sans(10), fr = R(0, Y(rowsY + 186), W, H - Y(rowsY + 186) - 4)
      let lines = wrapLines(ff, footnote(), W)
      if (lines.length * lineH(ff) > fr.h) lines = wrapLines(ff, footnote().split('\n')[0] + '\n' + tt('Hover the panel for the full rules.'), W)
      lines.forEach((l, i) => textIn(g, ff, M('#56544f'), R(0, fr.y + i * lineH(ff), W, lineH(ff)), AL.L | AL.VC, l))
    }} />
  )
}
