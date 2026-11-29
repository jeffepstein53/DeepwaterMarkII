// Painted widgets of Market › Fundamental Heatmap (the Qt app's FundWidgets): 8 score cards, policy / inflation history
// charts, the monetary policy card, the automated read, the pair comparator and the 8×6 heatmap.
import { useEffect, useRef, useState } from 'react'
import { onAccent, isDark, isDefault } from '../../../core/theme'
import { locale } from '../../../core/i18n'
import { useAnimationFrame } from '../../../core/page'
import type { FPoint, Inputs, Score, CurrencyMeta, Comparison, Reading, Release } from '../../../api/fundamental'
import { Painted } from '../kit/Painted'
import { drawFlag, useImages } from '../kit/images'
import { M, adv, text, textIn, fill, rrect, ellipse, poly, brackets, niceTicks, elide, wrapLines, metrics, lighter, alpha, mix, fixed, AL, R, inR, ok, dash, type Rect, type G, type F } from '../kit/qp'
import { col, look, tw, mono, sans, prose, bankShortName } from './style'

export function drawDiamond(g: G, cx: number, cy: number, r: number, c: string) { poly(g, [[cx, cy - r], [cx + r, cy], [cx, cy + r], [cx - r, cy]]); g.fillStyle = c; g.fill() }
export function drawMacroCard(g: G, r: Rect, bg: string, border: string) {
  fill(g, r, bg); g.strokeStyle = border; g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
  brackets(g, R(r.x + 4, r.y + 4, r.w - 8, r.h - 8), col().bracket, 8)
}
export function drawCardTitle(g: G, x: number, y: number, s: string) {
  drawDiamond(g, x, y, 3.6, col().diamond)
  textIn(g, mono(10, 400, 3), col().label2, R(x + 9, y - 8, 1200, 16), AL.L | AL.VC, s)
}
const biasAccent = (b: string) => (b === 'BULLISH' ? col().accentCyan : b === 'BEARISH' ? col().accentRed : col().accentNeutral)
const relOk = (r: Release | undefined) => !!r && ok(r.value)
const day = (iso: string | null | undefined) => (iso ? iso.slice(0, 10) : '')
export type Move = 'Hike' | 'Cut' | 'Hold' | 'Unknown'
export function lastMove(i: Inputs): Move {
  if (!ok(i.policyRate) || !ok(i.priorRate)) return 'Unknown'
  return i.policyRate > i.priorRate + 0.001 ? 'Hike' : i.policyRate < i.priorRate - 0.001 ? 'Cut' : 'Hold'
}
const moveWord = (m: Move) => (m === 'Hike' ? 'HIKE' : m === 'Cut' ? 'CUT' : m === 'Hold' ? 'HOLD' : '—')
function daysUntil(iso: string): number {
  const n = new Date(), a = Date.UTC(n.getFullYear(), n.getMonth(), n.getDate()), [y, m, d] = iso.slice(0, 10).split('-').map(Number)
  return Math.round((Date.UTC(y, m - 1, d) - a) / 86400000)
}
const monYear = (iso: string) => { const d = new Date(iso.slice(0, 10) + 'T12:00:00Z'); return `${new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(d)} ${d.getUTCFullYear()}` }

// ================================================================================================ CardStrip
export const stripHeight = (w: number) => (w < 760 ? 2 * 93 + 8 : 93)
export function CardStrip({ scores, ready, sel, fresh, onPick }: { scores: Score[]; ready: boolean; sel: string; fresh: boolean; onPick: (c: string) => void }) {
  const img = useImages()
  const [hover, setHover] = useState(-1)
  const [W, setW] = useState(0)
  const cardRect = (i: number, w: number) => {
    if (w < 760) { const gap = 8, cw = (w - 28 - 3 * gap) / 4; return R(14 + (i % 4) * (cw + gap), Math.floor(i / 4) * (93 + 8), cw, 93) }
    const gap = 8, cw = (w - 28 - 7 * gap) / 8
    return R(14 + i * (cw + gap), 0, cw, 93)
  }
  const hit = (x: number, y: number) => { for (let i = 0; i < 8; i++) if (inR(cardRect(i, W), x, y)) return i; return -1 }
  return (
    <Painted deps={[scores, ready, sel, fresh, hover, img]} cursor={hover >= 0 ? 'pointer' : 'default'}
      onMove={(m) => setHover(hit(m.x, m.y))} onLeave={() => setHover(-1)} onDown={(m) => { const i = hit(m.x, m.y); if (i >= 0 && i < scores.length) onPick(scores[i].ccy) }}
      paint={(g, w) => {
        if (w !== W) setTimeout(() => setW(w))
        const c = col()
        scores.slice(0, 8).forEach((s, i) => {
          const r = cardRect(i, w), isSel = s.ccy === sel, has = ready && ok(s.score)
          fill(g, r, c.card)
          const acc = has ? biasAccent(s.bias) : alpha(c.accentNeutral, 70)
          const gr = g.createLinearGradient(0, r.y + 2, 0, r.y + 22); gr.addColorStop(0, alpha(acc, 40)); gr.addColorStop(1, alpha(acc, 0))
          fill(g, R(r.x, r.y + 2, r.w, 20), gr); fill(g, R(r.x, r.y, r.w, 2), acc)
          g.strokeStyle = isSel ? (fresh ? c.selGold : c.selIdle) : i === hover ? mix(c.cardBorder, c.selIdle, 0.5) : c.cardBorder
          g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
          const compact = r.w < 150, tiny = w < 760
          if (!compact) textIn(g, mono(9), c.label, R(r.x + 11, r.y + 13, 20, 16), AL.L | AL.VC, String(i + 1).padStart(2, '0'))
          if (tiny) drawFlag(g, s.ccy, r.x + 6, r.y + 15, 16, 11); else drawFlag(g, s.ccy, r.x + (compact ? 9 : 30), r.y + 14, 20, 14)
          textIn(g, sans(tiny ? 13 : compact ? 15 : 16, 700), isSel && fresh ? M('#f0d070') : c.white, R(r.x + (tiny ? 25 : compact ? 34 : 57), r.y + 11, 80, 20), AL.L | AL.VC, s.ccy)
          const sc = !has ? c.sub : s.bias === 'BULLISH' ? lighter(c.cyanScore, 130) : s.bias === 'BEARISH' ? c.redScore : c.text
          textIn(g, mono(tiny ? 10 : 13, 700), sc, R(r.x + r.w - (tiny ? 76 : 81), r.y + 11, 70, 20), AL.R | AL.VC, has ? `${s.score! > 0 ? '+' : ''}${Math.trunc(s.score!)}` : dash)
          const y = r.y + 43, x0 = r.x + 11, x1 = r.x + r.w - 11, cx = (x0 + x1) / 2
          fill(g, R(x0, y - 1, x1 - x0, 2), c.track); fill(g, R(cx - 0.5, y - 3, 1, 6), alpha(c.text, 60))
          if (has) {
            if (Math.abs(s.score!) < 5) ellipse(g, cx, y, 2, 2, M('#e8e6e0'))
            else {
              const len = Math.min(1, Math.abs(s.score!) / 60) * (cx - x0), bc = s.score! > 0 ? c.cyan : c.red
              const br = s.score! > 0 ? R(cx, y - 2, len, 4) : R(cx - len, y - 2, len, 4)
              rrect(g, br.x - 1, br.y - 1.5, br.w + 2, br.h + 3, 2.5); g.fillStyle = alpha(bc, 60); g.fill()
              rrect(g, br.x, br.y, br.w, br.h, 1.5); g.fillStyle = bc; g.fill()
            }
          }
          const pr = tiny ? R(r.x + 6, r.y + 52, r.w - 12, 32) : R(r.x + 11, r.y + 52, r.w - 22, 32)
          let bg = c.pillNeutral, fg = c.pillNeutralText, bd = mix(c.pillNeutral, c.text, 0.08)
          if (has && s.bias === 'BULLISH') { bg = c.pillBull; fg = c.cyanText; bd = c.pillBullBorder }
          else if (has && s.bias === 'BEARISH') { bg = c.pillBear; fg = c.pillBearText; bd = mix(c.pillBear, c.pillBearText, 0.2) }
          if (!has) { bg = mix(c.card, c.pillNeutral, 0.6); fg = c.sub }
          const pg = g.createLinearGradient(0, pr.y, 0, pr.y + pr.h); pg.addColorStop(0, lighter(bg, 112)); pg.addColorStop(1, bg)
          rrect(g, pr.x + 0.5, pr.y + 0.5, pr.w - 1, pr.h - 1, 2); g.fillStyle = pg; g.fill(); g.strokeStyle = bd; g.lineWidth = 1; g.stroke()
          const word = has ? s.biasShown : ready ? dash : tw('LOADING')
          let wf: F = mono(12, 700, 2)
          if (tiny) for (const [px, sp] of [[12, 0.8], [11, 0.4], [10, 0.2], [9, 0]]) { if (adv(wf, word) <= pr.w - 6) break; wf = mono(px, 700, sp) }
          textIn(g, wf, fg, R(pr.x + 2, pr.y, pr.w - 2, pr.h), AL.C, word)
        })
      }} />
  )
}

// ================================================================================================ HistoryChart
export function HistoryChart({ kind, series, title, sub, target, targetLabel, status, years, replay, revealHook, hoverHook }: {
  kind: 'policy' | 'inflation'; series: FPoint[]; title: string; sub: string; target: number; targetLabel: string; status: string; years: number
  replay: number; revealHook: number | null; hoverHook: { x: number; y: number } | null
}) {
  const [hover, setHover] = useState<{ x: number; y: number } | null>(null)
  const [reveal, setReveal] = useState(1)
  const start = useRef(0)
  const first = useRef(true)
  useEffect(() => {
    if (first.current) { first.current = false; return }
    if (revealHook != null) { setReveal(revealHook); return }
    start.current = performance.now(); setReveal(0)
  }, [replay])
  useAnimationFrame(() => {
    const k = Math.min(1, (performance.now() - start.current) / 600)
    setReveal(k >= 1 ? 1 : 1 - Math.pow(1 - k, 2))
  }, 30, reveal < 1 && revealHook == null)
  useEffect(() => { if (hoverHook) setHover(hoverHook) }, [hoverHook])
  const vis = (() => {
    const pts = series.filter((p) => ok(p.value))
    if (!series.length || years <= 0) return series
    const last = series[series.length - 1].date, [y, m, d] = last.split('-').map(Number)
    const from = `${y - years}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`
    void pts
    return series.filter((p) => p.date >= from)
  })()
  return (
    <Painted deps={[series, title, sub, target, targetLabel, status, years, reveal, hover]} onMove={(m) => setHover({ x: m.x, y: m.y })} onLeave={() => setHover(null)}
      paint={(g, W, H) => {
        const c = col()
        fill(g, R(0, 0, W, H), c.chartBg); g.strokeStyle = c.chartBorder; g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
        textIn(g, mono(9, 400, 2.5), c.chartTitle, R(10, 8, W - 100, 16), AL.L | AL.VC, title)
        textIn(g, mono(9), isDefault() ? c.chartSub : c.chartTitle, R(10, 26, W - 20, 16), AL.L | AL.VC, sub)
        const P = R(43, 61, W - 43 - 14, H - 61 - 50)
        if (vis.length < 2) { textIn(g, mono(10), c.sub, P, AL.C, status || tw('No history')); return }
        const secs = vis.map((p) => Date.UTC(+p.date.slice(0, 4), +p.date.slice(5, 7) - 1, +p.date.slice(8, 10)) / 1000)
        const last = vis[vis.length - 1].value ?? NaN
        let lc = c.policyValue
        if (kind === 'inflation') lc = last > target + 0.5 ? c.inflRed : last < target - 0.5 ? c.policyValue : c.inflGold
        textIn(g, mono(13), lc, R(W - 110, 8, 100, 18), AL.R | AL.VC, fixed(last, kind === 'policy' ? 2 : 1) + '%')
        let lo = 1e9, hi = -1e9
        for (const x of vis) if (ok(x.value)) { lo = Math.min(lo, x.value); hi = Math.max(hi, x.value) }
        if (kind === 'inflation') { lo = Math.min(lo, target); hi = Math.max(hi, target) }
        lo = Math.min(lo, 0)
        const span = Math.max(hi - lo, 0.5); hi += span * 0.08; if (lo < 0) lo -= span * 0.08
        const ticks = niceTicks(lo, hi, 5)
        if (ticks.length) { lo = Math.min(lo, ticks[0]); hi = Math.max(hi, ticks[ticks.length - 1]) }
        const t0 = secs[0], t1 = secs[secs.length - 1]
        const XS = (s: number) => P.x + ((s - t0) / Math.max(1, t1 - t0)) * P.w, Y = (v: number) => P.y + P.h - ((v - lo) / (hi - lo)) * P.h
        const fine = ticks.length > 1 && ticks[1] - ticks[0] < 1 - 1e-9
        for (const t of ticks) {
          const y = Y(t)
          g.strokeStyle = Math.abs(t) < 1e-9 ? c.zero : c.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(P.x, y); g.lineTo(P.x + P.w, y); g.stroke()
          textIn(g, mono(11), c.axis, R(0, y - 7, P.x - 8, 14), AL.R | AL.VC, fixed(t, fine ? 1 : 0) + '%')
        }
        const y0 = +vis[0].date.slice(0, 4), y1 = +vis[vis.length - 1].date.slice(0, 4), step = y1 - y0 > 12 ? 4 : 2
        for (let y = y0 + 1; y <= y1; y++) {
          if (y % step) continue
          const x = XS(Date.UTC(y, 0, 1) / 1000)
          if (x < P.x + 10 || x > P.x + P.w - 5) continue
          textIn(g, prose(13), c.axis, R(x - 30, P.y + P.h + 8, 60, 16), AL.C, String(y))
        }
        const pts: [number, number][] = []
        vis.forEach((p, i) => {
          if (!ok(p.value)) return
          const pt: [number, number] = [XS(secs[i]), Y(p.value)]
          if (kind === 'policy' && pts.length) pts.push([pt[0], pts[pts.length - 1][1]])
          pts.push(pt)
        })
        if (!pts.length) return
        const path = () => { g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))) }
        g.save(); g.beginPath(); g.rect(0, 0, P.x + reveal * P.w + 1, H); g.clip()
        g.lineJoin = 'miter'
        if (kind === 'policy') {
          const zy = Y(Math.max(0, lo))
          path(); g.lineTo(pts[pts.length - 1][0], zy); g.lineTo(pts[0][0], zy); g.closePath()
          const gr = g.createLinearGradient(0, P.y, 0, zy); gr.addColorStop(0, alpha(M('#1b5c63'), 150)); gr.addColorStop(1, alpha(c.policyFill, 40))
          g.fillStyle = gr; g.fill()
          path(); g.strokeStyle = alpha(c.policyLine, 50); g.lineWidth = 4.5; g.stroke(); g.strokeStyle = c.policyLine; g.lineWidth = 1.6; g.stroke()
          if (reveal >= 1) { const [x, y] = pts[pts.length - 1]; ellipse(g, x, y, 5, 5, alpha(c.policyLine, 70)); ellipse(g, x, y, 2.6, 2.6, c.policyLine) }
        } else {
          const ty = Y(target)
          const area = () => { path(); g.lineTo(pts[pts.length - 1][0], ty); g.lineTo(pts[0][0], ty); g.closePath() }
          g.save(); g.beginPath(); g.rect(P.x - 2, P.y - 20, P.w + 4, ty - P.y + 20); g.clip(); area(); g.fillStyle = alpha(M('#5a2a1a'), 150); g.fill(); g.restore()
          g.save(); g.beginPath(); g.rect(P.x - 2, ty, P.w + 4, P.y + P.h - ty + 20); g.clip(); area(); g.fillStyle = alpha(M('#11403f'), 150); g.fill(); g.restore()
          path(); g.strokeStyle = alpha(c.inflLine, 45); g.lineWidth = 4.5; g.stroke(); g.strokeStyle = c.inflLine; g.lineWidth = 1.6; g.stroke()
        }
        g.restore()
        if (kind === 'inflation') {
          const ty = Y(target)
          g.strokeStyle = alpha(c.target, 170); g.lineWidth = 1; g.setLineDash([3, 3]); g.beginPath(); g.moveTo(P.x, ty); g.lineTo(P.x + reveal * P.w, ty); g.stroke(); g.setLineDash([])
          textIn(g, prose(13), M('#d8d6d0'), R(P.x + 6, ty - 18, 200, 14), AL.L | AL.VC, tw('%1 target', targetLabel))
        }
        if (reveal >= 1 && hover && inR(R(P.x, P.y - 10, P.w, P.h + 20), hover.x, hover.y)) {
          let best = -1, bd = 1e9
          vis.forEach((p, i) => { if (!ok(p.value)) return; const d = Math.abs(XS(secs[i]) - hover.x); if (d < bd) { bd = d; best = i } })
          if (best < 0) return
          const v = vis[best].value!, px = XS(secs[best]), py = Y(v)
          g.strokeStyle = c.crosshair; g.lineWidth = 1; g.setLineDash([3, 3]); g.beginPath(); g.moveTo(px, P.y); g.lineTo(px, P.y + P.h); g.stroke(); g.setLineDash([])
          ellipse(g, px, py, 4, 4, M('#ffffff'), kind === 'inflation' ? c.inflLine : c.policyLine, 1.6)
          const date = monYear(vis[best].date), l1 = (kind === 'inflation' ? tw('Inflation') : tw('Policy rate')) + ' ', val = fixed(v, kind === 'policy' ? 2 : 1) + '%'
          let l2 = '', l2c = c.tipCyan
          if (kind === 'inflation') { const gap = v - target; l2 = tw('%1%2 pt vs %3 target', gap >= 0 ? '+' : '', fixed(gap, 1), targetLabel); l2c = gap > 0 ? c.inflRed : c.tipCyan }
          else if (best > 0 && ok(vis[best - 1].value)) {
            const bp = Math.round((v - vis[best - 1].value!) * 100)
            l2 = bp === 0 ? tw('unchanged on the month') : tw('%1%2 bp on the month', bp > 0 ? '+' : '', bp)
            l2c = bp > 0 ? c.tipCyan : bp < 0 ? c.inflRed : c.sub
          }
          const w = Math.max(adv(mono(11), date), adv(mono(12, 700), l1 + val), adv(mono(11), l2)) + 22, h = l2 ? 62 : 44
          let tx = px + 40; if (tx + w > W - 4) tx = px - 40 - w
          const ty = Math.max(P.y, Math.min((kind === 'inflation' ? Y(target) : P.y + P.h / 2) - h / 2, P.y + P.h - h))
          rrect(g, tx + 0.5, ty + 0.5, w - 1, h - 1, 3); g.fillStyle = c.tipBg; g.fill(); g.strokeStyle = c.tipBorder; g.lineWidth = 1; g.stroke()
          textIn(g, mono(11), c.tipDate, R(tx + 11, ty + 8, w, 14), AL.L | AL.VC, date)
          textIn(g, mono(12), c.text, R(tx + 11, ty + 25, w, 15), AL.L | AL.VC, l1)
          textIn(g, mono(12, 700), M('#ffffff'), R(tx + 11 + adv(mono(12), l1), ty + 25, w, 15), AL.L | AL.VC, val)
          if (l2) textIn(g, mono(11), l2c, R(tx + 11, ty + 43, w, 14), AL.L | AL.VC, l2)
        }
      }} />
  )
}

// ================================================================================================ PolicyCard (frame)
export const PHONE_CHART_H = 260, PHONE_TOP = 352
export const policyPhoneHeight = () => PHONE_TOP + 2 * PHONE_CHART_H + 10 + 9
export function rangeRect(i: number, W: number): Rect {
  if (W < 760) { const pxs = [0, 46, 96, 146], pws = [42, 46, 46, 50]; return R(W - 12 - 196 + pxs[i], PHONE_TOP - 38, pws[i], 30) }
  const xs = [0, 32, 70, 106], ws = [28, 34, 32, 36]
  return R(W - 15 - 142 + xs[i], 156, ws[i], 18)
}
export function PolicyFrame({ inp, ccy, meta, range, onRange }: { inp: Inputs | null; ccy: string; meta: CurrencyMeta | undefined; range: number; onRange: (i: number) => void }) {
  const [W, setW] = useState(0)
  const [hov, setHov] = useState(false)
  return (
    <Painted deps={[inp, ccy, meta, range]} cursor={hov ? 'pointer' : 'default'}
      onMove={(m) => setHov([0, 1, 2, 3].some((i) => inR(rangeRect(i, W), m.x, m.y)))}
      onDown={(m) => { for (let i = 0; i < 4; i++) if (inR(rangeRect(i, W), m.x, m.y)) onRange(i) }}
      paint={(g, w, h) => {
        if (w !== W) setTimeout(() => setW(w))
        const c = col(), has = !!inp
        drawMacroCard(g, R(0, 0, w, h), c.card, c.panelBorder)
        const bankTitle = meta ? tw(meta.bankTitle) : ccy
        const phone = w < 760
        const t = tw('MONETARY POLICY · %1', bankTitle)
        if (phone) {
          let tf = mono(10, 400, 3)
          for (const sp of [1.5, 0.5]) if (adv(tf, t) > w - 40) tf = mono(10, 400, sp)
          drawDiamond(g, 14, 13, 3.6, c.diamond)
          textIn(g, tf, c.label2, R(23, 5, w - 37, 16), AL.L | AL.VC, elide(tf, t, w - 37))
        } else drawCardTitle(g, 14, 13, t)
        textIn(g, mono(9, 400, 2.5), c.label, R(11, 52, 400, 14), AL.L | AL.VC, has && inp!.rateText ? tw('POLICY RATE · TOP OF %1', inp!.rateText) : tw('POLICY RATE'))
        const hasRate = has && ok(inp!.policyRate)
        textIn(g, mono(44, 500), hasRate ? c.white : c.sub, R(9, 62, 190, 52), AL.L | AL.VC, hasRate ? fixed(inp!.policyRate!, 2) + '%' : dash)
        let prior = dash
        if (has && ok(inp!.priorRate)) prior = tw('prior %1% · %2', fixed(inp!.priorRate!, 2), day(inp!.lastDecision))
        else if (!has) prior = tw('prior %1', dash)
        textIn(g, mono(10), c.label, R(11, 117, 190, 14), AL.L | AL.VC, prior)
        const mv = has ? lastMove(inp!) : 'Unknown'
        const mp = phone ? R(11, 140, w - 22, 30) : R(191, 73, 301, 28)
        if (mv === 'Hike' || mv === 'Cut') { const gr = g.createLinearGradient(mp.x, 0, mp.x + mp.w, 0); gr.addColorStop(0, mv === 'Hike' ? c.hikeA : c.cutA); gr.addColorStop(1, mv === 'Hike' ? c.hikeB : c.cutB); g.fillStyle = gr }
        else g.fillStyle = mv === 'Hold' ? c.holdBg : mix(c.card, c.holdBg, 0.5)
        rrect(g, mp.x, mp.y, mp.w, mp.h, 2); g.fill()
        textIn(g, mono(11, 500, 2), mv === 'Hike' ? c.hikeText : mv === 'Cut' ? c.cutText : mv === 'Hold' ? c.holdText : c.sub, mp, AL.C, tw('LAST MOVE · %1', tw(moveWord(mv))))
        const nm = phone ? R(11, 176, w - 22, 26) : R(191, 107, 301, 23)
        g.strokeStyle = c.meetBorder; g.lineWidth = 1; g.strokeRect(nm.x + 0.5, nm.y + 0.5, nm.w - 1, nm.h - 1)
        {
          let a = tw('NEXT MEETING · '), b = ''
          if (has && inp!.nextMeeting) {
            a += day(inp!.nextMeeting) + ' · '
            const d = daysUntil(inp!.nextMeeting)
            b = d > 0 ? tw('IN %1D', d) : d === 0 ? tw('TODAY') : tw('PASSED')
          } else a += dash
          let fa = mono(11, 400, 2), fb = mono(11, 700, 2), wa = adv(fa, a), wb = adv(fb, b)
          for (const [px, sp] of [[11, 1.2], [11, 0.5], [10, 0.3], [9, 0]]) {
            if (wa + wb <= nm.w - 12) break
            fa = mono(px, 400, sp); fb = mono(px, 700, sp); wa = adv(fa, a); wb = adv(fb, b)
          }
          const x = nm.x + 8 + Math.max(0, (nm.w - 16 - wa - wb) / 2)
          textIn(g, fa, c.sub, R(x, nm.y, wa + 4, nm.h), AL.L | AL.VC, a)
          textIn(g, fb, c.meetGold, R(x + wa, nm.y, wb + 4, nm.h), AL.L | AL.VC, b)
        }
        {
          const target = meta ? meta.target : 2, tl = meta ? meta.targetLabel : '2%'
          const dy = phone ? 182 : 0, gx0 = phone ? 20 : 506, gx1 = w - (phone ? 20 : 12), gy = 78 + dy
          textIn(g, mono(9, 400, 3), c.label, R(phone ? 11 : gx0, 40 + dy, 500, 14), AL.L | AL.VC, tw('INFLATION VS THE %1 TARGET', tl))
          let lo = 0, hi = 6
          if (has) for (const v of [inp!.cpi.value, inp!.coreCpi.value]) if (ok(v)) { lo = Math.min(lo, Math.floor(v)); hi = Math.max(hi, Math.ceil(v)) }
          const X = (v: number) => gx0 + ((Math.max(lo, Math.min(hi, v)) - lo) / (hi - lo)) * (gx1 - gx0)
          const gr = g.createLinearGradient(gx0, 0, gx1, 0)
          const cl = (v: number) => Math.max(0, Math.min(1, v))
          gr.addColorStop(0, c.gaugeTeal); gr.addColorStop(cl((target - lo) / (hi - lo)), c.gaugeOlive); gr.addColorStop(cl((target + 1.5 - lo) / (hi - lo)), c.gaugeBrown); gr.addColorStop(1, c.gaugeRed)
          rrect(g, gx0, gy - 2, gx1 - gx0, 4, 2); g.fillStyle = gr; g.fill()
          if (meta && meta.targetHi > meta.targetLo) fill(g, R(X(meta.targetLo), gy - 4, X(meta.targetHi) - X(meta.targetLo), 8), alpha(M('#d8d0a0'), 40))
          fill(g, R(X(target) - 1, gy - 15, 2, 30), M('#e8e6e0'))
          textIn(g, mono(9), c.gaugeLabel, R(gx0, 97 + dy, 60, 14), AL.L | AL.VC, fixed(lo, 0) + '%')
          textIn(g, mono(9), c.gaugeLabel, R(gx1 - 60, 97 + dy, 60, 14), AL.R | AL.VC, fixed(hi, 0) + '%')
          textIn(g, mono(9), c.gaugeLabel, R(X(target) - 60, 97 + dy, 120, 14), AL.C, tw('%1 target', tl))
          const hasH = has && relOk(inp!.cpi), hasC = has && relOk(inp!.coreCpi)
          if (hasC) ellipse(g, X(inp!.coreCpi.value!), gy, 3.5, 3.5, M('#ffffff'), M('rgba(0,0,0,0.627)'), 1)
          if (hasH) {
            const hx = X(inp!.cpi.value!), overlap = hasC && Math.abs(X(inp!.coreCpi.value!) - hx) < 8
            if (overlap) ellipse(g, hx, gy, 13, 13, alpha(c.headline, 50))
            poly(g, [[hx, gy - 8], [hx + 8, gy], [hx, gy + 8], [hx - 8, gy]])
            if (overlap) { g.strokeStyle = c.headline; g.lineWidth = 2; g.stroke(); ellipse(g, hx, gy, 3, 3, M('#ffffff')) }
            else { g.fillStyle = c.headline; g.fill(); g.strokeStyle = M('#140e00'); g.lineWidth = 1.5; g.stroke() }
          }
          let lx = gx0
          drawDiamond(g, lx + 4, 124 + dy, 4, c.headline)
          const hl = tw('headline %1', hasH ? fixed(inp!.cpi.value!, 1) + '%' : dash)
          textIn(g, mono(11), c.legendGold, R(lx + 14, 117 + dy, 200, 14), AL.L | AL.VC, hl)
          lx += 14 + adv(mono(11), hl) + 18
          ellipse(g, lx + 3, 124 + dy, 3, 3, M('#ffffff'))
          textIn(g, mono(11), M('#e8e6e0'), R(lx + 12, 117 + dy, 200, 14), AL.L | AL.VC, tw('core %1', hasC ? fixed(inp!.coreCpi.value!, 1) + '%' : dash))
        }
        textIn(g, mono(9, 400, 3), c.label, R(11, phone ? rangeRect(0, w).y + 8 : 158, 200, 14), AL.L | AL.VC, tw('HISTORY'))
        ;['5Y', '10Y', '20Y', 'MAX'].forEach((n, i) => {
          const r = rangeRect(i, w)
          if (i === range) fill(g, r, c.segActive)
          textIn(g, mono(10, i === range ? 700 : 400, 1), i === range ? onAccent() : c.sub, r, AL.C, tw(n))
        })
      }} />
  )
}

// ================================================================================================ ReadCard
function flowH(s: string, f: F, w: number, lh: number) { return wrapLines(f, s, w).length * lh }
export function readHeight(r: Reading | null, w: number): number {
  if (!r) return 64
  let h = 38
  h += flowH(r.headline, sans(14, 700), w - 20, 20) + 4
  h += flowH(r.paragraph, prose(14), w - 20, 21) + 8
  for (const b of r.bullets) h += flowH(b, prose(13), w - 38, 17) + 4
  return Math.max(295, Math.floor(h + 12))
}
function flow(g: G, s: string, f: F, x: number, y: number, w: number, lh: number, c: string): number {
  const lines = wrapLines(f, s, w), m = metrics(f)
  lines.forEach((l, i) => text(g, f, c, x, y + i * lh + (lh - (m.asc + m.desc)) / 2 + m.asc, l))
  return lines.length * lh
}
export function ReadCard({ r, loading }: { r: Reading | null; loading: string }) {
  return (
    <Painted deps={[r, loading]} paint={(g, W, H) => {
      const c = col()
      fill(g, R(0, 0, W, H), c.readBg); g.strokeStyle = c.readBorder; g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
      const sx = 16, sy = 20
      g.beginPath(); g.moveTo(sx, sy - 6); g.quadraticCurveTo(sx, sy, sx + 6, sy); g.quadraticCurveTo(sx, sy, sx, sy + 6); g.quadraticCurveTo(sx, sy, sx - 6, sy); g.quadraticCurveTo(sx, sy, sx, sy - 6)
      g.strokeStyle = c.diamond; g.lineWidth = 1.1; g.stroke()
      ellipse(g, sx + 5, sy - 5, 1.2, 1.2, c.diamond)
      textIn(g, mono(10, 400, 3), c.label, R(29, 12, 300, 16), AL.L | AL.VC, tw('AUTOMATED READ'))
      const badge = R(W - 60, 11, 50, 18)
      rrect(g, badge.x, badge.y, badge.w, badge.h, 2); g.fillStyle = c.badgeGoldBg; g.fill()
      textIn(g, mono(9, 700, 1), c.badgeGold, badge, AL.C, tw('RULES'))
      if (!r) { textIn(g, mono(12), c.sub, R(10, 36, W - 20, 20), AL.L | AL.VC, loading); return }
      if (r.asOf) textIn(g, mono(10), c.label, R(W - 170, 12, 100, 16), AL.R | AL.VC, day(r.asOf))
      let y = 38
      y += flow(g, r.headline, sans(14, 700), 10, y, W - 20, 20, M('#ffffff')) + 4
      y += flow(g, r.paragraph, prose(14), 10, y, W - 20, 21, c.body) + 8
      for (const b of r.bullets) {
        const h = flow(g, b, prose(13), 28, y, W - 38, 17, c.body)
        fill(g, R(18, y + 1, 1, h - 2), c.readRule)
        y += h + 4
      }
    }} />
  )
}

// ================================================================================================ ComparatorCard
export const CMP_PITCH = 31, CMP_ROWS_TOP = 86, CMP_CARRY_H = 2 * CMP_PITCH + 22, CMP_HEIGHT = 412 + CMP_CARRY_H
const CHECKED = ['Policy rate', 'CPI y/y', 'Core CPI y/y', 'GDP q/q', 'Unemployment']
export function emptyComparison(): Comparison {
  const labels = [tw('Policy rate'), tw('Headline CPI y/y'), tw('Core CPI y/y'), tw('GDP q/q'), tw('Unemployment'), tw('Business conf. (OECD)'), tw('Retail sales y/y'), tw('Real rate (CPI)'), tw('Real rate (core CPI)')]
  return { rows: labels.map((label, i) => ({ label, a: null, b: null, better: 0, unit: i === 5 ? '' : '%', decimals: 2, note: '' })), carry: '', leadsA: 0, leadsB: 0, counted: 0, verdict: tw('Not enough releases to compare'), winner: 0 }
}
export const OTHERS_ORDER = ['AUD', 'EUR', 'USD', 'NZD', 'GBP', 'CHF', 'JPY', 'CAD']
export function ComparatorCard({ base, other, cmp, ready, scores, checks, onOther }: {
  base: string; other: string; cmp: Comparison | null; ready: boolean; scores: Score[]; checks: Map<string, { differs: boolean; tip: string }>; onOther: (c: string) => void
}) {
  const [hoverTab, setHoverTab] = useState(-1)
  const others = OTHERS_ORDER.filter((c) => c !== base)
  const tabRect = (i: number) => R(66 + i * 36.3, 43, 32, 18)
  const cm = cmp ?? emptyComparison()
  const num2 = (v: number, d: number) => new Intl.NumberFormat('en-US', { minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: false }).format(v)
  return (
    <Painted deps={[base, other, cmp, ready, scores, checks, hoverTab]} cursor={hoverTab >= 0 ? 'pointer' : 'default'}
      onMove={(m) => { let h = -1; for (let i = 0; i < 7; i++) if (inR(tabRect(i), m.x, m.y)) h = i; setHoverTab(h) }} onLeave={() => setHoverTab(-1)}
      onDown={(m) => { others.forEach((o, i) => { if (inR(tabRect(i), m.x, m.y)) onOther(o) }) }}
      tip={(_x, y) => {
        const i = Math.floor((y - CMP_ROWS_TOP) / CMP_PITCH)
        if (y < CMP_ROWS_TOP || i < 0 || i >= 9) return ''
        let tip = cmp ? cmp.rows[i]?.note ?? '' : ''
        const fig = CHECKED[i]
        if (fig) for (const ccy of [base, other]) { const t = checks.get(ccy + '|' + fig)?.tip; if (t) tip += (tip ? '\n' : '') + ccy + ': ' + t.replace(/\n/g, '\n    ') }
        return tip
      }}
      paint={(g, W, H) => {
        const c = col()
        drawMacroCard(g, R(0, 0, W, H), c.card, c.panelBorder)
        drawCardTitle(g, 14, 14, tw('PAIR COMPARATOR'))
        textIn(g, mono(16, 700), c.baseCode, R(10, 42, 50, 20), AL.L | AL.VC, base)
        {
          const ox = 47, oy = 52
          g.strokeStyle = c.sub; g.lineWidth = 1; g.beginPath()
          g.moveTo(ox - 5, oy - 2.5); g.lineTo(ox + 5, oy - 2.5); g.lineTo(ox + 2.5, oy - 5)
          g.moveTo(ox + 5, oy + 2.5); g.lineTo(ox - 5, oy + 2.5); g.lineTo(ox - 2.5, oy + 5); g.stroke()
        }
        others.forEach((o, i) => {
          const r = tabRect(i), act = o === other
          if (act) { rrect(g, r.x, r.y, r.w, r.h, 2); g.fillStyle = c.tabActiveBg; g.fill() }
          textIn(g, mono(11, act ? 700 : 400), act ? c.tabActive : i === hoverTab ? c.text : c.sub, r, AL.C, o)
        })
        const xa = W - 162, xb = W - 83, xd = W - 11
        textIn(g, mono(9, 400, 2), c.dim, R(xa - 80, 70, 80, 14), AL.R | AL.VC, base)
        textIn(g, mono(9, 400, 2), c.dim, R(xb - 80, 70, 80, 14), AL.R | AL.VC, other)
        textIn(g, mono(9, 400, 2), c.dim, R(xd - 80, 70, 80, 14), AL.R | AL.VC, tw('DIFF'))
        cm.rows.forEach((r, i) => {
          const y = CMP_ROWS_TOP + i * CMP_PITCH
          textIn(g, prose(14), M('#c9c6c1'), R(10, y, xa - 100, 24), AL.L | AL.VC, elide(prose(14), r.label, xa - 100))
          const val = (v: number | null) => (ok(v) ? num2(v, r.decimals) + r.unit : dash)
          const fig = CHECKED[i]
          const da = ok(r.a) && !!fig && !!checks.get(base + '|' + fig)?.differs, db = ok(r.b) && !!fig && !!checks.get(other + '|' + fig)?.differs
          const accent = getComputedStyle(document.documentElement).getPropertyValue('--accent').trim() || c.gold
          textIn(g, mono(13), da ? accent : r.better > 0 ? c.better : ok(r.a) ? M('#e8e5e0') : c.sub, R(xa - 90, y, 90, 24), AL.R | AL.VC, (da ? '≠ ' : '') + val(r.a))
          textIn(g, mono(13), db ? accent : r.better < 0 ? c.better : ok(r.b) ? M('#e8e5e0') : c.sub, R(xb - 90, y, 90, 24), AL.R | AL.VC, (db ? '≠ ' : '') + val(r.b))
          const d = ok(r.a) && ok(r.b) ? `${r.a - r.b >= 0 ? '+' : ''}${fixed(r.a - r.b, 2)}` : dash
          textIn(g, mono(12), c.sub, R(xd - 70, y, 70, 24), AL.R | AL.VC, d)
          fill(g, R(10, y + 28, W - 20, 1), c.rowRule)
        })
        if (cm.carry) textIn(g, mono(11), M('#c9c6c1'), R(10, CMP_ROWS_TOP + cm.rows.length * CMP_PITCH, W - 20, 20), AL.L | AL.VC, elide(mono(11), cm.carry, W - 20))
        const v = R(10, 314 + CMP_CARRY_H, W - 20, 90)
        rrect(g, v.x + 0.5, v.y + 0.5, v.w - 1, v.h - 1, 2); g.fillStyle = c.verdictBg; g.fill(); g.strokeStyle = c.verdictBorder; g.lineWidth = 1; g.stroke()
        textIn(g, mono(9, 400, 2), c.verdictLabel, R(v.x, v.y + 6, v.w, 16), AL.C, tw('FUNDAMENTAL VERDICT · LATEST RELEASES COMPARED'))
        const okk = ready && !!cmp && cm.counted > 0
        textIn(g, mono(15, 700), okk ? (cm.winner === 0 ? c.verdictNeutral : c.verdictCyan) : c.sub, R(v.x, v.y + 24, v.w, 22), AL.C,
          okk ? cm.verdict : ready && cmp ? cm.verdict : tw('Waiting for the latest releases…'))
        if (okk) {
          const sa = scores.find((s) => s.ccy === base)?.score, sb = scores.find((s) => s.ccy === other)?.score
          const sc = (s: number | null | undefined) => (ok(s) ? `${s > 0 ? '+' : ''}${Math.trunc(s)}` : dash)
          let line = tw('scores %1 %2 · %3 %4', base, sc(sa), other, sc(sb))
          if (ok(sa) && ok(sb)) line += ` · Δ ${sa - sb >= 0 ? '+' : ''}${Math.trunc(sa - sb)}`
          textIn(g, mono(11), c.sub, R(v.x, v.y + 46, v.w, 18), AL.C, line)
          textIn(g, mono(11), c.sub, R(v.x, v.y + 65, v.w, 18), AL.C, tw('levels: %1 leads on %2, %3 on %4 of %5', base, cm.leadsA, other, cm.leadsB, cm.counted))
        }
      }} />
  )
}

// ================================================================================================ HeatmapCard
export const PHONE_PITCH = 84
export const heatHeight = (n: number) => Math.floor(70 + (n - 1) * 63.5 + 58 + 12)
export const heatPhoneHeight = (n: number) => 70 + n * PHONE_PITCH + 6
function fitFont(s: string, px: number, ls: number, w: number, weight = 700): F {
  for (let size = px; size >= 9; size--)
    for (const sp of [ls, ls * 0.5, 0]) { const f = mono(size, weight, sp); if (adv(f, s) <= w) return f; if (ls === 0) break }
  return mono(9, weight, 0)
}
export function HeatmapCard({ scores, ready, sel, columns, onPick, hoverHook }: { scores: Score[]; ready: boolean; sel: string; columns: string[]; onPick: (c: string) => void; hoverHook: { x: number; y: number } | null }) {
  const img = useImages()
  const [hv, setHv] = useState<[number, number]>([-1, -1])
  const [W, setW] = useState(0)
  const cols = (w: number): [number, number][] => {
    const ws = [144, 123, 150, 115, 157, 138, 149, 88], gap = 6, total = w - 26 - 7 * gap, sum = ws.reduce((a, b) => a + b, 0)
    let biasMin = 0; for (const b of ['BULLISH', 'BEARISH', 'NEUTRAL']) biasMin = Math.max(biasMin, adv(mono(11, 700, 0.5), tw(b)) + 16)
    const biasW = Math.max((ws[7] / sum) * total, Math.min(biasMin, total * 0.2)), k = (total - biasW) / (sum - ws[7])
    const out: [number, number][] = []; let x = 13
    for (let i = 0; i < 8; i++) { const cw = i === 7 ? biasW : ws[i] * k; out.push([x, cw]); x += cw + gap }
    return out
  }
  const cell = (row: number, c: number, w: number): Rect => {
    if (w < 760) {
      const y = 70 + row * PHONE_PITCH, biasW = 112, gap = 5
      if (c === 0) return R(13, y, w - 26 - biasW - gap, 30)
      if (c === 7) return R(w - 13 - biasW, y, biasW, 30)
      const cw = (w - 26 - 5 * gap) / 6
      return R(13 + (c - 1) * (cw + gap), y + 34, cw, 42)
    }
    const cc = cols(w)
    return R(cc[c][0], 70 + row * 63.5, cc[c][1], 58)
  }
  const hit = (x: number, y: number): [number, number] => { for (let r = 0; r < scores.length; r++) for (let c = 0; c < 8; c++) if (inR(cell(r, c, W), x, y)) return [r, c]; return [-1, -1] }
  useEffect(() => { if (hoverHook && W) setHv(hit(hoverHook.x, hoverHook.y)) }, [hoverHook, W])
  const heads = [tw('CURRENCY'), ...columns, tw('BIAS')]
  return (
    <Painted deps={[scores, ready, sel, columns, hv, img]} cursor={hv[0] >= 0 ? 'pointer' : 'default'}
      onMove={(m) => { const h = hit(m.x, m.y); if (h[0] !== hv[0] || h[1] !== hv[1]) setHv(h) }} onLeave={() => setHv([-1, -1])}
      onDown={(m) => { const h = hit(m.x, m.y); if (h[0] >= 0) onPick(scores[h[0]].ccy) }}
      tip={(x, y) => {
        const [r, c] = hit(x, y)
        if (r < 0 || !ready) return ''
        const s = scores[r]
        if (c >= 1 && c <= 6) {
          const g = s.sig[c - 1]
          return ok(g.value) ? tw('%1 %2: %3\nSignal %4 (−1…+1), computed by Deepwater', s.ccy, columns[c - 1], g.why, fixed(g.value, 2)) : `${s.ccy} ${columns[c - 1]}: ${g.why}`
        }
        return ok(s.score) ? tw('%1 score %2: level %3 (100 × mean of %4 oriented signals) minus the 8-currency average\nBULLISH ≥ +8 · BEARISH ≤ −8 · computed by Deepwater', s.ccy, Math.trunc(s.score), fixed(s.level ?? NaN, 0), s.available)
          : tw('%1: fewer than 3 signals, no score', s.ccy)
      }}
      paint={(g, w, h) => {
        if (w !== W) setTimeout(() => setW(w))
        const k = col(), phone = w < 760
        drawMacroCard(g, R(0, 0, w, h), k.card, k.panelBorder)
        drawCardTitle(g, 14, 14, tw('FUNDAMENTAL HEATMAP · %1 CURRENCIES', scores.length))
        if (phone) for (let c = 1; c <= 6; c++) { const r = cell(0, c, w), f = fitFont(heads[c], 9, 1, r.w, 400); textIn(g, f, k.dim, R(r.x, 45, r.w, 16), AL.C, elide(f, heads[c], r.w)) }
        else {
          const cc = cols(w)
          for (let c = 0; c < 8; c++) {
            const f = fitFont(heads[c], 10, c === 7 ? 2 : 3, cc[c][1] - (c === 0 ? 6 : 2), c === 7 ? 700 : 400)
            textIn(g, f, c === 7 ? k.biasHeader : k.dim, R(cc[c][0] + (c === 0 ? 6 : 0), 45, cc[c][1] - (c === 0 ? 6 : 0), 16), (c === 0 ? AL.L : AL.HC) | AL.VC, elide(f, heads[c], cc[c][1]))
          }
        }
        const drawCell = (r: number, c: number, hover: boolean) => {
          const s = scores[r], isSel = s.ccy === sel
          let rc = cell(r, c, w)
          if (hover) rc = R(rc.x - 2, rc.y - 2, rc.w + 4, rc.h + 4)
          let fillC: string, border: string, word = '', sub = '', wd = '', sl = ''
          if (c === 0) { fillC = isSel ? k.cellSelected : k.cellCurrency; border = isSel ? k.cellSelBorder : mix(k.cellCurrency, k.text, 0.06) }
          else if (c === 7) {
            const has = ready && ok(s.score)
            if (has && s.bias === 'BULLISH') { fillC = M('#00565a'); border = M('#1f7476'); word = M('#5fd8e4') }
            else if (has && s.bias === 'BEARISH') { fillC = M('#5a2420'); border = M('#78403a'); word = M('#f07060') }
            else { const l = look(has ? 'Neutral' : 'Missing'); fillC = l.fill; border = l.border; word = has ? l.word : k.sub }
            wd = has ? s.biasShown : dash
          } else {
            const sg = s.sig[c - 1], l = look(ready ? sg.shade : 'Missing')
            fillC = l.fill; border = l.border; word = l.word; sub = l.sub
            wd = ready && ok(sg.value) ? sg.wordShown : dash
            sl = ready && ok(sg.value) ? sg.sub : ''
          }
          if (hover) { fillC = lighter(fillC, 118); border = lighter(border, 125) }
          if (isSel && c > 0) border = k.rowSelBorder
          if (hover) { rrect(g, rc.x + 1, rc.y + 4, rc.w, rc.h + 1, 3); g.fillStyle = `rgba(0,0,0,${isDark() ? 0.43 : 0.16})`; g.fill() }
          rrect(g, rc.x + 0.5, rc.y + 0.5, rc.w - 1, rc.h - 1, 2); g.fillStyle = fillC; g.fill(); g.strokeStyle = border; g.lineWidth = 1; g.stroke()
          if (c === 0) {
            const sc = ready && ok(s.score) ? `${s.score! > 0 ? '+' : ''}${Math.trunc(s.score!)}` : dash
            const cf = sans(15, 700), vf = mono(11)
            const need = 28 + adv(cf, s.ccy) + 8 + adv(vf, sc) + 8
            const fx = phone ? 10 : Math.max(6, Math.min(18, rc.w - need))
            const two = !phone && need + fx > rc.w
            drawFlag(g, s.ccy, rc.x + fx, rc.y + rc.h / 2 - 7, 20, 14)
            textIn(g, cf, isSel ? M('#f0d070') : k.white, R(rc.x + fx + 28, rc.y + (two ? 8 : 0), 60, two ? 22 : rc.h), AL.L | AL.VC, s.ccy)
            if (two) textIn(g, vf, k.scoreDim, R(rc.x + fx + 28, rc.y + 30, rc.w - fx - 30, 18), AL.L | AL.VC, sc)
            else textIn(g, vf, k.scoreDim, R(rc.x + rc.w - 60, rc.y, phone ? 50 : 52, rc.h), AL.R | AL.VC, sc)
          } else if (c === 7) {
            const f = fitFont(wd, 13, 2, rc.w - 12)
            textIn(g, f, word, R(rc.x + 2, rc.y, rc.w - 2, rc.h), AL.C, elide(f, wd, rc.w - 8))
          } else {
            const f = fitFont(wd, 12, 1.5, rc.w - (phone ? 6 : 12)), we = elide(f, wd, rc.w - (phone ? 4 : 8))
            if (!sl) textIn(g, f, word, rc, AL.C, we)
            else {
              const wy = phone ? 5 : 13, sy = phone ? 21 : 29
              textIn(g, f, word, R(rc.x, rc.y + wy, rc.w, 16), AL.C, we)
              const sf = fitFont(sl, 10, 0, rc.w - (phone ? 6 : 12), 400)
              textIn(g, sf, sub, R(rc.x, rc.y + sy, rc.w, 15), AL.C, elide(sf, sl, rc.w - (phone ? 4 : 8)))
            }
          }
        }
        for (let r = 0; r < scores.length; r++) for (let c = 0; c < 8; c++) if (!(r === hv[0] && c === hv[1])) drawCell(r, c, false)
        if (hv[0] >= 0 && hv[1] >= 0 && hv[0] < scores.length) drawCell(hv[0], hv[1], true)
      }} />
  )
}
