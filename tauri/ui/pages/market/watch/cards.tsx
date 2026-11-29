// Cards of the Markets Watch instrument sheet (the Qt app's SheetCards). Each card loads on its own and shows its own
// state (loading, computing with a spinner, connecting, not connected, a message, or its data) — never placeholder numbers.
import { useState } from 'react'
import { useAnimationFrame } from '../../../core/page'
import { locale } from '../../../core/i18n'
import { pal } from '../../../core/theme'
import { pct, num } from '../../../core/format'
import { monthFirstSlot, slotDate } from '../../../api/seasonality'
import { Painted } from '../kit/Painted'
import { M, mono, sans, cond, adv, text, textIn, textWrap, fill, strokeRect, rrect, ellipse, line, niceTicks, chartTooltip, elide, lighter, darker, alpha,
  AL, R, inR, ok, dash, type Rect, type G } from '../kit/qp'
import { col, wt } from './common'
import type { PerfLine } from './calc'

export type CardState = 'loading' | 'computing' | 'connecting' | 'notConnected' | 'message' | 'ready'
const cardTitleFont = cond(12, 600, 0.7), axisSans = sans(11)
const kAxis = () => M('#a1a1a1'), kAxisDim = () => M('#8a877e'), kGrid = () => M('#1a1a17'), kZero = () => M('#3e3a20')
/** "Jan" / "Janv." (Qt QLocale::monthName short, first letter up) */
export function monthShort(m0: number): string {
  const s = new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, m0, 15)))
  return s ? s[0].toUpperCase() + s.slice(1) : s
}
function centeredNote(g: G, r: Rect, s: string, sub = '') {
  const f = cond(14, 500)
  if (!sub) { textIn(g, f, M('#a8a49c'), r, AL.C, s); return }
  textIn(g, f, M('#a8a49c'), R(r.x, r.y + r.h / 2 - 16, r.w, 16), AL.C, s)
  textWrap(g, mono(9, 400, 1.2), M('#3e3b35'), R(r.x + 8, r.y + r.h / 2 + 2, r.w - 16, r.h / 2 - 4), sub, true)
}

// ------------------------------------------------------------------------------------------------ 3D pie
interface Slice { frac: number; top: string; side: string }
const rad = (deg: number) => (deg * Math.PI) / 180
/** Arc of an ellipse from a0 to a1 (Qt degrees: counter-clockwise from 3 o'clock). */
function arc(g: G, cx: number, cy: number, rx: number, ry: number, a0: number, a1: number, move: boolean) {
  const p0x = cx + rx * Math.cos(rad(a0)), p0y = cy - ry * Math.sin(rad(a0))
  if (move) g.moveTo(p0x, p0y); else g.lineTo(p0x, p0y)
  g.ellipse(cx, cy, rx, ry, 0, -rad(a0), -rad(a1), a1 > a0)
}
export function pie3d(g: G, cx: number, cy: number, rx: number, ry: number, depth: number, slices: Slice[], hole = 0) {
  const ang: [number, number][] = []; let a = 90
  for (const s of slices) { ang.push([a, a + s.frac * 360]); a += s.frac * 360 }
  slices.forEach((s, i) => {
    for (let k = -1; k <= 1; k++) {
      const lo = Math.max(ang[i][0], 180 + 360 * k), hi = Math.min(ang[i][1], 360 + 360 * k)
      if (hi <= lo) continue
      g.beginPath(); arc(g, cx, cy, rx, ry, lo, hi, true); arc(g, cx, cy + depth, rx, ry, hi, lo, false); g.closePath()
      const gr = g.createLinearGradient(cx - rx, 0, cx + rx, 0)
      gr.addColorStop(0, darker(s.side, 125)); gr.addColorStop(0.5, s.side); gr.addColorStop(1, darker(s.side, 140))
      g.fillStyle = gr; g.fill()
    }
  })
  slices.forEach((s, i) => {
    g.beginPath()
    if (hole <= 0) { g.moveTo(cx, cy); arc(g, cx, cy, rx, ry, ang[i][0], ang[i][1], false); g.closePath() }
    else { arc(g, cx, cy, rx, ry, ang[i][0], ang[i][1], true); arc(g, cx, cy, rx * hole, ry * hole, ang[i][1], ang[i][0], false); g.closePath() }
    const gx = cx - rx * 0.25, gy = cy - ry * 0.4
    const gr = g.createRadialGradient(gx, gy, 0, gx, gy, rx * 1.3)
    gr.addColorStop(0, lighter(s.top, 112)); gr.addColorStop(1, darker(s.top, 108))
    g.fillStyle = gr; g.fill(); g.strokeStyle = alpha(lighter(s.top, 130), 120); g.lineWidth = 0.8; g.stroke()
  })
  if (hole > 0) {
    const hx = rx * hole, hy = ry * hole
    g.save(); g.beginPath(); g.ellipse(cx, cy, hx, hy, 0, 0, Math.PI * 2); g.clip()
    g.fillStyle = M('#050403'); g.fill()
    slices.forEach((s, i) => {
      for (let k = -1; k <= 1; k++) {
        const lo = Math.max(ang[i][0], 360 * k), hi = Math.min(ang[i][1], 180 + 360 * k)
        if (hi <= lo) continue
        g.beginPath(); arc(g, cx, cy, hx, hy, lo, hi, true); arc(g, cx, cy + depth, hx, hy, hi, lo, false); g.closePath()
        g.fillStyle = darker(s.side, 130); g.fill()
      }
    })
    g.restore()
  }
}
const ellPoint = (cx: number, cy: number, rx: number, ry: number, deg: number) => [cx + rx * Math.cos(rad(deg)), cy - ry * Math.sin(rad(deg))]

// ------------------------------------------------------------------------------------------------ SheetCard
export interface CardProps {
  title: string; suffix?: string; state: CardState; message?: string; source?: string; frameless?: boolean
  body?: (g: G, b: Rect, W: number, H: number) => void
  placeholder?: (g: G, b: Rect, W: number, H: number, st: CardState) => boolean
  deps?: unknown[]; onMove?: (x: number, y: number) => void; onLeave?: () => void; tip?: (x: number, y: number) => string | null | undefined; cursor?: string
}
export function SheetCard(p: CardProps) {
  const [phase, setPhase] = useState(0)
  useAnimationFrame(() => setPhase((x) => (x + 1) % 24), 20, p.state === 'computing')
  const spinner = (g: G, cx: number, cy: number, r: number) => {
    ellipse(g, cx, cy, r, r, null, M('#3a3731'), 1.6)
    g.beginPath(); g.ellipse(cx, cy, r, r, 0, rad(phase * 15), rad(phase * 15) - rad(100), true)
    g.strokeStyle = M('#c8c4bc'); g.lineWidth = 1.6; g.lineCap = 'round'; g.stroke(); g.lineCap = 'butt'
  }
  return (
    <Painted deps={[p.title, p.suffix, p.state, p.message, p.source, phase, ...(p.deps ?? [])]} cursor={p.cursor}
      onMove={(m) => p.onMove?.(m.x, m.y)} onLeave={() => p.onLeave?.()} tip={p.tip}
      paint={(g, W, H) => {
        const msg = p.message ?? ''
        if (p.frameless && p.state === 'computing') {
          fill(g, R(0, 0, W, H), M('#040300'))
          spinner(g, W / 2, H / 2 - 8, 6)
          textIn(g, cond(12, 500), M('#b4b0a8'), R(0, H / 2 + 5, W, 16), AL.C, msg || wt('Computing...'))
          return
        }
        fill(g, R(0, 0, W, H), col.card()); strokeRect(g, R(0, 0, W, H), col.cardBorder())
        fill(g, R(1, 28, W - 2, 1), col.cardRule())
        const t = p.title.toUpperCase()
        text(g, cardTitleFont, col.cardTitle(), 9, 18.5, t)
        if (p.suffix) text(g, sans(9), M('#3a3731'), 9 + adv(cardTitleFont, t) + 7, 18.5, p.suffix)
        const b = R(1, 29, W - 2, H - 30)
        if (p.state === 'ready') { p.body?.(g, b, W, H); return }
        if (p.placeholder?.(g, b, W, H, p.state)) return
        if (p.state === 'loading') textIn(g, cond(12, 500), M('#45423c'), b, AL.C, wt('Loading...'))
        else if (p.state === 'computing') {
          spinner(g, b.x + b.w / 2, b.y + b.h / 2 - 10, 6)
          textIn(g, cond(12, 500), M('#b4b0a8'), R(b.x, b.y + b.h / 2 + 4, b.w, 16), AL.C, msg || wt('Computing...'))
        } else if (p.state === 'connecting') centeredNote(g, b, wt('Connecting…'), (p.source ?? '').toUpperCase())
        else if (p.state === 'notConnected') centeredNote(g, b, msg || wt('Not connected'), wt('DATA SOURCE NOT CONNECTED.'))
        else centeredNote(g, b, msg)
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ Retail
export interface RetailData { longPct: number; shortPct: number; source: string; updated: string | null }
export function RetailCard({ state, message, source, d }: { state: CardState; message?: string; source: string; d: RetailData | null }) {
  const tip = state === 'ready' && d ? `${d.source} · ${d.updated ? fmtDateTime(d.updated) : ''}` : ''
  return (
    <SheetCard title={wt('Retail Position')} state={state} message={message} source={source} deps={[d]} tip={() => tip}
      placeholder={(g, b, _W, H, st) => {
        if (st !== 'notConnected' && st !== 'connecting') return false
        const oy = Math.max(0, (H - 93) / 2), cx = b.x + b.w / 2, cy = 37 + oy, c = M('#a8a49c')
        g.save(); g.translate(cx, cy); g.rotate(-Math.PI / 4); g.strokeStyle = c; g.lineWidth = 1.3; g.lineCap = 'round'
        rrect(g, -3.5, -2, 7, 7, 1.5); g.stroke()
        g.beginPath(); g.moveTo(-1.6, -2); g.lineTo(-1.6, -5); g.moveTo(1.6, -2); g.lineTo(1.6, -5); g.moveTo(0, 5); g.lineTo(0, 9); g.stroke(); g.restore()
        g.strokeStyle = c; g.lineWidth = 1.2; g.beginPath(); g.moveTo(cx + 4, cy - 8); g.lineTo(cx + 2, cy - 4); g.lineTo(cx + 6, cy - 4); g.lineTo(cx + 3, cy); g.stroke()
        textIn(g, cond(13, 500), M('#c8c4bc'), R(b.x, 50 + oy, b.w, 16), AL.C, st === 'connecting' ? wt('Retail positioning connecting…') : wt('Retail positioning unavailable'))
        textWrap(g, cond(14, 500), M('#6e6a63'), R(b.x + 10, 72 + oy, b.w - 20, 34),
          st === 'connecting' ? (source ? source.toUpperCase() : wt('CONNECTING TO THE DATA SOURCE.')) : (message ? message.toUpperCase() : wt('DATA SOURCE NOT CONNECTED.')), true)
        return true
      }}
      body={(g, b) => {
        if (!d) return
        const L = d.longPct, S = d.shortPct, depth = 17, ryMax = (b.h - 30 - depth - 16) / 2
        const rx = Math.min(b.w * 0.307, ryMax / 0.68), ry = rx * 0.68
        const cx = b.x + b.w / 2, cy = b.y + (b.h - 30 - depth) / 2 + 3
        pie3d(g, cx, cy, rx, ry, depth, [{ frac: S / 100, top: M('#f46a6a'), side: M('#8a3030') }, { frac: L / 100, top: M('#1ed7ee'), side: M('#0d626d') }])
        const label = (mid: number, rr: number, p: string, w: string) => {
          const [x, y] = ellPoint(cx, cy, rx * rr, ry * rr, mid)
          textIn(g, cond(24, 700), M('#ffffff'), R(x - 50, y - 22, 100, 26), AL.C, p)
          textIn(g, cond(12, 700), M('#ffffff'), R(x - 50, y + 2, 100, 14), AL.C, w)
        }
        label(90 + (S / 100) * 180, S < 25 ? 0.62 : 0.55, `${Math.round(S)}%`, wt('SHORT'))
        label(90 + (S / 100) * 360 + (L / 100) * 180, 0.5, `${Math.round(L)}%`, wt('LONG'))
        const lf = sans(10), a = wt('Long %1%', Math.round(L)), s2 = wt('Short %1%', Math.round(S))
        const w = 10 + adv(lf, a) + 16 + 10 + adv(lf, s2)
        let x = b.x + b.w / 2 - w / 2; const y = b.y + b.h - 16
        ellipse(g, x + 3, y, 3, 3, M('#4ccfde')); text(g, lf, M('#4ccfde'), x + 10, y + 4, a); x += 10 + adv(lf, a) + 16
        ellipse(g, x + 3, y, 3, 3, M('#f25f6a')); text(g, lf, M('#f25f6a'), x + 10, y + 4, s2)
      }} />
  )
}
function fmtDateTime(iso: string) {
  const d = new Date(iso), p = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), o).format(d)
  return `${String(d.getDate()).padStart(2, '0')} ${p({ month: 'short' })} ${d.getFullYear()} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}
export function fmtDay(iso: string | null, pattern: 'dd MMM yyyy' | 'ddd dd MMM yyyy' | 'd MMM'): string {
  if (!iso) return ''
  const d = new Date(iso.slice(0, 10) + 'T12:00:00Z'), p = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), { ...o, timeZone: 'UTC' }).format(d)
  const dd = String(d.getUTCDate()).padStart(2, '0')
  if (pattern === 'd MMM') return `${d.getUTCDate()} ${p({ month: 'short' })}`
  if (pattern === 'dd MMM yyyy') return `${dd} ${p({ month: 'short' })} ${d.getUTCFullYear()}`
  return `${p({ weekday: 'short' })} ${dd} ${p({ month: 'short' })} ${d.getUTCFullYear()}`
}

// ------------------------------------------------------------------------------------------------ COT
export interface CotSide { label: string; longPct: number | null; shortPct: number | null; reportDate: string | null; tip: string }
export function CotCard({ state, message, source, sides }: { state: CardState; message?: string; source: string; sides: CotSide[] }) {
  const [lastW, setLastW] = useState(0)
  const paintSides = (g: G, b: Rect, H: number, data: boolean) => {
    const n = Math.max(1, sides.length)
    sides.forEach((s, i) => {
      const cx = n === 1 ? b.x + b.w / 2 : b.x + b.w * (i === 0 ? 0.25 : 0.75), cy = H - 96
      if (data && ok(s.longPct)) {
        pie3d(g, cx, cy, 55, 27, 11, [{ frac: s.shortPct! / 100, top: M('#f06563'), side: M('#862e2e') }, { frac: s.longPct / 100, top: M('#10d3e7'), side: M('#0b5c66') }], 0.5)
        const f = mono(11, 700), l = `L ${Math.round(s.longPct)}%`, sh = `S ${Math.round(s.shortPct!)}%`, w = adv(f, l) + 8 + adv(f, sh)
        text(g, f, M('#2dd5ee'), cx - w / 2, H - 40, l); text(g, f, M('#f06563'), cx - w / 2 + adv(f, l) + 8, H - 40, sh)
      } else textIn(g, mono(11), M('#45413a'), R(cx - 40, cy - 10, 80, 20), AL.C, '–')
      textIn(g, cond(12, 700), M('#a8a49c'), R(cx - 60, H - 24, 120, 16), AL.C, s.label)
    })
  }
  return (
    <SheetCard title={wt('COT Position')} state={state} message={message} source={source} deps={[sides]}
      tip={(x) => {
        if (state !== 'ready') return ''
        const i = sides.length === 2 && x > lastW / 2 ? 1 : 0
        const s = sides[i]
        if (!s) return ''
        return wt('%1 · non-commercial long %2% / short %3%\nreport %4%5', s.label, num(s.longPct, 1), num(s.shortPct, 1), fmtDay(s.reportDate, 'dd MMM yyyy'), s.tip ? '\n' + s.tip : '')
      }}
      placeholder={(g, b, W, H, st) => { if (W !== lastW) setTimeout(() => setLastW(W)); if (st === 'message') return false; paintSides(g, b, H, false); return true }}
      body={(g, b, W, H) => { if (W !== lastW) setTimeout(() => setLastW(W)); paintSides(g, b, H, true) }} />
  )
}

// ------------------------------------------------------------------------------------------------ Data compare
export interface CompareRow { label: string; values: string[]; tips: string[]; dates: string[]; differs: boolean[] }
export function DataCompareCard({ state, message, source, cols, rows }: { state: CardState; message?: string; source: string; cols: string[]; rows: CompareRow[] }) {
  const [w, setW] = useState(0)
  const geo = (W: number) => { const b = R(1, 29, W - 2, 0); return { right: b.x + b.w - 7, colW: b.w < 340 ? 64 : 85 } }
  return (
    <SheetCard title={wt('Data Compare')} state={state} message={message} source={source} deps={[cols, rows]}
      tip={(x, y) => {
        if (state !== 'ready') return ''
        const r = Math.floor((y - (29 + 25)) / 25.7), { right, colW } = geo(w)
        let c = -1
        cols.forEach((_, k) => { const rr = right - (cols.length - 1 - k) * colW; if (x > rr - colW && x <= rr) c = k })
        if (r >= 0 && r < rows.length && c >= 0 && rows[r].tips[c]) return rows[r].tips[c]
        if (r >= 0 && r < rows.length && c < 0) return rows[r].label
        return ''
      }}
      body={(g, b, W) => {
        if (W !== w) setTimeout(() => setW(W))
        const { right, colW } = geo(W)
        const hf = cond(10, 700), lf = cond(13, 500), vf = mono(12, 500), df = cond(10, 500)
        const hy = b.y + 13
        text(g, hf, M('#767465'), b.x + 7, hy + 4, wt('INDICATOR'))
        cols.forEach((c, k) => { const r = right - (cols.length - 1 - k) * colW; textIn(g, hf, M('#767465'), R(r - colW, hy - 8, colW, 16), AL.R | AL.VC, c) })
        let y = b.y + 25
        for (const row of rows) {
          fill(g, R(b.x, y, b.w, 1), M('#252117'))
          const lw = b.w - 14 - colW * cols.length
          textIn(g, lf, M('#8a8a80'), R(b.x + 7, y, lw, 26), AL.L | AL.VC, elide(lf, row.label, lw))
          cols.forEach((_, c) => {
            const differs = !!row.differs[c], val = row.values[c] ?? dash, v = (differs ? '≠ ' : '') + val
            const r = right - (cols.length - 1 - c) * colW
            textIn(g, vf, val === dash ? M('#55524b') : differs ? pal().accent : M('#ede8df'), R(r - colW, y, colW, 26), AL.R | AL.VC, v)
            const d = row.dates[c]
            if (d) {
              const room = colW - adv(vf, v) - 5
              if (adv(df, d) <= room + 4) textIn(g, df, M('#767465'), R(r - colW - 4, y, room + 4, 26), AL.R | AL.VC, d)
            }
          })
          y += 25.7
        }
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ Meeting compare
export interface MeetingBucket { label: string; prob: number | null }
export interface MeetingHalf { name: string; state: CardState; msg: string; meeting: string | null; buckets: MeetingBucket[]; source: string }
export function MeetingCard({ halves, source }: { halves: MeetingHalf[]; source: string }) {
  const any = halves.some((h) => h.state === 'ready')
  const [w, setW] = useState(0)
  const paintHalf = (g: G, h: Rect, hf: MeetingHalf) => {
    textIn(g, cond(10, 700, 0.8), M('#8a877e'), R(h.x, h.y + 5, h.w, 16), AL.C, hf.name.toUpperCase())
    const plot = R(h.x + 50, h.y + 46, h.w - 68, h.h - 46 - 33)
    if (hf.state !== 'ready' && hf.state !== 'connecting') {
      if (hf.state === 'notConnected') {
        const r = R(h.x + 14, h.y + 40, h.w - 28, h.h - 50)
        textIn(g, sans(12), M('#b8b4ac'), R(r.x, r.y + r.h / 2 - 30, r.w, 18), AL.C, wt('No market pricing'))
        textWrap(g, sans(10), M('#5e5a53'), R(r.x, r.y + r.h / 2 - 6, r.w, r.h / 2), hf.msg, true)
      } else centeredNote(g, plot, hf.msg)
      return
    }
    const f = mono(10)
    for (let k = 0; k <= 5; k++) {
      const y = plot.y + plot.h - (plot.h * k) / 5
      fill(g, R(plot.x, y, plot.w, 1), k === 0 ? M('#2e2a18') : M('#1d1b12'))
      textIn(g, f, M('#8a877e'), R(h.x + 4, y - 8, 40, 16), AL.R | AL.VC, `${k * 20}%`)
    }
    const bk = hf.buckets
    if (hf.state !== 'ready' || !bk.length) return
    const slot = plot.w / bk.length, bw = slot * 0.7
    let imax = 0; bk.forEach((b, i) => { if ((b.prob ?? -1) > (bk[imax].prob ?? -1)) imax = i })
    bk.forEach((b, i) => {
      const v = ok(b.prob) ? b.prob : 0
      const x = plot.x + slot * i + (slot - bw) / 2, hh = Math.max(1.5, (plot.h * v) / 100)
      const hike = b.label.startsWith('+'), cut = b.label.startsWith('-')
      const c = i === imax ? M('#aab1ba') : hike ? M('#00bfbe') : cut ? M('#e0666b') : M('#aab1ba')
      g.save(); g.beginPath(); g.rect(x - 1, plot.y - 2, bw + 2, plot.h + 2); g.clip()
      rrect(g, x, plot.y + plot.h - hh, bw, hh + 2, 2); g.fillStyle = c; g.fill(); g.restore()
      const t = !ok(b.prob) ? dash : v < 1 ? '<1%' : num(v, 1) + '%'
      textIn(g, f, M('#8a877e'), R(x - 10, plot.y + plot.h - hh - 18, bw + 20, 14), AL.C, t)
      let lab = b.label
      if (slot < 62) lab = i === 2 ? wt('Hold') : lab.replace('bps', '')
      textIn(g, f, M('#8a877e'), R(plot.x + slot * i - 4, plot.y + plot.h + 8, slot + 8, 14), AL.C, lab)
    })
  }
  const body = (g: G, b: Rect) => {
    const n = Math.max(1, halves.length)
    halves.forEach((hf, i) => {
      const h = R(b.x + (i * b.w) / n, b.y, b.w / n, b.h)
      if (i > 0) fill(g, R(h.x, h.y, 1, h.h), M('#232016'))
      paintHalf(g, h, hf)
    })
  }
  return (
    <SheetCard title={wt('Meeting Compare')} state={any ? 'ready' : 'connecting'} source={source} deps={[halves]}
      tip={(x) => {
        if (!halves.length) return ''
        const i = Math.max(0, Math.min(halves.length - 1, Math.floor(x / (w / halves.length))))
        const h = halves[i]
        let t = h.name
        if (h.state === 'ready') t += wt('\nNext meeting %1\n%2', fmtDay(h.meeting, 'ddd dd MMM yyyy'), h.source)
        else if (h.msg) t += '\n' + h.msg
        return t
      }}
      placeholder={(g, b, W, _H, st) => { if (W !== w) setTimeout(() => setW(W)); if (st !== 'connecting' && st !== 'notConnected') return false; body(g, b); return true }}
      body={(g, b, W) => { if (W !== w) setTimeout(() => setW(W)); body(g, b) }} />
  )
}

// ------------------------------------------------------------------------------------------------ Technical tiles
export interface Tile { key: string; value: string; bias: number; tip: string }
export function TechTilesCard({ state, message, tiles, cols }: { state: CardState; message?: string; tiles: Tile[]; cols: number }) {
  const [w, setW] = useState(0)
  const tileRect = (i: number, W: number) => {
    const b = R(1, 29, W - 2, 0), n = cols > 0 ? cols : Math.max(1, tiles.length), gap = 4, tw = (b.w - 14 - gap * (n - 1)) / n
    return R(b.x + 7 + (i % n) * (tw + gap), b.y + 7 + Math.floor(i / n) * 53, tw, 49)
  }
  return (
    <SheetCard title={wt('Technical Heatmap')} state={state} message={message} deps={[tiles, cols]}
      tip={(x, y) => {
        if (state !== 'ready') return ''
        for (let i = 0; i < tiles.length; i++) if (inR(tileRect(i, w), x, y)) return tiles[i].tip + wt('\nComputed by Deepwater from Yahoo daily candles.')
        return ''
      }}
      body={(g, _b, W) => {
        if (W !== w) setTimeout(() => setW(W))
        tiles.forEach((t, i) => {
          const r = tileRect(i, W)
          const bg = t.bias < 0 ? col.tileRed() : t.bias > 0 ? col.tileCyan() : col.tileGrey()
          rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fillStyle = bg; g.fill()
          g.strokeStyle = t.bias < 0 ? M('#552220') : t.bias > 0 ? M('#165058') : M('#2c2a27'); g.lineWidth = 1; g.stroke()
          textIn(g, cond(9, 600, 0.4), col.tileLabel(), R(r.x, r.y + 6, r.w, 13), AL.C, wt(t.key))
          textIn(g, cond(13, 600), t.bias < 0 ? col.tileRedText() : t.bias > 0 ? col.tileCyanText() : col.tileText(), R(r.x, r.y + 23, r.w, 18), AL.C, t.value)
        })
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ Index performance
export function IndexPerfCard({ state, message, a, b, hoverHook }: { state: CardState; message?: string; a: PerfLine | null; b: PerfLine | null; hoverHook?: null }) {
  const [mouse, setMouse] = useState<{ x: number; y: number } | null>(null)
  void hoverHook
  return (
    <SheetCard title={wt('Index Performance')} state={state} message={message} frameless deps={[a, b, mouse]}
      onMove={(x, y) => setMouse({ x, y })} onLeave={() => setMouse(null)}
      body={(g, bd, W, H) => {
        if (!a || !b) return
        let lo = Infinity, hi = -Infinity, t0 = Infinity, t1 = 0
        for (const l of [a, b]) l.pct.forEach((v, i) => { lo = Math.min(lo, v); hi = Math.max(hi, v); t0 = Math.min(t0, l.t[i]); t1 = Math.max(t1, l.t[i]) })
        if (!Number.isFinite(lo) || t1 <= t0) { centeredNote(g, bd, wt('No history')); return }
        const span = Math.max(hi - lo, 0.5); lo -= span * 0.04; hi += span * 0.04
        const ticks = niceTicks(lo, hi, 6)
        if (!ticks.length) { centeredNote(g, bd, wt('No history')); return }
        lo = Math.min(lo, ticks[0]); hi = Math.max(hi, ticks[ticks.length - 1])
        const dp = ticks.length > 1 && ticks[1] - ticks[0] >= 10 ? 0 : 1
        let lw = 0; for (const t of ticks) lw = Math.max(lw, adv(axisSans, num(t, dp) + '%'))
        const P = R(bd.x + lw + 16, bd.y + 34, bd.w - lw - 32, bd.h - 34 - 36)
        const Y = (v: number) => P.y + P.h - ((v - lo) / (hi - lo)) * P.h, X = (t: number) => P.x + ((t - t0) / (t1 - t0)) * P.w
        for (const t of ticks) {
          const y = Y(t)
          fill(g, R(P.x, y, P.w, 1), Math.abs(t) < 1e-9 ? M('#26241a') : kGrid())
          textIn(g, axisSans, kAxis(), R(bd.x, y - 8, lw + 10, 16), AL.R | AL.VC, num(t, dp) + '%')
        }
        const y0 = new Date(t0 * 1000).getUTCFullYear(), y1 = new Date(t1 * 1000).getUTCFullYear(), step = y1 - y0 > 6 ? 2 : 1
        for (let y = y0 + 1; y <= y1; y++) {
          if ((y - y0 - 1) % step) continue
          textIn(g, axisSans, kAxis(), R(X(Date.UTC(y, 0, 1) / 1000) - 30, P.y + P.h + 8, 60, 14), AL.C, String(y))
        }
        const draw = (l: PerfLine, c: string) => {
          g.beginPath(); l.pct.forEach((v, i) => (i ? g.lineTo(X(l.t[i]), Y(v)) : g.moveTo(X(l.t[i]), Y(v))))
          g.strokeStyle = c; g.lineWidth = 1.6; g.lineJoin = 'round'; g.lineCap = 'round'; g.stroke(); g.lineCap = 'butt'
        }
        draw(a, col.seriesBlue()); draw(b, col.seriesGold())
        const lf = sans(11), w = 2 * (28 + 6) + adv(lf, a.name) + 14 + adv(lf, b.name)
        let x = bd.x + bd.w / 2 - w / 2; const ly = bd.y + 17
        const item = (n: string, c: string) => {
          line(g, x, ly, x + 28, ly, c, 2)
          ellipse(g, x + 14, ly, 4.5, 4.5, M('#f2f2f2'), c, 2.4)
          text(g, lf, M('#c8c4bc'), x + 34, ly + 4, n); x += 34 + adv(lf, n) + 14
        }
        item(a.name, col.seriesBlue()); item(b.name, col.seriesGold())
        if (mouse && inR(P, mouse.x, mouse.y)) {
          const t = t0 + ((mouse.x - P.x) / P.w) * (t1 - t0)
          const lines = [fmtDay(new Date(t * 1000).toISOString(), 'dd MMM yyyy')], cols = [kAxisDim()]
          for (const l of [a, b]) {
            let i = l.t.findIndex((x2) => x2 >= t); if (i < 0) i = l.t.length - 1
            lines.push(`${l.name}  ${pct(l.pct[i], 1)}`); cols.push(l === a ? col.seriesBlue() : col.seriesGold())
            ellipse(g, X(l.t[i]), Y(l.pct[i]), 3, 3, M('#f2f2f2'), l === a ? col.seriesBlue() : col.seriesGold(), 1.5)
          }
          line(g, mouse.x, P.y, mouse.x, P.y + P.h, M('#8b8881'), 1, [4, 2])
          chartTooltip(g, mouse.x, mouse.y, lines, R(0, 0, W, H), cols)
        }
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ Seasonality
export interface SeasonData { firstYear: number; lastYear: number; pathFirstYear: number; pathLastYear: number; currentYear: number
  month: (number | null)[]; monthN: number[]; avgPath: (number | null)[]; curPath: (number | null)[] }
export function SeasonMonthCard({ state, message, s }: { state: CardState; message?: string; s: SeasonData | null }) {
  const [hover, setHover] = useState(-1)
  const plotOf = (W: number, H: number) => { const b = R(1, 29, W - 2, H - 30); return R(b.x + 54, b.y + 22, b.w - 66, b.h - 22 - 40) }
  const [size, setSize] = useState([0, 0])
  return (
    <SheetCard title={wt('Seasonality · By Month')} suffix={s && state === 'ready' ? `${s.firstYear}-${s.lastYear}` : ''} state={state} message={message} deps={[s, hover]}
      onMove={(x, y) => {
        const P = plotOf(size[0], size[1]); let h = -1
        if (inR(R(P.x, P.y - 10, P.w, P.h + 40), x, y)) h = Math.max(0, Math.min(11, Math.floor((x - P.x) / (P.w / 12))))
        if (h !== hover) setHover(h)
      }} onLeave={() => setHover(-1)}
      body={(g, b, W, H) => {
        if (W !== size[0] || H !== size[1]) setTimeout(() => setSize([W, H]))
        if (!s) return
        const P = plotOf(W, H)
        let m = 0; for (const v of s.month) if (ok(v)) m = Math.max(m, Math.abs(v))
        if (m <= 0) m = 1
        const probe = niceTicks(-m * 1.05, m * 1.05, 6), step = probe.length > 1 ? probe[1] - probe[0] : m
        const lim = Math.ceil((m * 1.02) / step) * step
        const ticks: number[] = []; for (let t = -lim; t <= lim + step * 1e-6; t += step) ticks.push(Math.abs(t) < step * 1e-6 ? 0 : t)
        const Y = (v: number) => P.y + P.h / 2 - (v / lim) * (P.h / 2)
        const dp = step < 0.1 ? 2 : step < 10 ? 1 : 0
        for (const t of ticks) { const y = Y(t); fill(g, R(P.x, y, P.w, 1), Math.abs(t) < 1e-9 ? kZero() : kGrid()); textIn(g, axisSans, kAxis(), R(b.x, y - 8, 46, 16), AL.R | AL.VC, num(t, dp) + '%') }
        const cur = new Date().getMonth(), slot = P.w / 12, bw = slot * 0.44
        let tipAt: [number, number, string[], string[]] | null = null
        for (let i = 0; i < 12; i++) {
          const cx = P.x + slot * (i + 0.5)
          textIn(g, sans(11), kAxisDim(), R(cx - slot / 2, P.y + P.h + 12, slot, 14), AL.C, monthShort(i))
          const v = s.month[i]
          if (!ok(v)) continue
          const y0 = Y(0), y1 = Y(v), r = R(cx - bw / 2, Math.min(y0, y1), bw, Math.max(1.5, Math.abs(y1 - y0)))
          if (i === cur) { fill(g, r, col.barNow()); g.strokeStyle = M('#ff9a3c'); g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1) }
          else fill(g, r, v >= 0 ? col.barPos() : col.barNeg())
          if (i === hover) tipAt = [cx, y1, [monthShort(i), pct(v, 2), wt('%1 years · %2-%3', s.monthN[i], s.firstYear, s.lastYear)], [kAxisDim(), v >= 0 ? col.up() : col.down(), kAxisDim()]]
        }
        if (tipAt) chartTooltip(g, tipAt[0], tipAt[1], tipAt[2], R(0, 0, W, H), tipAt[3])
      }} />
  )
}
export function YearPathCard({ state, message, s }: { state: CardState; message?: string; s: SeasonData | null }) {
  const [mouse, setMouse] = useState<{ x: number; y: number } | null>(null)
  return (
    <SheetCard title={wt('Seasonality · Year Path')} suffix={s && state === 'ready' ? `${s.pathFirstYear}-${s.pathLastYear}` : ''} state={state} message={message} deps={[s, mouse]}
      onMove={(x, y) => setMouse({ x, y })} onLeave={() => setMouse(null)}
      body={(g, b, W, H) => {
        if (!s) return
        const P = R(b.x + 44, b.y + 32, b.w - 56, b.h - 32 - 40)
        let lo = 0, hi = 0
        for (const v of [s.avgPath, s.curPath]) for (const x of v) if (ok(x)) { lo = Math.min(lo, x); hi = Math.max(hi, x) }
        const span = Math.max(hi - lo, 0.5), ticks = niceTicks(lo - span * 0.05, hi + span * 0.05, 9)
        if (ticks.length) { lo = Math.min(lo, ticks[0]); hi = Math.max(hi, ticks[ticks.length - 1]) }
        const Y = (v: number) => P.y + P.h - ((v - lo) / (hi - lo)) * P.h, X = (d: number) => P.x + (d / 365) * P.w
        const step = ticks.length > 1 ? ticks[1] - ticks[0] : 1
        for (const t of ticks) { const y = Y(t); fill(g, R(P.x, y, P.w, 1), Math.abs(t) < 1e-9 ? kZero() : kGrid()); textIn(g, axisSans, kAxis(), R(b.x, y - 8, 38, 16), AL.R | AL.VC, num(t, step < 1 ? 1 : 0) + '%') }
        for (let m = 0; m < 12; m++) textIn(g, sans(11), kAxisDim(), R(X(monthFirstSlot(m + 1)) - 20, P.y + P.h + 12, 40, 14), AL.C, monthShort(m))
        const path = (v: (number | null)[]) => { g.beginPath(); let st = false, fx = 0, lx = 0; v.forEach((x, d) => { if (!ok(x)) return; if (!st) { g.moveTo(X(d), Y(x)); st = true; fx = X(d) } else g.lineTo(X(d), Y(x)); lx = X(d) }); return st ? [fx, lx] : null }
        const ends = path(s.avgPath)
        if (ends) { g.lineTo(ends[1], Y(0)); g.lineTo(ends[0], Y(0)); g.closePath(); g.fillStyle = M('rgba(239,213,96,0.102)'); g.fill() }
        g.lineJoin = 'round'; g.lineCap = 'round'
        if (path(s.avgPath)) { g.strokeStyle = M('#efd560'); g.lineWidth = 1.6; g.stroke() }
        if (path(s.curPath)) { g.strokeStyle = col.seriesTeal(); g.lineWidth = 1.6; g.stroke() }
        g.lineCap = 'butt'
        const lf = sans(11), la = wt('Average %1-%2', s.pathFirstYear, s.pathLastYear), lc = String(s.currentYear)
        let x = b.x + b.w - 14 - adv(lf, lc) - 22 - 26 - adv(lf, la) - 22
        const ly = b.y + 15
        fill(g, R(x, ly - 2, 14, 4), M('#efd560')); text(g, lf, M('#c8c4bc'), x + 20, ly + 4, la)
        x += 20 + adv(lf, la) + 26
        fill(g, R(x, ly - 2, 14, 4), col.seriesTeal()); text(g, lf, M('#c8c4bc'), x + 20, ly + 4, lc)
        if (mouse && inR(P, mouse.x, mouse.y)) {
          const d = Math.max(0, Math.min(365, Math.round(((mouse.x - P.x) / P.w) * 365)))
          const sd = slotDate(d)
          const lines = [`${sd.d} ${new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(new Date(Date.UTC(2024, sd.m - 1, 15)))}`], cols = [kAxisDim()]
          if (ok(s.avgPath[d])) { lines.push(wt('Average %1', pct(s.avgPath[d], 2))); cols.push(M('#efd560')) }
          if (ok(s.curPath[d])) { lines.push(`${s.currentYear}  ${pct(s.curPath[d], 2)}`); cols.push(col.seriesTeal()) }
          line(g, X(d), P.y, X(d), P.y + P.h, M('#8b8881'), 1, [4, 2])
          chartTooltip(g, mouse.x, mouse.y, lines, R(0, 0, W, H), cols)
        }
      }} />
  )
}
