// Widgets of the Markets Watch list (the Qt app's WatchList: all painted to match the reference frames).
import { useRef, useState } from 'react'
import { pct, num } from '../../../core/format'
import { isDark } from '../../../core/theme'
import { Painted } from '../kit/Painted'
import { useImages } from '../kit/images'
import { M, mono, sans, adv, text, textIn, elide, fill, strokeRect, rrect, poly, brackets, ellipse, AL, R, inR, dash, ok, type Rect } from '../kit/qp'
import { col, wt, drawIcon, iconWidth, stockNameColor, onAccentText } from './common'
import { drawStar } from '../kit/watchlist'

// ------------------------------------------------------------------------------------------------ HeroHeader
export const heroHeight = (compact: boolean) => (compact ? 62 : 126)
export function HeroHeader({ count, compact }: { count: number; compact: boolean }) {
  return (
    <Painted deps={[count, compact]} style={{ pointerEvents: 'none' }} paint={(g, w) => {
      if (!compact) text(g, mono(10, 400, 3), M('#5e5956'), 20, 31, wt('MARKET WATCH'))
      const tf = mono(compact ? 32 : 51, 800, compact ? -0.5 : -0.8), title = wt('MARKETS')
      const base = compact ? 43 : 92, sub = compact ? 43 : 99
      text(g, tf, col.text(), 19, base, title)
      const x0 = 20 + adv(tf, title) + (compact ? 16 : 19)
      const nb = mono(compact ? 12 : 13, 700, 2), sb = mono(compact ? 12 : 13, 400, 2.6), n = String(count)
      text(g, nb, M('#fff9f6'), x0, sub, n)
      const x1 = x0 + adv(nb, n) + 7
      text(g, sb, M('#8a857c'), x1, sub, elide(sb, wt('LIVE MARKETS · QUOTES REFRESH EVERY 20S'), w - 20 - x1))
      const y = compact ? 56.5 : 119.5, x2 = w - 20
      const gr = g.createLinearGradient(20, 0, x2, 0)
      ;([[0, '#d6d0b7'], [0.18, '#aca48f'], [0.38, '#726d5e'], [0.58, '#2d2c24'], [0.95, '#151006'], [1, 'rgba(21,16,6,0)']] as [number, string][]).forEach(([k, c]) => gr.addColorStop(k, M(c)))
      const h = g.createLinearGradient(20, 0, x2, 0)
      h.addColorStop(0, M('rgba(67,56,30,0.627)')); h.addColorStop(0.5, M('rgba(45,38,0,0.235)')); h.addColorStop(1, 'rgba(0,0,0,0)')
      g.fillStyle = h; g.fillRect(20, y - 1.5, x2 - 20, 3)
      g.fillStyle = gr; g.fillRect(20, y - 0.5, x2 - 20, 1)
    }} />
  )
}

// ------------------------------------------------------------------------------------------------ SearchBox
export function SearchBox({ value, onChange, count, inputRef, onKey }: {
  value: string; onChange: (s: string) => void; count: number; inputRef: React.RefObject<HTMLInputElement | null>; onKey: (e: React.KeyboardEvent<HTMLInputElement>) => void
}) {
  const [focus, setFocus] = useState(false)
  return (
    <div onMouseDown={(e) => { if (e.target !== inputRef.current) { e.preventDefault(); inputRef.current?.focus() } }}
      style={{ position: 'absolute', inset: 0, background: M('#030302'), border: `1px solid ${focus ? M('#4a401a') : M('#1a1b14')}`, cursor: 'text' }}>
      <svg style={{ position: 'absolute', left: 11, top: 'calc(50% - 13px)' }} width="26" height="26">
        <circle cx="11" cy="12" r="5.6" fill="none" stroke={M('#d4b020')} strokeWidth="1.6" />
        <line x1="15.2" y1="16.2" x2="18.6" y2="19.6" stroke={M('#d4b020')} strokeWidth="1.6" />
      </svg>
      <input ref={inputRef} value={value} spellCheck={false} placeholder={wt('Search %1 markets — EUR/USD, Gold, Nvidia, Bitcoin…', count)}
        onChange={(e) => onChange(e.target.value)} onFocus={() => setFocus(true)} onBlur={() => setFocus(false)} onKeyDown={onKey}
        className="mw-search" style={{ position: 'absolute', left: 40, top: 0, right: 52, height: '100%', background: 'transparent', border: 'none', padding: 0, margin: 0,
          font: `400 17px var(--mono)`, color: M('#edeae3'), outline: 'none', borderRadius: 0, ['--ph' as string]: M('#4a4a47') }} />
      <div style={{ position: 'absolute', right: 15, top: 'calc(50% - 12px)', width: 23, height: 24, border: `1px solid ${M('#201a15')}`, borderRadius: 2,
        display: 'flex', alignItems: 'center', justifyContent: 'center', font: '400 12px var(--mono)', color: M('#5a5650') }}>/</div>
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ CategoryPills
const pillFont = mono(12, 700, 1.6), badgeFont = mono(10, 500, 0.8)
export function pillRects(labels: string[], counts: number[], wrapW: number): Rect[] {
  const out: Rect[] = []; let x = 0, y = 0
  const h = wrapW > 0 ? 34 : 28
  labels.forEach((l, i) => {
    const w = 11 + adv(pillFont, l) + 7 + adv(badgeFont, String(counts[i] ?? 0)) + 8 + 9
    if (wrapW > 0 && x > 0 && x + w > wrapW) { x = 0; y += h + 8 }
    out.push(R(x, y, w, h)); x += w + 8
  })
  return out
}
export function CategoryPills({ labels, counts, current, onChange, wrapW }: { labels: string[]; counts: number[]; current: number; onChange: (i: number) => void; wrapW: number }) {
  const [hover, setHover] = useState(-1)
  const rs = pillRects(labels, counts, wrapW)
  const hit = (x: number, y: number) => rs.findIndex((r) => inR(r, x, y))
  return (
    <Painted deps={[labels.join(), counts.join(), current, hover, wrapW]} cursor="pointer"
      onMove={(m) => setHover(hit(m.x, m.y))} onLeave={() => setHover(-1)}
      onDown={(m) => { const i = hit(m.x, m.y); if (i >= 0 && i !== current) onChange(i) }}
      paint={(g) => {
        rs.forEach((r, i) => {
          const on = i === current, hov = i === hover
          if (on) fill(g, r, col.gold())
          else { fill(g, r, M('#060303')); strokeRect(g, r, hov ? M('#4a401a') : col.subtle()) }
          const lw = adv(pillFont, labels[i])
          textIn(g, pillFont, on ? onAccentText() : hov ? col.gold() : col.muted(), R(r.x + 11, r.y, lw + 4, r.h), AL.L | AL.VC, labels[i])
          const n = String(counts[i] ?? 0)
          const b = R(r.x + 11 + lw + 7, r.y + r.h / 2 - 8, adv(badgeFont, n) + 8, 16)
          rrect(g, b.x, b.y, b.w, b.h, 1.5); g.fillStyle = on ? col.goldDark() : M('#1d1a14'); g.fill()
          textIn(g, badgeFont, on ? onAccentText() : M('#8a8780'), b, AL.C, n)
        })
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ Segmented
const segLabelFont = mono(10, 400, 2.3), segFont = mono(11, 700, 1.4)
export function segRects(label: string, items: string[], tall: boolean): Rect[] {
  const out: Rect[] = []; let x = adv(segLabelFont, label) + 10 + 4
  for (const s of items) { const w = adv(segFont, s) + (tall ? 26 : 18); out.push(R(x, 3, w, tall ? 30 : 18)); x += w + 2 }
  return out
}
export const segWidth = (label: string, items: string[], tall: boolean) => { const r = segRects(label, items, tall); const l = r[r.length - 1]; return Math.floor(l.x + l.w) + 5 }
export function Segmented({ label, items, current, onChange, tall }: { label: string; items: string[]; current: number; onChange: (i: number) => void; tall: boolean }) {
  const [hover, setHover] = useState(-1)
  const rs = segRects(label, items, tall)
  const hit = (x: number, y: number) => rs.findIndex((r) => inR(R(r.x - 1, r.y - 3, r.w + 2, r.h + 6), x, y))
  return (
    <Painted deps={[label, items.join(), current, hover, tall]} cursor={hover >= 0 ? 'pointer' : 'default'}
      onMove={(m) => setHover(hit(m.x, m.y))} onLeave={() => setHover(-1)}
      onDown={(m) => { const i = hit(m.x, m.y); if (i >= 0 && i !== current) onChange(i) }}
      paint={(g, _w, h) => {
        const lw = adv(segLabelFont, label) + 10
        textIn(g, segLabelFont, col.label(), R(0, 0, lw, h), AL.L | AL.VC, label)
        const last = rs[rs.length - 1]
        strokeRect(g, R(lw, 0, last.x + last.w + 4 - lw, h), M('#202212'))
        rs.forEach((r, i) => {
          const on = i === current
          if (on) { rrect(g, r.x, r.y, r.w, r.h, 1.5); g.fillStyle = col.gold(); g.fill() }
          textIn(g, segFont, on ? onAccentText() : i === hover ? col.gold() : col.muted(), r, AL.C, items[i])
        })
      }} />
  )
}

// ------------------------------------------------------------------------------------------------ StatCard
export type StatKind = 0 | 1 | 2 | 3
export interface StatData { has: boolean; up?: number; down?: number; flat?: number; pct?: number; n?: number; sym?: string; name?: string }
export function StatCard({ kind, period, d, phone }: { kind: StatKind; period: string; d: StatData; phone: boolean }) {
  const names = [wt('BREADTH'), wt('AVERAGE MOVE'), wt('LEADER'), wt('LAGGARD')]
  const tip = !d.has ? '' : kind === 0 ? wt('%1 up · %2 down · %3 unchanged', d.up, d.down, d.flat) : kind >= 2 ? `${d.sym} · ${d.name} · ${pct(d.pct)}` : ''
  return (
    <Painted deps={[kind, period, JSON.stringify(d), phone]} tip={() => tip} paint={(g, W, H) => {
      fill(g, R(0, 0, W, H), M('#0d0802')); strokeRect(g, R(0, 0, W, H), M('#3c381c'))
      const head = `${names[kind]} · ${period}`
      let lf = mono(10, 400, 2.2)
      for (const sp of [1.0, 0.3]) if (adv(lf, head) > W - 20) lf = mono(10, 400, sp)
      text(g, lf, M('#5a5348'), 11, 20, elide(lf, head, W - 20))
      const dimc = '#45413a'   // Qt: a raw QColor, not theme-mapped (stays readable on light themes)
      if (!d.has) { text(g, mono(20, 500), dimc, 11, 49, dash); return }
      if (kind === 0) {
        const up = d.up!, dn = d.down!, fl = d.flat!, tot = up + dn + fl, w = W - 22
        const wu = tot ? (w * up) / tot : 0, wf = tot ? (w * fl) / tot : 0
        fill(g, R(11, 31, wu, 3), M('#37d8ee')); fill(g, R(11 + wu, 31, wf, 3), M('#5a564e')); fill(g, R(11 + wu + wf, 31, w - wu - wf, 3), M('#e86e60'))
        const f = mono(13)
        poly(g, [[19, 43], [25, 54], [13, 54]]); g.fillStyle = M('#2dd5ee'); g.fill()
        let us = wt('%1 up', up), s = wt('%1 down', dn)
        if (35 + adv(f, us) + 24 + adv(f, s) + 20 > W - 11) { us = String(up); s = String(dn) }
        text(g, f, M('#2dd5ee'), 35, 53, us)
        const r = W - 11
        poly(g, [[r - 12, 43], [r, 43], [r - 6, 54]]); g.fillStyle = M('#eb7063'); g.fill()
        text(g, f, M('#eb7063'), r - 20 - adv(f, s), 53, s)
      } else if (kind === 1) {
        text(g, mono(24, 700), col.sign(d.pct!), 11, 49, pct(d.pct))
        text(g, mono(10), dimc, 11, 65, wt('across %1 markets shown', d.n))
      } else {
        const f = mono(22, 700), pf = mono(13, 500)
        const maxw = phone ? W - 22 - 7 - adv(pf, pct(d.pct)) : W - 120
        const s = elide(f, d.sym!, maxw)
        text(g, f, M('#f0f0ee'), 11, 49, s)
        text(g, pf, col.sign(d.pct!), 11 + adv(f, s) + 7, 49, pct(d.pct))
        text(g, mono(10), dimc, 11, 67, phone ? elide(mono(10), d.name!, W - 20) : d.name!)
      }
    }} />
  )
}

// ------------------------------------------------------------------------------------------------ MarketPanel
export interface Row { symbol: string; label: string; sub: string; decimals: number; last: number | null; chg: number | null; chgTip: string }
const kHead = 57
export const perColumn = (n: number, cols: number) => (cols <= 1 ? n : Math.ceil(n / cols))
export const panelHeight = (n: number, tall: boolean, cols: number) => kHead + Math.max(1, perColumn(n, cols)) * (tall ? 49 : 33) + 6
const STAR_W = 20   // the watchlist star, left of each row (kit/watchlist)
export function MarketPanel({ title, tall, rows, period, total, cols, onOpen, starred, onStar }: {
  title: string; tall: boolean; rows: Row[]; period: string; total: number; cols: number; onOpen: (s: string) => void
  starred: Set<string>; onStar: (s: string) => void
}) {
  const img = useImages()
  const [hover, setHover] = useState(-1)
  const wRef = useRef(0)
  const pitch = tall ? 49 : 33
  const rowRect = (i: number, W: number) => {
    const pc = Math.max(1, perColumn(rows.length, cols)), c = cols <= 1 ? 0 : Math.floor(i / pc), k = cols <= 1 ? i : i % pc
    const cw = (W - 2) / cols
    return R(1 + c * cw, kHead + k * pitch, cw, pitch)
  }
  const rowAt = (x: number, y: number) => { for (let i = 0; i < rows.length; i++) if (inR(rowRect(i, wRef.current), x, y)) return i; return -1 }
  const onStarAt = (i: number, x: number) => x < rowRect(i, wRef.current).x + STAR_W + 2
  const starKey = [...starred].join(',')
  return (
    <Painted deps={[rows, period, total, cols, hover, title, img, starKey]} cursor={hover >= 0 ? 'pointer' : 'default'}
      onMove={(m) => setHover(rowAt(m.x, m.y))} onLeave={() => setHover(-1)}
      onDown={(m) => {
        const i = rowAt(m.x, m.y)
        if (i < 0 || m.button !== 0) return
        if (onStarAt(i, m.x)) onStar(rows[i].symbol); else onOpen(rows[i].symbol)
      }}
      tip={(x, y) => {
        const i = rowAt(x, y)
        if (i < 0) return ''
        if (onStarAt(i, x)) return starred.has(rows[i].symbol.toUpperCase()) ? wt('Remove from the watchlist') : wt('Add to the watchlist')
        const rr = rowRect(i, wRef.current), r = rows[i]
        if (r.chgTip && x > rr.x + rr.w * 0.74) return r.chgTip
        return r.sub ? `${r.label} · ${r.sub}` : r.label
      }}
      paint={(g, W, H) => {
        wRef.current = W
        fill(g, R(0, 0, W, H), col.panel()); strokeRect(g, R(0, 0, W, H), col.panelBorder())
        brackets(g, R(3, 3, W - 6, H - 6), col.bracket(), 8)
        ellipse(g, 14, 17, 2.2, 2.2, M('#e6c83a'))
        const tf = mono(13, 700, 2.2), af = mono(11)
        let s = 0, n = 0
        for (const r of rows) if (ok(r.chg)) { s += r.chg; n++ }
        const avgWord = wt('avg') + ' ', v = n ? pct(s / n) : ''
        let avgLeft = W - 9 - adv(af, v) - adv(af, avgWord)
        const count = String(total), cntW = adv(mono(9), count) + 8
        let showWord = true
        if (n && 23 + adv(tf, title) + cntW > avgLeft) { showWord = false; avgLeft = W - 9 - adv(af, v) - 6 }
        const t = elide(tf, title, (n ? avgLeft : W - 12) - 23 - cntW)
        text(g, tf, col.goldText(), 23, 22, t)
        text(g, mono(9), M('#48453c'), 23 + adv(tf, t) + 4, 16, count)
        if (n) {
          const c = col.sign(s / n), vx = W - 9 - adv(af, v)
          text(g, af, c, vx, 22, v)
          if (showWord) text(g, af, c, vx - adv(af, avgWord), 22, avgWord)
        }
        const cw = (W - 2) / cols, hf = mono(9, 400, 1.6)
        for (let c = 0; c < cols; c++) {
          const x0 = 1 + c * cw
          text(g, hf, M('#57534c'), x0 + STAR_W + 2, 48, wt('MARKET'))
          const lastR = x0 + cw * 0.72, chgR = x0 + cw - 9, last = wt('LAST')
          text(g, hf, M('#57534c'), lastR - adv(hf, last) + 1.6, 48, last)
          text(g, hf, M('#57534c'), chgR - adv(hf, period) + 1.6, 48, period)
        }
        fill(g, R(1, 54, W - 2, 1), M('#1a150a'))
        if (!rows.length) { textIn(g, mono(11), M('#45413a'), R(0, kHead, W, 33), AL.C, wt('No match')); return }
        const sf = mono(13, 700), lf = mono(13, 500), cf = mono(12), nf = sans(9)
        rows.forEach((r, i) => {
          const rr = rowRect(i, W)
          const k = cols <= 1 ? i : i % Math.max(1, perColumn(rows.length, cols))
          if (i === hover) fill(g, rr, col.hover())
          else if (k % 2 === 1) fill(g, rr, M('#120d04'))
          const cy = rr.y + rr.h / 2, ih = tall ? 16 : 12
          const iw = iconWidth(r.symbol, ih)
          // the star: gold when followed, outlined on the row under the pointer, otherwise a faint outline
          const on = starred.has(r.symbol.toUpperCase())
          drawStar(g, rr.x + 11, cy, 5.5, on, on ? col.gold() : i === hover ? col.muted() : M('#2e2a20'))
          const ix = rr.x + STAR_W + 2
          drawIcon(g, r.symbol, ix, cy - ih / 2, ih, i === hover ? col.hover() : k % 2 === 1 ? M('#120d04') : col.panel())
          const tx = ix + Math.max(iw, 17) + 4
          const lastR = rr.x + rr.w * 0.72, chgR = rr.x + rr.w - 8
          const last = num(r.last, r.decimals)
          const lastW = adv(lf, last), symMax = lastR - lastW - 8 - tx
          const sym = elide(sf, r.label, symMax)
          if (tall) {
            text(g, sf, col.symbol(), tx, cy - 2, sym)
            text(g, nf, stockNameColor(), tx, cy + 12, elide(nf, r.sub, symMax))
          } else text(g, sf, col.symbol(), tx, cy + 5, sym)
          text(g, lf, ok(r.last) ? M('#f4f1ea') : M('#45413a'), lastR - lastW, cy + 5, last)
          const ch = ok(r.chg) ? pct(r.chg) : dash
          text(g, cf, ok(r.chg) ? (r.chg < 0 || ch.startsWith('-') ? col.down() : r.chg > 0 ? col.up() : col.muted()) : M('#45413a'), chgR - adv(cf, ch), cy + 5, ch)
        })
      }} />
  )
}
export { isDark }
