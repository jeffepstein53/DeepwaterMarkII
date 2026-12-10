// Instrument detail modal of Retail Sentiment (port of the Qt app's RetailModal): average retail entries, candles
// (Yahoo Finance), 3D long/short pie, statistics (Myfxbook figures + values computed by Deepwater from the live quote),
// history charts from the app's own recordings, CFTC open interest of the matching contract, a generated narrative.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { call } from '../../../core/ipc'
import { useQuotes, instruments, type Instrument } from '../../../core/quotes'
import { useInterval } from '../../../core/page'
import { map, alpha, isDefault } from '../../../core/theme'
import { num, signedNum, pct, compact, whole } from '../../../core/format'
import { t } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { cot, retail, statusOf, type CotHistory, type RetailPoint, type RetailState } from '../../../api/positioning'
import type { Bar, Series } from '../../../api/analytics'
import { F, text, measure, wrap, roundRect, pie3D, pieLabelPoint, statusBadge, pieInk } from '../kit/draw'
import { CandleChart } from '../kit/CandleChart'
import { dmHm, tpn } from './RetailSentimentPage'

const tp = (s: string, ...a: unknown[]) => t('positioning', s, ...a)
const CY = '#3cd6e6', RD = '#e65f62', PANEL_BG = '#0a0c0c', PANEL_BD = '#1f2222'
function decimalsFor(sym: string, v: number | null | undefined) {
  const s = sym.toUpperCase()
  if (s.includes('JPY')) return 3
  if (s.startsWith('XAU') || s.startsWith('BTC') || s.startsWith('ETH')) return 2
  if (s.startsWith('XAG')) return 3
  if (v != null && v > 20) return 2
  return 5
}
const NAMES: Record<string, string> = { EUR: 'Euro', USD: 'U.S. Dollar', GBP: 'British Pound', JPY: 'Japanese Yen', CHF: 'Swiss Franc', CAD: 'Canadian Dollar', AUD: 'Australian Dollar',
  NZD: 'New Zealand Dollar', XAU: 'Gold', XAG: 'Silver', BTC: 'Bitcoin', ETH: 'Ethereum', LTC: 'Litecoin', XRP: 'XRP' }
function fullName(sym: string) {
  const a = NAMES[sym.slice(0, 3)], b = NAMES[sym.slice(3)]
  return sym.length === 6 && a && b ? `${tp(a)} / ${tp(b)}` : sym
}
const RANGES: [string, string, number][] = [['1h', '1mo', 5], ['1h', '1mo', 14], ['1h', '1mo', 31], ['1d', '3mo', 0], ['1d', '6mo', 0], ['1d', '1y', 0]]
const RANGE_LABELS = () => [tp('5D'), tp('2W'), tp('1M'), tp('3M'), tp('6M'), tp('1Y')]
const FOOT = () => tp('Long / short %, volumes, positions and average entries: Myfxbook community outlook (volume-weighted). Price vs Entry compares the average entry price for that side to the current live quote — a real calculation by this app, not a broker-reported figure, and only as accurate as the underlying average-entry data. Open Interest is the real CFTC futures figure for the matching standalone currency contract, not a retail-CFD metric — retail CFD positions have no open interest of their own. History charts are this app\'s own recordings of the Myfxbook answers.')

export function RetailModal({ symbol, st, onClose, hookAt }: { symbol: string; st: RetailState; onClose: () => void; hookAt: { x: number; y: number; scroll: number } | null }) {
  const s = st.symbols.find((x) => x.name === symbol)!
  const [ins, setIns] = useState<Instrument | null | undefined>()
  useEffect(() => { let live = true; instruments().then((l) => { if (live) setIns(l.find((i) => i.symbol === symbol) ?? null) }).catch(() => { if (live) setIns(null) }); return () => { live = false } }, [symbol])
  const q = useQuotes(ins ? [symbol] : [])
  const [hist, setHist] = useState<RetailPoint[]>([])
  useEffect(() => { let live = true; retail.history(symbol).then((h) => { if (live) setHist(h) }).catch(() => {}); return () => { live = false } }, [symbol, st.time])
  const [cotH, setCotH] = useState<CotHistory | null>(null)
  const [cotMsg, setCotMsg] = useState('')
  const [cotLoading, setCotLoading] = useState(false)
  useEffect(() => {
    // the symbol can change in place: the last one's contract is cleared, and its answers still in flight dropped
    let live = true
    setCotH(null); setCotMsg(''); setCotLoading(false)
    cot.marketForSymbol(symbol).then((mk) => {
      if (!live) return
      if (!mk) { setCotMsg(tp('No standalone CFTC futures contract matches %1 (open interest exists for the pairs against the USD, gold, silver and bitcoin).', s.display)); return }
      setCotLoading(true)
      cot.history(mk.id).then((h) => { if (!live) return; setCotLoading(false); if (h.error || !h.weeks.length) setCotMsg(tp('CFTC unavailable: %1', h.error)); else setCotH(h) })
        .catch((e) => { if (live) { setCotLoading(false); setCotMsg(tp('CFTC unavailable: %1', String(e))) } })
    }).catch(() => {})
    return () => { live = false }
  }, [symbol])
  const [range, setRange] = useState(1)
  const [series, setSeries] = useState<Series | null>(null)
  const [chartLoading, setChartLoading] = useState(true)
  const [chartMsg, setChartMsg] = useState('')
  const req = useRef(0)
  useEffect(() => {
    if (ins === undefined) return
    if (!ins) { setChartMsg(tp('No price feed for %1', symbol)); setChartLoading(false); return }
    const [iv, rg] = RANGES[range]
    const n = ++req.current, asked = Date.now()
    setChartLoading(true)
    call<Series>('candles.get', { symbol, interval: iv, range: rg }).then((ser) => {
      // a cached answer arrives at once: keep the skeleton ≈0.5 s, as the reference shows while its chart loads
      setTimeout(() => { if (n !== req.current) return; setSeries(ser); setChartLoading(false); setChartMsg(ser.bars.length ? '' : tp('Yahoo Finance: %1', ser.error)) }, Math.max(0, 500 - (Date.now() - asked)))
    }).catch((e) => { setChartLoading(false); setChartMsg(String(e)) })
  }, [ins, range, symbol])
  const [iv, , days] = RANGES[range]
  const bars = useMemo<Bar[]>(() => {
    const b = (series?.bars ?? []).map((x) => ({ ...x }))
    if (iv === '1d' && ins?.category === 'Forex') for (let i = 1; i < b.length; i++) { b[i].o = b[i - 1].c; b[i].h = Math.max(b[i].h, b[i].o); b[i].l = Math.min(b[i].l, b[i].o) }
    return b
  }, [series, iv, ins])
  const visible = useMemo(() => {
    if (days <= 0 || !bars.length) return 0
    const from = bars[bars.length - 1].t - days * 86400
    return bars.filter((b) => b.t >= from).length
  }, [bars, days])
  const live = q.get(symbol)?.price ?? null
  const last = live ?? (bars.length ? bars[bars.length - 1].c : null)
  const lastFromCandle = live == null && last != null
  const dec = decimalsFor(symbol, s.avgLong)
  const [clock, setClock] = useState('')
  useInterval(() => {
    const now = new Date(), off = -now.getTimezoneOffset() / 60, p = (n: number) => String(n).padStart(2, '0')
    setClock(`${p(now.getHours())}:${p(now.getMinutes())}:${p(now.getSeconds())} UTC${off >= 0 ? '+' : '-'}${Math.abs(Math.trunc(off))}`)
  }, 1000, true)
  // draw-in of the history bars (0.5 s)
  const [prog, setProg] = useState(0)
  useEffect(() => { const t0 = performance.now(); let raf = 0; const step = () => { const k = Math.min(1, (performance.now() - t0) / 500); setProg(k); if (k < 1) raf = requestAnimationFrame(step) }; raf = requestAnimationFrame(step); return () => cancelAnimationFrame(raf) }, [symbol])
  useEffect(() => { const k = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }; window.addEventListener('keydown', k); return () => window.removeEventListener('keydown', k) }, [onClose])

  const rootRef = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  useEffect(() => {
    const el = rootRef.current; if (!el) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight })); ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const scrollRef = useRef<HTMLDivElement>(null)
  useEffect(() => { if (hookAt?.scroll && scrollRef.current) setTimeout(() => { scrollRef.current!.scrollTop = hookAt.scroll }, 3500) }, [hookAt])
  // box: 14 px margin, capped at 2200 px wide
  let bx = 14, bw = size.w - 28
  if (bw > 2200) { bx = (size.w - 2200) / 2; bw = 2200 }
  const bh = size.h - 28
  const BW = bw - 2
  const phone = BW < 640
  const chartH = Math.min(900, Math.max(673, bh - 49 - 216))
  const chartTop = phone ? 72 : 40
  const PCH = 400, PHIST = 300
  const rc = phone ? { x: 12, y: chartTop + PCH + 12, w: BW - 24, h: 288 + 13 + 402 } : { x: BW - 12 - 407, y: 10, w: 407, h: chartH + 30 }
  const hist1 = phone ? rc.y + rc.h + 12 : 40 + chartH + 12
  const hist2 = phone ? hist1 + 2 * (PHIST + 10) : hist1 + 396
  const narrY = phone ? hist2 + 2 * (PHIST + 10) : hist2 + 396
  const narrative = useMemo(() => {
    const stt = statusOf(s.longPct)
    const state = stt === 'CrowdedLong' ? tp('crowded long') : stt === 'LeaningLong' ? tp('leaning long') : stt === 'CrowdedShort' ? tp('crowded short') : stt === 'LeaningShort' ? tp('leaning short') : tp('balanced')
    let tx = tp('%1 is %2 — %3% long vs %4% short across %5 open positions.', s.display, state, whole(s.longPct), whole(s.shortPct), num(s.totalPositions, 0))
    if (last != null && s.avgLong != null && s.avgShort != null) {
      const lp = ((last - s.avgLong) / s.avgLong) * 100, sp = ((s.avgShort - last) / s.avgShort) * 100
      const ud = (v: number) => (v >= 0 ? tp('up %1%', num(Math.abs(v), 2)) : tp('down %1%', num(Math.abs(v), 2)))
      const sentence = lp >= 0 && sp >= 0 ? tp('The average long entry (%1) is currently %2, while the average short entry (%3) is %4 — both sides are ahead of their own average entry.')
        : lp < 0 && sp < 0 ? tp('The average long entry (%1) is currently %2, while the average short entry (%3) is %4 — both sides show a mixed real result versus their own average entry.')
          : lp >= 0 ? tp('The average long entry (%1) is currently %2, while the average short entry (%3) is %4 — longs are ahead and shorts behind their own average entry.')
            : tp('The average long entry (%1) is currently %2, while the average short entry (%3) is %4 — shorts are ahead and longs behind their own average entry.')
      tx += ' ' + sentence.replace('%1', num(s.avgLong, dec, false)).replace('%2', ud(lp)).replace('%3', num(s.avgShort, dec, false)).replace('%4', ud(sp))
    }
    if (hist.length >= 2) {
      const d = (s.longPct ?? 0) - (hist[0].symbol.longPct ?? 0), since = dmHm(hist[0].time), pts = Math.round(Math.abs(d))
      if (pts === 0) tx += ' ' + tp("Long exposure is unchanged since this app's first snapshot (%1).", since)
      else if (d > 0) tx += ' ' + tpn("Long exposure has increased %n point(s) since this app's first snapshot (%1).", pts, since)
      else tx += ' ' + tpn("Long exposure has decreased %n point(s) since this app's first snapshot (%1).", pts, since)
    } else tx += ' ' + tp('Changes over time will appear as the app records more snapshots.')
    return tx
  }, [s, last, hist, dec])
  const measureCtx = useMemo(() => document.createElement('canvas').getContext('2d')!, [])
  const narrLines = wrap(measureCtx, narrative, F.cond(14, 500), Math.min(BW - 24 - 32, 1560))
  const narrH = Math.max(83, narrLines.length * 18 + 20)
  const footLines = wrap(measureCtx, FOOT(), F.cond(12, 500), Math.min(BW - 28, 1560))
  const footH = Math.max(44, footLines.length * 15 + 4)
  const bodyH = narrY + narrH + 9 + footH + 12

  const body = useCanvas((g, W) => {
    // chips
    {
      let x = 12, cy = 22
      const f = F.mono(12)
      const chip = (str: string, c: string, border: boolean) => {
        const w = measure(g, str, f) + (border ? 14 : 4)
        if (border) { g.strokeStyle = alpha(c, 150); g.lineWidth = 1; roundRect(g, x + 0.5, cy - 10.5, w - 1, 21, 2); g.stroke() }
        text(g, str, x + w / 2, cy, f, c, 'center'); x += w + 7
      }
      const lastV = last != null ? num(last, dec, false) : '—'
      const lastS = lastFromCandle ? tp('Last %1 (last 1h close)', lastV) : tp('Last %1', lastV)
      let a = tp('Avg retail LONG entry %1', num(s.avgLong, dec, false)), b = tp('Avg retail SHORT entry %1', num(s.avgShort, dec, false))
      const avail = phone ? W - 24 - 18 + measure(g, lastS, f) : W - 12 - 407 - 23 - 12
      if (measure(g, a + b + lastS, f) + 3 * 7 + 32 > avail) { a = tp('Avg LONG %1', num(s.avgLong, dec, false)); b = tp('Avg SHORT %1', num(s.avgShort, dec, false)) }
      chip(a, map(CY), true); chip(b, map(RD), true)
      if (phone) { x = 12; cy += 30 }
      chip(lastS, map('#767572'), false)
      g.fillStyle = map('#232420'); g.fillRect(0, chartTop - 2, phone ? W : W - 12 - 407 - 11, 1)
    }
    const ex = phone ? 0 : chartH - 673
    const k = 1 + Math.min(0.3, (ex / 288) * 0.6)
    {
      const r = { x: rc.x, y: rc.y, w: rc.w, h: 288 + ex }
      g.strokeStyle = map(PANEL_BD); g.fillStyle = map(PANEL_BG); g.lineWidth = 1; roundRect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke()
      text(g, tp('LONG / SHORT DISTRIBUTION'), r.x + r.w / 2, r.y + 21, F.mono(9, 700), map('#747471'), 'center', 1.6)
      const cx = r.x + r.w / 2, cy = r.y + 139 + ex / 2, rx = 118 * k, ry = 74 * k
      {
        g.save(); g.translate(cx, cy + 30); g.scale(1, 0.45)
        const gr = g.createRadialGradient(0, 0, 0, 0, 0, 150); gr.addColorStop(0, alpha(map('#14c0d0'), 40)); gr.addColorStop(1, 'rgba(0,0,0,0)')
        g.fillStyle = gr; g.beginPath(); g.arc(0, 0, 150, 0, 7); g.fill(); g.restore()
      }
      pie3D(g, cx, cy, rx, ry, 15 * k, s.longPct, 0, 0.6)
      const label = (lng: boolean) => {
        const share = lng ? s.longPct : s.shortPct
        if (share == null || share < 4) return
        const [px, py] = pieLabelPoint(cx, cy, rx, ry, s.longPct ?? 0, lng, share < 25 ? 0.7 : 0.5)
        for (let q = 0; q < 6; q++) text(g, `${whole(share)}%`, px + Math.cos(q) * 1.5, py - 8 + Math.sin(q) * 1.5, F.mono(22, 700), 'rgba(0,0,0,0.16)', 'center')
        text(g, `${whole(share)}%`, px, py - 8, F.mono(22, 700), pieInk(), 'center')
        text(g, lng ? tp('LONG') : tp('SHORT'), px, py + 10, F.mono(11, 700), pieInk(), 'center')
      }
      label(false); label(true)
      const lf = F.cond(12, 500), a = tp('Long %1%', whole(s.longPct)), b = tp('Short %1%', whole(s.shortPct))
      const tw = 10 + measure(g, a, lf) + 18 + 10 + measure(g, b, lf)
      let x = cx - tw / 2
      const y = r.y + r.h - 23
      g.fillStyle = map(CY); g.beginPath(); g.arc(x + 3, y, 3, 0, 7); g.fill(); text(g, a, x + 10, y, lf, map('#688e92'))
      x += 10 + measure(g, a, lf) + 18
      g.fillStyle = map(RD); g.beginPath(); g.arc(x + 3, y, 3, 0, 7); g.fill(); text(g, b, x + 10, y, lf, map('#8a5a5a'))
    }
    {
      const r = { x: rc.x, y: rc.y + 301 + ex, w: rc.w, h: 402 }
      g.strokeStyle = map(PANEL_BD); g.fillStyle = map(PANEL_BG); roundRect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke()
      text(g, tp('RETAIL POSITIONING STATISTICS'), r.x + 11, r.y + 17, F.mono(9, 500), map('#757772'), 'left', 1)
      const lpe = last != null && s.avgLong != null ? last - s.avgLong : null, spe = last != null && s.avgShort != null ? s.avgShort - last : null
      const w = map('#f5f5f4')
      const rows: [string, string, string, boolean][] = [
        [tp('Long Positions'), num(s.longPositions, 0), map(CY), false], [tp('Short Positions'), num(s.shortPositions, 0), map(RD), false],
        [tp('Total Positions'), num(s.totalPositions, 0), w, false], [tp('Average Long Price'), num(s.avgLong, dec, false), map(CY), false],
        [tp('Average Short Price'), num(s.avgShort, dec, false), map(RD), false],
        [tp('Long Position Ratio'), `${whole(s.longPct)}%`, map(CY), false], [tp('Short Position Ratio'), `${whole(s.shortPct)}%`, map(RD), false],
        [tp('Long Volume'), num(s.longVolume, 1) + ' lots', map(CY), false], [tp('Short Volume'), num(s.shortVolume, 1) + ' lots', map(RD), false],
        [tp('Long Price vs Entry'), signedNum(lpe, dec), map(CY), true], [tp('Short Price vs Entry'), signedNum(spe, dec), map(RD), true],
        [tp('Long Est. avg P&L'), pct(lpe != null ? (lpe / s.avgLong!) * 100 : null, 2), map(CY), true], [tp('Short Est. avg P&L'), pct(spe != null ? (spe / s.avgShort!) * 100 : null, 2), map(RD), true]]
      let y = r.y + 32
      rows.forEach(([l, v, c, computed], i) => {
        if (i === 9) y += 14
        g.fillStyle = map('#21211e'); g.fillRect(r.x + 11, y + 25.7, r.w - 22, 1)
        text(g, l, r.x + 11, y + 13.35, F.cond(12, 500), computed && isDefault() ? map('#3b3b3a') : map('#575957'))
        text(g, v, r.x + r.w - 11, y + 13.35, F.mono(12, 600), c, 'right')
        y += 26.7
      })
    }
    // history rows
    const lw = (W - 24 - 10) / 2
    let h1l = [12, hist1, lw, 385], h1r = [12 + lw + 10, hist1, W - 24 - lw - 10, 385], h2l = [12, hist2, lw, 384], h2r = [h1r[0], hist2, h1r[2], 384]
    if (phone) { const st2 = PHIST + 10; h1l = [12, hist1, W - 24, PHIST]; h1r = [12, hist1 + st2, W - 24, PHIST]; h2l = [12, hist1 + 2 * st2, W - 24, PHIST]; h2r = [12, hist1 + 3 * st2, W - 24, PHIST] }
    for (const r of [h1l, h1r, h2l, h2r]) { g.strokeStyle = map('#232217'); g.fillStyle = map('#140f05'); g.fillRect(r[0], r[1], r[2], r[3]); g.strokeRect(r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1) }
    const small = (r: number[], s2: string) => text(g, s2, r[0] + 10, r[1] + 16, F.mono(9, 500), map('#605c55'), 'left', 1)
    small(h1l, tp('LONG / SHORT HISTORY')); small(h2l, tp('VOLUME')); small(h2r, tp('POSITION'))
    small(h1r, tp('OPEN INTEREST — %1', cotH ? cotH.market.shortName : 'CFTC'))
    const note = (r: number[], s2: string) => text(g, s2, r[0] + r[2] - 10, r[1] + 16, F.cond(11, 500), map('#454137'), 'right')
    note(h1r, tp('CFTC, weekly')); note(h2l, tp('each side indexed to its own range')); note(h2r, tp('each side indexed to its own range')); note(h1l, tp('Deepwater recordings of Myfxbook'))
    const n = hist.length
    if (n < 2) {
      const tt = n ? tpn('History is recorded by Deepwater from each Myfxbook answer (every 30 minutes while the app runs).\n%n snapshot(s) so far since %1.', n, dmHm(hist[0].time))
        : tp('History is recorded by Deepwater from each Myfxbook answer (every 30 minutes while the app runs).\nNo snapshot so far.')
      for (const r of [h1l, h2l, h2r]) {
        const ls = wrap(g, tt, F.mono(10), r[2] - 60)
        ls.forEach((l, k2) => text(g, l, r[0] + r[2] / 2, r[1] + 30 + (r[3] - 40) / 2 - (ls.length * 14) / 2 + 7 + k2 * 14, F.mono(10), map('#6e6a5e'), 'center'))
      }
    } else {
      const show = Math.min(n, 150), hs = hist.slice(n - show)
      {
        const pl = { x: h1l[0] + 10, y: h1l[1] + 34, w: h1l[2] - 20, h: h1l[3] - 46 }, pb = pl.y + pl.h, bw2 = pl.w / show, upto = Math.ceil(show * prog), grow = Math.min(1, prog * 1.4)
        for (let i = 0; i < upto; i++) {
          const L = hs[i].symbol.longPct
          if (L == null) continue
          const x = pl.x + i * bw2, w2 = Math.max(1, bw2 * 0.55), ly = pb - (pl.h * L) / 100 * grow, top = pb - pl.h * grow
          const gr = g.createLinearGradient(0, ly, 0, pb); gr.addColorStop(0, map('#75ceda')); gr.addColorStop(1, map('#2e7e86'))
          g.fillStyle = gr; g.fillRect(x, ly, w2, pb - ly); g.fillStyle = map('#ac6765'); g.fillRect(x, top, w2, ly - top)
        }
        g.strokeStyle = alpha(map('#70b8b4'), 170); g.setLineDash([4, 4]); g.beginPath(); g.moveTo(pl.x, pl.y + pl.h / 2); g.lineTo(pl.x + pl.w, pl.y + pl.h / 2); g.stroke(); g.setLineDash([])
      }
      const diverging = (r: number[], volume: boolean) => {
        const pl = { x: r[0] + 10, y: r[1] + 34, w: r[2] - 20, h: r[3] - 48 }, mid = pl.y + pl.h / 2, half = pl.h / 2 - 4, bw2 = pl.w / show
        const lv = (p: RetailPoint) => (volume ? p.symbol.longVolume : p.symbol.longPositions) ?? NaN, sv = (p: RetailPoint) => (volume ? p.symbol.shortVolume : p.symbol.shortPositions) ?? NaN
        let lmin = Infinity, lmax = -Infinity, smin = Infinity, smax = -Infinity
        for (const p of hs) { lmin = Math.min(lmin, lv(p)); lmax = Math.max(lmax, lv(p)); smin = Math.min(smin, sv(p)); smax = Math.max(smax, sv(p)) }
        const upto = Math.ceil(show * prog), gk = Math.min(1, prog * 1.4)
        for (let i = 0; i < upto; i++) {
          const x = pl.x + i * bw2, w2 = Math.max(1, bw2 * 0.55)
          const a = lmax > lmin ? (lv(hs[i]) - lmin) / (lmax - lmin) : 0.5, b = smax > smin ? (sv(hs[i]) - smin) / (smax - smin) : 0.5
          const ha = (4 + (half - 4) * a) * gk, hb = (4 + (half - 4) * b) * gk
          const gu = g.createLinearGradient(0, mid - ha, 0, mid); gu.addColorStop(0, map('#73c2cb')); gu.addColorStop(1, map('#2a7a84')); g.fillStyle = gu; g.fillRect(x, mid - ha, w2, ha)
          const gd = g.createLinearGradient(0, mid, 0, mid + hb); gd.addColorStop(0, map('#7a3e3c')); gd.addColorStop(1, map('#b46e6a')); g.fillStyle = gd; g.fillRect(x, mid, w2, hb)
        }
      }
      diverging(h2l, true); diverging(h2r, false)
    }
    {
      const pl = { x: h1r[0] + 10, y: h1r[1] + 30, w: h1r[2] - 20, h: h1r[3] - 40 }, pb = pl.y + pl.h
      if (cotH) {
        const ws = cotH.weeks.slice(Math.max(0, cotH.weeks.length - 26))
        let lo = Infinity, hi = -Infinity
        for (const w2 of ws) { lo = Math.min(lo, w2.oi ?? Infinity); hi = Math.max(hi, w2.oi ?? -Infinity) }
        const slot = pl.w / ws.length, bw2 = slot * 0.78
        ws.forEach((w2, i) => {
          const tt = hi > lo ? ((w2.oi ?? lo) - lo) / (hi - lo) : 0.5, hh = pl.h * (0.08 + 0.92 * tt) * Math.min(1, prog * 1.2)
          const gr = g.createLinearGradient(0, pb - pl.h, 0, pb); gr.addColorStop(0, map('#f8d910')); gr.addColorStop(0.6, map('#cbab0e')); gr.addColorStop(1, map('#6c580c'))
          g.fillStyle = gr; roundRect(g, pl.x + i * slot + (slot - bw2) / 2, pb - hh, bw2, hh, 1); g.fill()
        })
        text(g, tp('%1 – %2 contracts · %3', compact(lo, 1), compact(hi, 1), ws[ws.length - 1].date), pl.x + pl.w, pl.y + 1, F.mono(9), map('#5a5548'), 'right')
      } else text(g, cotLoading ? tp('Loading CFTC open interest…') : cotMsg, pl.x + pl.w / 2, pl.y + pl.h / 2, F.mono(10), map('#6e6a5e'), 'center')
    }
    {
      const r = [12, narrY, W - 24, narrH]
      g.strokeStyle = map('#473f1e'); g.fillStyle = map('#2e2808'); roundRect(g, r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1, 2); g.fill(); g.stroke()
      const y0 = r[1] + r[3] / 2 - (narrLines.length * 18) / 2 + 9
      narrLines.forEach((l, k2) => text(g, l, r[0] + 16, y0 + k2 * 18, F.cond(14, 500), map('#938c6e')))
    }
    footLines.forEach((l, k2) => text(g, l, 14, narrY + narrH + 9 + 7.5 + k2 * 15, F.cond(12, 500), map('#585b5a')))
  }, [s, last, lastFromCandle, dec, hist, cotH, cotMsg, cotLoading, prog, chartH, narrLines.join('\n'), footLines.join('\n'), phone, BW])
  const header = useCanvas((g, W, H) => {
    g.fillStyle = map('#1a1e1d'); g.fillRect(0, H - 1, W, 1)
    g.textBaseline = 'alphabetic'; g.textAlign = 'left'
    g.font = F.disp(20, 700); (g as any).letterSpacing = '0.5px'; g.fillStyle = map('#f5f2eb'); g.fillText(s.display, 16, H / 2 + 7)
    let x = 16 + g.measureText(s.display).width + 12; (g as any).letterSpacing = '0px'
    const nm = fullName(symbol)
    const nw = measure(g, nm, F.cond(14, 500)) + 14
    const bwid = statusBadge(g, -1000, H / 2, statusOf(s.longPct), 17)
    if (x + nw + bwid <= W - 46 || W >= 640) { g.font = F.cond(14, 500); g.fillStyle = map('#6c6e6c'); g.fillText(nm, x, H / 2 + 5); x += nw }
    statusBadge(g, x + bwid, H / 2, statusOf(s.longPct), 17)
  }, [s, symbol])
  const [closeHover, setCloseHover] = useState(false)
  const ranges = RANGE_LABELS()
  const chartW = phone ? BW - 24 : BW - 12 - 407 - 12 - 11
  const ch = phone ? PCH : chartH
  return (
    <div ref={rootRef} style={{ position: 'absolute', inset: 0, zIndex: 30, background: map('#020200') }} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      {(
        <div style={{ position: 'absolute', left: bx, top: 14, width: Math.max(0, bw), height: Math.max(0, bh), background: map('#020506'), border: `1px solid ${map('#202420')}`, boxSizing: 'border-box' }}>
          <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 2, background: `linear-gradient(90deg, ${map('#609ca3')}, ${map('#3a6e6f')}, ${map('#1d241b')})` }} />
          <div style={{ position: 'absolute', left: 0, top: 3, width: BW, height: 44 }}>
            <canvas ref={header} className="pk-canvas" />
            <button onClick={onClose} onMouseEnter={() => setCloseHover(true)} onMouseLeave={() => setCloseHover(false)}
              style={{ position: 'absolute', right: 8, top: 4, width: 32, height: 32, border: 0, background: 'none', cursor: 'pointer', color: closeHover ? map('#e8e3da') : map('#7d7c79') }}>
              <svg width="12" height="12" viewBox="0 0 12 12"><path d="M1 1L11 11M1 11L11 1" stroke="currentColor" strokeWidth="1.3" /></svg>
            </button>
          </div>
          <div ref={scrollRef} className="pk-scroll" style={{ position: 'absolute', left: 0, top: 48, width: BW, bottom: 0 }}>
            <div style={{ position: 'relative', height: bodyH }}>
              <canvas ref={body} className="pk-canvas" style={{ position: 'absolute', inset: 0 }} />
              <Tip text={tp('Computed by Deepwater from Myfxbook\'s average entry prices and the live quote (Yahoo Finance) — not a broker figure.')}>
                <div style={{ position: 'absolute', left: rc.x, top: rc.y + 301 + (phone ? 0 : chartH - 673) + 270, width: rc.w, height: 132 }} />
              </Tip>
              <div style={{ position: 'absolute', left: 12, top: chartTop, width: chartW, height: ch, background: map('#0a0a0a') }}>
                <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: 40, background: map('#000000'), borderBottom: `1px solid ${map('#1d1e22')}`, display: 'flex', alignItems: 'center', gap: 12, padding: '0 14px 0 8px' }}>
                  <span style={{ width: 32, height: 28, borderRadius: 4, background: map('#2a2e39'), display: 'inline-flex', alignItems: 'center', justifyContent: 'center' }}>
                    <svg width="16" height="16" viewBox="0 0 16 16"><path d="M5 3V13M11 3V13" stroke={map('#d1d4dc')} strokeWidth="1.2" /><rect x="2.5" y="6" width="5" height="5" fill="none" stroke={map('#d1d4dc')} strokeWidth="1.2" /><rect x="8.5" y="5" width="5" height="6" fill={map('#d1d4dc')} /></svg>
                  </span>
                  <span style={{ font: '500 13px var(--sans)', color: map('#c2c4cc'), whiteSpace: 'nowrap' }}>{tp('Candles · 1h · Yahoo Finance (delayed)')}</span>
                  {chartW > 420 ? <span style={{ marginLeft: 'auto', font: '11px var(--sans)', color: map('#5d6068') }}>{tp('Deepwater chart')}</span> : null}
                </div>
                <div style={{ position: 'absolute', left: 1, right: 1, top: 41, bottom: 41 }}>
                  <CandleChart bars={bars} decimals={decimalsFor(symbol, bars.length ? bars[bars.length - 1].c : null)} intraday={iv !== '1d'} timezone={series?.timezone} visible={visible}
                    kind="modal" loading={chartLoading} message={chartMsg} title={`${fullName(symbol)} · ${iv} · Yahoo Finance`} shortTitle={`${s.display} · ${iv}`}
                    hover={hookAt && hookAt.x >= 0 ? { x: hookAt.x - bx - 1 - 12 - 1, y: hookAt.y - 36 - 14 - 48 - chartTop - 41 } : null} />
                </div>
                <div style={{ position: 'absolute', left: 0, right: 0, bottom: 0, height: 40, background: map('#000000'), borderTop: `1px solid ${map('#1d1e22')}`, display: 'flex', alignItems: 'center', padding: '0 14px' }}>
                  {ranges.map((r, i) => (
                    <button key={i} onClick={() => setRange(i)} style={{ width: 34, height: 22, marginRight: 4, border: 0, borderRadius: 3, cursor: 'pointer', font: '600 13px var(--sans)',
                      background: i === range ? map('#2a2e39') : 'transparent', color: i === range ? map('#f0f3fa') : map('#bec2c6') }}>{r}</button>
                  ))}
                  <span style={{ marginLeft: 'auto', font: '500 13px var(--sans)', color: map('#d1d4dc') }}>{clock}</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
