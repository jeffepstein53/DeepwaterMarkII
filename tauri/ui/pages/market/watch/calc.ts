// Small computations of the instrument sheet (the Qt app's WatchCalc): moving averages, 4-hour bars, currency index and
// rebased performance lines.
import type { Bar } from '../../../api/market'
import { find, MAJORS } from './common'

export function sma(b: Bar[], n: number): number[] {
  const out = new Array(b.length).fill(NaN); let s = 0
  for (let i = 0; i < b.length; i++) { s += b[i].c; if (i >= n) s -= b[i - n].c; if (i >= n - 1) out[i] = s / n }
  return out
}
export function ema(b: Bar[], n: number): number[] {
  const out = new Array(b.length).fill(NaN), k = 2 / (n + 1); let e = NaN
  for (let i = 0; i < b.length; i++) {
    if (i === n - 1) { let s = 0; for (let j = 0; j < n; j++) s += b[j].c; e = s / n }
    else if (i >= n) e = b[i].c * k + e * (1 - k)
    if (i >= n - 1) out[i] = e
  }
  return out
}
/** Bars grouped into UTC buckets of `sec` (4 h from 1 h). */
export function aggregate(inp: Bar[], sec: number): Bar[] {
  const out: Bar[] = []
  for (const b of inp) {
    const k = b.t - (((b.t % sec) + sec) % sec)
    const o = out[out.length - 1]
    if (o && o.t === k) { o.h = Math.max(o.h, b.h); o.l = Math.min(o.l, b.l); o.c = b.c; o.v += b.v }
    else out.push({ ...b, t: k })
  }
  return out
}

export interface PerfLine { name: string; t: number[]; pct: number[] }
export function indexPairs(ccy: string): string[] {
  const out: string[] = []
  for (const o of MAJORS) {
    if (o === ccy) continue
    if (find(ccy + o)) out.push(ccy + o)
    else if (find(o + ccy)) out.push(o + ccy)
  }
  return out
}
function rebase(l: PerfLine) {
  if (!l.pct.length) return
  const b = l.pct[0]
  l.pct = l.pct.map((v) => (Math.exp(v - b) - 1) * 100)
}
/** Mean log change of `ccy` against the other majors (starts when every pair has a value). */
export function currencyIndex(ccy: string, pairs: Map<string, Bar[]>, from: number): PerfLine {
  const out: PerfLine = { name: ccy, t: [], pct: [] }
  const ps: { byDay: Map<number, number>; sign: number; last: number }[] = []
  const days = new Set<number>()
  for (const [sym, bars] of pairs) {
    const ins = find(sym)
    if (!ins || !bars.length) continue
    const p = { byDay: new Map<number, number>(), sign: ins.base === ccy ? 1 : -1, last: NaN }
    for (const b of bars) if (b.t >= from && b.c > 0) { const d = Math.floor(b.t / 86400); p.byDay.set(d, Math.log(b.c)); days.add(d) }
    ps.push(p)
  }
  if (ps.length < 3) return out
  for (const d of [...days].sort((a, b) => a - b)) {
    let s = 0, k = 0
    for (const p of ps) {
      const v = p.byDay.get(d)
      if (v !== undefined) p.last = v
      if (Number.isFinite(p.last)) { s += p.sign * p.last; k++ }
    }
    if (k < ps.length) continue
    out.t.push(d * 86400); out.pct.push(s / k)
  }
  rebase(out)
  return out
}
export function rebased(name: string, daily: Bar[], from: number): PerfLine {
  const l: PerfLine = { name, t: [], pct: [] }
  for (const b of daily) if (b.t >= from && b.c > 0) { l.t.push(Math.floor(b.t / 86400) * 86400); l.pct.push(Math.log(b.c)) }
  rebase(l)
  return l
}
/** Both lines start on the same day (the later first day), rebased again. */
export function alignPair(a: PerfLine, b: PerfLine) {
  if (!a.t.length || !b.t.length) return
  const start = Math.max(a.t[0], b.t[0])
  for (const l of [a, b]) {
    let i = 0; while (i < l.t.length && l.t[i] < start) i++
    if (i === 0) continue
    l.t = l.t.slice(i); l.pct = l.pct.slice(i)
    if (!l.pct.length) continue
    const b0 = 1 + l.pct[0] / 100
    l.pct = l.pct.map((v) => ((1 + v / 100) / b0 - 1) * 100)
  }
}
