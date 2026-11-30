// Bottom panel of the Liquidity page (the Qt app's LiquidityPanel): tabs LIQUIDITY POOLS (pools by price with a LAST band
// at the current price), SWEEP ALERTS (swept pools, most recent first) and SESSION EXTREMES (session highs / lows).
import { useEffect, useRef, useState } from 'react'
import { useAnimationFrame } from '../../../core/page'
import { num, pct } from '../../../core/format'
import type { Bar, Pool, SessionTable } from '../../../api/analytics'
import { Painted } from '../kit/Painted'
import { M, mono, sans, adv, text, textIn, fill, rrect, ellipse, alpha, AL, R, inR, ok, dash, tc, type G } from '../kit/qp'
import { tt, sem, ago } from '../kit/mkit'

const kTabH = 33, kPitch = 36.3, kCard = 77, kSessPitch = 50.7
const TABS = ['LIQUIDITY POOLS', 'SWEEP ALERTS', 'SESSION EXTREMES']
const tabFont = mono(9, 600, 0.2)
export interface PanelData { list: Pool[]; swept: Pool[]; sweptTime: number[]; sessions: SessionTable | null }
export function panelData(pools: Pool[], bars: Bar[], sessions: SessionTable | null): PanelData {
  const list = pools.filter((p) => p.state === 'Untested' || (p.eventIndex ?? -1) >= bars.length - 720)
  const swept = pools.filter((p) => p.state === 'Swept').sort((a, b) => (b.eventIndex ?? -1) - (a.eventIndex ?? -1))
  return { list, swept, sweptTime: swept.map((p) => (p.eventIndex != null && p.eventIndex >= 0 && p.eventIndex < bars.length ? bars[p.eventIndex].t : 0)), sessions }
}
export const panelColumns = (w: number) => (w >= 3000 ? 3 : w >= 2000 ? 2 : 1)
export function panelHeight(d: PanelData, tab: number, w: number) {
  const cols = panelColumns(w), per = (n: number) => Math.ceil(Math.max(1, n) / cols)
  if (tab === 0) return Math.floor(kTabH + 4 + per(d.list.length + 1) * kPitch + 6)
  if (tab === 1) return Math.floor(kTabH + 3 + per(d.swept.length) * kCard + 4)
  return Math.floor(kTabH + 30 + Math.max(1, d.sessions?.rows.length ?? 0) * kSessPitch + 4)
}
const tabRect = (i: number) => { let x = 13; for (let k = 0; k < i; k++) x += adv(tabFont, tt(TABS[k])) + 22; return R(x - 13, 1, adv(tabFont, tt(TABS[i])) + 26, kTabH - 2) }
let hexTile: HTMLCanvasElement | null = null, hexRev = ''
function hexPattern(g: G, w: number, h: number) {
  const s = 36, tw = Math.sqrt(3) * s, key = M('rgba(32,24,8,0.275)')
  if (!hexTile || hexRev !== key) {
    hexRev = key; hexTile = document.createElement('canvas'); hexTile.width = Math.round(tw * 2); hexTile.height = Math.round(3 * s * 2)
    const t = hexTile.getContext('2d')!; t.scale(2, 2); t.strokeStyle = key; t.lineWidth = 1
    const hex = (cx: number, cy: number) => { t.beginPath(); for (let k = 0; k < 6; k++) { const a = Math.PI / 6 + (k * Math.PI) / 3; const x = cx + s * Math.cos(a), y = cy + s * Math.sin(a); if (k) t.lineTo(x, y); else t.moveTo(x, y) } t.closePath(); t.stroke() }
    hex(tw / 2, s); hex(0, 2.5 * s); hex(tw, 2.5 * s); hex(0, -0.5 * s); hex(tw, -0.5 * s)
  }
  const p = g.createPattern(hexTile, 'repeat')!
  p.setTransform(new DOMMatrix().scale(0.5))
  g.fillStyle = p; g.fillRect(0, 0, w, h)
}

export function LiquidityPanel({ d, tab, onTab, last, dec, hoverHook }: { d: PanelData; tab: number; onTab: (t: number) => void; last: number | null; dec: number; hoverHook?: { x: number; y: number } | null }) {
  const [hoverTab, setHoverTab] = useState(-1)
  const [focusA, setFocusA] = useState(0)
  const focusStart = useRef(0)
  const [animating, setAnimating] = useState(false)
  const firstTab = useRef(true)
  useEffect(() => { setFocusA(0); if (firstTab.current) { firstTab.current = false; return } const t = setTimeout(() => { focusStart.current = performance.now(); setAnimating(true) }, 500); return () => clearTimeout(t) }, [tab])
  useAnimationFrame(() => { const k = Math.min(1, (performance.now() - focusStart.current) / 450); setFocusA(k); if (k >= 1) setAnimating(false) }, 30, animating)
  useEffect(() => { if (hoverHook) { for (let i = 0; i < 3; i++) if (inR(tabRect(i), hoverHook.x, hoverHook.y)) setHoverTab(i) } }, [hoverHook])
  return (
    <Painted deps={[d, tab, hoverTab, focusA, last, dec]} cursor={hoverTab >= 0 ? 'pointer' : 'default'}
      onMove={(m) => {
        let h = -1; for (let i = 0; i < 3; i++) if (inR(tabRect(i), m.x, m.y)) h = i
        if (h !== hoverTab) { setHoverTab(h); if (h === tab && focusA < 1 && !animating) { focusStart.current = performance.now(); setAnimating(true) } }
      }}
      onLeave={() => setHoverTab(-1)} onDown={(m) => { for (let i = 0; i < 3; i++) if (inR(tabRect(i), m.x, m.y) && i !== tab) onTab(i) }}
      paint={(g, W, H) => {
        fill(g, R(0, 0, W, H), M('#0d0802'))
        hexPattern(g, W, H)
        for (let i = 0; i < 3; i++) {
          const r = tabRect(i), on = i === tab, hov = i === hoverTab
          if (on && (focusA > 0 || hov)) {
            const a = hov ? 1 : focusA
            rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 3); g.fillStyle = alpha(M('#1a1505'), 200 * a); g.fill(); g.strokeStyle = alpha(M('#6b6550'), 255 * a); g.lineWidth = 1; g.stroke()
          }
          text(g, tabFont, on ? M('#ecd98a') : hov ? sem().goldText : M('#68655b'), r.x + 13, 19.5, tt(TABS[i]))
          if (on) fill(g, R(r.x + 8, 28, r.w - 16, 2), M('#f3e197'))
        }
        fill(g, R(1, kTabH, W - 2, 1), M('#1e1a0f'))
        g.save(); g.beginPath(); g.rect(1, kTabH + 1, W - 2, H - kTabH - 2); g.clip()
        if (tab === 2) sessions(g, kTabH + 1, W)
        else {
          const cols = panelColumns(W), gap = 24, cw = (W - (cols - 1) * gap) / cols
          const n = tab === 0 ? d.list.length + 1 : d.swept.length, per = Math.max(1, Math.ceil(n / cols))
          for (let c = 0; c < cols; c++) {
            g.save(); g.translate(c * (cw + gap), 0); g.beginPath(); g.rect(0, kTabH + 1, cw, H - kTabH - 2); g.clip()
            if (tab === 0) poolsList(g, kTabH + 1, cw, c * per, (c + 1) * per); else sweeps(g, kTabH + 1, cw, c * per, (c + 1) * per)
            g.restore()
            if (c > 0) fill(g, R(c * (cw + gap) - gap / 2, kTabH + 8, 1, H - kTabH - 16), M('#1e1a0f'))
          }
        }
        g.restore()
        g.strokeStyle = M('#3f3b1a'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
      }} />
  )
  function poolsList(g: G, y0: number, W: number, from: number, to: number) {
    if (!d.list.length) { if (from === 0) textIn(g, mono(10, 400, 2), M('#6a6967'), R(0, y0, W, kPitch), AL.C, tt('NO POOL DETECTED IN THE LOADED HISTORY')); return }
    const side = mono(9, 700, 1), price = mono(14, 700), small = mono(9), pctF = mono(10), status = mono(8, 400, 1.5)
    const entries: number[] = []
    let lastDone = !ok(last)
    d.list.forEach((p, i) => { if (!lastDone && p.level < (last as number)) { entries.push(-1); lastDone = true } entries.push(i) })
    if (!lastDone) entries.push(-1)
    const narrow = W < 520, priceX = narrow ? 56 : 88, dotX = narrow ? 168 : 236, statusMin = narrow ? 0 : 330
    let y = y0 + 3
    for (let e = from; e < to && e < entries.length; e++) {
      const cy = y + kPitch / 2
      if (entries[e] < 0) {
        const gr = g.createLinearGradient(0, 0, W, 0); gr.addColorStop(0, M('#2a220d')); gr.addColorStop(1, M('#1f1902'))
        fill(g, R(1, y + 3, W - 2, kPitch - 6), gr)
        text(g, side, M('#eee490'), 14, cy + 3.5, 'LAST')
        const s = num(last, dec)
        text(g, price, M('#f9e59b'), 50, cy + 5, s)
        const x = 50 + adv(price, s) + 10
        fill(g, R(x, cy, W - 14 - x, 1), M('#6a5b28'))
        y += kPitch; continue
      }
      const p = d.list[entries[e]], bsl = p.side === 'BuySide', live = p.state === 'Untested'
      fill(g, R(14, cy - 5.5, 2, 11), bsl ? M('#e05656') : M('#1fb8cc'))
      text(g, side, bsl ? M('#e2a9a7') : M('#9fced6'), 20, cy + 3.5, bsl ? 'BSL' : 'SSL')
      text(g, price, live ? M('#fffffa') : M('#8b8880'), priceX, cy + 5, num(p.level, dec))
      const dots = Math.min(5, p.touches), dc = bsl ? M('#e7757d') : M('#3fcfe0')
      for (let k = 0; k < dots; k++) ellipse(g, dotX + k * 8, cy, 2.2, 2.2, alpha(dc, 90 + k * 40))
      let x = dotX - 3 + dots * 8
      if (p.touches > 5) { const t = '+' + (p.touches - 5); text(g, small, M('#5c5951'), x + 1, cy + 3.5, t); x += adv(small, t) + 4 }
      const st = p.state === 'Swept' ? tt('SWEPT') : p.state === 'Broken' ? tt('BROKEN') : ''
      if (st) text(g, status, M('#4f4c44'), Math.max(x + 8, statusMin), cy + 3, st)
      textIn(g, pctF, M('#928e88'), R(W - 214, y, 200, kPitch), AL.R | AL.VC, ok(last) && last > 0 ? pct(((p.level - last) / last) * 100, 2) : dash)
      fill(g, R(1, y + kPitch - 0.5, W - 2, 1), M('#130d03'))
      y += kPitch
    }
  }
  function sweeps(g: G, y0: number, W: number, from: number, to: number) {
    if (!d.swept.length) { if (from === 0) textIn(g, mono(10, 400, 2), M('#6a6967'), R(0, y0, W, kCard), AL.C, tt('NO SWEEP IN THE LOADED HISTORY')); return }
    const head = mono(9, 700, 0.3), sent = sans(12), numF = mono(13, 700), small = sans(9), smallB = sans(9, 700)
    let y = y0 + 2
    for (let i = from; i < to && i < d.swept.length; i++) {
      const s = d.swept[i], sell = s.side === 'SellSide', c = sell ? M('#32d2da') : M('#e0585e')
      fill(g, R(1, y, 2, kCard - 1), sell ? M('#7ed7e8') : M('#e8a4a5'))
      ellipse(g, 17.5, y + 15, 2.8, 2.8, c)
      text(g, head, c, 24, y + 18.5, tt('LIQUIDITY SWEEP DETECTED'))
      const a = (sell ? tt('Sell-side liquidity taken at') : tt('Buy-side liquidity taken at')) + ' '
      text(g, sent, M('#f2f0eb'), 14, y + 40, a)
      text(g, numF, M('#fffffa'), 14 + adv(sent, a), y + 40, num(s.level, dec))
      let x = 14
      const rc = tt('Reversal confirmation:') + ' '
      text(g, small, M('#6e6b64'), x, y + 61, rc); x += adv(small, rc)
      text(g, smallB, M('#fdfbf5'), x, y + 61, s.reversalText); x += adv(smallB, s.reversalText)
      text(g, small, M('#67645c'), x, y + 61, '  ·  ' + ago(d.sweptTime[i]))
      fill(g, R(1, y + kCard - 1, W - 2, 1), M('#1d180d'))
      y += kCard
    }
  }
  function sessions(g: G, y0: number, W: number) {
    const hf = mono(8, 400, 2), hy = y0 + 18
    text(g, hf, M('#6a6760'), 14, hy, tt('WINDOW'))
    textIn(g, hf, M('#6a6760'), R(W - 334, hy - 10, 200, 14), AL.R | AL.VC, tc('technical', 'HIGH', 'session high column'))
    textIn(g, hf, M('#6a6760'), R(W - 214, hy - 10, 200, 14), AL.R | AL.VC, tc('technical', 'LOW', 'session low column'))
    const nf = sans(12, 600), sf = sans(9), vf = mono(14)
    let y = y0 + 27
    for (const r of d.sessions?.rows ?? []) {
      text(g, nf, r.summary ? M('#f7e49c') : M('#f2f0eb'), 14, y + 17, r.name)
      text(g, sf, M('#4a473e'), 14, y + 33, r.sub)
      textIn(g, vf, ok(r.high) ? M('#e29a9b') : M('#56524b'), R(W - 334, y, 200, 46), AL.R | AL.VC, ok(r.high) ? num(r.high, dec) : dash)
      textIn(g, vf, ok(r.low) ? M('#91c9cc') : M('#56524b'), R(W - 214, y, 200, 46), AL.R | AL.VC, ok(r.low) ? num(r.low, dec) : dash)
      y += kSessPitch
    }
  }
}
