// Candlestick chart (port of the Qt app's src/pages/positioning/CandleChart): right price axis, time axis, last-price
// dotted line + axis tag, crosshair with price / date tags, optional OHLC legend (modal style).
import { useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { map } from '../../../core/theme'
import { num, signedNum, pct } from '../../../core/format'
import { locale, t } from '../../../core/i18n'
import type { Bar } from '../../../api/analytics'
import { F, niceTicks, text, measure } from './draw'

interface Style {
  bg: string | null; up: string; down: string; axisText: string; grid: string; cross: string; tagBg: string; tagFg: string
  legendText: string; legendLabel: string; axisFont: string; timeFont: string; timeFontBold: string; legendPx: number; tagFont: string
  axisW: number; timeH: number; legendH: number; padTop: number; boldMonths: boolean; darkTagOnUp: boolean; tickSpacing: number
  rightPadBars: number; timeLabelGap: number; bodyFrac: number; gridLines: boolean
}
function modalStyle(): Style {
  return { bg: map('#0a0a0a'), up: map('#00c2e4'), down: map('#ff656b'), axisText: map('#d1d4dc'), grid: map('#161616'), cross: map('#9a9a9a'),
    tagBg: map('#2a2e39'), tagFg: map('#f0f3fa'), legendText: map('#e5e9f8'), legendLabel: map('#c8cbd4'), axisFont: F.sans(13, 500),
    timeFont: F.sans(13, 600), timeFontBold: F.sans(13, 600), legendPx: 16, tagFont: F.sans(13, 600), axisW: 74, timeH: 30, legendH: 40, padTop: 14,
    boldMonths: false, darkTagOnUp: false, tickSpacing: 38, rightPadBars: 0, timeLabelGap: 54, bodyFrac: 0.7, gridLines: false }
}
function cotStyle(): Style {
  return { bg: null, up: map('#22d3ee'), down: map('#ef5f5f'), axisText: map('#878680'), grid: map('#1c1a10'), cross: map('#8a8455'),
    tagBg: map('#483c04'), tagFg: map('#ebe4ce'), legendText: map('#f0ece0'), legendLabel: map('#929086'), axisFont: F.mono(11),
    timeFont: F.mono(11, 500), timeFontBold: F.mono(11, 700), legendPx: 11, tagFont: F.mono(11, 700), axisW: 58, timeH: 28, legendH: 0, padTop: 6,
    boldMonths: true, darkTagOnUp: true, tickSpacing: 50, rightPadBars: 5, timeLabelGap: 80, bodyFrac: 0.7, gridLines: false }
}

const dayFmt = new Map<string, Intl.DateTimeFormat>()
function df(tz: string) {
  const k = tz || 'local'
  let f = dayFmt.get(k)
  if (!f) dayFmt.set(k, (f = new Intl.DateTimeFormat('en-CA', { timeZone: tz || undefined, year: 'numeric', month: '2-digit', day: '2-digit' })))
  return f
}
/** Y-M-D of a bar: intraday in the viewer's clock, daily on its session day in the exchange zone. */
function dayOf(tSec: number, intraday: boolean, tz: string): [number, number, number] {
  const s = df(intraday ? '' : tz).format(new Date(tSec * 1000))
  const [y, m, d] = s.split('-').map(Number)
  return [y, m, d]
}
const monthName = (m: number) => new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2000, m - 1, 15))).replace('.', '')

export function CandleChart({ bars, decimals, intraday, timezone = '', visible = 0, kind = 'cot', loading, message, title = '', shortTitle = '', hover }: {
  bars: Bar[]; decimals: number; intraday: boolean; timezone?: string; visible?: number; kind?: 'cot' | 'modal'; loading?: boolean; message?: string
  title?: string; shortTitle?: string; hover?: { x: number; y: number } | null
}) {
  const [mouse, setMouse] = useState<{ x: number; y: number } | null>(null)
  const hv = mouse ?? hover ?? null
  const ref = useCanvas((g, W, H) => {
    const s = kind === 'modal' ? modalStyle() : cotStyle()
    if (s.bg) { g.fillStyle = s.bg; g.fillRect(0, 0, W, H) }
    const plot = { l: 0, t: s.legendH + s.padTop, w: W - s.axisW, h: H - s.legendH - s.padTop - s.timeH }
    const pr = plot.l + plot.w, pb = plot.t + plot.h
    if (loading || !bars.length) {
      if (loading) {
        g.fillStyle = map('#0d0b07'); g.fillRect(0, 0, W, H)
        const n = 25, w = W / n
        g.fillStyle = map('#171410')
        for (let i = 0; i < n; i++) { const h = H * (0.42 + 0.27 * Math.abs(Math.sin(i * 1.7 + 0.4))); g.fillRect(i * w + w * 0.1, H - h, w * 0.8, h - 2) }
      }
      if (message || !loading) text(g, message || t('positioning', 'No price history'), W / 2, H / 2, F.mono(11), s.axisText, 'center')
      return
    }
    const n = bars.length
    const first = visible > 0 ? Math.max(0, n - visible) : 0
    const cnt = n - first
    let lo = Infinity, hi = -Infinity
    for (let i = first; i < n; i++) { lo = Math.min(lo, bars[i].l); hi = Math.max(hi, bars[i].h) }
    const pad = Math.max((hi - lo) * 0.08, Math.max(Math.abs(hi), 1) * 1e-6); lo -= pad; hi += pad
    const slot = plot.w / Math.max(1, cnt + s.rightPadBars)
    const X = (i: number) => plot.l + (i - first + 0.5) * slot
    const Y = (v: number) => pb - ((v - lo) / (hi - lo)) * plot.h
    const last = bars[n - 1]
    const inPlot = hv && hv.x >= plot.l && hv.x <= pr && hv.y >= plot.t && hv.y <= pb
    // price axis
    for (const tk of niceTicks(lo, hi, Math.max(3, Math.floor(plot.h / s.tickSpacing)))) {
      const y = Y(tk)
      if (y < plot.t + 4 || y > pb - 4) continue
      if (Math.abs(y - Y(last.c)) < 15) continue
      if (inPlot && Math.abs(y - hv!.y) < 15) continue
      text(g, num(tk, decimals, false), W - 6, y, s.axisFont, s.axisText, 'right')
    }
    // time axis
    const labels: { x: number; s: string; major: boolean }[] = []
    let lastX = -1e9
    const step = Math.max(1, Math.ceil(60 / slot))
    let pd: [number, number, number] | null = null
    for (let i = first; i < n; i++) {
      const d = dayOf(bars[i].t, intraday, timezone)
      let lab = '', mj = false
      if (intraday) { if (pd && d[2] !== pd[2]) lab = String(d[2]) }
      else if (pd && d[1] !== pd[1]) {
        mj = true
        if (d[1] === 1) lab = String(d[0])
        else { const m = monthName(d[1]); lab = m.charAt(0).toUpperCase() + m.slice(1) }
      } else if (i > first && (i - first) % step === 0) lab = String(d[2])
      pd = d
      if (!lab) continue
      const x = X(i)
      if (x - lastX < s.timeLabelGap) {
        if (mj && labels.length && !labels[labels.length - 1].major) labels.pop()
        else continue
      }
      if (x > pr - 14) continue
      labels.push({ x, s: lab, major: mj }); lastX = x
    }
    const tagText = (tSec: number) => {
      const d = dayOf(tSec, intraday, timezone)
      const day = `${d[2]} ${monthName(d[1])} '${String(d[0] % 100).padStart(2, '0')}`
      if (!intraday) return day
      const x = new Date(tSec * 1000)
      return `${day}  ${String(x.getHours()).padStart(2, '0')}:${String(x.getMinutes()).padStart(2, '0')}`
    }
    let hoverTag: { cx: number; w: number } | null = null
    if (inPlot) {
      const raw = first + Math.floor((hv!.x - plot.l) / slot)
      if (raw <= n - 1) { const hb = Math.max(first, raw); hoverTag = { cx: X(hb), w: measure(g, tagText(bars[hb].t), s.tagFont) + 28 } }
    }
    for (const L of labels) {
      if (hoverTag && Math.abs(L.x - hoverTag.cx) < hoverTag.w / 2 + measure(g, L.s, s.timeFont) / 2) continue
      text(g, L.s, L.x, pb + s.timeH / 2 + 1, s.boldMonths && L.major ? s.timeFontBold : s.timeFont, L.major && s.boldMonths ? s.legendLabel : s.axisText, 'center')
    }
    // candles
    const bw = Math.max(1, slot * s.bodyFrac)
    for (let i = first; i < n; i++) {
      const b = bars[i], c = b.c >= b.o ? s.up : s.down, x = Math.round(X(i)) + 0.5
      g.fillStyle = c
      g.fillRect(x - 0.5, Y(b.h), 1, Math.max(1, Y(b.l) - Y(b.h)))
      const y0 = Y(Math.max(b.o, b.c)), y1 = Y(Math.min(b.o, b.c))
      g.fillRect(x - bw / 2, y0, bw, Math.max(1, y1 - y0))
    }
    // last price
    const lc = last.c >= last.o ? s.up : s.down, ly = Y(last.c)
    g.strokeStyle = lc; g.lineWidth = 1; g.setLineDash([1, 2]); g.beginPath(); g.moveTo(plot.l, ly); g.lineTo(pr, ly); g.stroke(); g.setLineDash([])
    const tag = (y: number, txt: string, bg: string, fg: string) => {
      g.fillStyle = bg; g.fillRect(pr + 1, y - 10, s.axisW - 3, 20)
      text(g, txt, pr + s.axisW - 7, y, s.tagFont, fg, 'right')
    }
    tag(ly, num(last.c, decimals, false), lc, s.darkTagOnUp && last.c >= last.o ? map('#05080a') : map('#ffffff'))
    let hi_ = n - 1
    if (inPlot) {
      const raw = first + Math.floor((hv!.x - plot.l) / slot)
      hi_ = Math.max(first, Math.min(n - 1, raw))
      const beyond = raw > n - 1
      const cx = beyond ? hv!.x : X(hi_)
      g.strokeStyle = s.cross; g.setLineDash([3, 3]); g.beginPath()
      g.moveTo(cx, plot.t); g.lineTo(cx, pb); g.moveTo(plot.l, hv!.y); g.lineTo(pr, hv!.y); g.stroke(); g.setLineDash([])
      tag(hv!.y, num(lo + ((pb - hv!.y) / plot.h) * (hi - lo), decimals, false), s.tagBg, s.tagFg)
      if (!beyond) {
        const tt = tagText(bars[hi_].t), w = measure(g, tt, s.tagFont) + 16
        let rx = cx - w / 2
        rx = Math.min(rx, pr - w); rx = Math.max(rx, plot.l)
        g.fillStyle = s.tagBg; g.fillRect(rx, pb + 2, w, s.timeH - 4)
        text(g, tt, rx + w / 2, pb + s.timeH / 2, s.tagFont, s.tagFg, 'center')
      }
    }
    if (s.legendH > 0) {
      const b = bars[hi_], prev = hi_ > 0 ? bars[hi_ - 1].c : b.o, vc = b.c >= b.o ? s.up : s.down
      let x = 10
      const base = s.legendH / 2 + 1
      const lf = F.sans(s.legendPx - 2, 500), tf = F.sans(s.legendPx, 500)
      const ch = b.c - prev
      const vals = [num(b.o, decimals, false), num(b.h, decimals, false), num(b.l, decimals, false), num(b.c, decimals, false),
        `${signedNum(ch, decimals)} (${pct(prev !== 0 ? (ch / prev) * 100 : 0, 2)})`]
      let partsW = 0
      for (const v of vals) partsW += measure(g, 'OO' + v, lf) + 7
      let ti = title
      if (x + measure(g, ti, tf) + 14 + partsW > W - 8 && shortTitle) ti = shortTitle
      const showChange = x + measure(g, ti, tf) + 14 + partsW <= W - 8
      const ohlcW = partsW - (measure(g, 'OO' + vals[4], lf) + 7)
      const showTitle = W >= 520 || x + measure(g, ti, tf) + 14 + ohlcW <= W - 8
      if (showTitle) { text(g, ti, x, base, tf, s.legendText); x += measure(g, ti, tf) + 14 }
      const part = (k: string, v: string) => {
        text(g, k, x, base, lf, s.legendLabel); x += measure(g, k, lf)
        text(g, v, x, base, lf, vc); x += measure(g, v, lf) + 7
      }
      part(t('positioning', 'O'), vals[0]); part(t('positioning', 'H'), vals[1]); part(t('positioning', 'L'), vals[2]); part(t('positioning', 'C'), vals[3])
      if (showChange) part('', vals[4])
    }
  }, [bars, decimals, intraday, timezone, visible, kind, loading, message, title, shortTitle, hv?.x, hv?.y])
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  return (
    <canvas ref={ref} className="pk-canvas" onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setMouse({ x: e.clientX - r.left, y: e.clientY - r.top }) }}
      onMouseLeave={() => setMouse(null)} />
  )
}
