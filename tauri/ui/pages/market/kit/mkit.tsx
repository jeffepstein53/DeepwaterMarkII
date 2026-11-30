// Widgets shared by the Technical Heatmap and Liquidity pages (the Qt app's MarketKit): semantic colours, page backdrop,
// title strip (glyph, pulsing dot, letter-spaced title, blinking block cursor), info badge, KPI card, chip group, search box.
import { useRef, useState, type ReactNode } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useAnimationFrame } from '../../../core/page'
import { t } from '../../../core/i18n'
import { isDefault, isDark, pal, parse } from '../../../core/theme'
import { Painted } from './Painted'
import { M, mono, sans, adv, text, textIn, fill, rrect, ellipse, brackets, elide, metrics, alpha, mix, AL, R, inR, type F, type G, type Rect } from './qp'

export const tt = (s: string, ...a: unknown[]) => t('technical', s, ...a)
const SEM = { cyan: '#22d3ee', red: '#f87171', gold: '#facc15', violet: '#a78bfa', grey: '#a3a09a', goldFill: '#fcd515', goldText: '#fce56b', chipText: '#95928d',
  chipCount: '#62605a', muted: '#6b6a5e', dim: '#51504e', subtle: '#1a1815', page: '#050402', cell: '#060503', panel: '#0b0802', panelBorder: '#3f3826',
  bracket: '#8a7d60', strip: '#3f3a1a', white: '#fffffa' }
export function sem(): typeof SEM {
  if (isDefault()) return SEM
  const o = {} as typeof SEM
  for (const k of Object.keys(SEM) as (keyof typeof SEM)[]) o[k] = M(SEM[k])
  return o
}
export function ago(tSec: number, nowSec = Date.now() / 1000): string {
  const s = Math.max(0, Math.floor(nowSec - tSec))
  if (s < 60) return tt('%1s ago', s)
  if (s < 3600) return tt('%1m ago', Math.floor(s / 60))
  if (s < 86400) return tt('%1h ago', Math.floor(s / 3600))
  return tt('%1d ago', Math.floor(s / 86400))
}
const relLum = (c: string) => { const x = parse(c); const ch = (v: number) => (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)); return 0.2126 * ch(x.r) + 0.7152 * ch(x.g) + 0.0722 * ch(x.b) }
/** Text on a filled tile: near-black or white when the mapped pair falls under 3.5:1 (identity for Deepwater). */
export function readable(text: string, fillC: string): string {
  if (isDefault()) return text
  const lt = relLum(text), lf = relLum(fillC)
  if ((Math.max(lt, lf) + 0.05) / (Math.min(lt, lf) + 0.05) >= 3.5) return text
  return lf > 0.22 ? '#101010' : '#ffffff'
}
/** Page background: warm near-black, a faint 64 px grid and a soft warm glow under the title strip. */
export function paintBackdrop(g: G, W: number, H: number, glowTop: number, offX = 0, offY = 0) {
  fill(g, R(0, 0, W, H), sem().page)
  g.strokeStyle = M('rgb(10,8,5)'); g.lineWidth = 1; g.beginPath()
  for (let x = 63 - (offX % 64); x < W; x += 64) { g.moveTo(x + 0.5, 0); g.lineTo(x + 0.5, H) }
  for (let y = 63 - (offY % 64); y < H; y += 64) { g.moveTo(0, y + 0.5); g.lineTo(W, y + 0.5) }
  g.stroke()
  const gr = g.createLinearGradient(0, glowTop, 0, glowTop + 220)
  gr.addColorStop(0, M('rgba(30,22,4,0.235)')); gr.addColorStop(1, M('rgba(30,22,4,0)'))
  fill(g, R(0, glowTop, W, 220), gr)
}
/** Text with a soft halo in its colour (KPI values). */
export function glowText(g: G, f: F, x: number, base: number, s: string, c: string, strength = 3) {
  if (!isDark()) strength = 0
  const halo = alpha(c, 13)
  for (let r = strength; r >= 1; r--) for (let k = 0; k < 8; k++) { const a = (k * Math.PI) / 4; text(g, f, halo, x + r * Math.cos(a), base + r * Math.sin(a), s) }
  text(g, f, c, x, base, s)
}

// ------------------------------------------------------------------------------------------------ TitleStrip
const titleFont = mono(10, 400, 2.5)
export function titleRight(title: string, room = -1) {
  if (room === 0) return 32
  const s = room < 0 ? title : elide(titleFont, title, room)
  return Math.floor(50 + adv(titleFont, s) + 4 + 9)
}
export function TitleStrip({ title, glyph, height, after, right, room = -1 }: { title: string; glyph: 'pulse' | 'menu'; height: number; after?: ReactNode; right?: ReactNode; room?: number }) {
  const t0 = useRef(performance.now())
  const shown = room < 0 ? title : room === 0 ? '' : elide(titleFont, title, room)
  const tr = titleRight(title, room)
  const cv = useCanvas((g, W, H) => {
    const cy = H / 2
    const gr = g.createLinearGradient(0, 0, 0, H); gr.addColorStop(0, M('#181205')); gr.addColorStop(1, M('#0d0802'))
    fill(g, R(0, 0, W, H), gr); fill(g, R(0, H - 1, W, 1), sem().strip)
    g.lineCap = 'round'; g.lineJoin = 'round'
    if (glyph === 'pulse') {
      g.beginPath(); g.moveTo(12, cy); g.lineTo(15.5, cy); g.lineTo(18, cy - 6); g.lineTo(21, cy + 6); g.lineTo(23.5, cy); g.lineTo(26, cy)
      g.strokeStyle = M('#d8c97a'); g.lineWidth = 1.4; g.stroke()
    } else {
      g.strokeStyle = M('#d7cb88'); g.lineWidth = 1.3
      for (let i = 0; i < 3; i++) {
        const y = cy - 4.5 + i * 4.5
        g.beginPath(); g.moveTo(14, y); g.bezierCurveTo(15.5, y - 1.6, 17, y - 1.6, 18.5, y); g.bezierCurveTo(20, y + 1.6, 21.5, y + 1.6, 23, y); g.bezierCurveTo(23.6, y - 0.7, 24.3, y - 0.9, 25, y - 0.6); g.stroke()
      }
    }
    g.lineCap = 'butt'
    text(g, titleFont, sem().muted, 50, cy + metrics(titleFont).cap / 2, shown)
    const el = performance.now() - t0.current
    const k = 0.5 + 0.5 * Math.sin((el / 2000) * 2 * Math.PI)
    const dot = mix(M('#6e6819'), M('#fbe32c'), k)
    const rg = g.createRadialGradient(38, cy, 0, 38, cy, 7); rg.addColorStop(0, alpha(dot, 110 * k)); rg.addColorStop(1, alpha(dot, 0))
    ellipse(g, 38, cy, 7, 7, rg); ellipse(g, 38, cy, 4, 4, dot)
    if (Math.floor(el / 1000) % 2 === 0 && room !== 0) fill(g, R(tr - 9, cy - 6.5, 8, 12), pal().accent)
  }, [title, glyph, room])
  // the frames change only the pulsing dot (and, once a second, the cursor block): only those squares are painted again
  const lastCursor = useRef(-1)
  useAnimationFrame(() => {
    const c = cv.current
    if (!c) return
    const cy = c.clientHeight / 2, on = Math.floor((performance.now() - t0.current) / 1000) % 2
    if (on === lastCursor.current) cv.repaintRect(30, cy - 8, 16, 16)
    else { lastCursor.current = on; cv.repaintRect(30, cy - 8, Math.max(16, tr - 30), 16) }
  }, 10)
  return (
    <div style={{ position: 'relative', height }}>
      <canvas ref={cv} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%' }} />
      <div style={{ position: 'absolute', inset: 0, display: 'flex', alignItems: 'center', gap: 8, paddingRight: 14, paddingLeft: tr + 18 }}>
        {after}
        <div style={{ flex: 1 }} />
        {right}
      </div>
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ Badge
const badgeFont = mono(9, 700, 1)
export const badgeWidth = (s: string) => Math.floor(adv(badgeFont, s) + 22)
export function Badge({ text: s, progress = -1, tip, maxW }: { text: string; progress?: number; tip?: string; maxW?: number }) {
  const w = Math.min(badgeWidth(s), maxW ?? 1e9)
  return (
    <div style={{ width: w, height: 18, flex: 'none' }}>
      <Painted deps={[s, progress]} tip={() => tip ?? ''} paint={(g, W, H) => {
        rrect(g, 0.5, 0.5, W - 1, H - 1, 2); g.fillStyle = M('#1d1702'); g.fill(); g.strokeStyle = M('#a08a1c'); g.lineWidth = 1; g.stroke()
        if (progress >= 0) fill(g, R(1, H - 3, (W - 2) * Math.max(0, Math.min(1, progress)), 2), alpha(pal().accent, 160))
        ellipse(g, 8, H / 2, 1.6, 1.6, M('#fff189'))
        textIn(g, badgeFont, readable(M('#fff189'), M('#1d1702')), R(13, 0, W - 13, H), AL.L | AL.VC, elide(badgeFont, s, W - 15))
      }} />
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ KpiCard
export function KpiCard({ label, value, valueColor, sub, accent, valuePx = 30, valueWeight = 500, labelPx = 10, labelSpacing = 2.6, custom, tip, deps = [] }: {
  label: string; value?: string; valueColor?: string; sub?: string; accent?: string | null; valuePx?: number; valueWeight?: number; labelPx?: number; labelSpacing?: number
  custom?: (g: G, r: Rect) => void; tip?: string; deps?: unknown[]
}) {
  const [W, setW] = useState(0)
  const lines = (w: number): [string[], F] => {
    const room = w - 16
    let lf = mono(labelPx, 400, labelSpacing)
    if (adv(lf, label) > room) lf = mono(labelPx, 400, 0.6)
    if (adv(lf, label) <= room || sub || !label.includes(' ')) return [[label], lf]
    const words = label.split(' ')
    let first = words[0], i = 1
    while (i < words.length && adv(lf, first + ' ' + words[i]) <= room) first += ' ' + words[i++]
    return [[first, words.slice(i).join(' ')], lf]
  }
  const elided = () => { const [l, f] = lines(W); return l.some((x) => adv(f, x) > W - 16) }
  return (
    <Painted deps={[label, value, valueColor, sub, accent, valuePx, labelPx, labelSpacing, ...deps]} tip={() => (elided() ? (tip ? label + '\n' + tip : label) : tip ?? '')}
      paint={(g, w, h) => {
        if (w !== W) setTimeout(() => setW(w))
        fill(g, R(0, 0, w, h), M('#0c0801')); g.strokeStyle = M('#40392a'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, w - 1, h - 1)
        if (accent) {
          const gr = g.createLinearGradient(0, 2, 0, 16); gr.addColorStop(0, alpha(accent, 45)); gr.addColorStop(1, alpha(accent, 0))
          fill(g, R(1, 2, w - 2, 14), gr); fill(g, R(0, 0, w, 2), accent)
        }
        brackets(g, R(3, 3, w - 6, h - 6), M('#7a735c'), 9)
        const [ls, lf] = lines(w)
        ls.forEach((l, i) => text(g, lf, M('#62665d'), 11, ls.length === 1 ? 20 : 17 + i * 11, elide(lf, l, w - 16)))
        const dy = ls.length > 1 ? 7 : 0
        if (custom) { custom(g, R(11, 26 + dy, w - 22, h - 30 - dy)); return }
        const vf = mono(valuePx, valueWeight)
        glowText(g, vf, 12, sub ? 51 : h - 15, value ?? '', valueColor ?? sem().grey, valuePx >= 26 ? 3 : 2)
        if (sub) text(g, sans(10), M('#737069'), 13, 70, sub)
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ ChipGroup
export interface Chip { label: string; count: number; color?: string }
const chipFont = mono(10, 500, 1.9), countFont = mono(10, 400, 1)
const natW = (c: Chip) => adv(chipFont, c.label) - 1.9 + 18 + (c.count >= 0 ? 5 + adv(countFont, String(c.count)) - 1 : 0)
export function chipRects(chips: Chip[], wrapW: number, rowH: number): Rect[] {
  const out: Rect[] = []
  if (wrapW > 0) {
    const nw = chips.map(natW), avail = wrapW - 4
    let y = 2
    for (let i = 0; i < nw.length;) {
      let j = i, sum = 0
      while (j < nw.length && (j === i || sum + 1 + nw[j] <= avail)) { sum += (j > i ? 1 : 0) + nw[j]; j++ }
      const extra = Math.max(0, (avail - sum) / (j - i))
      let x = 2
      for (let k = i; k < j; k++) { out.push(R(x, y, nw[k] + extra, rowH - 4)); x += nw[k] + extra + 1 }
      y += rowH; i = j
    }
    return out
  }
  let x = 2
  for (const c of chips) { const w = natW(c); out.push(R(x, 2, w, 27 - 4)); x += w + 1 }
  return out
}
export const chipsWidth = (chips: Chip[]) => { const r = chipRects(chips, 0, 27); return r.length ? Math.floor(r[r.length - 1].x + r[r.length - 1].w + 3) : 10 }
export const chipsHeight = (chips: Chip[], wrapW: number, rowH: number) => { if (wrapW <= 0) return 27; const r = chipRects(chips, wrapW, rowH); return r.length ? Math.floor(r[r.length - 1].y + r[r.length - 1].h) + 2 : rowH }
export function ChipGroup({ chips, current, onChange, wrapW = 0, rowH = 27 }: { chips: Chip[]; current: number; onChange: (i: number) => void; wrapW?: number; rowH?: number }) {
  const [hover, setHover] = useState(-1)
  const rs = chipRects(chips, wrapW, rowH)
  const hit = (x: number, y: number) => rs.findIndex((r) => inR(r, x, y))
  return (
    <Painted deps={[chips, current, hover, wrapW, rowH]} cursor="pointer" onMove={(m) => setHover(hit(m.x, m.y))} onLeave={() => setHover(-1)}
      onDown={(m) => { const i = hit(m.x, m.y); if (i >= 0 && i !== current) onChange(i) }}
      paint={(g, W, H) => {
        const s = sem()
        fill(g, R(0, 0, W, H), s.cell); g.strokeStyle = s.subtle; g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
        const fm = metrics(chipFont)
        rs.forEach((r, i) => {
          const c = chips[i], on = i === current, hov = i === hover && !on
          if (on) {
            for (let k = 3; k >= 1; k--) { rrect(g, r.x - k, r.y - k, r.w + 2 * k, r.h + 2 * k, 2 + k); g.fillStyle = alpha(s.goldFill, 26 + (3 - k) * 14); g.fill() }
            rrect(g, r.x, r.y, r.w, r.h, 2); g.fillStyle = s.goldFill; g.fill()
          }
          const by = r.y + r.h / 2 + fm.cap / 2
          const lf = hov ? mono(10, 700, 1.9) : chipFont
          let tx = r.x + 9
          if (wrapW > 0) tx += (r.w - natW(c)) / 2
          text(g, lf, on ? readable(M('#1a1400'), s.goldFill) : hov ? s.goldText : c.color ?? s.chipText, tx, by, c.label)
          if (c.count >= 0) {
            const onCount = isDefault() ? M('#3a3000') : alpha(readable(M('#1a1400'), s.goldFill), 170)
            text(g, countFont, on ? onCount : hov ? s.goldText : s.chipCount, tx + adv(chipFont, c.label) - 1.9 + 5, by, String(c.count))
          }
        })
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ SearchBox
export function SearchBox({ placeholder, upper, value, onChange, autoFocus, onKey, inputRef }: {
  placeholder: string; upper: boolean; value: string; onChange: (s: string) => void; autoFocus?: boolean; onKey?: (e: React.KeyboardEvent) => void
  inputRef?: React.RefObject<HTMLInputElement | null>
}) {
  const s = sem()
  return (
    <div style={{ position: 'absolute', inset: 0, background: s.page, border: `1px solid ${s.subtle}` }}>
      <svg width="20" height="100%" style={{ position: 'absolute', left: 0, top: 0 }} viewBox="0 0 20 25" preserveAspectRatio="xMinYMid meet">
        <circle cx="12" cy="12" r="3.2" fill="none" stroke={M('#64635e')} strokeWidth="1.1" /><line x1="14.4" y1="14.4" x2="16.2" y2="16.2" stroke={M('#64635e')} strokeWidth="1.1" />
      </svg>
      <input ref={inputRef} className="mk-input" value={value} placeholder={placeholder} spellCheck={false} autoFocus={autoFocus} onKeyDown={onKey}
        onChange={(e) => onChange(e.target.value)}
        style={{ position: 'absolute', left: 22, top: 0, right: 4, height: '100%', color: pal().text, font: `400 12px var(--mono)`,   // Qt: the app style sheet's QLineEdit font (JetBrains Mono 12) overrides setFont's family and size
          letterSpacing: upper ? 1.5 : 0, ['--ph' as string]: M(upper ? '#64635e' : '#4d4741') }} />
    </div>
  )
}
