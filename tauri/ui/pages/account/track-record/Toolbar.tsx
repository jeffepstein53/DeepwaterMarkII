// Track Record toolbar (the Qt app's TrToolbar): view tabs, FILTERS toggle, year selector, account box, last import,
// + LOG TRADE, IMPORT TRADES. One band of 86 px on a desktop; stacked rows of 36 px on phones and narrow windows.
import { useEffect, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { t } from '../../../core/i18n'
import { onAccent } from '../../../core/theme'
import { TipBox } from '../../../kit'
import { createPortal } from 'react-dom'
import { c, M, mono, cond, setFont, textW, text, textIn, ascent, elide, rect, inR, adj, A, roundRect, chevron, compact, type R } from '../kit'
import { fakeCursor } from '../PaintPanel'

export const TOOLBAR_H = 86
export const tabName = (i: number) => i === 0 ? t('account', 'DASHBOARD') : i === 1 ? t('account', 'TRADE LOG') : t('account', 'ADVANCED DETAILS')
export const filtersText = () => t('account', 'FILTERS')
export const logText = () => t('account', '+ LOG TRADE')
export const importText = () => t('account', 'IMPORT TRADES')

let mctx: CanvasRenderingContext2D | null = null
const g0 = () => (mctx ??= document.createElement('canvas').getContext('2d')!)
const W = (s: string, f: ReturnType<typeof mono>) => textW(g0(), s, f)
const tabWidth = (i: number, px = 12) => Math.ceil(W(tabName(i), mono(px, true, 1.9)) + 24)
const filtersWidth = () => Math.max(87, Math.ceil(W(filtersText(), mono(11, false, 1.4)) + 32))
const logWidth = () => Math.max(100, Math.ceil(W(logText(), mono(11, true, 1)) + 24))
const importWidth = () => Math.max(134, Math.ceil(W(importText(), mono(11, true, 1.3)) + 37))

interface L { tabs: R[]; filters: R; year: R; account: R; lastImport: R; log: R; imp: R; showImport: boolean; yearPx: number; tabPx: number }

function stackRows(w: number, year: string): number {
  // the one-band toolbar fits when, with the last import dropped and the smallest year label, the account box keeps 160 px
  if (!compact(w)) {
    const refW = [106, 102, 169]
    let tx = 10
    for (let i = 0; i < 3; i++) tx += Math.max(refW[i], tabWidth(i))
    const minLeft = tx + 6 + filtersWidth() + 12 + Math.ceil(W(year, mono(12, true)) + 34) + 12
    const accRight = w - 10 - logWidth() - 8
    if (accRight - minLeft >= 160) return 0
  }
  let tabs = 0
  for (let i = 0; i < 3; i++) tabs += tabWidth(i)
  return tabs + 6 + filtersWidth() + 12 + logWidth() + 8 + importWidth() + 20 <= w ? 2 : 3
}
export function toolbarHeight(w: number, year: string) {
  const rows = stackRows(w, year)
  return rows === 0 ? TOOLBAR_H : 8 + rows * (36 + 8)
}

function stacked(Wd: number, year: string): L {
  const rowH = 36, gap = 8
  const l: L = { tabs: [], filters: rect(0, 0, 0, 0), year: rect(0, 0, 0, 0), account: rect(0, 0, 0, 0), lastImport: rect(0, 0, 0, 0), log: rect(0, 0, 0, 0), imp: rect(0, 0, 0, 0), showImport: false, yearPx: 16, tabPx: 12 }
  const fw = filtersWidth()
  let lw = logWidth(), iw = importWidth()
  const yw = Math.ceil(W(year, mono(16, true)) + 34)
  if (stackRows(Wd, year) === 2) {
    let x = 10
    for (let i = 0; i < 3; i++) { const w = tabWidth(i); l.tabs.push(rect(x, gap, w, rowH)); x += w }
    l.filters = rect(x + 6, gap, fw, rowH)
    l.imp = rect(Wd - 10 - iw, gap, iw, rowH)
    l.log = rect(l.imp.x - 8 - lw, gap, lw, rowH)
    const y2 = gap + rowH + gap
    l.year = rect(Wd - 10 - yw, y2, yw, rowH)
    l.account = rect(10, y2, l.year.x - 8 - 10, rowH)
    return l
  }
  l.year = rect(Wd - 10 - yw, gap, yw, rowH)
  l.account = rect(10, gap, l.year.x - 8 - 10, rowH)
  const avail = Wd - 20
  let tw = [0, 0, 0], sum = 0
  for (const px of [12, 11, 10]) {
    l.tabPx = px; sum = 0
    for (let i = 0; i < 3; i++) { tw[i] = tabWidth(i, px) - 8; sum += tw[i] }
    if (sum <= avail) break
  }
  let x = 10
  for (let i = 0; i < 3; i++) {
    const w = sum <= avail ? tw[i] + (avail - sum) / 3 : tw[i] * avail / sum
    l.tabs.push(rect(x, gap + rowH + gap, w, rowH)); x += w
  }
  const y3 = gap + 2 * (rowH + gap)
  l.filters = rect(10, y3, fw, rowH)
  const room = Wd - 10 - (l.filters.x + l.filters.w + 12) - 8
  if (lw + iw > room) { const k = room / (lw + iw); lw *= k; iw *= k }
  l.imp = rect(Wd - 10 - iw, y3, iw, rowH)
  l.log = rect(l.imp.x - 8 - lw, y3, lw, rowH)
  return l
}

export function toolbarLayout(Wd: number, year: string, last: string): L {
  if (stackRows(Wd, year)) return stacked(Wd, year)
  const l: L = { tabs: [], filters: rect(0, 0, 0, 0), year: rect(0, 0, 0, 0), account: rect(0, 0, 0, 0), lastImport: rect(0, 0, 0, 0), log: rect(0, 0, 0, 0), imp: rect(0, 0, 0, 0), showImport: true, yearPx: 19, tabPx: 12 }
  const refW = [106, 102, 169]
  let tx = 10
  for (let i = 0; i < 3; i++) { const w = Math.max(refW[i], tabWidth(i)); l.tabs.push(rect(tx, 27, w, 31)); tx += w }
  l.filters = rect(tx + 6, 27, filtersWidth(), 31)
  const logW = logWidth(), impW = importWidth()
  l.log = rect(Wd - 10 - logW, 11, logW, 30)
  l.imp = rect(Wd - 10 - impW, 51, impW, 26)
  const lastW = last ? W(last, mono(11)) + 15 : 0
  l.lastImport = rect(l.log.x - 6 - lastW, 11, lastW, 30)
  let accRight = last ? l.lastImport.x - 8 : l.log.x - 8
  let accW = 281
  const yearW = (px: number) => { const tw = W(year, mono(px, true)); return px === 19 ? Math.max(149, Math.ceil(tw + 46)) : Math.ceil(tw + 34) }
  let yw = yearW(19)
  const minLeftFor = (w: number) => l.filters.x + l.filters.w + 12 + w + 12
  if (accRight - accW < minLeftFor(yw) && last) { l.showImport = false; accRight = l.log.x - 8 }
  for (const px of [16, 14, 12]) {
    if (accRight - 160 >= minLeftFor(yw)) break
    l.yearPx = px; yw = yearW(px)
  }
  const minLeft = minLeftFor(yw)
  if (accRight - accW < minLeft) accW = Math.max(160, accRight - minLeft)
  l.account = rect(accRight - accW, 8, accW, 36)
  let yx = Wd / 2 - 74 - (yw - 149) / 2
  yx = Math.max(l.filters.x + l.filters.w + 12, Math.min(yx, l.account.x - 12 - yw))
  l.year = rect(yx, 25, yw, 36)
  return l
}

/** 0..2 tabs, 3 filters, 4 year, 5 account, 6 log, 7 import, -1 */
function hitTest(l: L, x: number, y: number): number {
  for (let i = 0; i < 3; i++) if (inR(l.tabs[i], x, y)) return i
  if (inR(l.filters, x, y)) return 3
  if (inR(l.year, x, y)) return 4
  if (inR(l.account, x, y)) return 5
  if (inR(l.log, x, y)) return 6
  if (inR(l.imp, x, y)) return 7
  return -1
}

export interface ToolbarProps {
  width: number; height: number; view: number; filtersOn: boolean; year: string; name: string; balance: string; last: string
  onView: (v: number) => void; onFilters: () => void; onYear: (r: R) => void; onAccount: (r: R) => void; onLog: () => void; onImport: () => void
}

export function Toolbar(p: ToolbarProps) {
  const [hover, setHover] = useState(-1)
  const [focus, setFocus] = useState(-1)
  const [focusShown, setFocusShown] = useState(false)
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  const tipTimer = useRef<number | null>(null)
  const focusTimer = useRef<number | null>(null)
  const l = toolbarLayout(p.width, p.year, p.last)
  const hv = (() => { const f = fakeCursor(); return f && f.y < p.height ? hitTest(l, f.x, f.y) : hover })()
  useEffect(() => {
    const off = (e: MouseEvent) => { if (!(e.target as HTMLElement)?.closest?.('.acct-toolbar')) { setFocus(-1); setFocusShown(false) } }
    window.addEventListener('mousedown', off)
    return () => window.removeEventListener('mousedown', off)
  }, [])
  const ref = useCanvas((g, w, h) => {
    const k = c()
    g.fillStyle = M('#070503'); g.fillRect(0, 0, w, h)
    g.fillStyle = M('#2a271c'); g.fillRect(0, h - 1, w, 1)
    // view tabs
    const box = rect(l.tabs[0].x, l.tabs[0].y, l.tabs[2].x + l.tabs[2].w - l.tabs[0].x, l.tabs[0].h)
    g.fillStyle = M('#110c04'); g.fillRect(box.x, box.y, box.w, box.h)
    g.strokeStyle = M('#2f291a'); g.lineWidth = 1; g.strokeRect(box.x + 0.5, box.y + 0.5, box.w - 1, box.h - 1)
    for (let i = 0; i < 3; i++) {
      const r = l.tabs[i]
      const on = i === p.view, hov = i === hv
      if (on) {
        g.fillStyle = M('#2a2605'); g.fillRect(r.x + 1, r.y + 1, r.w - 2, r.h - 2)
        g.fillStyle = k.label; g.fillRect(r.x + 1, r.y + r.h - 3, r.w - 2, 2)
      }
      setFont(g, mono(l.tabPx, true, 1.9))
      g.fillStyle = on ? k.tabText : hov ? M('#e8e4da') : k.dim
      textIn(g, rect(r.x, r.y - 1, r.w, r.h), A.C, tabName(i))
      if (on && focus === i && focusShown) { g.strokeStyle = k.label; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1) }
    }
    // FILTERS toggle
    {
      const r = l.filters
      if (focus === 3 && focusShown) { roundRect(g, adj(r, 0.5, 0.5, -0.5, -0.5), 5); g.strokeStyle = M('#cdb558'); g.stroke() }
      const col = hv === 3 ? M('#e8e4da') : M('#6f6a5e')
      const fx = r.x + 13, fy = r.y + r.h / 2 - 3.5
      g.beginPath(); g.moveTo(fx, fy); g.lineTo(fx + 8, fy); g.lineTo(fx + 5, fy + 4); g.lineTo(fx + 5, fy + 8); g.lineTo(fx + 3, fy + 7); g.lineTo(fx + 3, fy + 4); g.closePath()
      g.strokeStyle = col; g.lineWidth = 1; g.stroke()
      setFont(g, mono(11, false, 1.4)); g.fillStyle = col
      textIn(g, rect(r.x + 24, r.y, r.w - 24, r.h), A.V | A.L, filtersText())
    }
    // year selector
    {
      const r = l.year
      roundRect(g, adj(r, 0.5, 0.5, -0.5, -0.5), 3)
      g.fillStyle = M('#211c02'); g.fill(); g.strokeStyle = M(hv === 4 ? '#5a4f22' : '#3a331a'); g.stroke()
      setFont(g, mono(l.yearPx, true)); g.fillStyle = k.selector
      const tw = textW(g, p.year)
      const x0 = r.x + r.w / 2 - (tw + 18) / 2
      text(g, x0, r.y + r.h / 2 + ascent(g) / 2 - 2, p.year)
      chevron(g, x0 + tw + 14, r.y + r.h / 2 + 1, 3.5, k.selector, 1.5)
    }
    // account box
    {
      const r = l.account
      roundRect(g, adj(r, 0.5, 0.5, -0.5, -0.5), 3)
      g.fillStyle = M('#1d1503'); g.fill(); g.strokeStyle = M(hv === 5 ? '#5a4f22' : '#3a321a'); g.stroke()
      setFont(g, mono(9, true, 2)); g.fillStyle = M('#e6b800')
      text(g, r.x + 9, r.y + 12, t('account', 'ACCOUNT'))
      setFont(g, mono(11)); const bw = textW(g, p.balance); g.fillStyle = M('#a59f90')
      text(g, r.x + r.w - 26 - bw, r.y + r.h / 2 + 4, p.balance)
      chevron(g, r.x + r.w - 14, r.y + r.h / 2, 3, M('#d8d2c4'), 1.3)
      setFont(g, cond(15, true)); g.fillStyle = M('#ece6d8')
      text(g, r.x + 9, r.y + 29, elide(g, p.name || t('account', 'No account · add or import one'), r.w - 9 - bw - 40))
    }
    // last import
    if (l.showImport && p.last) {
      const ir = l.lastImport
      const ix = ir.x + 5, iy = ir.y + ir.h / 2
      g.strokeStyle = k.faint; g.lineWidth = 1.1
      g.beginPath(); g.arc(ix, iy, 4, -60 * Math.PI / 180, (-60 - 280) * Math.PI / 180, true); g.stroke()
      g.beginPath(); g.moveTo(ix + 2, iy - 3.5); g.lineTo(ix + 4.2, iy - 3.5); g.lineTo(ix + 4.2, iy - 1.3); g.stroke()
      setFont(g, mono(11)); g.fillStyle = k.faint
      textIn(g, adj(ir, 13, 0, 0, 0), A.V | A.L, p.last)
    }
    // + LOG TRADE
    {
      const r = l.log
      roundRect(g, adj(r, 0.5, 0.5, -0.5, -0.5), 2); g.strokeStyle = M(hv === 6 ? '#6a5f3c' : '#3d3618'); g.lineWidth = 1; g.stroke()
      setFont(g, mono(11, true, 1)); g.fillStyle = hv === 6 ? k.white : M('#a09988')
      textIn(g, r, A.C, logText())
    }
    // IMPORT TRADES
    {
      const r = l.imp
      roundRect(g, r, 3); g.fillStyle = hv === 7 ? M('#ffe04a') : k.accent; g.fill()
      setFont(g, mono(11, true, 1.3))
      const tw = textW(g, importText())
      const x0 = r.x + r.w / 2 - (tw + 13) / 2
      g.strokeStyle = onAccent(); g.lineWidth = 1.3
      const gx = x0 + 4, gy = r.y + r.h / 2
      const seg = (a: number, b: number, cc: number, d: number) => { g.beginPath(); g.moveTo(gx + a, gy + b); g.lineTo(gx + cc, gy + d); g.stroke() }
      seg(0, 3, 0, -4); seg(-2.5, -1.5, 0, -4); seg(2.5, -1.5, 0, -4); seg(-4, 2, -4, 4); seg(-4, 4, 4, 4); seg(4, 4, 4, 2)
      g.fillStyle = onAccent()
      text(g, x0 + 13, r.y + r.h / 2 + ascent(g) / 2 - 1.5, importText())
    }
  }, [p.width, p.height, p.view, p.filtersOn, p.year, p.name, p.balance, p.last, hv, focus, focusShown])
  const pos = (e: React.MouseEvent) => { const b = (e.currentTarget as HTMLElement).getBoundingClientRect(); return { x: e.clientX - b.left, y: e.clientY - b.top } }
  return (
    <>
      <canvas ref={ref} className="acct-toolbar" style={{ position: 'absolute', left: 0, top: 0, width: p.width, height: p.height }}
        onMouseMove={(e) => {
          const q = pos(e), h = hitTest(l, q.x, q.y)
          if (h !== hover) setHover(h)
          e.currentTarget.style.cursor = h >= 0 ? 'pointer' : 'default'
          let tx = ''
          if (inR(l.account, q.x, q.y)) tx = p.name + (p.last ? '\n' + p.last : '') + '\n' + t('account', 'Starting balance %1', p.balance)
          else if (inR(l.imp, q.x, q.y)) tx = t('account', 'Import an MT4 / MT5 statement, a cTrader or CSV history, or set up the live bridge')
          if (tipTimer.current) clearTimeout(tipTimer.current)
          if (!tx) setTip(null)
          else { const cx = e.clientX, cy = e.clientY; tipTimer.current = window.setTimeout(() => setTip({ x: cx, y: cy, text: tx }), 600) }
        }}
        onMouseLeave={() => { setHover(-1); if (tipTimer.current) clearTimeout(tipTimer.current); setTip(null) }}
        onMouseDown={(e) => {
          const q = pos(e), h = hitTest(l, q.x, q.y)
          setTip(null)
          if (h >= 0 && h <= 3) {
            setFocus(h); setFocusShown(false)
            if (focusTimer.current) clearTimeout(focusTimer.current)
            focusTimer.current = window.setTimeout(() => setFocusShown(true), 1300)   // the ring shows shortly after the click
          }
          const b = (e.currentTarget as HTMLElement).getBoundingClientRect()
          const abs = (r: R) => rect(b.left + r.x, b.top + r.y, r.w, r.h)
          if (h >= 0 && h <= 2) p.onView(h)
          else if (h === 3) p.onFilters()
          else if (h === 4) p.onYear(abs(l.year))
          else if (h === 5) p.onAccount(abs(l.account))
          else if (h === 6) p.onLog()
          else if (h === 7) p.onImport()
        }} />
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </>
  )
}
