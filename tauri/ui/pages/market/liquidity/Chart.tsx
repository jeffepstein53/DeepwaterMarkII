// Candlestick chart of the Liquidity page (the Qt app's liquidity CandleChart): hourly candles on a bar-index time scale
// (no weekend gaps), pool lines (BSL dotted red, SSL dotted cyan), PDH/PDL dashed gold, stacked level tags on the price
// axis, last-price tag, dashed crosshair with price and date labels (UTC), wheel zoom around the cursor, drag to pan,
// price auto-scale over the visible candles and nearby levels, bottom-right grip resizes the chart height.
import { useEffect, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { locale } from '../../../core/i18n'
import { num } from '../../../core/format'
import type { Bar, Pool } from '../../../api/analytics'
import { M, mono, sans, adv, textIn, text, fill, brackets, niceTicks, alpha, AL, R, inR, qdash, undash, type G } from '../kit/qp'
import { tt, readable } from '../kit/mkit'

const kAxisW = 49, kTimeH = 32
const kUp = () => M('#22d3ee'), kDown = () => M('#f87171'), kGold = () => M('#facc15')
const monShort = (m0: number) => new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, m0, 15)))

export interface LiqChartApi { zoomAt: (x: number, steps: number) => void; setHover: (x: number, y: number) => void }
export function LiqChart({ bars, pools, pdh, pdl, last, dec, resetKey, status, onHeight, apiRef }: {
  bars: Bar[]; pools: Pool[]; pdh: number | null; pdl: number | null; last: number | null; dec: number; resetKey: number; status: string
  onHeight: (h: number) => void; apiRef?: (a: LiqChartApi) => void
}) {
  const s = useRef({ spacing: 3, right: 0, lo: 0, hi: 1, resetPending: true, mouse: { x: -1, y: -1 }, pinned: false, drag: false, resize: false, from: { x: 0, y: 0 }, dragRight: 0, dragH: 0, W: 0, H: 0, n: 0, acc: 0 }).current
  const [cursor, setCursor] = useState('crosshair')
  const plot = () => R(1, 1, s.W - 2 - kAxisW, s.H - 2 - kTimeH)
  const xOf = (i: number) => { const p = plot(); return p.x + p.w - (s.right - i) * s.spacing }
  const indexAt = (x: number) => { const p = plot(); return s.right - (p.x + p.w - x) / s.spacing }
  const yOf = (v: number) => { const p = plot(); return p.y + p.h - ((v - s.lo) / (s.hi - s.lo)) * p.h }
  const priceAt = (y: number) => { const p = plot(); return s.lo + ((p.y + p.h - y) / p.h) * (s.hi - s.lo) }
  const clampView = () => { if (!bars.length) return; const vis = plot().w / s.spacing; s.right = Math.max(Math.min(vis * 0.2, bars.length), Math.min(s.right, bars.length - 1 + vis * 0.5)) }
  const lastPx = last != null && Number.isFinite(last) ? last : bars.length ? bars[bars.length - 1].c : NaN
  const nearest = (() => {
    const set = new Set<number>()
    if (!Number.isFinite(lastPx)) return set
    const up: [number, number][] = [], dn: [number, number][] = []
    pools.forEach((p, i) => { if (p.state !== 'Untested') return; const d = p.level - lastPx; (d >= 0 ? up : dn).push([Math.abs(d), i]) })
    up.sort((a, b) => a[0] - b[0]); dn.sort((a, b) => a[0] - b[0])
    up.slice(0, 4).forEach(([, i]) => set.add(i)); dn.slice(0, 4).forEach(([, i]) => set.add(i))
    return set
  })()
  const shown = (i: number, firstVisible: number) => {
    const p = pools[i]
    if (p.state === 'Broken') return false
    if (p.state === 'Swept') {
      if ((p.eventIndex ?? -1) < firstVisible) return false
      let newer = 0; for (const q of pools) if (q.state === 'Swept' && (q.eventIndex ?? -1) > (p.eventIndex ?? -1)) newer++
      return newer < 3
    }
    return nearest.has(i)
  }
  // data changes: reset or follow the end
  const prevN = useRef(0), prevReset = useRef(-1)
  useEffect(() => {
    const hadData = prevN.current > 0
    if (resetKey !== prevReset.current || !hadData) { s.resetPending = true; s.right = bars.length - 1 + 1.5; prevReset.current = resetKey }
    else if (Math.abs(s.right - (prevN.current - 1 + 1.5)) < 1) s.right = bars.length - 1 + 1.5
    prevN.current = bars.length
    clampView(); cv.repaint()
  }, [bars, resetKey])
  const applyReset = () => {
    if (!s.resetPending || s.W < 200 || !bars.length) return
    s.resetPending = false
    s.spacing = Math.max(0.6, Math.min(60, plot().w / 480)); s.right = bars.length - 1 + 1.5; clampView()
  }
  const autoscale = () => {
    let lo = Infinity, hi = -Infinity
    const a = Math.max(0, Math.floor(indexAt(plot().x))), b = Math.min(bars.length - 1, Math.ceil(s.right))
    for (let i = a; i <= b; i++) { lo = Math.min(lo, bars[i].l); hi = Math.max(hi, bars[i].h) }
    if (!Number.isFinite(lo)) { lo = 0; hi = 1 }
    const r = hi - lo, reach = Math.max(r * 0.3, Math.abs(hi) * 1e-6)
    const take = (v: number | null) => { if (v != null && Number.isFinite(v) && v > lo - reach && v < hi + reach) { lo = Math.min(lo, v); hi = Math.max(hi, v) } }
    pools.forEach((p, i) => { if (shown(i, a)) take(p.level) })
    take(pdh); take(pdl)
    if (hi - lo < Math.abs(hi) * 1e-6) { hi += Math.abs(hi) * 1e-4 + 1e-9; lo -= Math.abs(lo) * 1e-4 + 1e-9 }
    const span = hi - lo
    s.hi = hi + (span * 0.2) / 0.7; s.lo = lo - (span * 0.1) / 0.7
  }
  const cv = useCanvas((g, w, h) => {
    s.W = w; s.H = h
    applyReset()
    const pl = plot()
    fill(g, R(0, 0, w, h), M('#0a0802'))
    if (!bars.length) {
      textIn(g, mono(11, 400, 2), M('#6a6967'), R(0, 0, w, h), AL.C, status || tt('LOADING HOURLY CANDLES…'))
    } else paintStatic(g, w, h, pl)
    g.strokeStyle = M('#393322'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, w - 1, h - 1)
    brackets(g, R(3, 3, w - 6, h - 6), M('#8a7d60'), 9, true, false)
    g.strokeStyle = M('#7f7d66'); g.beginPath(); g.moveTo(w - 6.5, h - 15); g.lineTo(w - 6.5, h - 6.5); g.lineTo(w - 15, h - 6.5); g.stroke()
    if (bars.length && inR(pl, s.mouse.x, s.mouse.y) && !s.drag && !s.resize) crosshair(g, pl)
  }, [bars, pools, pdh, pdl, last, dec, status])
  // fingers (Qt: the touch's mouse events): a sideways drag is the mouse's (pan, crosshair), a vertical swipe scrolls
  // the page, two fingers pinch to zoom (wheel steps)
  useFingerMouse(cv, { pan: 'y', pinch: true })
  function paintStatic(g: G, w: number, h: number, pl: ReturnType<typeof R>) {
    autoscale()
    const ticks = niceTicks(s.lo, s.hi, Math.max(3, Math.floor(pl.h / 55)))
    const step = ticks.length > 1 ? ticks[1] - ticks[0] : 0
    const tickDec = step > 0 ? Math.max(0, Math.min(6, Math.ceil(-Math.log10(step) - 1e-9))) : dec
    const af = mono(9)
    const tickLabels: [number, string][] = []
    for (const t of ticks) {
      const y = Math.round(yOf(t)) + 0.5
      if (y < pl.y + 4 || y > pl.y + pl.h - 2) continue
      g.strokeStyle = M('#140f03'); g.lineWidth = 1; g.beginPath(); g.moveTo(pl.x, y); g.lineTo(pl.x + pl.w, y); g.stroke()
      tickLabels.push([y, num(t, tickDec)])
    }
    const a = Math.max(0, Math.floor(indexAt(pl.x))), b = Math.min(bars.length - 1, Math.ceil(s.right))
    const marks: { i: number; w: number; text: string }[] = []
    for (let i = Math.max(a, 1); i <= b; i++) {
      const t = new Date(bars[i].t * 1000), t0 = new Date(bars[i - 1].t * 1000)
      let wgt = 0, txt = ''
      if (t.getUTCFullYear() !== t0.getUTCFullYear()) { wgt = 6; txt = String(t.getUTCFullYear()) }
      else if (t.getUTCMonth() !== t0.getUTCMonth()) { wgt = 5; txt = monShort(t.getUTCMonth()) }
      else if (t.getUTCDate() !== t0.getUTCDate()) { wgt = 4; txt = String(t.getUTCDate()) }
      else {
        const hh = t.getUTCHours(), h0 = t0.getUTCHours()
        if (Math.floor(hh / 12) !== Math.floor(h0 / 12)) wgt = 3; else if (Math.floor(hh / 6) !== Math.floor(h0 / 6)) wgt = 2; else if (Math.floor(hh / 3) !== Math.floor(h0 / 3)) wgt = 1
        txt = `${String(hh).padStart(2, '0')}:${String(t.getUTCMinutes()).padStart(2, '0')}`
      }
      if (wgt > 0) marks.push({ i, w: wgt, text: txt })
    }
    const placed: number[] = [], shownMarks: typeof marks = [], minGap = 64
    const days = marks.filter((m) => m.w >= 4).length
    const dayPx = days ? (xOf(b) - xOf(a)) / days : Infinity
    const minW = dayPx < 2 * minGap ? 4 : 1
    for (let wgt = 6; wgt >= minW; wgt--) for (const m of marks) {
      if (m.w !== wgt) continue
      const x = xOf(m.i)
      if (x < pl.x + 10 || x > pl.x + pl.w - 10) continue
      if (placed.some((q) => Math.abs(q - x) < minGap)) continue
      placed.push(x); shownMarks.push(m)
    }
    for (const m of shownMarks) {
      const x = Math.round(xOf(m.i)) + 0.5
      g.strokeStyle = M('#140f03'); g.beginPath(); g.moveTo(x, pl.y); g.lineTo(x, pl.y + pl.h); g.stroke()
      textIn(g, sans(13), M('#898882'), R(x - 40, pl.y + pl.h + 6, 80, 18), AL.C, m.text)   // the painter's default (application) font, as the Qt chart
    }
    g.save(); g.beginPath(); g.rect(pl.x, pl.y, pl.w, pl.h); g.clip()
    const bw = Math.max(1, Math.ceil(s.spacing * 0.8) - (s.spacing > 6 ? 1 : 0))
    for (let i = a; i <= b; i++) {
      const k = bars[i], c = k.c >= k.o ? kUp() : kDown(), x = Math.round(xOf(i))
      fill(g, R(x, Math.round(yOf(k.h)), 1, Math.max(1, Math.round(yOf(k.l)) - Math.round(yOf(k.h)))), c)
      const top = Math.round(Math.min(yOf(k.o), yOf(k.c))), bot = Math.round(Math.max(yOf(k.o), yOf(k.c)))
      if (bw > 1) fill(g, R(x - Math.floor(bw / 2), top, bw, Math.max(1, bot - top)), c)
    }
    interface Tag { y: number; label: string; value: string; bg: string; fg: string; dist: number }
    let tags: Tag[] = []
    pools.forEach((p, i) => {
      if (!shown(i, a)) return
      const y = Math.round(yOf(p.level)) + 0.5
      if (y < pl.y || y > pl.y + pl.h) return
      const bsl = p.side === 'BuySide'
      qdash(g, alpha(bsl ? kDown() : kUp(), p.state === 'Untested' ? 165 : 120), 1, [1, 2]); g.beginPath(); g.moveTo(pl.x, y); g.lineTo(pl.x + pl.w, y); g.stroke(); undash(g)
      tags.push({ y, label: `${bsl ? 'BSL' : 'SSL'} ×${p.members}`, value: num(p.level, dec), bg: bsl ? kDown() : kUp(), fg: bsl ? M('#ffffff') : M('#0b2a33'), dist: Number.isFinite(last ?? NaN) ? Math.abs(p.level - (last as number)) : 0 })
    })
    for (const [k, v] of [[0, pdh], [1, pdl]] as [number, number | null][]) {
      if (v == null || !Number.isFinite(v)) continue
      const y = Math.round(yOf(v)) + 0.5
      if (y < pl.y || y > pl.y + pl.h) continue
      qdash(g, M('rgba(250,204,21,0.843)'), 1.2, [5, 3.4]); g.beginPath(); g.moveTo(pl.x, y); g.lineTo(pl.x + pl.w, y); g.stroke(); undash(g)
      tags.push({ y, label: k ? 'PDL' : 'PDH', value: num(v, dec), bg: kGold(), fg: M('#2a2000'), dist: -1 })
    }
    g.restore()
    fill(g, R(pl.x + pl.w + 1, 0, 1, h - 1), M('#312e1b'))
    fill(g, R(0, pl.y + pl.h + 1, w - 1, 1), M('#3b3724'))
    const lastUp = bars[bars.length - 1].c >= bars[bars.length - 1].o, ly0 = yOf(lastPx)
    if (ly0 >= pl.y && ly0 <= pl.y + pl.h) tags.push({ y: ly0, label: '', value: num(lastPx, dec), bg: lastUp ? kUp() : kDown(), fg: lastUp ? M('#0b2a33') : M('#ffffff'), dist: -2 })
    const th = 14, maxShift = 24
    const stack = (ts: Tag[]) => {
      ts.sort((x, y) => x.y - y.y)
      const out = ts.map((t) => t.y - th / 2)
      for (let i = 1; i < out.length; i++) out[i] = Math.max(out[i], out[i - 1] + th + 1)
      if (out.length && out[out.length - 1] + th > pl.y + pl.h) {
        out[out.length - 1] = pl.y + pl.h - th
        for (let i = out.length - 2; i >= 0; i--) out[i] = Math.min(out[i], out[i + 1] - th - 1)
      }
      return out
    }
    tags.sort((x, y) => x.dist - y.dist)
    let kept: Tag[] = []
    for (const t of tags) {
      const trial = [...kept, t], pos = stack(trial)
      const okk = trial.every((x, i) => Math.abs(pos[i] - (x.y - th / 2)) <= maxShift)
      if (okk || !kept.length) kept = trial
    }
    tags = kept
    const ty = stack(tags)
    for (const [y, txt] of tickLabels) {
      if (ty.some((t0) => y > t0 - 6 && y < t0 + th + 6)) continue
      textIn(g, af, M('#8e8d86'), R(pl.x + pl.w + 6, y - 7, kAxisW - 8, 14), AL.L | AL.VC, txt)
    }
    const tf = mono(9, 500)
    tags.forEach((t, i) => {
      const vr = R(pl.x + pl.w + 1, ty[i], kAxisW - 3, th)
      fill(g, vr, t.bg)
      if (t.label) {
        const lw = adv(tf, t.label) + 10, lr = R(pl.x + pl.w - lw + 1, ty[i], lw, th)
        if (Math.abs(lr.y + lr.h / 2 - t.y) > 3) { g.strokeStyle = t.bg; g.lineWidth = 1; g.beginPath(); g.moveTo(lr.x - 10, t.y); g.lineTo(lr.x, lr.y + lr.h / 2); g.stroke() }
        fill(g, lr, t.bg); fill(g, R(pl.x + pl.w + 1, ty[i], 1, th), 'rgba(0,0,0,0.157)')
        textIn(g, tf, readable(t.fg, t.bg), lr, AL.C, t.label)
      }
      textIn(g, tf, readable(t.fg, t.bg), vr, AL.C, t.value)
    })
    let lf = mono(10, 500, 3), x = 10, ly = 14
    const items: [string, string, string, number][] = [['BSL BUY-SIDE POOL', '#c78e8e', kDown(), 0], ['SSL SELL-SIDE POOL', '#81b8bc', kUp(), 0], ['PDH / PDL', '#e3d27b', kGold(), 1]]
    const legendW = items.reduce((acc, it) => acc + 24 + adv(lf, tt(it[0])) + 12, 0)
    const wrap = legendW > pl.w - 10
    if (wrap) lf = mono(10, 500, 1)
    for (const [t, c, sw, style] of items) {
      const txt = tt(t)
      if (wrap && x > 10 && x + 24 + adv(lf, txt) > pl.x + pl.w - 4) { x = 10; ly += 17 }
      g.strokeStyle = sw; g.lineWidth = style ? 2 : 1.4; g.setLineDash(style ? [1 * 2, 2 * 2] : [4 * 1.4, 1.5 * 1.4]); g.beginPath(); g.moveTo(x, ly); g.lineTo(x + 16, ly); g.stroke(); g.setLineDash([])
      x += 24
      text(g, lf, M(c), x, ly + 3.5, txt)
      x += adv(lf, txt) + 12
    }
  }
  function crosshair(g: G, pl: ReturnType<typeof R>) {
    const i = Math.max(0, Math.min(bars.length - 1, Math.round(indexAt(s.mouse.x))))
    const x = Math.round(xOf(i)) + 0.5, y = Math.round(s.mouse.y) + 0.5
    qdash(g, M('#8b8881'), 1, [4, 4]); g.beginPath(); g.moveTo(x, pl.y); g.lineTo(x, pl.y + pl.h); g.moveTo(pl.x, y); g.lineTo(pl.x + pl.w, y); g.stroke(); undash(g)
    const f = mono(9, 700)
    const pr = R(pl.x + pl.w + 1, y - 7.5, kAxisW - 3, 15)
    fill(g, pr, M('#1a1d2c')); textIn(g, f, M('#f5f6ff'), pr, AL.C, num(priceAt(s.mouse.y), dec))
    const t = new Date(bars[i].t * 1000), two = (n: number) => String(n).padStart(2, '0')
    const ts = `${two(t.getUTCDate())} ${monShort(t.getUTCMonth())} '${two(t.getUTCFullYear() % 100)}  ${two(t.getUTCHours())}:${two(t.getUTCMinutes())}:${two(t.getUTCSeconds())}`
    const tw = adv(f, ts) + 16
    let tx = x - tw / 2
    if (tx < 1) tx = 1
    if (tx + tw > pl.x + pl.w) tx = pl.x + pl.w - tw
    const trr = R(tx, pl.y + pl.h + 4, tw, 17)
    fill(g, trr, M('#172230')); textIn(g, f, M('#e9edf2'), trr, AL.C, ts)
  }
  const zoomAt = (x: number, steps: number) => {
    if (!bars.length || !steps) return
    applyReset()
    const anchor = indexAt(x), ns = Math.max(0.35, Math.min(80, s.spacing * Math.pow(1.15, steps)))
    if (ns === s.spacing) return
    s.spacing = ns; s.right = anchor + (plot().x + plot().w - x) / s.spacing
    clampView(); cv.repaint()
  }
  useEffect(() => { apiRef?.({ zoomAt, setHover: (x, y) => { s.mouse = { x, y }; s.pinned = true; cv.repaint() } }) })
  useEffect(() => {
    const c = cv.current
    if (!c) return
    const f = (e: WheelEvent) => {
      const d = -(e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY)
      if (!d) return
      e.preventDefault()
      s.acc += d * 1.2
      const steps = Math.trunc(s.acc / 120); s.acc -= steps * 120
      const r = c.getBoundingClientRect()
      if (steps) zoomAt(e.clientX - r.left, steps)
    }
    c.addEventListener('wheel', f, { passive: false })
    return () => c.removeEventListener('wheel', f)
  }, [bars])
  const pos = (e: React.MouseEvent) => { const r = cv.current!.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top } }
  const inGrip = (p: { x: number; y: number }) => p.x > s.W - 18 && p.y > s.H - 18
  useEffect(() => {
    const up = () => { if (s.drag || s.resize) { s.drag = false; s.resize = false; setCursor('crosshair'); cv.repaint() } }
    const mv = (e: MouseEvent) => {
      if (!s.drag && !s.resize) return
      const r = cv.current!.getBoundingClientRect(), p = { x: e.clientX - r.left, y: e.clientY - r.top }
      if (s.resize) { onHeight(Math.max(260, Math.min(1400, Math.round(s.dragH + p.y - s.from.y)))); return }
      applyReset(); s.right = s.dragRight - (p.x - s.from.x) / s.spacing; clampView(); cv.repaint()
    }
    window.addEventListener('mouseup', up); window.addEventListener('mousemove', mv)
    return () => { window.removeEventListener('mouseup', up); window.removeEventListener('mousemove', mv) }
  }, [bars])
  return (
    <canvas ref={cv} style={{ display: 'block', width: '100%', height: '100%', cursor }}
      onMouseDown={(e) => {
        const p = pos(e)
        if (inGrip(p)) { s.resize = true; s.from = p; s.dragH = s.H; return }
        if (inR(plot(), p.x, p.y)) { s.drag = true; s.from = p; s.dragRight = s.right; setCursor('grabbing'); cv.repaint() }
      }}
      onMouseMove={(e) => {
        const p = pos(e)
        s.pinned = false
        if (s.drag || s.resize) return
        setCursor(inGrip(p) ? 'ns-resize' : 'crosshair')
        const was = inR(plot(), s.mouse.x, s.mouse.y), now = inR(plot(), p.x, p.y)
        s.mouse = p
        if (was || now) cv.repaint()
      }}
      onMouseLeave={() => { if (s.pinned) return; s.mouse = { x: -1, y: -1 }; cv.repaint() }} />
  )
}
