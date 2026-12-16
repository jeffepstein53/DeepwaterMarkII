// The heatmap table (the Qt app's HeatTable): header row + one row of seven tiles per instrument, painted (visible rows
// only), scrolled with the wheel (thin scrollbar), rows fading in top → bottom after a filter change, legend under the rows.
// Narrow tables (< 520 px, phones) draw each instrument on two bands. Full-height mode (the page scrolls): the parent gives
// the scroll offset; the header stays pinned at the top of the visible band.
import { useEffect, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFinger } from '../../../core/touch'
import { useAnimationFrame } from '../../../core/page'
import { useThemeRevision, isDefault } from '../../../core/theme'
import type { TechRead } from '../../../api/analytics'
import { TipBox } from '../../../kit/Tip'
import { createPortal } from 'react-dom'
import { M, mono, adv, text, fill, rrect, elide, metrics, alpha, mix, lightness, R, type G, type F } from '../kit/qp'
import { sem, readable, glowText, tt } from '../kit/mkit'
import { columnTitle, type Cell } from './cells'
import { drawStar } from '../kit/watchlist'

export interface HeatRow { symbol: string; name: string; price: string; read: TechRead; cells: Cell[] }
const kPitch = 63.5, kCellH = 58, kBodyTop = 35, kHeaderH = 26, kGap = 6
const kHeaderHP = 30, kBodyTopP = 36, kNameHP = 22, kTileHP = 44, kPitchP = 76, kGapP = 4
const nameFont = mono(14, 700), priceFont = mono(10)
const wordFont = (tight: boolean) => mono(11, 700, tight ? 0.3 : 1.5)
const detailFont = (tight: boolean) => mono(10, 400, tight ? 0 : 0.6)
const headFont = (bold: boolean, tight: boolean) => mono(10, bold ? 700 : 400, tight ? 0.5 : 3)
const phoneWord = (tw: number) => mono(tw >= 58 ? 9 : 8, 700, 0)
const phoneDetail = mono(8, 400, 0)

interface Layout { x: number[]; w: number[]; hidden: boolean[]; tight: boolean; phone: boolean }
function layoutColumns(W: number, rows: HeatRow[]): Layout {
  const x0 = 5, x1 = W - 4
  if (W > 0 && W < 520) {
    const x = new Array(7).fill(0), w = new Array(7).fill(0)
    x[0] = x0; w[0] = x1 - x0
    const tw = (x1 - x0 - 8 - 5 * kGapP) / 6
    for (let c = 1; c < 7; c++) { const a = x0 + 4 + (c - 1) * (tw + kGapP); x[c] = Math.round(a); w[c] = Math.round(a + tw) - Math.round(a) }
    return { x, w, hidden: new Array(7).fill(false), tight: true, phone: true }
  }
  const nat = new Array(7).fill(0), hidden = new Array(7).fill(false)
  const need = () => { let s = 0, n = 0; for (let c = 0; c < 7; c++) if (!hidden[c]) { s += nat[c]; n++ } return s + (n - 1) * kGap }
  const natural = (tight: boolean) => {
    const fw = wordFont(tight), fd = detailFont(tight), fh = headFont(true, tight), pad = tight ? 12 : 40, hpad = tight ? 10 : 24
    nat[0] = adv(fh, tt('INSTRUMENT')) + hpad
    for (let c = 1; c < 7; c++) nat[c] = adv(fh, columnTitle(c - 1) + ' ▾') + hpad
    for (const r of rows) {
      nat[0] = Math.max(nat[0], tight ? Math.min(adv(nameFont, r.name) + 30, Math.max(110, adv(priceFont, r.price) + 30)) : Math.max(adv(nameFont, r.name), adv(priceFont, r.price)) + 30)
      for (let c = 1; c < 7; c++) { const k = r.cells[c - 1]; nat[c] = Math.max(nat[c], (tight ? adv(fw, k.word) : Math.max(adv(fw, k.word), adv(fd, k.detail))) + pad) }
    }
    if (!rows.length) nat[0] = Math.max(nat[0], tight ? 110 : 150)
  }
  natural(false)
  const tight = need() > x1 - x0
  if (tight) natural(true)
  for (const c of [5, 4]) if (need() > x1 - x0) hidden[c] = true
  const wgt = [2, 1, 1, 1, 1, 1, 1]
  let sum = 0, wsum = 0, shown = 0
  for (let c = 0; c < 7; c++) if (!hidden[c]) { sum += nat[c]; wsum += nat[c] * wgt[c]; shown++ }
  const extra = x1 - x0 - (shown - 1) * kGap - sum
  const ww = nat.map((n, c) => (hidden[c] ? 0 : n + (extra > 0 ? (extra * n * wgt[c]) / wsum : (extra * n) / sum)))
  if (ww[0] > 340) {
    const spare = ww[0] - 340; ww[0] = 340
    const rest = ww.slice(1).reduce((a, b) => a + b, 0)
    for (let c = 1; c < 7; c++) if (rest > 0) ww[c] += (spare * ww[c]) / rest
  }
  const x: number[] = [], w: number[] = []
  let xx = x0
  for (let c = 0; c < 7; c++) {
    if (hidden[c]) { x.push(xx); w.push(0); continue }
    x.push(Math.round(xx)); w.push(Math.round(xx + ww[c]) - Math.round(xx)); xx += ww[c] + kGap
  }
  return { x, w, hidden, tight, phone: false }
}
function legendHeight(W: number) {
  const f = mono(9, 400, 2), fb = mono(9, 700, 2)
  let w = 26 + adv(f, tt('LEGEND'))
  for (const t of ['BULLISH LEAN', 'BEARISH LEAN', 'ELEVATED VS OWN BASELINE', 'SUBDUED', 'NEAR A LIQUIDITY POOL']) w += 26 + adv(fb, tt(t))
  w += adv(f, tt('INTENSITY = MAGNITUDE OF THE READ'))
  return w > W - 4 ? 34 : 18
}
export function tableFullHeight(W: number, n: number) {
  const phone = W > 0 && W < 520, pitch = phone ? kPitchP : kPitch, cellH = phone ? kNameHP + kTileHP : kCellH, bodyTop = phone ? kBodyTopP : kBodyTop
  const content = n ? n * pitch - (pitch - cellH) + 16 + legendHeight(W) : 72 + legendHeight(W)
  return Math.ceil(bodyTop + content)
}
function tile(g: G, x: number, y: number, w: number, h: number, fillC: string, border: string) {
  rrect(g, x + 0.5, y + 0.5, w - 1, h - 1, 2.5); g.fillStyle = fillC; g.fill()
  if (lightness(fillC) > 20) {
    const edge = mix(fillC, M('#ffffff'), 0.16)
    for (let k = 1; k <= 7; k++) { rrect(g, x + k + 0.5, y + k + 0.5, w - 2 * k - 1, h - 2 * k - 1, 2); g.strokeStyle = alpha(edge, 70 - k * 9); g.lineWidth = 1; g.stroke() }
  }
  rrect(g, x + 0.5, y + 0.5, w - 1, h - 1, 2.5); g.strokeStyle = border; g.lineWidth = 1; g.stroke()
}

export function HeatTable({ rows, selected, second = '', sortCol, desc, loading, fadeKey, onRow, onHeader, full, hoverHook, starred, onStar }: {
  rows: HeatRow[]; selected: string; second?: string; sortCol: number; desc: boolean; loading: string; fadeKey: number; onRow: (s: string, shift: boolean) => void; onHeader: (c: number) => void
  full?: { scroll: number; height: number } | null; hoverHook?: { x: number; y: number } | null
  starred: Set<string>; onStar: (s: string) => void   // the watchlist (kit/watchlist): a star in each name tile
}) {
  useThemeRevision()
  const [W, setW] = useState(0)
  const st = useRef({ scroll: 0, hover: -1, hoverHeader: -1, fade: 0, fading: false })
  const s = st.current
  const lay = useMemo(() => layoutColumns(W, rows), [W, rows])
  const pitch = lay.phone ? kPitchP : kPitch, cellH = lay.phone ? kNameHP + kTileHP : kCellH, bodyTop = lay.phone ? kBodyTopP : kBodyTop, headerH = lay.phone ? kHeaderHP : kHeaderH
  const [tip, setTip] = useState<{ text: string; x: number; y: number } | null>(null)
  const contentH = () => (rows.length ? rows.length * pitch - (pitch - cellH) + 16 + legendHeight(W) : 72 + legendHeight(W))
  const scroll = () => (full ? Math.max(0, Math.min(full.scroll, contentH() + bodyTop - full.height)) : s.scroll)
  const clamp = (H: number) => { s.scroll = Math.max(0, Math.min(s.scroll, Math.max(0, contentH() - (H - bodyTop)))) }
  // the fade runs as React state: set in an effect, a ref alone never turned the animation loop on (the rows stayed
  // transparent after a filter change until something else repainted the table)
  const [fadingOn, setFadingOn] = useState(false)
  useEffect(() => { s.scroll = 0; s.fade = performance.now(); s.fading = true; setFadingOn(true); cv.repaint() }, [fadeKey])
  const starKey = [...starred].join(',')
  const cv = useCanvas((g, w, h) => paint(g, w, h), [lay, rows, selected, second, sortCol, desc, loading, full?.scroll, full?.height, starKey])
  const star = (g: G, row: HeatRow, cx: number, cy: number, hov: boolean) => {
    const on = starred.has(row.symbol.toUpperCase())
    drawStar(g, cx, cy, 5.5, on, on ? M('#f3d64a') : hov ? M('#8a8470') : M('#3a3420'))
  }
  // a finger drags the table (Qt: a scroll area, given a QScroller on a touch screen: kinetic, a tap still opens the row);
  // full (the page scrolls it): the finger is the page's
  useFinger(cv, full ? null : { get: () => s.scroll, max: () => Math.max(0, contentH() - ((cv.current?.clientHeight ?? 0) - bodyTop)),
    set: (v) => { s.scroll = v; cv.repaint() } })
  useAnimationFrame(() => {
    const vis = Math.floor((full?.height ?? cv.current?.clientHeight ?? 800) / pitch) + 2
    if (performance.now() - s.fade > vis * 12 + 130) { s.fading = false; setFadingOn(false) }
    cv.repaint()
  }, 30, fadingOn)
  function paint(g: G, w: number, h: number) {
    if (w !== W) setTimeout(() => setW(w))
    if (!full) clamp(h)
    const sc = scroll(), { x, w: cw, phone, tight } = lay
    if (x.length < 7) return
    // header
    for (let c = phone ? 1 : 0; c < 7; c++) {
      if (cw[c] <= 0) continue
      fill(g, R(x[c], 0, cw[c], headerH), M('#0c0a07'))
      const active = c === sortCol, hov = c === s.hoverHeader
      const f: F = phone ? mono(8, active ? 700 : 400, 0.3) : headFont(active, tight)
      const arrowW = active ? (phone ? 9 : 12) : 0
      const t = elide(f, c === 0 ? tt('INSTRUMENT') : columnTitle(c - 1), cw[c] - (phone ? 4 : 10) - arrowW)
      const by = headerH / 2 + metrics(f).cap / 2
      const col = active ? M('#f3dc7d') : hov ? sem().goldText : M('#6b6a66')
      const tw = adv(f, t) - (phone ? 0.3 : tight ? 0.5 : 3)
      const tx = c === 0 ? x[c] + 7 : x[c] + cw[c] / 2 - (tw + arrowW) / 2
      if (active) glowText(g, f, tx, by, t, col, 1); else text(g, f, col, tx, by, t)
      if (active) {
        const ax = tx + tw + (phone ? 6 : 8), ay = by - 3.5
        g.beginPath()
        if (desc) { g.moveTo(ax - 2.5, ay - 1.2); g.lineTo(ax + 2.5, ay - 1.2); g.lineTo(ax, ay + 1.8) } else { g.moveTo(ax - 2.5, ay + 1.8); g.lineTo(ax + 2.5, ay + 1.8); g.lineTo(ax, ay - 1.2) }
        g.closePath(); g.fillStyle = M('#f3d64a'); g.fill()
      }
    }
    g.save(); g.beginPath(); g.rect(0, bodyTop, w, h - bodyTop); g.clip()
    const first = Math.max(0, Math.floor(sc / pitch)), last = Math.min(rows.length - 1, Math.floor((h - bodyTop + sc) / pitch) + 1)
    const el = s.fading ? performance.now() - s.fade : 1e9
    const fw = wordFont(tight), fd = detailFont(tight), capW = metrics(fw).cap
    for (let i = first; i <= last; i++) {
      const row = rows[i], y = bodyTop + i * pitch - sc
      const a = Math.max(0, Math.min(1, (el - (i - first) * 12) / 110))
      if (a <= 0) continue
      g.globalAlpha = a
      const sel = row.symbol === selected, hov = i === s.hover, two = !sel && row.symbol === second
      if (phone) { phoneRow(g, row, y, sel, hov); continue }
      // the second market (Shift+click): its name tile in the radar's second colour
      tile(g, x[0], y, cw[0], kCellH, sel ? M('#282103') : two ? M('#0b2224') : sem().cell, sel ? M('#4d4318') : two ? M('#2f7d82') : hov ? M('#3a3420') : sem().subtle)
      text(g, nameFont, sel ? M('#f7dc72') : two ? M('#67e3eb') : M('#fffffd'), x[0] + 9, y + 25, elide(nameFont, row.name, cw[0] - 34))
      star(g, row, x[0] + cw[0] - 14, y + 15, hov)
      text(g, priceFont, sel ? M('#8f8550') : M('#5b5a56'), x[0] + 10, y + 43, row.price)
      for (let c = 1; c < 7; c++) {
        if (cw[c] <= 0) continue
        const k = row.cells[c - 1]
        const fillC = k.fill ?? M('#0b0a06')
        const border = sel ? M('#b49a3c') : two ? M('#2f7d82') : k.fill ? mix(k.fill, M('#ffffff'), 0.07) : sem().subtle
        tile(g, x[c], y, cw[c], kCellH, fillC, border)
        const txt = readable(k.text, fillC)
        const word = elide(fw, k.word, cw[c] - 8), tw = adv(fw, word) - (tight ? 0.3 : 1.5)
        if (!k.detail) text(g, fw, txt, x[c] + cw[c] / 2 - tw / 2, y + kCellH / 2 + capW / 2, word)
        else {
          text(g, fw, txt, x[c] + cw[c] / 2 - tw / 2, y + 24, word)
          const det = elide(fd, k.detail, cw[c] - 8), dw = adv(fd, det) - (tight ? 0 : 0.6)
          text(g, fd, alpha(txt, isDefault() ? 185 : 215), x[c] + cw[c] / 2 - dw / 2, y + 41, det)
        }
      }
    }
    g.globalAlpha = 1
    if (!rows.length) {
      const f = phone ? mono(10, 400, 0.8) : mono(11, 400, 3)
      const msg = loading || tt('NO INSTRUMENT MATCHES THESE FILTERS.')
      const tw = adv(f, msg) - (phone ? 0.8 : 3), xa = x[0], xb = x[6] + cw[6]
      text(g, f, M('#6a6967'), (xa + xb) / 2 - tw / 2, bodyTop + 32 - sc, msg)
      legend(g, bodyTop + 71 - sc, w)
    } else legend(g, bodyTop + rows.length * pitch - (pitch - cellH) + 18 - sc, w)
    g.restore()
    const ch = contentH(), vh = h - bodyTop
    if (!full && ch > vh + 1) {
      const hh = Math.max(24, (vh * vh) / ch), hy = bodyTop + (vh - hh) * (sc / (ch - vh))
      rrect(g, w - 2.5, hy, 2.5, hh, 1.2); g.fillStyle = M('rgba(58,50,32,0.588)'); g.fill()
    }
  }
  function phoneRow(g: G, row: HeatRow, y: number, sel: boolean, hov: boolean) {
    const { x, w: cw } = lay
    tile(g, x[0], y, cw[0], cellH, sel ? M('#282103') : sem().cell, sel ? M('#4d4318') : hov ? M('#3a3420') : sem().subtle)
    const fn = mono(13, 700), fw = phoneWord(cw[1])
    star(g, row, x[0] + 13, y + 11.5, hov)
    text(g, fn, sel ? M('#f7dc72') : M('#fffffd'), x[0] + 25, y + 16, elide(fn, row.name, cw[0] - 46 - adv(priceFont, row.price)))
    text(g, priceFont, sel ? M('#8f8550') : M('#8a8984'), x[0] + cw[0] - 9 - adv(priceFont, row.price), y + 16, row.price)
    const ty = y + kNameHP, th = kTileHP - 4, wa = metrics(fw).cap, da = metrics(phoneDetail).cap
    for (let c = 1; c < 7; c++) {
      const k = row.cells[c - 1], fillC = k.fill ?? M('#0b0a06')
      tile(g, x[c], ty, cw[c], th, fillC, sel ? M('#b49a3c') : k.fill ? mix(k.fill, M('#ffffff'), 0.07) : sem().subtle)
      const tc = readable(k.text, fillC), room = cw[c] - 6
      let a = k.word, b = ''
      if (adv(fw, a) > room && a.includes(' ')) {
        const parts = a.split(' '); a = parts[0]; let j = 1
        while (j < parts.length && adv(fw, a + ' ' + parts[j]) <= room) a += ' ' + parts[j++]
        b = parts.slice(j).join(' ')
      }
      a = elide(fw, a, room); b = elide(fw, b, room)
      const det = elide(phoneDetail, k.detail, room)
      const lines = (b ? 2 : 1) * 11 + (det ? 10 : 0) - 4
      let by = ty + (th - lines) / 2 + wa
      text(g, fw, tc, x[c] + cw[c] / 2 - adv(fw, a) / 2, by, a)
      if (b) { by += 11; text(g, fw, tc, x[c] + cw[c] / 2 - adv(fw, b) / 2, by, b) }
      if (det) text(g, phoneDetail, alpha(tc, isDefault() ? 185 : 215), x[c] + cw[c] / 2 - adv(phoneDetail, det) / 2, by + 10 + da - wa + 1, det)
    }
  }
  function legend(g: G, y: number, w: number) {
    const f = mono(9, 400, 2), fb = mono(9, 700, 2)
    let x = 1
    const wrap = (ww: number) => { if (x + ww > w - 4 && x > 20) { x = 13; y += 16 } }
    const dim = M('#5a574d')
    g.beginPath(); g.ellipse(x + 4, y - 3.2, 3.6, 3.6, 0, 0, Math.PI * 2); g.strokeStyle = dim; g.lineWidth = 1; g.stroke()
    x += 12; text(g, f, dim, x, y, tt('LEGEND')); x += adv(f, tt('LEGEND')) + 14
    for (const [t, c] of [['BULLISH LEAN', '#2cd5ea'], ['BEARISH LEAN', '#f48284'], ['ELEVATED VS OWN BASELINE', '#f8d734'], ['SUBDUED', '#b0b1b9'], ['NEAR A LIQUIDITY POOL', '#afa3e5']]) {
      const s2 = tt(t), cc = M(c)
      wrap(12 + adv(fb, s2))
      fill(g, R(x, y - 6, 6, 6), cc); x += 12; text(g, fb, cc, x, y, s2); x += adv(fb, s2) + 14
    }
    const it = tt('INTENSITY = MAGNITUDE OF THE READ')
    wrap(adv(f, it)); text(g, f, M('#4a4842'), x, y, it)
  }
  // ------------------------------------------------------------------ interaction
  const rowAt = (px: number, py: number) => {
    if (py < bodyTop) return -1
    const y = py - bodyTop + scroll(), i = Math.floor(y / pitch)
    if (i < 0 || i >= rows.length || y % pitch > cellH) return -1
    if (px < lay.x[0] || px > lay.x[6] + lay.w[6]) return -1
    return i
  }
  /** Whether (px, py) is on row i's star. */
  const onStarAt = (i: number, px: number, py: number) => {
    const ry = py - bodyTop + scroll() - i * pitch
    return lay.phone ? ry < kNameHP && px < lay.x[0] + 26 : ry < 30 && px > lay.x[0] + lay.w[0] - 28 && px <= lay.x[0] + lay.w[0]
  }
  const headerAt = (px: number, py: number) => {
    if (py < 0 || py >= headerH + 2) return -1
    for (let c = lay.phone ? 1 : 0; c < 7; c++) if (lay.w[c] > 0 && px >= lay.x[c] && px <= lay.x[c] + lay.w[c]) return c
    return -1
  }
  const tipAt = (px: number, py: number, i: number) => {
    if (i < 0) return ''
    if (onStarAt(i, px, py)) return starred.has(rows[i].symbol.toUpperCase()) ? tt('Remove from the watchlist') : tt('Add to the watchlist')
    const nameBand = lay.phone && (py - bodyTop + scroll()) % pitch < kNameHP
    let tp = ''
    if (!nameBand) for (let c = 1; c < 7; c++) if (lay.w[c] > 0 && px >= lay.x[c] && px <= lay.x[c] + lay.w[c]) tp = rows[i].cells[c - 1].tip
    if (lay.phone ? nameBand : px <= lay.x[0] + lay.w[0]) {
      tp = rows[i].name
      for (let c = 1; c < 7; c++) if (lay.hidden[c]) { const k = rows[i].cells[c - 1]; tp += `\n${columnTitle(c - 1)}: ${k.word}${k.detail ? ' ' + k.detail : ''}` }
    }
    return tp
  }
  const move = (px: number, py: number, cx: number, cy: number) => {
    const i = rowAt(px, py), hh = headerAt(px, py)
    if (i !== s.hover || hh !== s.hoverHeader) { s.hover = i; s.hoverHeader = hh; cv.repaint() }
    if (cv.current) cv.current.style.cursor = i >= 0 || hh >= 0 ? 'pointer' : 'default'
    const t = tipAt(px, py, i)
    setTip(t ? { text: t, x: cx, y: cy } : null)
  }
  useEffect(() => { if (hoverHook && W) { const r = cv.current!.getBoundingClientRect(); move(hoverHook.x, hoverHook.y, r.left + hoverHook.x, r.top + hoverHook.y) } }, [hoverHook, W])
  useEffect(() => {
    const c = cv.current
    if (!c) return
    const f = (e: WheelEvent) => {
      if (full) return
      e.preventDefault()
      const d = e.deltaMode === 1 ? e.deltaY * kPitch * 1.5 / 3 : e.deltaY
      const before = s.scroll; s.scroll += d; clamp(c.clientHeight)
      if (s.scroll !== before) cv.repaint()
    }
    c.addEventListener('wheel', f, { passive: false })
    return () => c.removeEventListener('wheel', f)
  }, [full, rows, W])
  const pos = (e: React.MouseEvent) => { const r = cv.current!.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] }
  return (
    <>
      <canvas ref={cv} style={{ display: 'block', width: '100%', height: '100%' }}
        onMouseMove={(e) => { const [px, py] = pos(e); move(px, py, e.clientX, e.clientY) }}
        onMouseLeave={() => { s.hover = -1; s.hoverHeader = -1; setTip(null); cv.repaint() }}
        onMouseDown={(e) => {
          const [px, py] = pos(e), hh = headerAt(px, py)
          if (hh >= 0) { onHeader(hh); return }
          if (py < headerH + 2) return
          const i = rowAt(px, py)
          if (i >= 0) { if (onStarAt(i, px, py)) onStar(rows[i].symbol); else onRow(rows[i].symbol, e.shiftKey) }
        }} />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </>
  )
}
