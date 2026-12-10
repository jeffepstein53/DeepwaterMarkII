// FX BANK FORECASTS overlay (port of the Qt app's ForecastOverlay + ForecastChart): pair pills, bank × quarter table
// (left), daily candles with one dashed line per quarter at the average of the banks' forecasts (right). Clicking a bank
// row shows that bank's own forecasts; clicking a quarter pill hides / shows its line.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useQuotes } from '../../../core/quotes'
import { call } from '../../../core/ipc'
import { hook, usePageFocused } from '../../../core/page'
import { map, alpha, isDefault, onAccent } from '../../../core/theme'
import { t, locale } from '../../../core/i18n'
import { flagImage } from '../../../kit/Flag'
import { forecasts, quarterLabel, type Bank, type Forecast, type ForecastMarket, type QuarterView } from '../../../api/banks'
import type { Series } from '../../../api/analytics'
import { F, text, measure, wrap, roundRect, niceTicks } from '../kit/draw'
import { PopupMenu } from '../kit/kit'
import { quarterColor, quarterTextColor, inkOn, revLabel } from './look'

const tb = (s: string, ...a: unknown[]) => t('banks', s, ...a)
const fmtN = (v: number, d: number) => new Intl.NumberFormat('en-US', { minimumFractionDigits: d, maximumFractionDigits: d }).format(v)
const KHEAD = 45, KPITCH = 35, KTABLEW = 785
const PH = { head: 84, chartTop: 74, foot: 50, tableHead: 40, row: 52, note: 92 }
interface Line { label: string; value: number; color: string }

function ForecastChart({ series, lines, last, dec, progress, msg }: { series: Series | null; lines: Line[]; last: number | null; dec: number; progress: number; msg: string }) {
  const ref = useCanvas((g, W, H) => {
    const pr = { l: 10, t: 24, w: W - 90, h: H - 24 - 30 }
    const pb = pr.t + pr.h, prr = pr.l + pr.w
    const bars = series?.bars ?? []
    if (!bars.length) { text(g, msg || tb('LOADING PRICES'), W / 2, H / 2, F.mono(10), map('#5b5750'), 'center', 2); return }
    let lo = Infinity, hi = -Infinity
    for (const b of bars) { lo = Math.min(lo, b.l); hi = Math.max(hi, b.h) }
    for (const l of lines) { lo = Math.min(lo, l.value); hi = Math.max(hi, l.value) }
    if (last != null) { lo = Math.min(lo, last); hi = Math.max(hi, last) }
    if (hi <= lo) hi = lo + 1
    const Y = (v: number) => pb - ((v - lo) / (hi - lo)) * pr.h
    const n = bars.length, step = pr.w / Math.max(1, n), X = (i: number) => pr.l + (i + 0.5) * step
    const used: number[] = []
    const label = (v: number, y: number) => {
      if (used.some((u) => Math.abs(u - y) < 16)) return
      used.push(y); text(g, fmtN(v, dec), prr + 10, y, F.mono(11), map('#84807a'))
    }
    label(hi, Y(hi) + 2); label(lo, Y(lo) - 2)
    for (const tk of niceTicks(lo, hi, 5)) {
      if (tk <= lo || tk >= hi) continue
      g.fillStyle = map('#151006'); g.fillRect(pr.l, Math.round(Y(tk)), pr.w, 1); label(tk, Y(tk))
    }
    g.fillStyle = map('#3e3b1d'); g.fillRect(pr.l, Math.round(pb), pr.w, 1)
    let lastMonth = -1, k = 0
    const mf = new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' })
    for (let i = 0; i < n; i++) {
      const d = new Date(bars[i].t * 1000), m = d.getUTCMonth()
      if (m === lastMonth) continue
      lastMonth = m
      if (k++ % 2 !== 0) continue
      text(g, mf.format(d), i === 0 ? pr.l + 2 : X(i), pb + 15, F.sans(11), map('#8e8b85'), 'center')
    }
    const bw = Math.max(1, Math.min(step * 0.6, 7))
    for (let i = 0; i < n; i++) {
      const b = bars[i], c = b.c >= b.o ? map('#4cb4c0') : map('#c0726d'), x = Math.round(X(i)) + 0.5
      g.fillStyle = c; g.fillRect(x - 0.5, Y(b.h), 1, Math.max(1, Y(b.l) - Y(b.h)))
      const y1 = Y(Math.max(b.o, b.c)), y2 = Y(Math.min(b.o, b.c)); g.fillRect(x - bw / 2, y1, bw, Math.max(1, y2 - y1))
    }
    const xEnd = pr.l + pr.w * progress
    g.lineWidth = 2; g.setLineDash([6, 4]); g.lineCap = 'butt'
    for (const l of lines) { g.strokeStyle = l.color; g.beginPath(); g.moveTo(pr.l, Y(l.value)); g.lineTo(xEnd, Y(l.value)); g.stroke() }
    g.setLineDash([])
    const lf = F.sans(11, 500)
    for (const l of lines) {
      const y = Y(l.value), bw2 = Math.max(125, measure(g, l.label, lf) + 12), by = y - 21 < 0 ? y + 5 : y - 21
      g.fillStyle = l.color; g.fillRect(pr.l + 6, by, bw2, 14)
      g.save(); g.beginPath(); g.rect(pr.l + 6, by, bw2, 14); g.clip()
      text(g, l.label, pr.l + 12, by + 7.5, lf, inkOn(l.color, '#141008')); g.restore()
    }
    if (last != null) {
      const y = Y(last)
      g.strokeStyle = map('#54bc80'); g.lineWidth = 1.6; g.setLineDash([4.8, 3.2]); g.beginPath(); g.moveTo(pr.l, y); g.lineTo(xEnd, y); g.stroke(); g.setLineDash([])
      const s = fmtN(last, dec), tw = measure(g, s, F.mono(11)) + 12, tx = Math.min(xEnd + 6, prr + 6)
      g.fillStyle = map('#54bc80'); g.fillRect(tx, y - 8, tw, 16)
      text(g, s, tx + tw / 2, y, F.mono(11), inkOn(map('#54bc80'), '#ffffff'), 'center')
    }
  }, [series, lines, last, dec, progress, msg])
  return <canvas ref={ref} className="pk-canvas" />
}

export function ForecastOverlay({ W, H, initialPair, banks, onClose }: { W: number; H: number; initialPair: string; banks: Map<string, Bank>; onClose: () => void }) {
  const focused = usePageFocused()   // Escape: the split view's other pane keeps its own
  const [pairs, setPairs] = useState<string[]>([])
  const [pair, setPair] = useState(initialPair)
  const [bank, setBank] = useState('')
  const [quarters, setQuarters] = useState<QuarterView[]>([])
  const [qOn, setQOn] = useState<boolean[]>([])
  const [rows, setRows] = useState<string[]>([])
  const [all, setAll] = useState<Forecast[]>([])
  const [loaded, setLoaded] = useState(false)
  const [mk, setMk] = useState<Map<string, ForecastMarket>>(new Map())
  const [series, setSeries] = useState<Series | null>(null)
  const [msg, setMsg] = useState('')
  const [progress, setProgress] = useState(1)
  const [hoverPill, setHoverPill] = useState(-1)
  const [hoverClose, setHoverClose] = useState(false)
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const phone = W > 0 && W < 760
  useEffect(() => {
    Promise.all([forecasts.fxPairs(), forecasts.upcoming(6), forecasts.markets(), forecasts.state()]).then(([p, q, m, st]) => {
      setPairs(p); setQuarters(q); setQOn(q.map(() => true)); setMk(new Map(m.map((x) => [x.id, x]))); setLoaded(st.loaded)
      setPair((cur) => cur || p[0] || '')
    }).catch(console.error)
  }, [])
  const market = mk.get(pair)
  const dec = market?.decimals ?? 4
  const q = useQuotes(market ? [market.spot] : [])
  const quote = market ? q.get(market.spot.toUpperCase()) ?? [...q.values()][0] : undefined
  const last = quote?.price ?? (series?.bars.length ? series.bars[series.bars.length - 1].c : null)
  const animate = () => {
    const fixed = hook('DW_BANKPOS_PROGRESS')
    if (fixed != null && fixed !== '') { setProgress(Math.max(0, Math.min(1, Number(fixed)))); return }
    const t0 = performance.now()
    const step = () => { const k = Math.min(1, (performance.now() - t0) / 500); setProgress(1 - Math.pow(1 - k, 3)); if (k < 1) requestAnimationFrame(step) }
    setProgress(0); requestAnimationFrame(step)
  }
  useEffect(() => {
    if (!pair) return
    // answers for a pair no longer selected are dropped
    let live = true
    forecasts.banksFor(pair).then((r) => { if (live) { setRows(r); setBank((b) => (r.includes(b) ? b : '')) } }).catch((e) => { if (live) console.error(e) })
    forecasts.get(pair).then((f) => { if (live) setAll(f) }).catch((e) => { if (live) console.error(e) })
    setSeries(null); setMsg('')
    if (market) call<Series>('candles.get', { symbol: market.spot, interval: '1d', range: '1y' }).then((s) => {
      if (!live) return
      if (s.error && !s.bars.length) { setMsg(tb('PRICE HISTORY UNAVAILABLE · %1', s.error.toUpperCase())); return }
      setSeries(s); animate()
    }).catch((e) => { if (live) setMsg(String(e)) })
    return () => { live = false }
  }, [pair, market?.spot])
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape' && focused) onClose() }
    window.addEventListener('keydown', k); return () => window.removeEventListener('keydown', k)
  }, [onClose, focused])
  const lines = useMemo(() => {
    const out: Line[] = []
    quarters.forEach((qq, i) => {
      if (!qOn[i]) return
      const fs = all.filter((f) => f.quarter.year === qq.year && f.quarter.q === qq.q && (!bank || f.bankId === bank))
      if (!fs.length) return
      const avg = fs.reduce((a, f) => a + f.value, 0) / fs.length
      let label = `${quarterLabel(qq)} ${fmtN(avg, dec)}`
      if (bank) label += ' · ' + (banks.get(bank)?.shortName ?? bank)
      else if (fs.length > 1) label += tb(' · %1 banks', fs.length)
      out.push({ label, value: avg, color: quarterColor(i) })
    })
    // quarters with the same value share one line and one label
    const merged: Line[] = [], names: string[][] = [], tails: string[] = []
    for (const l of out) {
      const parts = l.label.split(' '), qn = parts.slice(0, 2).join(' '), tail = parts.slice(2).join(' ')
      const f = merged.findIndex((m) => Math.abs(m.value - l.value) < 1e-9)
      if (f < 0) { merged.push({ ...l }); names.push([qn]); tails.push(tail) } else names[f].push(qn)
    }
    merged.forEach((m, k) => { m.label = names[k].join(' / ') + ' ' + tails[k] })
    return merged.sort((a, b) => b.value - a.value)
  }, [quarters, qOn, all, bank, dec, banks])
  useEffect(() => { if (series) animate() }, [bank])

  // ------------------------------------------------------------------------ geometry
  const geo = useMemo(() => {
    const c = document.createElement('canvas').getContext('2d')!
    const m = (s: string, f: string, ls = 0) => measure(c, s, f, ls)
    const rowsN = Math.max(1, rows.length)
    let panel: number[], chart: number[], tableTop = 0
    if (phone) {
      const fixed = PH.head + PH.chartTop + PH.foot + PH.tableHead + rowsN * PH.row + PH.note + 10
      const chartH = Math.min(380, Math.max(160, H - 60 - fixed))
      panel = [10, 50, W - 20, fixed + chartH]
      chart = [panel[0] + 10, 50 + PH.head + PH.chartTop, panel[2] - 20, chartH]
      tableTop = chart[1] + chartH + PH.foot
    } else {
      const grow = Math.max(0, H - 966) * 1.5
      const h = Math.max(496 + grow, KHEAD + 30 + (rows.length + 1) * KPITCH + 40)
      panel = [14, 41, W - 28, Math.min(h, H - 55)]
      chart = [0, 0, 0, 0]
    }
    const [pl, pt, pw, ph] = panel
    const cx = pl + Math.min(pw / 2, 900)
    const head = pl + 11 + m(tb('FX BANK FORECASTS'), F.disp(20, 700), 0.8) + 12 + m(tb('INSTITUTIONAL PRICE PROJECTIONS'), F.mono(10), 2.2) + 24
    const minX = phone ? pl + 11 : Math.max(pl + 540, head), right = pl + pw - 11
    const top = phone ? pt + 44 : pt + 10, pillH = phone ? 30 : 26
    const ws = pairs.map((id) => m(mk.get(id)?.display ?? id, F.mono(11, 500), 0.3) + 16)
    let n = pairs.length, avail = right - minX
    if (ws.reduce((a, w) => a + w + 5, 0) > avail) { avail -= 46; let acc = 0; n = 0; while (n < ws.length && acc + ws[n] + 5 <= avail) { acc += ws[n] + 5; n++ } }
    const pills: number[][] = []
    let x = right - (n < pairs.length ? 46 : 0)
    for (let i = n - 1; i >= 0; i--) { pills.unshift([x - ws[i], top, ws[i], pillH]); x -= ws[i] + 5 }
    const more = n < pairs.length ? [pl + pw - 11 - 41, top, 41, pillH] : null
    const qr: number[][] = []
    if (phone) {
      let qx = pl + 11
      for (const qq of quarters) { const w = m(quarterLabel(qq), F.mono(10, 500)) + 14; qr.push([qx, pt + PH.head + 36, w, 28]); qx += w + 5 }
    } else {
      const compact = pw < 1200
      let qx = pl + pw - 11
      for (let i = quarters.length - 1; i >= 0; i--) {
        const w = m(quarterLabel(quarters[i]), F.mono(compact ? 10 : 11, 500)) + (compact ? 8 : 14)
        qr.unshift([qx - w, pt + KHEAD + 8, w, 23]); qx -= w + 5
      }
    }
    const foot = bank
      ? tb("LINES = THIS BANK'S OWN FORECASTS (CLICK THE ROW AGAIN FOR THE AVERAGES) · FORECASTS AS WRITTEN IN THE BANK'S TABLE")
      : tb("LINES = AVERAGE OF THE BANKS' FORECASTS PER QUARTER (CLICK A BANK FOR ITS OWN) · FORECASTS AS WRITTEN IN EACH BANK'S TABLE")
    const two = phone || m(foot, F.mono(9)) > pl + pw - cx - 30
    if (!phone) chart = [cx, pt + KHEAD + 39, pl + pw - cx, pt + ph - (pt + KHEAD + 39) - (two ? 42 : 30)]
    const rowRect = (i: number) => phone ? [pl + 1, tableTop + PH.tableHead + i * PH.row, pw - 2, PH.row] : [pl + 1, pt + KHEAD + 31 + i * KPITCH, cx - pl - 1, KPITCH]
    const close = phone ? [W - 10 - 96, 8, 96, 34] : [W - 83, 12, 68, 22]
    return { panel, chart, cx, pills, more, qr, foot, two, rowRect, close, tableTop }
  }, [W, H, phone, rows, pairs, mk, quarters, bank])

  const [flagRev, setFlagRev] = useState(0)
  const flag = (code: string) => flagImage(code, () => setFlagRev((n) => n + 1))
  const ref = useCanvas((g, w) => {
    const [pl, pt, pw, ph] = geo.panel
    g.fillStyle = map('#040302'); g.fillRect(0, 0, w, H)
    const cr = geo.close
    g.strokeStyle = hoverClose ? map('#5a5440') : map('#2b2a1d'); g.lineWidth = 1; roundRect(g, cr[0] + 0.5, cr[1] + 0.5, cr[2] - 1, cr[3] - 1, 2); g.stroke()
    text(g, tb('× CLOSE'), cr[0] + cr[2] / 2, cr[1] + cr[3] / 2, F.mono(11), hoverClose ? map('#d8d4c8') : map('#81817d'), 'center', 1.2)
    g.fillStyle = map('#0c0601'); g.fillRect(pl, pt, pw, ph)
    g.strokeStyle = map('#45412f'); g.strokeRect(pl + 0.5, pt + 0.5, pw - 1, ph - 1)
    g.strokeStyle = map('#8c7f45'); g.lineWidth = 2; g.lineCap = 'square'
    g.beginPath(); g.moveTo(pl + 4 + 8, pt + 4); g.lineTo(pl + 4, pt + 4); g.lineTo(pl + 4, pt + 4 + 8)
    g.moveTo(pl + pw - 4 - 8, pt + ph - 4); g.lineTo(pl + pw - 4, pt + ph - 4); g.lineTo(pl + pw - 4, pt + ph - 4 - 8); g.stroke()
    g.textBaseline = 'alphabetic'; g.textAlign = 'left'
    const title = tb('FX BANK FORECASTS')
    g.font = F.disp(20, 700); (g as any).letterSpacing = '0.8px'; g.fillStyle = map('#fffdf8'); g.fillText(title, pl + 11, pt + 29)
    const tw = g.measureText(title).width; (g as any).letterSpacing = '0px'
    if (!phone) { g.font = F.mono(10); (g as any).letterSpacing = '2.2px'; g.fillStyle = map('#5b5750'); g.fillText(tb('INSTITUTIONAL PRICE PROJECTIONS'), pl + 11 + tw + 12, pt + 27); (g as any).letterSpacing = '0px' }
    geo.pills.forEach((r, i) => {
      const on = pairs[i] === pair
      if (on) { g.fillStyle = map('#fcd808'); roundRect(g, r[0], r[1], r[2], r[3], 2); g.fill() }
      else { g.strokeStyle = i === hoverPill ? map('#4a4630') : map('#2b2a1d'); g.lineWidth = 1; roundRect(g, r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1, 2); g.stroke() }
      text(g, mk.get(pairs[i])?.display ?? pairs[i], r[0] + r[2] / 2, r[1] + r[3] / 2, F.mono(11, on ? 700 : 500), on ? (isDefault() ? '#0c0601' : onAccent()) : map('#98958d'), 'center', 0.3)
    })
    if (geo.more) {
      const r = geo.more
      g.strokeStyle = map('#2b2a1d'); g.lineWidth = 1; roundRect(g, r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1, 2); g.stroke()
      text(g, `+${pairs.length - geo.pills.length}`, r[0] + r[2] / 2, r[1] + r[3] / 2, F.mono(11, 500), map('#98958d'), 'center', 0.3)
    }
    g.fillStyle = map('#2d2818'); g.fillRect(pl + 1, pt + (phone ? PH.head : KHEAD), pw - 2, 1)
    const revOf = (id: string) => { let r: string | null = null; for (const x of all) if (x.bankId === id && x.revised && (!r || x.revised > r)) r = x.revised; return revLabel(r, 'MMM dd') }
    const valOf = (id: string, qq: QuarterView) => all.find((x) => x.bankId === id && x.quarter.year === qq.year && x.quarter.q === qq.q)?.value
    const bankName = (id: string) => (banks.get(id)?.legalName ?? id).split(' ')[0]
    const flagOf = (id: string) => banks.get(id)?.country ?? 'eu'
    const noteText = tb('FORECASTS READ FROM ING THINK (© ING BANK N.V., REUSE WITH ATTRIBUTION). TD, MUFG, KBC, SCOTIABANK AND COMMERZBANK PUBLISH FX TABLES TOO, BUT THEIR TERMS FORBID REUSE OR AUTOMATED ACCESS: NOT INCLUDED. QUARTER-END VALUES (EOP). LINE AVERAGES COMPUTED BY DEEPWATER.')
    const pairName = mk.get(pair)?.display ?? pair
    const drawQuarterPills = (fs: number) => geo.qr.forEach((r, i) => {
      const on = qOn[i], c = quarterColor(i)
      if (on) { g.fillStyle = c; roundRect(g, r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1, 2); g.fill() }
      else { g.strokeStyle = alpha(c, 120); g.lineWidth = 1; roundRect(g, r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1, 2); g.stroke() }
      text(g, quarterLabel(quarters[i]), r[0] + r[2] / 2, r[1] + r[3] / 2, F.mono(fs, 500), on ? inkOn(c, '#141008') : alpha(c, 170), 'center')
    })
    if (phone) {
      const chy = pt + PH.head + 20
      if (pair) g.drawImage(flag(pair.slice(0, 3)), pl + 11, chy - 7, 22, 14)
      g.font = F.sans(15, 700); g.fillStyle = map('#fffefb'); g.fillText(pairName, pl + 41, chy + 6)
      if (last != null) { const x = pl + 41 + g.measureText(pairName).width + 8; g.font = F.mono(14); g.fillStyle = map('#97938d'); g.fillText(fmtN(last, dec), x, chy + 6) }
      drawQuarterPills(10)
      wrap(g, geo.foot, F.mono(9), pw - 22).forEach((l, k) => text(g, l, pl + 11, geo.chart[1] + geo.chart[3] + 10 + k * 13, F.mono(9), map('#555149'), 'left', 0.8))
      const tl = pl + 1, w0 = 118, step = (pw - 2 - w0 - 10) / 3
      const colRight = (qi: number) => tl + w0 + step * ((qi % 3) + 1)
      const lineTop = (top: number, qi: number) => top + (qi < 3 ? 3 : 24)
      g.fillStyle = map('#2d2818'); g.fillRect(pl + 1, geo.tableTop, pw - 2, 1)
      text(g, tb('INSTITUTION'), tl + 10, geo.tableTop + 12, F.mono(9), map('#5e5a52'), 'left', 1.8)
      quarters.forEach((qq, qi) => text(g, quarterLabel(qq).toUpperCase(), colRight(qi), lineTop(geo.tableTop, qi) + 8, F.mono(10, 700), quarterTextColor(qi), 'right', 1))
      rows.forEach((id, r) => {
        const rr = geo.rowRect(r)
        if (id === bank) { g.fillStyle = map('#1b1503'); g.fillRect(rr[0], rr[1], rr[2], rr[3]); g.fillStyle = map('#fcd808'); g.fillRect(rr[0], rr[1], 2, rr[3]) }
        g.fillStyle = map('#1e1a0f'); g.fillRect(rr[0], rr[1] + rr[3], rr[2], 1)
        g.drawImage(flag(flagOf(id)), tl + 10, rr[1] + 8, 18, 12)
        text(g, bankName(id), tl + 35, rr[1] + 13, F.sans(12), map('#e0ddd8'))
        text(g, tb('REV. %1', revOf(id)), tl + 35, rr[1] + 33, F.mono(9), map('#8c8881'))
        quarters.forEach((qq, qi) => {
          const v = valOf(id, qq)
          text(g, v != null ? fmtN(v, dec) : '—', colRight(qi), lineTop(rr[1], qi) + 10, F.mono(v != null ? 13 : 12), v != null ? map('#fffdfa') : map('#5e5b53'), 'right')
        })
      })
      if (!rows.length) text(g, loaded ? tb('NO BANK FORECAST FOR THIS PAIR') : tb("LOADING THE BANKS' FORECASTS"), pl + 11, geo.rowRect(0)[1] + PH.row / 2, F.mono(10), map('#5b5750'), 'left', 2)
      const nl = wrap(g, noteText, F.mono(9), pw - 22, 1)
      nl.forEach((l, k) => text(g, l, tl + 10, pt + ph - 8 - (nl.length - k) * 13 + 6, F.mono(9), map('#4a473f'), 'left', 1))
      return
    }
    const cx = geo.cx
    g.fillStyle = map('#2a2516'); g.fillRect(cx - 1, pt + KHEAD + 1, 1, ph - KHEAD - 2)
    const tl = pl + 1, f = (cx - 1 - tl) / KTABLEW
    const narrowT = cx - 1 - tl < 640
    const colRight = (c: number) => {
      if (!narrowT) return tl + (c === 0 ? 285 : 285 + 82 * c) * f
      const w0 = 118, step = (cx - 1 - tl - w0 - 8) / 6
      return tl + w0 + step * c
    }
    const hy = pt + KHEAD + 16
    text(g, tb('INSTITUTION'), tl + 10, hy, F.mono(9), map('#5e5a52'), 'left', 1.8)
    if (!narrowT) text(g, tb('LAST REVISED'), colRight(0), hy, F.mono(9), map('#5e5a52'), 'right', 1.8)
    quarters.forEach((qq, qi) => text(g, quarterLabel(qq).toUpperCase(), colRight(qi + 1), hy, F.mono(10, 700), quarterTextColor(qi), 'right', 1))
    rows.forEach((id, r) => {
      const rr = geo.rowRect(r), cy = rr[1] + rr[3] / 2
      if (id === bank) { g.fillStyle = map('#1b1503'); g.fillRect(rr[0], rr[1], rr[2], rr[3]); g.fillStyle = map('#fcd808'); g.fillRect(rr[0], rr[1], 2, rr[3]) }
      g.fillStyle = map('#1e1a0f'); g.fillRect(rr[0], rr[1] + rr[3], rr[2], 1)
      g.drawImage(flag(flagOf(id)), tl + 10, cy - 6, 18, 12)
      if (narrowT) {
        text(g, bankName(id), tl + 35, rr[1] + 11, F.sans(12), map('#e0ddd8'))
        text(g, tb('REV. %1', revOf(id)), tl + 35, rr[1] + 24.5, F.mono(9), map('#8c8881'))
      } else {
        text(g, bankName(id), tl + 35, cy, F.sans(12), map('#e0ddd8'))
        text(g, revOf(id), colRight(0), cy, F.mono(12), map('#8c8881'), 'right')
      }
      quarters.forEach((qq, qi) => {
        const v = valOf(id, qq)
        text(g, v != null ? fmtN(v, dec) : '—', colRight(qi + 1), cy, F.mono(v != null ? 13 : 12), v != null ? map('#fffdfa') : map('#5e5b53'), 'right')
      })
    })
    if (!rows.length) text(g, loaded ? tb('NO BANK FORECAST FOR THIS PAIR') : tb("LOADING THE BANKS' FORECASTS"), tl + 10, geo.rowRect(0)[1] + KPITCH / 2, F.mono(10), map('#5b5750'), 'left', 2)
    const nl = wrap(g, noteText, F.mono(9), cx - tl - 20, 1)
    nl.forEach((l, k) => text(g, l, tl + 10, pt + ph - 8 - (nl.length - k) * 13 + 6, F.mono(9), map('#4a473f'), 'left', 1))
    const chy = pt + KHEAD + 20
    if (pair) g.drawImage(flag(pair.slice(0, 3)), cx + 11, chy - 6, 22, 14)
    g.textBaseline = 'alphabetic'; g.font = F.sans(15, 700); g.fillStyle = map('#fffefb'); g.fillText(pairName, cx + 41, chy + 6)
    if (last != null) {
      const px = cx + 41 + g.measureText(pairName).width + 8, ls = fmtN(last, dec)
      g.font = F.mono(14)
      if (w >= 1024 || !geo.qr.length || px + g.measureText(ls).width + 6 < geo.qr[0][0]) { g.fillStyle = map('#97938d'); g.fillText(ls, px, chy + 6) }
    }
    drawQuarterPills(pw < 1200 ? 10 : 11)
    const fw = pl + pw - cx - 30
    const fl = geo.two ? wrap(g, geo.foot, F.mono(9), fw, 0.8).slice(0, 2) : [geo.foot]
    fl.forEach((l, k) => {
      const sp = Math.max(0, Math.min(0.8, (fw - measure(g, l, F.mono(9))) / Math.max(1, l.length)))   // fits on its line
      text(g, l, cx + 10, pt + ph - (geo.two ? 38 : 26) + 8 + (geo.two ? k * 14 + (fl.length === 1 ? 7 : 0) : 0), F.mono(9), map('#555149'), 'left', sp)
    })
  }, [geo, pairs, pair, bank, quarters, qOn, rows, all, loaded, mk, last, hoverClose, hoverPill, flagRev, banks, H])
  const hit = (r: number[] | null, x: number, y: number) => !!r && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
  const pos = (e: React.MouseEvent) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
  return (
    <div style={{ position: 'absolute', inset: 0, zIndex: 20 }}>
      <canvas ref={ref} className="pk-canvas"
        onMouseMove={(e) => {
          const [x, y] = pos(e)
          setHoverClose(hit(geo.close, x, y)); setHoverPill(geo.pills.findIndex((r) => hit(r, x, y)))
          const hand = hit(geo.close, x, y) || geo.pills.some((r) => hit(r, x, y)) || hit(geo.more, x, y) || geo.qr.some((r) => hit(r, x, y)) || rows.some((_, i) => hit(geo.rowRect(i), x, y))
          e.currentTarget.style.cursor = hand ? 'pointer' : 'default'
        }}
        onClick={(e) => {
          const [x, y] = pos(e)
          if (hit(geo.close, x, y)) { onClose(); return }
          const pi = geo.pills.findIndex((r) => hit(r, x, y))
          if (pi >= 0) { setPair(pairs[pi]); setBank(''); return }
          if (hit(geo.more, x, y)) { const r = e.currentTarget.getBoundingClientRect(); setMenu({ x: r.left + geo.more![0], y: r.top + geo.more![1] + geo.more![3] + 2 }); return }
          const qi = geo.qr.findIndex((r) => hit(r, x, y))
          if (qi >= 0) { setQOn((o) => o.map((v, i) => (i === qi ? !v : v))); return }
          const ri = rows.findIndex((_, i) => hit(geo.rowRect(i), x, y))
          if (ri >= 0) setBank((b) => (b === rows[ri] ? '' : rows[ri]))
        }} />
      <div style={{ position: 'absolute', left: geo.chart[0], top: geo.chart[1], width: geo.chart[2], height: geo.chart[3], pointerEvents: 'none' }}>
        <ForecastChart series={series} lines={lines} last={last} dec={dec} progress={progress} msg={msg} />
      </div>
      {menu ? <PopupMenu x={menu.x} y={menu.y} onClose={() => setMenu(null)} items={pairs.slice(geo.pills.length).map((id, k) => ({
        label: mk.get(id)?.display ?? id,
        onPick: () => {
          const i = geo.pills.length + k, slot = Math.max(0, geo.pills.length - 1)
          const np = [...pairs]; const [x] = np.splice(i, 1); np.splice(slot, 0, x)
          setPairs(np); setPair(np[slot]); setBank('')
        },
      }))} /> : null}
    </div>
  )
}
