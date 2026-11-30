// Positioning › Risk Sentiment (port of the Qt app's src/pages/positioning/RiskSentimentPage): composite cross-asset
// risk appetite gauge, its one-year history, the seven components and the S&P 500 / VIX one-year charts.
// Test hooks: DW_RISK_HOVER=x,y (page coordinates: components row or history), DW_RISK_SCROLL=px.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { useInterval, usePageActive, useEvent, hook } from '../../../core/page'
import { map, alpha, mix, isDark, useThemeRevision } from '../../../core/theme'
import { num, pct as fpct, whole, signedNum } from '../../../core/format'
import { t, locale } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { risk, type RiskData } from '../../../api/positioning'
import { PkPage, TitleBar, useWidth, usePulse30 } from '../kit/kit'
import { F, text, measure, elide, wrap, roundRect } from '../kit/draw'

const tp = (s: string, ...a: unknown[]) => t('positioning', s, ...a)
const zoneColor = (v: number | null | undefined) => (v == null || !Number.isFinite(v) ? map('#88857e') : v < 40 ? map('#f87171') : v < 60 ? map('#facc15') : map('#22d3ee'))
const BAND = ['#371b15', '#1f1108', '#1b1503', '#0b1915', '#0f2d2c']
const ZONE_LABELS = ['EXTREME OFF', 'RISK-OFF', 'NEUTRAL', 'RISK-ON', 'EXTREME ON']
const zoneLabel = (v: number) => tp(ZONE_LABELS[v < 20 ? 0 : v < 40 ? 1 : v < 60 ? 2 : v < 80 ? 3 : 4])

function paintPanel(g: CanvasRenderingContext2D, w: number, h: number, brackets = true) {
  g.fillStyle = map('#0c0601'); g.fillRect(0, 0, w, h)
  g.strokeStyle = map('#363122'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, w - 1, h - 1)
  if (!brackets) return
  const L = 9, i = 4
  g.lineWidth = 1.4
  g.strokeStyle = map('#6f6a45'); g.beginPath(); g.moveTo(i + L, i); g.lineTo(i, i); g.lineTo(i, i + L); g.stroke()
  g.strokeStyle = map('#4a462c'); g.beginPath(); g.moveTo(w - i - L, h - i); g.lineTo(w - i, h - i); g.lineTo(w - i, h - i - L); g.stroke()
}
const TITLE_F = F.mono(10)
function panelTitle(g: CanvasRenderingContext2D, x: number, cy: number, s: string, c = map('#5e5c57')): number {
  text(g, s, x, cy, TITLE_F, c, 'left', 3)
  return measure(g, s, TITLE_F, 3)
}
function glowText(g: CanvasRenderingContext2D, s: string, x: number, y: number, font: string, c: string, r: number, spacing = 0) {
  if (isDark()) for (let k = 0; k < 12; k++) {
    const a = (k * Math.PI) / 6, rr = r * (k % 2 ? 1 : 0.55)
    text(g, s, x + rr * Math.cos(a), y + rr * Math.sin(a), font, alpha(c, 16), 'center', spacing)
  }
  text(g, s, x, y, font, c, 'center', spacing)
}
const monthCaps = (iso: string) => new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(iso + 'T12:00:00Z')).toUpperCase().replace('.', '')
function monthTicks(d: string[]): [number, string][] {
  const out: [number, string][] = []
  for (let i = 1; i < d.length; i++) if (d[i].slice(5, 7) !== d[i - 1].slice(5, 7)) out.push([i, monthCaps(d[i])])
  return out
}
function niceTicks3(lo: number, hi: number, n: number): number[] {
  const out: number[] = []
  if (!(hi > lo)) return out
  const raw = (hi - lo) / n, mag = Math.pow(10, Math.floor(Math.log10(raw))), f = raw / mag
  const step = (f <= 1 ? 1 : f <= 2 ? 2 : f <= 3 ? 3 : f <= 5 ? 5 : 10) * mag
  if (!(step > 0) || lo + step === lo) return out
  const k0 = Math.ceil(lo / step)
  for (let k = 0; k < 1000 && (k0 + k) * step <= hi + step * 1e-9; k++) out.push((k0 + k) * step)
  return out
}

// ------------------------------------------------------------------------------------------------ gauge
function Gauge({ d }: { d: RiskData | undefined }) {
  const [cx, setCx] = useState(250)
  const ref = useCanvas((g, W, H) => {
    paintPanel(g, W, H)
    const s = Math.min(1.7, (W - 40) / 640, (H - 20) / 472)
    const c = { x: W / 2, y: 329 * s + (H - 492 * s) * 0.5 }
    if (isDark()) {
      const gr = g.createRadialGradient(c.x, c.y, 0, c.x, c.y, 300 * s)
      gr.addColorStop(0, alpha(map('#2a1808'), 120)); gr.addColorStop(1, 'rgba(0,0,0,0)')
      g.fillStyle = gr; g.fillRect(1, 1, W - 2, H - 2)
    }
    const tw = panelTitle(g, 14, 18, tp('COMPOSITE RISK APPETITE'))
    if (Math.abs(14 + tw + 2 - cx) > 0.5) setCx(14 + tw + 2)
    const v = d?.value ?? null
    const ok = v != null && Number.isFinite(v)
    const ang = (x: number) => ((210 - 2.4 * x) * Math.PI) / 180
    const pt = (x: number, r: number): [number, number] => [c.x + r * s * Math.cos(ang(x)), c.y - r * s * Math.sin(ang(x))]
    const line = (a: [number, number], b: [number, number]) => { g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.stroke() }
    g.lineWidth = 1
    for (let i = 0; i < 120; i++) {
      const x0 = (i * 100) / 120, x1 = ((i + 1) * 100) / 120
      g.strokeStyle = mix(map('#6a6040'), map('#2a2618'), x0 / 100); line(pt(x0, 268), pt(x1, 268))
    }
    for (let k = 0; k <= 50; k++) {
      const x = k * 2
      if (k % 5 === 0) { g.strokeStyle = map('#d3bf5f'); g.lineWidth = 2; g.lineCap = 'butt'; line(pt(x, 268), pt(x, 255)) }
      else { g.strokeStyle = map('#4e4830'); g.lineWidth = 1; line(pt(x, 268), pt(x, 263)) }
    }
    for (let k = 0; k <= 10; k++) { const q = pt(k * 10, 290); text(g, String(k * 10), q[0], q[1], F.mono(Math.round(15 * Math.max(0.8, s))), map('#9e9b95'), 'center') }
    const zc = zoneColor(v)
    const vv = v ?? 0
    const litA = vv < 40 ? map('#bb5d56') : vv < 60 ? map('#a88c22') : map('#1e8a96')
    const litB = vv < 40 ? map('#fb8b86') : vv < 60 ? map('#f8dc5a') : map('#6ce6f2')
    g.lineCap = 'round'
    for (let i = 0; i <= 60; i++) {
      const x = (i * 100) / 60
      const lit = ok && x <= vv + 1e-9
      const col = lit ? mix(litA, litB, vv > 0 ? x / vv : 1) : x < 40 ? map('#372815') : x < 60 ? map('#353011') : mix(map('#1b3026'), map('#182c23'), (x - 60) / 40)
      if (lit && isDark()) for (const [w, a] of [[19, 14], [15, 26]]) { g.strokeStyle = alpha(col, a); g.lineWidth = w * s; line(pt(x, 203), pt(x, 236)) }
      g.strokeStyle = col; g.lineWidth = 9.5 * s; line(pt(x, 204), pt(x, 235))
    }
    const zones: [number, string, string][] = [[9, 'EXTREME OFF', '#6a3a30'], [30, 'RISK-OFF', '#d06c66'], [50, 'NEUTRAL', '#726d43'], [69, 'RISK-ON', '#2d6f6a'], [90, 'EXTREME ON', '#1f4c48']]
    for (const [at, lab, cc] of zones) {
      const q = pt(at, 186)
      g.save(); g.translate(q[0], q[1]); g.rotate(((90 - (210 - 2.4 * at)) * Math.PI) / 180)
      text(g, tp(lab), 0, 0, F.mono(Math.round(10 * Math.max(0.85, s)), 500), map(cc), 'center', 2.2)
      g.restore()
    }
    const marker = (x: number | null | undefined, lab: string) => {
      if (x == null || !Number.isFinite(x)) return
      g.strokeStyle = map('#d8d2b8'); g.lineWidth = 2; g.lineCap = 'butt'; g.setLineDash([2, 3]); line(pt(x, 162), pt(x, 180)); g.setLineDash([])
      const q = pt(x, 146); text(g, lab, q[0], q[1], F.mono(10, 500), map('#9c9990'), 'center')
    }
    marker(d?.monthAgo, tp('1M')); marker(d?.weekAgo, tp('1W'))
    if (ok) {
      const tip = pt(vv, 192), core = mix(zc, map('#ffffff'), 0.75)
      g.lineCap = 'round'
      if (isDark()) for (let k = 3; k >= 1; k--) { g.strokeStyle = alpha(zc, 40); g.lineWidth = 3 + 4 * k; line([c.x, c.y], tip) }
      g.strokeStyle = mix(zc, map('#ffffff'), 0.35); g.lineWidth = 3; line([c.x, c.y], tip)
      g.strokeStyle = core; g.lineWidth = 1.2; line([c.x, c.y], tip)
    }
    g.strokeStyle = alpha(zc, 120); g.lineWidth = 1; g.setLineDash([1, 3]); g.beginPath(); g.arc(c.x, c.y, 38 * s, 0, 7); g.stroke(); g.setLineDash([])
    g.fillStyle = alpha(zc, 40); g.beginPath(); g.arc(c.x, c.y, 24 * s, 0, 7); g.fill()
    g.fillStyle = map('#140806'); g.beginPath(); g.arc(c.x, c.y, 17 * s, 0, 7); g.fill()
    g.strokeStyle = mix(zc, map('#ffffff'), 0.25); g.lineWidth = 3 * s; g.beginPath(); g.arc(c.x, c.y, 16 * s, 0, 7); g.stroke()
    g.fillStyle = map('#fff0e0'); g.beginPath(); g.arc(c.x, c.y, 3.5 * s, 0, 7); g.fill()
    glowText(g, ok ? whole(vv) : '—', c.x, c.y + 57 * s, F.mono(Math.floor(66 * s), 800), mix(zc, map('#ffffff'), 0.08), 7)
    glowText(g, ok ? zoneLabel(vv) : d?.error ? tp('NO DATA') : tp('LOADING'), c.x, c.y + 107 * s, F.mono(Math.floor(20 * s), 500), zc, 3, 6 * s)
    if (ok) {
      const f = F.mono(11)
      const block = (lab: string, prev: number | null): [string, string][] => {
        const out: [string, string][] = [[lab + '  ', map('#8e8c81')]]
        if (prev == null) { out.push(['—', map('#5c594b')]); return out }
        const dd = Math.round(vv) - Math.round(prev)
        const cc = dd < 0 ? map('#d36a66') : dd > 0 ? map('#4fc8d8') : map('#8e8c81')
        out.push([dd < 0 ? '▼ ' : dd > 0 ? '▲ ' : '= ', cc], [Math.abs(dd) + ' ', cc], [tp('(WAS %1)', Math.round(prev)), map('#5c594b')])
        return out
      }
      const blocks = [block(tp('1W'), d!.weekAgo), block(tp('1M'), d!.monthAgo)]
      const ws = blocks.map((b) => b.reduce((a, x) => a + measure(g, x[0], f, 1), 0) + 22)
      let x0 = c.x - (ws[0] + ws[1] + 8) / 2
      blocks.forEach((b, k) => {
        const py = c.y + 129 * s + (W < 520 ? 24 : 0)
        g.strokeStyle = map('#2b2a1d'); g.fillStyle = map('#141000'); roundRect(g, x0 + 0.5, py + 0.5, ws[k] - 1, 18, 2); g.fill(); g.stroke()
        let x = x0 + 11
        for (const [s2, cc] of b) { text(g, s2, x, py + 9.5, f, cc, 'left', 1); x += measure(g, s2, f, 1) }
        x0 += ws[k] + 8
      })
    }
  }, [d])
  return <><canvas ref={ref} className="pk-canvas" /><i className="pk-cursor" style={{ position: 'absolute', left: cx, top: 12, height: 12, width: 7 }} /></>
}

// ------------------------------------------------------------------------------------------------ history
function History({ d, hover }: { d: RiskData | undefined; hover: { x: number; y: number } | null }) {
  const [m, setM] = useState<{ x: number; y: number } | null>(null)
  const hv = m ?? hover
  const ref = useCanvas((g, W, H) => {
    paintPanel(g, W, H)
    panelTitle(g, 11, 14, tp('COMPOSITE HISTORY · 1 YEAR'))
    const below = W < 660
    {
      const f = F.mono(10, 700)
      const items: [string, string][] = [[tp('RISK-OFF < 40'), map('#e98e8b')], [tp('NEUTRAL 40-60'), map('#f0d962')], [tp('RISK-ON > 60'), map('#5ccdd9')]]
      let x = W - 12
      const ly = below ? 33 : 14
      for (let k = items.length - 1; k >= 0; k--) {
        x -= measure(g, items[k][0], f, 1.6); text(g, items[k][0], x, ly, f, items[k][1], 'left', 1.6)
        x -= 13; g.fillStyle = items[k][1]; g.fillRect(x, ly - 3, 6, 6); x -= 16
      }
    }
    const top = below ? 54 : 39
    const pl = { l: 9, t: top, w: W - 9 - 53, h: H - top - 28 }
    const pb = pl.t + pl.h, pr = pl.l + pl.w
    for (let z = 0; z < 5; z++) { const y0 = pb - ((z + 1) * pl.h) / 5; g.fillStyle = map(BAND[z]); g.fillRect(pl.l, y0, pl.w, pl.h / 5) }
    g.fillStyle = 'rgba(255,255,255,0.03)'
    for (let k = 1; k < 5; k++) g.fillRect(pl.l, Math.round(pb - (k * pl.h) / 5), pl.w, 1)
    g.strokeStyle = map('#393325'); g.setLineDash([1, 2]); g.beginPath(); g.moveTo(pl.l, pl.t + pl.h / 2 + 0.5); g.lineTo(pr, pl.t + pl.h / 2 + 0.5); g.stroke(); g.setLineDash([])
    for (let k = 0; k <= 5; k++) text(g, String(k * 20), pr + 8, pb - (k * pl.h) / 5, F.mono(11), map('#7c7972'))
    const comp = d?.composite ?? [], n = comp.length
    if (n < 2) { text(g, d?.error ? tp(d.error) : tp('Loading Yahoo Finance daily closes…'), pl.l + pl.w / 2, pl.t + pl.h / 2, F.mono(11), map('#7c7972'), 'center'); return }
    let lastRight = -1e9
    for (const [i, lab] of monthTicks(d!.dates)) {
      const x = pl.l + (pl.w * i) / (n - 1)
      if (x < pl.l + 14 || x > pr - 14) continue
      if (W < 520) { const w = measure(g, lab, F.sans(11, 500)); if (x - w / 2 < lastRight + 6) continue; lastRight = x + w / 2 }
      text(g, lab, x, pb + 14, F.sans(11, 500), map('#86837a'), 'center')
    }
    const P = (i: number, v: number): [number, number] => [pl.l + (pl.w * i) / (n - 1), pb - (v / 100) * pl.h]
    const segs: [[number, number], [number, number], string][] = []
    for (let i = 1; i < n; i++) {
      const v0 = comp[i - 1], v1 = comp[i]
      if (v0 == null || v1 == null) continue
      const cuts = [0]
      for (const th of [40, 60]) if ((v0 - th) * (v1 - th) < 0) cuts.push((th - v0) / (v1 - v0))
      cuts.sort((a, b) => a - b); cuts.push(1)
      for (let k = 1; k < cuts.length; k++) {
        const t0 = cuts[k - 1], t1 = cuts[k], tm = (t0 + t1) / 2
        segs.push([P(i - 1 + t0, v0 + (v1 - v0) * t0), P(i - 1 + t1, v0 + (v1 - v0) * t1), zoneColor(v0 + (v1 - v0) * tm)])
      }
    }
    g.lineCap = 'round'
    for (let pass = isDark() ? 0 : 1; pass < 2; pass++) for (const [a, b, c] of segs) {
      g.strokeStyle = pass === 0 ? alpha(c, 45) : c; g.lineWidth = pass === 0 ? 6 : 1.8
      g.beginPath(); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); g.stroke()
    }
    if (!hv || hv.x < pl.l || hv.x > pr || hv.y < pl.t || hv.y > pb) return
    const i = Math.max(0, Math.min(n - 1, Math.round(((hv.x - pl.l) / pl.w) * (n - 1))))
    const v = comp[i], x = pl.l + (pl.w * i) / (n - 1)
    g.strokeStyle = alpha(map('#f9f4b5'), 200); g.lineWidth = 1; g.setLineDash([3, 3]); g.beginPath(); g.moveTo(x, pl.t); g.lineTo(x, pb); g.stroke(); g.setLineDash([])
    if (v == null) return
    const y = pb - (v / 100) * pl.h
    g.strokeStyle = map('#2a2208'); g.lineWidth = 1.5; g.fillStyle = map('#f9f4c5'); g.beginPath(); g.arc(x, y, 3.5, 0, 7); g.fill(); g.stroke()
    let bx = hv.x - 25 - 92, by = hv.y + 17
    if (bx < pl.l) bx = hv.x + 16
    if (by + 60 > H - 4) by = H - 64
    g.strokeStyle = map('#62553f'); g.fillStyle = alpha(map('#0c0800'), 245); g.lineWidth = 1; roundRect(g, bx, by, 92, 60, 3); g.fill(); g.stroke()
    text(g, d!.dates[i], bx + 46, by + 15, F.mono(12), map('#f2efe6'), 'center')
    g.fillStyle = zoneColor(v); g.beginPath(); g.arc(bx + 18, by + 39, 5, 0, 7); g.fill()
    text(g, whole(v), bx + 80, by + 39, F.mono(12, 700), map('#ffffff'), 'right')
  }, [d, hv?.x, hv?.y])
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  return <canvas ref={ref} className="pk-canvas" onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setM({ x: e.clientX - r.left, y: e.clientY - r.top }) }} onMouseLeave={() => setM(null)} />
}

// ------------------------------------------------------------------------------------------------ components
const KHEAD = 36, KROW = 74.3, KPHONE = 86
function Components({ d, hoverRow }: { d: RiskData | undefined; hoverRow: number }) {
  const [row, setRow] = useState(-1)
  const [titleTip, setTitleTip] = useState('')
  const pulseBox = useRef<HTMLDivElement>(null)
  usePulse30(pulseBox)
  const hr = row >= 0 ? row : hoverRow
  const rowH = (W: number, H: number) => (W < 520 ? KPHONE : Math.min(104, KROW + Math.max(0, H - 797) / 7))
  const ref = useCanvas((g, W, H) => {
    paintPanel(g, W, H, false)
    const title = tp('COMPONENTS — PERCENTILE VS OWN PAST YEAR')
    const shown = elide(g, title, TITLE_F, W - 31 - 12)
    if ((shown !== title ? title : '') !== titleTip) setTitleTip(shown !== title ? title : '')
    panelTitle(g, 31, 18, shown, map('#605b51'))
    g.fillStyle = map('#2a2414'); g.fillRect(1, KHEAD - 1, W - 2, 1)
    const L = 11, R = W - 11, rh = rowH(W, H), phone = W < 520
    for (let i = 0; i < 7; i++) {
      const y = KHEAD + i * rh, oy = phone ? 2 : (rh - 74.3) / 2
      if (i === hr) { const gr = g.createLinearGradient(0, 0, W * 0.6, 0); gr.addColorStop(0, map('#2b2104')); gr.addColorStop(1, alpha(map('#2b2104'), 0)); g.fillStyle = gr; g.fillRect(1, y, W - 2, rh - 1) }
      g.fillStyle = map('#1a150a'); g.fillRect(1, y + rh - 1, W - 2, 1)
      const c = d?.components[i]
      if (!c) continue
      g.textBaseline = 'alphabetic'
      g.font = F.mono(14, 700); g.fillStyle = map('#fffefb'); g.textAlign = 'left'; g.fillText(tp(c.name), L, y + oy + 25)
      const ok = c.percentile != null
      const pv = ok ? whole(c.percentile) : '—'
      g.font = F.mono(18, 700); g.fillStyle = ok ? zoneColor(c.percentile) : map('#5c594b'); g.textAlign = 'right'; g.fillText(pv, R, y + oy + 26)
      g.font = F.mono(12); g.fillStyle = map('#88857e'); g.fillText(c.rawText, R - 37, y + oy + 25)
      const tr = { x: L, y: y + oy + 39, w: R - L }
      g.fillStyle = map('#28231a'); roundRect(g, tr.x, tr.y, tr.w, 4, 2); g.fill()
      g.fillStyle = map('#4f4b43'); g.fillRect(tr.x + tr.w / 2, tr.y - 1, 1, 6)
      if (ok) {
        const w = Math.max(4, (tr.w * c.percentile!) / 100)
        if (c.percentile! < 3) { g.fillStyle = map('#e6c718'); g.beginPath(); g.arc(tr.x + 3, tr.y + 2, 2.6, 0, 7); g.fill() }
        else {
          const gr = g.createLinearGradient(tr.x, 0, tr.x + w, 0)
          gr.addColorStop(0, map('#ef7a75')); gr.addColorStop(0.25, map('#f1a144')); gr.addColorStop(0.5, map('#e6c718')); gr.addColorStop(0.75, map('#80c797')); gr.addColorStop(1, map('#4ec4c9'))
          g.fillStyle = gr; roundRect(g, tr.x, tr.y, w, 4, 2); g.fill()
        }
      }
      const desc = tp(c.description)
      g.textAlign = 'left'
      if (phone) wrap(g, desc, F.cond(12, 500), R - L).slice(0, 2).forEach((l, k) => { g.font = F.cond(12, 500); g.fillStyle = map('#524e46'); g.fillText(l, L, y + oy + 58 + k * 15) })
      else { g.font = F.cond(12, 500); g.fillStyle = map('#524e46'); g.fillText(desc, L, y + oy + 59) }
    }
    if (!d?.components.length) text(g, d?.error ? tp(d.error) : tp('Loading…'), W / 2, KHEAD + (H - KHEAD) / 2, F.mono(11), map('#7c7972'), 'center')
  }, [d, hr, titleTip])
  return (
    <div ref={pulseBox} style={{ position: 'absolute', inset: 0 }} onMouseMove={(e) => {
      const r = e.currentTarget.getBoundingClientRect(), y = e.clientY - r.top - KHEAD, rh = rowH(r.width, r.height)
      setRow(y >= 0 && y < 7 * rh ? Math.floor(y / rh) : -1)
    }} onMouseLeave={() => setRow(-1)}>
      <canvas ref={ref} className="pk-canvas" />
      <i className="pk-dot-pulse" style={{ position: 'absolute', left: 15.2, top: 15.2, width: 5.6, height: 5.6, borderRadius: '50%', animation: 'pk-pulse 2s ease-in-out infinite', background: 'var(--pk-dotdim)' }} />
      {titleTip ? <Tip text={titleTip}><div style={{ position: 'absolute', left: 0, top: 0, right: 0, height: KHEAD }} /></Tip> : null}
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ S&P / VIX
function LinePanel({ d, vix }: { d: RiskData | undefined; vix: boolean }) {
  const ref = useCanvas((g, W, H) => {
    paintPanel(g, W, H)
    panelTitle(g, 11, 22, vix ? tp('VIX · VOLATILITY INDEX · 1 YEAR') : tp('S&P 500 · 1 YEAR'))
    const v = (vix ? d?.vix : d?.spx) ?? [], dts = (vix ? d?.vixDates : d?.spxDates) ?? []
    const c = vix ? map('#f87171') : map('#22d3ee')
    if (v.length < 2) { text(g, d?.error ? tp(d.error) : tp('Loading…'), W / 2, H / 2, F.mono(11), map('#7c7972'), 'center'); return }
    const phone = W < 520
    {
      const chg = (v[v.length - 1] / v[0] - 1) * 100
      const sf = F.mono(11), cs = tp('%1 1Y', fpct(chg, 1))
      let x = W - 12 - measure(g, cs, sf)
      const dy = phone ? 24 : 0
      g.textBaseline = 'alphabetic'; g.textAlign = 'left'
      g.font = sf; g.fillStyle = chg >= 0 ? map('#4fd0e0') : map('#e86a66'); g.fillText(cs, x, 26 + dy)
      const bf = F.mono(18, 700), vs = num(v[v.length - 1], 2)
      x -= measure(g, vs, bf) + 10
      g.font = bf; g.fillStyle = map('#faf8f2'); g.fillText(vs, x, 27 + dy)
    }
    const top = phone ? 66 : 47
    const pl = { l: 10, t: top, w: W - 10 - 64, h: H - top - 30 }
    const pb = pl.t + pl.h, pr = pl.l + pl.w
    let lo = Math.min(...v), hi = Math.max(...v)
    if (hi === lo) { const dd = Math.abs(lo) * 0.01 + 1e-9; lo -= dd; hi += dd }
    const mg = (hi - lo) * 0.06; lo -= mg; hi += mg
    const ticks = niceTicks3(lo, hi, 7)
    if (ticks.length >= 2) { lo = Math.min(lo, ticks[0]); hi = Math.max(hi, ticks[ticks.length - 1]) }
    const Y = (x: number) => pb - ((x - lo) / (hi - lo)) * pl.h
    for (const tk of ticks) {
      const y = Math.round(Y(tk)) + 0.5
      g.strokeStyle = map('#221e10'); g.lineWidth = 1; g.setLineDash([1, 2]); g.beginPath(); g.moveTo(pl.l, y); g.lineTo(pr, y); g.stroke(); g.setLineDash([])
      text(g, num(tk, 0), pr + 8, y, F.mono(11), map('#7f7c75'))
    }
    if (vix) for (const [lvl, lab, lc] of [[30, tp('30 · stress'), map('#908d87')], [20, tp('20 · elevated'), map('#cd9791')]] as [number, string, string][]) {
      if (lvl < lo || lvl > hi) continue
      const y = Y(lvl)
      g.strokeStyle = alpha(lc, 150); g.setLineDash([4, 3]); g.beginPath(); g.moveTo(pl.l, y); g.lineTo(pr, y); g.stroke(); g.setLineDash([])
      g.font = F.cond(13, 500); g.fillStyle = lc; g.textAlign = 'left'; g.textBaseline = 'alphabetic'; g.fillText(lab, pl.l + 6, y - 5)
    }
    const n = v.length
    let lastRight = -1e9
    for (const [i, lab] of monthTicks(dts)) {
      const x = pl.l + (pl.w * i) / (n - 1)
      if (x < pl.l + 14 || x > pr - 10) continue
      if (W < 520) { const w = measure(g, lab, F.sans(11, 500)); if (x - w / 2 < lastRight + 6) continue; lastRight = x + w / 2 }
      text(g, lab, x, pb + 16, F.sans(11, 500), map('#86837a'), 'center')
    }
    const X = (i: number) => pl.l + (pl.w * i) / (n - 1)
    g.beginPath(); v.forEach((y, i) => (i ? g.lineTo(X(i), Y(y)) : g.moveTo(X(i), Y(y))))
    const path = new Path2D(); v.forEach((y, i) => (i ? path.lineTo(X(i), Y(y)) : path.moveTo(X(i), Y(y))))
    const area = new Path2D(path); area.lineTo(pr, pb); area.lineTo(pl.l, pb); area.closePath()
    const gr = g.createLinearGradient(0, pl.t, 0, pb); gr.addColorStop(0, alpha(c, 50)); gr.addColorStop(1, alpha(c, 0))
    g.fillStyle = gr; g.fill(area)
    g.lineCap = 'round'; g.lineJoin = 'round'
    if (isDark()) { g.strokeStyle = alpha(c, 45); g.lineWidth = 5; g.stroke(path) }
    g.strokeStyle = mix(c, map('#ffffff'), 0.15); g.lineWidth = 1.5; g.stroke(path)
  }, [d, vix])
  return <canvas ref={ref} className="pk-canvas" />
}

// ------------------------------------------------------------------------------------------------ page
const KHEIGHT = 1142
export default function RiskSentimentPage() {
  useThemeRevision()
  const active = usePageActive()
  const [d, setD] = useState<RiskData | undefined>()
  const load = (ttl: number) => risk.index(ttl).then(setD).catch((e) => console.error('[risk]', e))
  useEffect(() => { risk.current().then((x) => { if (x) setD(x) }).catch(() => {}) }, [])
  useEffect(() => { if (active) load(240) }, [active])
  useInterval(() => load(240), 5 * 60 * 1000)   // a page left open would otherwise show the closes of the moment it was opened
  useEvent('risk', () => risk.current().then((x) => { if (x) setD(x) }))
  const [scrollRef, W, H] = useWidth<HTMLDivElement>()
  const phone = W > 0 && W < 760
  const box = useMemo(() => {
    const m = 14, gap = 11
    if (!W) return null
    if (phone) {
      const pm = 10, w = W - 2 * pm
      const gh = Math.max(260, Math.round((472 * (w - 40)) / 640) + 76)
      const ch = 36 + 7 * KPHONE + 2
      let y = 12
      const gauge = [pm, y, w, gh]; y += gh + 10
      const comps = [pm, y, w, ch]; y += ch + 10
      const history = [pm, y, w, 270]; y += 280
      const spx = [pm, y, w, 240]; y += 250
      const vixr = [pm, y, w, 240]; y += 246
      return { gauge, comps, history, spx, vix: vixr, foot: y, height: y + 90 }
    }
    const extra = Math.max(0, H - KHEIGHT)
    const gh = 492 + Math.floor((extra * 45) / 100), hh = 293 + Math.floor((extra * 25) / 100), ch = 280 + Math.floor((extra * 30) / 100)
    const lw = Math.round((W - 2 * m - gap) * 0.5554)
    const cy = 15 + gh + 12 + hh + 12, bw = Math.floor((W - 2 * m - gap) / 2)
    return {
      gauge: [m, 15, lw, gh], history: [m, 15 + gh + 12, lw, hh], comps: [m + lw + gap, 15, W - 2 * m - gap - lw, gh + 12 + hh],
      spx: [m, cy, bw, ch], vix: [m + bw + gap, cy, W - 2 * m - gap - bw, ch], foot: cy + ch + 6, height: Math.max(KHEIGHT, H),
    }
  }, [W, H, phone])
  // test hooks
  const [hookHover, setHookHover] = useState<{ x: number; y: number } | null>(null)
  const [hookRow, setHookRow] = useState(-1)
  const done = useRef(false)
  useEffect(() => {
    if (done.current || !box || !d) return
    const hv = hook('DW_RISK_HOVER'), sc = hook('DW_RISK_SCROLL')
    if (!hv && !sc) return
    done.current = true
    setTimeout(() => {
      const top = Number(sc || 0)
      if (sc && scrollRef.current) scrollRef.current.scrollTop = top
      const xy = (hv || '').split(',').map(Number)
      if (xy.length !== 2) return
      const px = xy[0], py = xy[1] - 36 + (scrollRef.current?.scrollTop ?? 0)
      const inR = (r: number[]) => px >= r[0] && px < r[0] + r[2] && py >= r[1] && py < r[1] + r[3]
      if (inR(box.comps)) { const y = py - box.comps[1] - KHEAD; setHookRow(y >= 0 ? Math.floor(y / KROW) : -1) }
      if (inR(box.history)) setHookHover({ x: px - box.history[0], y: py - box.history[1] })
    }, 600)
  }, [box, d])
  const n = d?.components.filter((c) => c.percentile != null).length ?? 0
  const badge = phone ? '' : tp('%1 MARKETS · DAILY CLOSES · PERCENTILE VS 1 YEAR', d && d.value != null ? n : 7)
  const upd = d?.updated ? new Date(d.updated) : null
  const foot = tp("EACH COMPONENT: TODAY'S READ AGAINST ITS OWN PREVIOUS 252 TRADING DAYS (PERCENTILE), ORIENTED SO HIGHER = MORE RISK APPETITE · COMPOSITE = AVERAGE OF AVAILABLE COMPONENTS, COMPUTED BY DEEPWATER · YAHOO FINANCE DAILY CLOSES · UPDATED %1",
    upd ? `${String(upd.getHours()).padStart(2, '0')}:${String(upd.getMinutes()).padStart(2, '0')}` : '—')
  const abs = (r: number[]) => ({ position: 'absolute' as const, left: r[0], top: r[1], width: r[2], height: r[3] })
  void signedNum
  return (
    <PkPage>
      <TitleBar icon="gauge" title={tp('RISK SENTIMENT — CROSS-ASSET RISK APPETITE')} pulse badge={badge} badgeDot height={36} />
      <div ref={scrollRef} className="pk-scroll" style={{ position: 'relative' }}>
        {box ? (
          <div style={{ position: 'relative', height: box.height }}>
            <div style={abs(box.gauge)}><Gauge d={d} /></div>
            <div style={abs(box.history)}><History d={d} hover={hookHover} /></div>
            <div style={abs(box.comps)}><Components d={d} hoverRow={hookRow} /></div>
            <div style={abs(box.spx)}><LinePanel d={d} vix={false} /></div>
            <div style={abs(box.vix)}><LinePanel d={d} vix /></div>
            <div style={{ position: 'absolute', left: 14, top: box.foot, right: 14, font: '9px var(--mono)', letterSpacing: 1, color: map('#514f49'), lineHeight: 1.35 }}>{foot}</div>
          </div>
        ) : null}
      </div>
    </PkPage>
  )
}
