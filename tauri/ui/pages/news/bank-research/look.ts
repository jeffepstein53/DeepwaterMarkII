// Bank Research look (Qt pages/news/bank-research/Look.h): measured colours, the bank logo tiles (Qt banks::logo), the
// shared blink of the block cursors and gold dots, small line icons.
import { mix } from '../../../core/theme'
import type { Bank } from '../../../api/banks'
import { M, mono, W, textIn, rrect } from '../kit/qt'

export const look = {
  page: () => M('#050402'), strip: () => M('#120d04'), stripBorder: () => M('#3e381d'), leftBg: () => M('#050402'), rightBg: () => M('#080603'),
  colBorder: () => M('#1c1a17'), band: () => M('#231b04'), bandBorder: () => M('#3a3214'), dim: () => M('#5f5b51'), dimmer: () => M('#4f4d49'),
  footer: () => M('#4b4a45'), cursor: () => M('#f5e392'), dot: () => M('#948954'), gold: () => M('#d1c497'), goldTitle: () => M('#f9e8ab'),
  goldBright: () => M('#f7e069'), groupLabel: () => M('#e1d5a6'), white: () => M('#fefdf8'), age: () => M('#54534c'), rowSep: () => M('#171511'),
  rowSel: () => M('#2a2104'), selBar: () => M('#f5e093'), tabInactive: () => M('#625e49'), badgeText: () => M('#eddc98'), badgeBg: () => M('#4a3f05'),
  badgeBorder: () => M('#736935'), chipBg: () => M('#483e01'), chipBorder: () => M('#6b5d1a'), chipText: () => M('#f3e4a5'), chipOffBg: () => M('#110f0b'),
  chipOffText: () => M('#54514c'), regIndex: () => M('#535249'), regValue: () => M('#828073'), regSep: () => M('#1b170c'), regHeader: () => M('#6e6958'),
  dropBg: () => M('#040501'), dropBorder: () => M('#18170d'), panelBg: () => M('#070503'), panelBorder: () => M('#3e3b2c'), btnText: () => M('#85827b'),
  btnBorder: () => M('#2a2820'), pdfToolbar: () => M('#4a4a49'), pdfGutter: () => M('#2d3130'), pdfText: () => M('#f1f1f1'),
}

/** shared blink (≈ 1 s period, hard on / off), toggled by the page every 500 ms */
export const blink = { on: true, subs: new Set<() => void>() }
export function blockCursor(g: CanvasRenderingContext2D, x: number, y: number, w = 7, h = 13) { if (blink.on) { g.fillStyle = look.cursor(); g.fillRect(x, y, w, h) } }

/** the bank's logo tile (bank colours as published: not theme-mapped, like the Qt app) */
export function drawLogo(g: CanvasRenderingContext2D, b: Bank | undefined, x: number, y: number, px: number) {
  const lg = b?.logo ?? { bg: '#f6f6f6', fg: '#333333', mark: '?', shape: 0 as const }
  g.save()
  g.translate(x, y)
  rrect(g, 0, 0, px, px, px * 0.14); g.fillStyle = lg.bg; g.fill()
  const c = px / 2
  if (lg.shape === 1) {
    g.strokeStyle = lg.fg; g.lineWidth = px * 0.16; g.beginPath(); g.arc(c, c, px * 0.28, 0, 7); g.stroke()
    g.fillStyle = lg.fg; g.beginPath(); g.arc(c, c, px * 0.1, 0, 7); g.fill()
  } else if (lg.shape === 2) {
    g.fillStyle = lg.fg; g.fillRect(px * 0.16, px * 0.42, px * 0.68, px * 0.18)
    g.fillStyle = '#ffffff'; g.fillRect(px * 0.16, px * 0.42, px * 0.3, px * 0.18)
    g.strokeStyle = lg.fg; g.lineWidth = 0.8; g.strokeRect(px * 0.16, px * 0.42, px * 0.68, px * 0.18)
  } else if (lg.shape === 3) {
    g.fillStyle = lg.fg; g.beginPath(); g.arc(c, c, px * 0.22, 0, 7); g.fill()
  } else if (lg.shape === 4) {
    g.fillStyle = 'rgba(0,0,0,0.157)'; g.fillRect(px * 0.2, px * 0.2, px * 0.6, px * 0.6)
  } else {
    const n = lg.mark.length
    const fpx = Math.floor(n <= 1 ? px * 0.62 : n === 2 ? px * 0.46 : n === 3 ? px * 0.34 : px * 0.3)
    textIn(g, lg.mark, 0, 0, px, px, mono(fpx, W.Bold), lg.fg, 'center')
  }
  g.restore()
}

// small line icons ---------------------------------------------------------------------------------------------
export function iconBank(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) {
  g.save(); g.strokeStyle = c; g.lineWidth = 1.2
  g.beginPath(); g.moveTo(x, y + h * 0.35); g.lineTo(x + w / 2, y); g.lineTo(x + w, y + h * 0.35); g.stroke()
  g.beginPath(); g.moveTo(x, y + h * 0.35); g.lineTo(x + w, y + h * 0.35); g.stroke()
  for (let i = 0; i < 3; i++) { const cx = x + w * (0.22 + i * 0.28); g.beginPath(); g.moveTo(cx, y + h * 0.45); g.lineTo(cx, y + h * 0.85); g.stroke() }
  g.beginPath(); g.moveTo(x, y + h); g.lineTo(x + w, y + h); g.stroke()
  g.restore()
}
export function iconDoc(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) {
  g.save(); g.strokeStyle = c; g.lineWidth = 1.2
  rrect(g, x + 1, y, w - 2, h, 1.5); g.stroke()
  for (let i = 0; i < 3; i++) { g.beginPath(); g.moveTo(x + 3.5, y + 3.5 + i * 3); g.lineTo(x + w - 3.5, y + 3.5 + i * 3); g.stroke() }
  g.restore()
}
export function iconNews(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) {
  g.save(); g.strokeStyle = c; g.lineWidth = 1.1
  g.strokeRect(x, y + 1, w, h - 2)
  g.fillStyle = c; g.fillRect(x + 2, y + 3, w / 2 - 2, h / 2 - 2)
  g.beginPath(); g.moveTo(x + w / 2 + 1, y + 4); g.lineTo(x + w - 2, y + 4); g.moveTo(x + 2, y + h - 3); g.lineTo(x + w - 2, y + h - 3); g.stroke()
  g.restore()
}
export function iconDb(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) {
  g.save(); g.strokeStyle = c; g.lineWidth = 1.1
  const eh = h * 0.3
  g.beginPath(); g.ellipse(x + w / 2, y + eh / 2, w / 2, eh / 2, 0, 0, 7); g.stroke()
  g.beginPath(); g.moveTo(x, y + eh / 2); g.lineTo(x, y + h - eh / 2); g.moveTo(x + w, y + eh / 2); g.lineTo(x + w, y + h - eh / 2); g.stroke()
  g.beginPath(); g.ellipse(x + w / 2, y + h - eh / 2, w / 2, eh / 2, 0, 0, Math.PI); g.stroke()
  g.beginPath(); g.ellipse(x + w / 2, y + h / 2, w / 2, eh / 2, 0, 0, Math.PI); g.stroke()
  g.restore()
}
export function iconSignal(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string) {
  g.save(); g.strokeStyle = c; g.fillStyle = c; g.lineWidth = 1.1
  const cx = x + w / 2, cy = y + h / 2
  g.beginPath(); g.arc(cx, cy, 1.4, 0, 7); g.fill()
  for (let k = 1; k <= 2; k++) {
    const r = 2.5 * k + 0.5
    g.beginPath(); g.arc(cx, cy, r, (-50 * Math.PI) / 180, (50 * Math.PI) / 180); g.stroke()
    g.beginPath(); g.arc(cx, cy, r, (130 * Math.PI) / 180, (230 * Math.PI) / 180); g.stroke()
  }
  g.restore()
}
export const half = (a: string, b: string) => mix(a, b, 0.5)
