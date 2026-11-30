// AI › ML result charts (the Qt app's MlPage.cpp painted widgets and MlCharts.h): the test period's actual and predicted
// or hit rate, groups along time, maps of rows or embeddings, unusualness, loss per epoch, simulated equity, result per
// episode, the k scan, importance bars. `compact` = AI › Agents' activity panel: no captions, the chart takes the height.
// MlMiniChart({ run, compact }) is the small chart of a finished run, exported for AI › Agents (AgentActivity).
import { useEffect, useRef, useState } from 'react'
// the classes of the small chart (ml-mini, ml-micro): AI › Agents shows it without the ML page having been opened
import './ml.css'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, mix, pal } from '../../../core/theme'
import { useThemeRevision } from '../../../core/theme'
import { mlChart, type Assign, type Chart, type Equity, type PredLines, type Run } from '../../../api/ml'
import { T, g as qg, groupColor, groupName, jnum, pct, ret } from './common'

type G = CanvasRenderingContext2D
interface Rect { x: number; y: number; w: number; h: number }
const R = (x: number, y: number, w: number, h: number): Rect => ({ x, y, w, h })
const bottom = (r: Rect) => r.y + r.h
const right = (r: Rect) => r.x + r.w

/** QPainter::drawText(rect, flags, text): h 'l' | 'r' | 'c', v 't' | 'm' | 'b' */
function text(g: G, s: string, r: Rect, h: 'l' | 'r' | 'c' = 'l', v: 't' | 'm' | 'b' = 't') {
  g.textAlign = h === 'l' ? 'left' : h === 'r' ? 'right' : 'center'
  g.textBaseline = v === 't' ? 'top' : v === 'm' ? 'middle' : 'bottom'
  g.fillText(s, h === 'l' ? r.x : h === 'r' ? right(r) : r.x + r.w / 2, v === 't' ? r.y + 1 : v === 'm' ? r.y + r.h / 2 : bottom(r))
}
function frame(g: G, r: Rect) {
  g.strokeStyle = pal().border
  g.lineWidth = 1
  g.strokeRect(Math.round(r.x) + 0.5, Math.round(r.y) + 0.5, Math.round(r.w), Math.round(r.h))
}
function line(g: G, n: number, P: (i: number) => [number, number] | null, col: string, w: number) {
  g.beginPath()
  let started = false
  for (let i = 0; i < n; i++) {
    const p = P(i)
    if (!p) continue
    if (!started) { g.moveTo(p[0], p[1]); started = true } else g.lineTo(p[0], p[1])
  }
  g.strokeStyle = col; g.lineWidth = w; g.lineJoin = 'round'; g.setLineDash([]); g.stroke()
}
function dashed(g: G, x0: number, y0: number, x1: number, y1: number, col: string) {
  g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1)
  g.strokeStyle = col; g.lineWidth = 1; g.setLineDash([4, 2]); g.stroke(); g.setLineDash([])
}
/** n far beyond the pixel columns (the activity panel's small charts): each column one vertical stroke */
function denseLine(g: G, n: number, P: (i: number) => [number, number], col: string, w: number) {
  let column = -Infinity, lo = 0, hi = 0, prevLast = NaN, last = 0
  g.fillStyle = col
  const flush = () => {
    if (column === -Infinity) return
    let a = lo, b = hi
    if (Number.isFinite(prevLast)) { a = Math.min(a, prevLast); b = Math.max(b, prevLast) }
    g.fillRect(column, a - w / 2, Math.max(1, w * 0.8), b - a + w)
    prevLast = last
  }
  for (let i = 0; i < n; i++) {
    const [x, y] = P(i)
    if (Math.floor(x) !== column) { flush(); column = Math.floor(x); lo = hi = y } else { lo = Math.min(lo, y); hi = Math.max(hi, y) }
    last = y
  }
  flush()
}

// ------------------------------------------------------------------------------------------------ test period
/** regression → actual vs predicted; classification → rolling hit rate (30 rows) against the no-skill line */
export function PredChart({ lines, cls, base, compact, height }: { lines: PredLines | null; cls: boolean; base: number; compact?: boolean; height?: number }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(44, compact ? 6 : 20, w - 52, h - (compact ? 6 : 20) - 20)
    frame(g, r)
    if (!lines) return
    const n = lines.a.length
    if (n < 2) return
    const { lo, hi } = lines
    const X = (i: number) => r.x + (r.w * i) / (n - 1)
    const Y = (v: number) => bottom(r) - (r.h * (v - lo)) / (hi - lo)
    g.font = font.mono(9); g.fillStyle = p.textMute
    for (let k = 0; k <= 2; k++) {
      const v = lo + ((hi - lo) * k) / 2
      text(g, cls ? pct(v, 0) : qg(v, 4), R(0, Y(v) - 8, 40, 16), 'r', 'm')
    }
    text(g, lines.dates[0], R(r.x, bottom(r) + 3, 120, 14))
    text(g, lines.dates[n - 1], R(right(r) - 120, bottom(r) + 3, 120, 14), 'r')
    const draw = (s: number[], col: string, lw: number) => {
      if (compact && s.length > 2 * r.w) { denseLine(g, s.length, (i) => [X(i), Y(s[i])], col, lw); return }
      line(g, s.length, (i) => [X(i), Y(s[i])], col, lw)
    }
    if (cls) {
      if (Number.isFinite(base)) dashed(g, r.x, Y(base), right(r), Y(base), p.textMute)
      draw(lines.s1, p.accent, 1.5)
      if (compact) return
      g.font = font.mono(9); g.fillStyle = p.textDim
      text(g, T('hit rate over the last 30 test rows  ·  dashed: no-skill rate'), R(r.x, 2, r.w, 14), 'r')
    } else {
      draw(lines.s1, p.textDim, 1.2)
      draw(lines.s2, p.accent, 1.4)
      if (compact) return
      g.font = font.mono(9); g.fillStyle = p.textDim
      text(g, T('grey: actual  ·  amber: predicted'), R(r.x, 2, r.w, 14), 'r')
    }
  }, [lines, cls, base, compact])
  return <canvas ref={ref} style={{ width: '100%', height: height ?? 184, display: 'block', flex: compact ? 1 : undefined }} />
}

/** each row's group along time; anomaly runs: unusual rows in red */
export function RegimeStrip({ a, anomaly }: { a: Assign; anomaly: boolean }) {
  const ref = useCanvas((g, w) => {
    const p = pal()
    const n = a.label.length
    if (n < 2) return
    const r = R(0, 2, w, 26)
    g.fillStyle = p.panelAlt; g.fillRect(r.x, r.y, r.w, r.h)
    for (let i = 0; i < n; i++) {
      const lab = a.label[i]
      if (anomaly && lab === 0) continue
      const x0 = r.x + (r.w * i) / n, x1 = r.x + (r.w * (i + 1)) / n
      g.fillStyle = anomaly ? p.down : groupColor(lab)
      g.fillRect(x0, r.y, Math.max(1, x1 - x0), r.h)
    }
    g.font = font.mono(9); g.fillStyle = p.textMute
    text(g, a.dates[0], R(0, bottom(r) + 3, 140, 14))
    text(g, a.dates[n - 1], R(w - 140, bottom(r) + 3, 140, 14), 'r')
  }, [a, anomaly])
  return <canvas ref={ref} style={{ width: '100%', height: 46, display: 'block', flex: 'none' }} />
}

function bounds(v: number[]): [number, number] {
  const f = v.filter((x) => Number.isFinite(x)).sort((x, y) => x - y)
  if (!f.length) return [0, 1]
  const m = f.length
  let lo = f[Math.floor(m * 0.005)], hi = f[Math.min(m - 1, Math.floor(m * 0.995))]
  if (hi - lo < 1e-12) hi = lo + 1
  return [lo, hi]
}
export type MapMode = 'groups' | 'anomaly' | 'time'
/** rows on a plane (the first two principal axes, or the t-SNE map): coloured by group, or by date when there is none */
export function ScatterMap({ a, mode, compact, height }: { a: Assign; mode: MapMode; compact?: boolean; height?: number }) {
  const [bx, by] = [useRef<[number, number]>([0, 1]), useRef<[number, number]>([0, 1])]
  const seen = useRef<Assign | null>(null)
  if (seen.current !== a) { seen.current = a; bx.current = bounds(a.x); by.current = bounds(a.y) }
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = compact ? R(0, 0, w - 1, h - 1) : R(4, 4, w - 8, h - 22)
    frame(g, r)
    const n = a.x.length
    if (n < 2) return
    const [x0, x1] = bx.current, [y0, y1] = by.current
    const inn = R(r.x + 8, r.y + 8, r.w - 16, r.h - 16)
    const cl = (v: number) => Math.max(0, Math.min(1, v))
    const P = (i: number): [number, number] => [inn.x + inn.w * cl((a.x[i] - x0) / (x1 - x0)), bottom(inn) - inn.h * cl((a.y[i] - y0) / (y1 - y0))]
    const step = Math.max(1, Math.floor(n / (compact ? 3000 : 8000)))
    for (let pass = 0; pass < 2; pass++)
      for (let i = 0; i < n; i += step) {
        const top = mode === 'anomaly' ? a.label[i] === 1 : a.label[i] < 0
        if ((pass === 1) !== top) continue
        let col = mode === 'time' ? mix(p.textMute, p.accent, i / (n - 1)) : mode === 'anomaly' ? (a.label[i] ? p.down : alpha(p.textDim, 120)) : groupColor(a.label[i])
        if (mode === 'groups') col = alpha(col, 170)
        const rad = mode === 'anomaly' && a.label[i] ? 2.6 : 1.6
        const [x, y] = P(i)
        g.fillStyle = col
        g.beginPath(); g.arc(x, y, rad, 0, Math.PI * 2); g.fill()
      }
    // the latest row, ringed
    const [lx, ly] = P(n - 1)
    g.strokeStyle = p.text; g.lineWidth = 1.4
    g.beginPath(); g.arc(lx, ly, 5, 0, Math.PI * 2); g.stroke()
    if (compact) return
    g.font = font.mono(9); g.fillStyle = p.textMute
    text(g, mode === 'time' ? T('colour: from the oldest rows (grey) to the latest (amber)  ·  ring: latest row') : T('each dot is a row  ·  ring: latest row'), R(r.x, bottom(r) + 3, r.w, 14))
  }, [a, mode, compact])
  return <canvas ref={ref} style={{ width: '100%', height: height ?? 280, display: 'block', flex: compact ? 1 : 'none', minHeight: 0 }} />
}

/** unusualness score along time, unusual rows marked */
export function ScoreLine({ a }: { a: Assign }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(2, 4, w - 4, h - 22)
    frame(g, r)
    const n = a.score.length
    if (n < 2) return
    let lo = Infinity, hi = -Infinity
    for (const v of a.score) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
    if (hi - lo < 1e-12) hi = lo + 1
    const X = (i: number) => r.x + (r.w * i) / (n - 1)
    const Y = (v: number) => bottom(r) - ((r.h - 4) * (v - lo)) / (hi - lo)
    line(g, n, (i) => [X(i), Y(a.score[i])], alpha(p.textDim, 160), 1)
    g.fillStyle = p.down
    for (let i = 0; i < n; i++) if (a.label[i]) { g.beginPath(); g.arc(X(i), Y(a.score[i]), 2.2, 0, Math.PI * 2); g.fill() }
    g.font = font.mono(9); g.fillStyle = p.textMute
    text(g, a.dates[0], R(r.x, bottom(r) + 3, 140, 14))
    text(g, a.dates[n - 1], R(right(r) - 140, bottom(r) + 3, 140, 14), 'r')
  }, [a])
  return <canvas ref={ref} style={{ width: '100%', height: 130, display: 'block' }} />
}

/** self-supervised: pretext loss per epoch, training windows (amber) and later held-out ones (grey) */
export function LossChart({ history }: { history: any[] }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(44, 18, w - 52, h - 36)
    frame(g, r)
    const t = history.map((v) => Number(v.train ?? 0)), va = history.map((v) => (typeof v.valid === 'number' ? v.valid : NaN))
    const n = t.length
    if (n < 2) return
    let lo = Infinity, hi = -Infinity
    for (const v of t) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
    for (const v of va) if (Number.isFinite(v)) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
    if (hi - lo < 1e-12) hi = lo + 1
    const X = (i: number) => r.x + (r.w * i) / (n - 1)
    const Y = (v: number) => bottom(r) - (r.h * (v - lo)) / (hi - lo)
    line(g, n, (i) => (Number.isFinite(va[i]) ? [X(i), Y(va[i])] : null), p.textDim, 1.5)
    line(g, n, (i) => [X(i), Y(t[i])], p.accent, 1.5)
    g.font = font.mono(9); g.fillStyle = p.textMute
    text(g, qg(hi, 3), R(0, r.y - 6, 40, 14), 'r')
    text(g, qg(lo, 3), R(0, bottom(r) - 8, 40, 14), 'r')
    text(g, '1', R(r.x, bottom(r) + 3, 60, 14))
    text(g, String(n), R(right(r) - 60, bottom(r) + 3, 60, 14), 'r')
    text(g, T('amber: training windows  ·  grey: later windows, never trained on  ·  per epoch'), R(r.x, 1, r.w, 14), 'r')
  }, [history])
  return <canvas ref={ref} style={{ width: '100%', height: 130, display: 'block' }} />
}

/** reinforcement, test period: the agent's equity (amber) against buy & hold (grey), positions in a strip below */
export function EquityChart({ e, compact, height }: { e: Equity; compact?: boolean; height?: number }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(46, compact ? 6 : 18, w - 54, h - (compact ? 6 : 18) - 40)
    frame(g, r)
    const n = e.a.length
    if (n < 2) return
    let lo = 1, hi = 1
    for (let i = 0; i < n; i++) { lo = Math.min(lo, e.a[i], e.b[i]); hi = Math.max(hi, e.a[i], e.b[i]) }
    if (hi - lo < 1e-9) { hi += 0.01; lo -= 0.01 }
    const X = (i: number) => r.x + (r.w * i) / (n - 1)
    const Y = (v: number) => bottom(r) - (r.h * (v - lo)) / (hi - lo)
    dashed(g, r.x, Y(1), right(r), Y(1), p.textMute)
    const draw = (s: number[], col: string, lw: number) => {
      if (compact && n > 2 * r.w) { denseLine(g, n, (i) => [X(i), Y(s[i])], col, lw); return }
      line(g, n, (i) => [X(i), Y(s[i])], col, lw)
    }
    draw(e.b, p.textDim, 1.2)
    draw(e.a, p.accent, 1.6)
    g.font = font.mono(9); g.fillStyle = p.textMute
    for (const v of [lo, 1, hi]) text(g, `${v >= 1 ? '+' : ''}${((v - 1) * 100).toFixed(0)}%`, R(0, Y(v) - 8, 42, 16), 'r', 'm')
    // positions: long up (green), short down (red), flat empty
    const strip = R(r.x, bottom(r) + 6, r.w, 12)
    g.fillStyle = p.panelAlt; g.fillRect(strip.x, strip.y, strip.w, strip.h)
    for (let i = 0; i < n; i++) {
      if (e.pos[i] === 0) continue
      const x0 = strip.x + (strip.w * i) / n, x1 = strip.x + (strip.w * (i + 1)) / n
      g.fillStyle = e.pos[i] > 0 ? p.up : p.down
      g.fillRect(x0, strip.y, Math.max(1, x1 - x0), strip.h)
    }
    g.fillStyle = p.textMute
    text(g, e.d[0], R(r.x, bottom(strip) + 3, 120, 14))
    text(g, e.d[n - 1], R(right(r) - 120, bottom(strip) + 3, 120, 14), 'r')
    if (compact) return
    text(g, T('amber: agent  ·  grey: buy & hold  ·  strip: long (green), short (red), flat (empty)'), R(r.x, 1, r.w, 14), 'r')
  }, [e, compact])
  return <canvas ref={ref} style={{ width: '100%', height: height ?? 200, display: 'block', flex: compact ? 1 : 'none', minHeight: 0 }} />
}

/** reinforcement learning curve: greedy result per episode on the training rows (amber) and the test rows (grey) */
export function RlCurve({ history }: { history: any[] }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(52, 18, w - 60, h - 36)
    frame(g, r)
    const tr = history.map((v) => Number(v.train_return ?? 0)), te = history.map((v) => Number(v.test_return ?? 0))
    const n = tr.length
    if (n < 1) return
    // returns drawn as log(1 + x) so a huge training gain does not flatten the test line
    const lg = (v: number) => Math.log(Math.max(1e-6, 1 + v))
    let lo = 0, hi = 0
    for (let i = 0; i < n; i++) { lo = Math.min(lo, lg(tr[i]), lg(te[i])); hi = Math.max(hi, lg(tr[i]), lg(te[i])) }
    if (hi - lo < 1e-9) { hi += 0.01; lo -= 0.01 }
    const X = (i: number) => (n === 1 ? r.x + r.w / 2 : r.x + (r.w * i) / (n - 1))
    const Y = (v: number) => bottom(r) - (r.h * (lg(v) - lo)) / (hi - lo)
    dashed(g, r.x, Y(0), right(r), Y(0), p.textMute)
    const draw = (s: number[], col: string) => {
      line(g, n, (i) => [X(i), Y(s[i])], col, 1.5)
      g.fillStyle = col; g.beginPath(); g.arc(X(n - 1), Y(s[n - 1]), 2.5, 0, Math.PI * 2); g.fill()
    }
    draw(te, p.textDim)
    draw(tr, p.accent)
    g.font = font.mono(9); g.fillStyle = p.textMute
    text(g, ret(Math.exp(hi) - 1), R(0, r.y - 6, 48, 14), 'r')
    text(g, ret(Math.exp(lo) - 1), R(0, bottom(r) - 8, 48, 14), 'r')
    text(g, '1', R(r.x, bottom(r) + 3, 60, 14))
    text(g, String(n), R(right(r) - 60, bottom(r) + 3, 60, 14), 'r')
    text(g, T('result per episode  ·  amber: training rows  ·  grey: test rows (never trained on)  ·  log scale'), R(r.x, 1, r.w, 14), 'r')
  }, [history])
  return <canvas ref={ref} style={{ width: '100%', height: 130, display: 'block' }} />
}

/** k-means scan: silhouette for each k, the chosen k marked */
export function KScan({ scan, chosen }: { scan: any[]; chosen: number }) {
  const ref = useCanvas((g, w, h) => {
    const p = pal()
    const r = R(36, 6, w - 46, h - 24)
    frame(g, r)
    const k = scan.map((v) => Number(v.k)), s = scan.map((v) => Number(v.silhouette ?? 0))
    const n = k.length
    if (n < 2) return
    let lo = Infinity, hi = -Infinity
    for (const v of s) { lo = Math.min(lo, v); hi = Math.max(hi, v) }
    if (hi - lo < 1e-9) { hi += 0.05; lo -= 0.05 }
    const X = (i: number) => r.x + (r.w * i) / (n - 1)
    const Y = (v: number) => bottom(r) - (r.h * (v - lo)) / (hi - lo)
    line(g, n, (i) => [X(i), Y(s[i])], p.accent, 1.5)
    g.font = font.mono(9)
    for (let i = 0; i < n; i++) {
      const sel = k[i] === chosen
      g.fillStyle = sel ? p.up : p.accent
      g.beginPath(); g.arc(X(i), Y(s[i]), sel ? 4 : 2.5, 0, Math.PI * 2); g.fill()
      g.fillStyle = sel ? p.up : p.textMute
      text(g, String(k[i]), R(X(i) - 12, bottom(r) + 3, 24, 14), 'c')
    }
    g.fillStyle = p.textMute
    text(g, hi.toFixed(2), R(0, r.y - 6, 32, 14), 'r')
    text(g, lo.toFixed(2), R(0, bottom(r) - 8, 32, 14), 'r')
  }, [scan, chosen])
  return <canvas ref={ref} style={{ width: '100%', height: 110, display: 'block' }} />
}

/** horizontal bars: name, bar, share */
export function ImportanceBars({ items }: { items: [string, number][] }) {
  const list = items.slice(0, 12)
  const ref = useCanvas((g, w) => {
    const p = pal()
    let mx = 0
    for (const it of list) mx = Math.max(mx, it[1])
    if (mx <= 0) return
    const nameW = Math.min(170, w / 3)
    g.font = font.mono(10)
    list.forEach(([name, v], i) => {
      const y = i * 18 + 2
      g.fillStyle = p.textDim
      text(g, elideMiddle(g, name, nameW - 6), R(0, y, nameW - 6, 16), 'r', 'm')
      const bw = ((w - nameW - 54) * v) / mx
      g.fillStyle = alpha(p.accent, 170)
      roundRect(g, nameW, y + 3, Math.max(1, bw), 10, 2)
      g.fillStyle = p.textMute
      text(g, (v * 100).toFixed(1) + '%', R(nameW + bw + 6, y, 50, 16), 'l', 'm')
    })
  }, [items])
  return <canvas ref={ref} style={{ width: '100%', height: list.length * 18 + 4, display: 'block', flex: 'none' }} />
}
function roundRect(g: G, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath(); g.roundRect(x, y, w, h, Math.min(r, w / 2)); g.fill()
}
export function elideMiddle(g: G, s: string, w: number): string {
  if (g.measureText(s).width <= w) return s
  let a = Math.ceil(s.length / 2), b = Math.floor(s.length / 2)
  while (a > 0) {
    const t = s.slice(0, a) + '…' + s.slice(s.length - b)
    if (g.measureText(t).width <= w) return t
    a--; b = Math.max(0, b - 1)
  }
  return '…'
}
export function elideRight(g: G, s: string, w: number): string {
  if (g.measureText(s).width <= w) return s
  let lo = 0, hi = s.length
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (g.measureText(s.slice(0, m) + '…').width <= w) lo = m; else hi = m - 1 }
  return s.slice(0, lo) + '…'
}

/** under a small map of groups: each group's colour, name and share of the rows */
function GroupLegend({ groups, kind }: { groups: any[]; kind: string }) {
  const rows = Math.ceil(groups.length / 2)
  const ref = useCanvas((g, w) => {
    const p = pal()
    g.font = font.mono(9)
    const colW = Math.floor(w / 2)
    groups.forEach((gr, i) => {
      const lab = Number(gr.label)
      const cx = (i % 2) * colW, cy = 2 + Math.floor(i / 2) * 16
      g.fillStyle = kind === 'anomaly' ? (lab ? p.down : p.textDim) : groupColor(lab)
      g.fillRect(cx, cy + 3, 8, 8)
      g.fillStyle = p.textDim
      text(g, elideRight(g, groupName(lab, kind) + '  ' + pct(jnum(gr.share), 0), colW - 19), R(cx + 13, cy, colW - 19, 14), 'l', 'm')
    })
  }, [groups, kind])
  return <canvas ref={ref} style={{ width: '100%', height: 16 * rows + 4, display: 'block', flex: 'none' }} />
}

// ------------------------------------------------------------------------------------------------ AI › Agents
export interface MiniInfo { title: string; caption: string; heightFor: (width: number) => number }
/** The small chart's heading and caption, and its height for a width (null when the run has none: not done). */
export function miniChartInfo(run: Run): MiniInfo | null {
  if (run.state !== 'done') return null
  const res = run.result ?? {}, fam = run.job.family ?? 'supervised'
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v))
  if (fam === 'unsupervised') {
    const kind = res.kind ?? ''
    if (kind === 'clustering' || kind === 'anomaly') {
      const extra = 16 * Math.ceil((res.groups ?? []).length / 2) + 4 + 46 + 12
      return { title: T('MAP OF THE ROWS (FIRST TWO PRINCIPAL AXES)'), caption: T('each dot is a row  ·  ring: latest row'), heightFor: (w) => clamp(Math.floor(w * 0.62), 140, 340) + extra }
    }
    return { title: T('MAP OF THE ROWS (FIRST TWO AXES)'), caption: T('colour: from the oldest rows (grey) to the latest (amber)  ·  ring: latest row'), heightFor: (w) => clamp(Math.floor(w * 0.62), 140, 340) }
  }
  if (fam === 'self_supervised')
    return { title: T('MAP OF THE EMBEDDINGS (FIRST TWO AXES)'), caption: T('colour: from the oldest rows (grey) to the latest (amber)  ·  ring: latest row'), heightFor: (w) => clamp(Math.floor(w * 0.62), 140, 340) }
  if (fam === 'reinforcement')
    return { title: T('TEST PERIOD: SIMULATED EQUITY'), caption: T('amber: agent  ·  grey: buy & hold  ·  strip: long (green), short (red), flat (empty)'), heightFor: (w) => clamp(Math.floor(w * 0.55), 150, 300) }
  const cls = res.task === 'classification'
  return {
    title: cls ? T('TEST PERIOD: HIT RATE') : T('TEST PERIOD: ACTUAL AND PREDICTED'),
    caption: cls ? T('hit rate over the last 30 test rows  ·  dashed: no-skill rate') : T('grey: actual  ·  amber: predicted'),
    heightFor: (w) => clamp(Math.floor(w * 0.5), 130, 280),
  }
}

/** A finished run's result chart, small (the ML page's own charts): map of the rows by group and groups along time
 *  (clustering, anomalies), map of rows / embeddings (reduction, self-supervised), actual vs predicted or hit rate
 *  (supervised), simulated equity vs buy & hold (reinforcement). Its heading above and its caption below unless `bare`;
 *  `compact`: the activity panel's tighter drawing (the default). Nothing while the run is not done. */
export function MlMiniChart({ run, compact = true, bare = false }: { run: Run; compact?: boolean; bare?: boolean }) {
  const info = miniChartInfo(run)
  const [chart, setChart] = useState<Chart | null>(null)
  const [width, setWidth] = useState(300)
  const box = useRef<HTMLDivElement>(null)
  useThemeRevision()
  useEffect(() => {
    if (run.state !== 'done') { setChart(null); return }
    let live = true
    mlChart(run.id, run.job.family === 'reinforcement' || (run.job.family !== 'unsupervised' && run.job.family !== 'self_supervised') ? 4000 : 8000)
      .then((c) => { if (live) setChart(c) }).catch(() => {})
    return () => { live = false }
  }, [run.id, run.state])
  useEffect(() => {
    const el = box.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth || 300))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  if (!info) return null
  const res = run.result ?? {}, fam = run.job.family ?? 'supervised'
  const h = info.heightFor(width)
  let body: React.ReactNode = null
  if (chart) {
    if (fam === 'unsupervised' && chart.assign) {
      const kind = res.kind ?? ''
      if (kind === 'clustering' || kind === 'anomaly')
        body = (<>
          <ScatterMap a={chart.assign} mode={kind === 'anomaly' ? 'anomaly' : 'groups'} compact={compact} />
          <GroupLegend groups={res.groups ?? []} kind={kind} />
          <RegimeStrip a={chart.assign} anomaly={kind === 'anomaly'} />
        </>)
      else body = <ScatterMap a={chart.assign} mode="time" compact={compact} />
    } else if (fam === 'self_supervised' && chart.assign) body = <ScatterMap a={chart.assign} mode="time" compact={compact} />
    else if (fam === 'reinforcement' && chart.equity) body = <EquityChart e={chart.equity} compact={compact} />
    else if (chart.pred) {
      const cls = res.task === 'classification'
      body = <PredChart lines={chart.pred} cls={cls} base={cls ? jnum(res.baseline?.accuracy) : NaN} compact={compact} />
    }
  }
  return (
    <div className="ml-mini" ref={box}>
      {bare ? null : <div className="ml-micro">{info.title}</div>}
      <div style={{ height: h, display: 'flex', flexDirection: 'column', gap: 6 }}>{body}</div>
      {bare ? null : <div className="ml-micro" style={{ letterSpacing: 0.5, textTransform: 'none' }}>{info.caption}</div>}
    </div>
  )
}
