// The registry, releases and wire columns of Global › Session Recap (port of the Qt app's RecapWidgets), and their
// smooth wheel scrolling (≈150 px per notch, animated 150 ms, free).
import { t } from '../../../core/i18n'
import { map, isDark, roles } from '../../../core/theme'
import { pct, dash } from '../../../core/format'
import type { WireItem } from '../../../api/wire'
import { flagImage } from '../../../kit'
import * as L from '../look'
import { mono, condensed, text, width, rect, type R } from '../look'
import { fmtAt, hm } from '../time'
import { assetTag, winKey, winFlag, winLive, type Window, type Release } from './model'
import { star } from './centre'

const M = map
const pos = () => M('#8ec4b4'), neg = () => M('#cc9a99')
export const DAY_H = 22, ROW_H = 51

/** Smooth wheel scrolling: a notch animates 150 ms (OutCubic), trackpad pixels move at once. */
export class Smooth {
  value = 0; max = 0
  private target = 0; private raf = 0
  constructor(private repaint: () => void) {}
  setMax(m: number) { this.max = Math.max(0, m); if (this.value > this.max) { this.value = this.max; this.target = this.value } }
  set(v: number) { cancelAnimationFrame(this.raf); this.raf = 0; this.value = this.target = Math.max(0, Math.min(v, this.max)); this.repaint() }
  /** Returns false when nothing moved (the wheel then goes on to the page). */
  wheel(dy: number, pass: boolean): boolean {
    if (pass && this.max === 0) return false
    if (Math.abs(dy) < 50) { this.set(this.value + dy); return true }
    this.scrollBy(dy * 1.5)
    return true
  }
  scrollBy(dy: number) {
    const base = this.raf ? this.target : this.value
    this.target = Math.max(0, Math.min(base + dy, this.max))
    const from = this.value, to = this.target, t0 = performance.now()
    cancelAnimationFrame(this.raf)
    const step = (now: number) => {
      const x = Math.min(1, (now - t0) / 150)
      this.value = Math.round(from + (to - from) * (1 - Math.pow(1 - x, 3)))
      this.repaint()
      this.raf = x < 1 ? requestAnimationFrame(step) : 0
    }
    this.raf = requestAnimationFrame(step)
  }
}

export function columnHeader(g: CanvasRenderingContext2D, r: R, title: string, right: string) {
  g.fillStyle = M('#140f04'); g.fillRect(r.x, r.y, r.w, r.h)
  g.fillStyle = M('#3a3214'); g.fillRect(r.x, r.y + r.h - 1, r.w, 1)
  const fr = mono(10, 400, 1)
  const room = r.w - 26 - (right ? width(g, right, fr) + 10 : 0)
  let ft = mono(10, 400, 3.6)
  if (width(g, title, ft) > room) ft = mono(10, 400, 1.6)
  L.textIn(g, r.x + 13, r.y, r.w - 26, r.h, L.elide(g, title, ft, room), ft, M('#5b5750'), 'left')
  if (right) L.textIn(g, r.x + 13, r.y, r.w - 25, r.h, right, fr, M('#4e4a42'), 'right')
}

// ------------------------------------------------------------------------------------------------ strip
export function paintStrip(g: CanvasRenderingContext2D, w: number, on: boolean, utcLabel: string, phone: boolean) {
  const lg = g.createLinearGradient(0, 0, w, 0)
  lg.addColorStop(0, M('#100a03')); lg.addColorStop(1, M('#161005'))
  g.fillStyle = lg; g.fillRect(0, 0, w, 37)
  g.fillStyle = M('#3e381d'); g.fillRect(0, 35, w, 2)
  star(g, 19, 17, 5.5, 3.5, M('#a07a1c'), 1.3)
  L.disc(g, 38, 17.5, 3, on ? M('#d9c25a') : M('#5e5523'))
  const b = t('wire', '• TOKYO · LONDON · NEW YORK · %1', utcLabel)
  const f = mono(10, 700, 1.6)
  const bw = width(g, b, f) + 18
  const r = rect(w - 15 - bw, 9, bw, 19)
  const tf = mono(11, 400, 3.1)
  const full = t('wire', 'SESSION RECAP — AUTOMATED READ OF EACH SESSION')
  const tt = L.elide(g, full, tf, r.x - 70)
  if (!phone || r.x - 70 >= 120) {
    const tw = text(g, 50, 22, tt, tf, M('#5e5a50'))
    if (on) { g.fillStyle = M('#f5e392'); g.fillRect(50 + tw + 2, 10, 7, 14) }
  }
  const bg = g.createLinearGradient(0, r.y, 0, r.y + r.h)
  bg.addColorStop(0, M('#554600')); bg.addColorStop(1, M('#342100'))
  L.roundRect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fillStyle = bg; g.fill(); g.strokeStyle = M('#736935'); g.lineWidth = 1; g.stroke()
  L.textIn(g, r.x, r.y, r.w, r.h, b, f, M('#efdd99'), 'center')
}
export const stripTip = (g: CanvasRenderingContext2D, w: number, utcLabel: string) => {
  const b = t('wire', '• TOKYO · LONDON · NEW YORK · %1', utcLabel)
  const bw = width(g, b, mono(10, 700, 1.6)) + 18
  const full = t('wire', 'SESSION RECAP — AUTOMATED READ OF EACH SESSION')
  return L.elide(g, full, mono(11, 400, 3.1), w - 15 - bw - 70) !== full ? full : ''
}

// ------------------------------------------------------------------------------------------------ registry head
export function paintHead(g: CanvasRenderingContext2D, w: number, h: number, tab: number, hover: number, blink: boolean) {
  g.fillStyle = M('#050402'); g.fillRect(0, 0, w, h)
  g.fillStyle = M('#221b04'); g.fillRect(0, 3, w, 31)
  g.fillStyle = M('#151202'); g.fillRect(0, 34, w, h - 35)
  g.fillStyle = M('#3a3214'); g.fillRect(0, 33, w, 1)
  L.disc(g, 17, 18.5, 2.6, M('#c9a72a'))
  const tw = text(g, 29, 23, t('wire', 'RECAP REGISTRY'), mono(11, 400, 3), M('#6e6852'))
  if (blink) { g.fillStyle = M('#f5e392'); g.fillRect(29 + tw + 2, 11, 7, 14) }
  const half = Math.floor(w / 2)
  ;[t('wire', 'SESSIONS'), t('wire', 'WEEKS')].forEach((s, i) => {
    const r = rect(i * half, 37, half, 31)
    const on = i === tab
    L.textIn(g, r.x, r.y - 4, r.w, r.h + 4, s, mono(12, on ? 700 : 400, 3), on ? M('#e6dfbc') : hover === i ? M('#8e8a78') : M('#5a5749'), 'center')
    if (on) { g.fillStyle = M('#dbc677'); g.fillRect(r.x + 10, 63, r.w - 20, 3) }
  })
  g.fillStyle = M('#14110a'); g.fillRect(0, h - 1, w, 1)
}

// ------------------------------------------------------------------------------------------------ registry list
export interface ListRow { header: boolean; label: string; w: Window | null; line2: string; chg: number }
export function listYs(rows: ListRow[]): number[] {
  const y: number[] = []
  let acc = 0
  for (const r of rows) { y.push(acc); acc += r.header ? DAY_H : ROW_H }
  y.push(acc)
  return y
}
export function rowAt(ys: number[], rows: ListRow[], y: number): number {
  if (!rows.length || y < 0 || y >= ys[ys.length - 1]) return -1
  let lo = 0, hi = rows.length - 1
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (ys[m] <= y) lo = m; else hi = m - 1 }
  return lo
}
export function paintList(g: CanvasRenderingContext2D, w: number, h: number, rows: ListRow[], ys: number[], sel: string, hover: number, top: number, repaint: () => void) {
  g.fillStyle = M('#050402'); g.fillRect(0, 0, w, h)
  if (!rows.length) {
    const f = mono(10, 400, 1)
    L.layoutLines(g, t('wire', 'Loading 15-minute bars…'), f, w - 32).forEach((l, i) => L.textCenter(g, w / 2, 30 + L.ascent(g, f) + i * 13, l, f, M('#504e46')))
    return
  }
  for (let i = Math.max(0, rowAt(ys, rows, top)); i >= 0 && i < rows.length && ys[i] - top <= h; i++) {
    const r = rows[i]
    const y0 = ys[i] - top
    if (r.header) {
      g.fillStyle = M('#1a1506'); g.fillRect(0, y0, w, DAY_H)
      L.textIn(g, 8, y0, w - 16, DAY_H, r.label, mono(10, 400, 2.4), M('#504e46'), 'left')
      continue
    }
    const win = r.w!
    const isSel = winKey(win) === sel
    if (isSel) { g.fillStyle = M('#433805'); g.fillRect(0, y0, w, ROW_H) }
    else if (i === hover) { g.fillStyle = M('#1a1503'); g.fillRect(0, y0, w, ROW_H) }
    g.fillStyle = M('#110f06'); g.fillRect(0, y0 + ROW_H - 1, w, 1)
    let tx = 10
    if (!win.week) { const im = flagImage(winFlag(win), repaint); if (im.complete && im.naturalWidth) g.drawImage(im, 9, y0 + 19, 20, 13); tx = 37 }
    const fn = condensed(14, 700, 0.6)
    const lw = text(g, tx, y0 + 23, r.label, fn, M('#fefae8'))
    if (winLive(win)) {
      const lx = tx + lw + 8
      L.fillRound(g, lx, y0 + 11, 34, 14, 2, M('#382e08'))
      L.textIn(g, lx, y0 + 11, 34, 14, 'LIVE', mono(8, 700, 0.8), M('#e8d491'), 'center')
    }
    const f2 = mono(10)
    L.textIn(g, tx, y0 + 29, w - tx - 80, 16, L.elide(g, r.line2, f2, w - tx - 80), f2, isSel ? (isDark() ? M('#8b7d3c') : roles().textDim) : M('#5f5631'), 'left')
    L.textIn(g, w - 120, y0, 112, ROW_H, Number.isFinite(r.chg) ? pct(r.chg) : dash(), mono(13, 600), Number.isFinite(r.chg) ? (r.chg >= 0 ? pos() : neg()) : M('#5f5d57'), 'right')
  }
}

// ------------------------------------------------------------------------------------------------ releases
export const releasesPreferred = (n: number) => 33 + Math.max(1, n) * 52 + 4
export function paintReleases(g: CanvasRenderingContext2D, w: number, h: number, rel: Release[], connected: boolean, top: number, utcLabel: string, repaint: () => void) {
  g.fillStyle = M('#0d0906'); g.fillRect(0, 0, w, h)
  if (!rel.length) {
    const f = mono(10, 400, 0.5)
    const msg = connected ? t('wire', 'No medium or high impact release in this window.') : t('wire', 'Calendar connecting… releases appear once the News calendar is connected.')
    const lines = L.layoutLines(g, msg, f, w - 26), lh = 13
    lines.forEach((l, i) => L.textIn(g, 13, 33 - top + 26 - (lines.length * lh) / 2 + i * lh, w - 26, lh, l, f, M('#504e46'), 'left'))
  }
  rel.forEach((r, i) => {
    const y0 = 33 + i * 52 - top
    if (y0 > h || y0 + 52 < 0) return
    g.fillStyle = M('#14120c'); g.fillRect(0, y0 + 51, w, 1)
    text(g, 11, y0 + 21, hm(r.time), mono(12), M('#5f5d57'))
    const im = flagImage(r.currency, repaint)
    if (im.complete && im.naturalWidth) g.drawImage(im, 50, y0 + 10, 20, 13)
    const cx = 81, cy = y0 + 16.5
    g.beginPath(); g.moveTo(cx, cy - 3.6); g.lineTo(cx + 3.6, cy); g.lineTo(cx, cy + 3.6); g.lineTo(cx - 3.6, cy); g.closePath()
    g.strokeStyle = r.impact >= 3 ? M('#e8da9b') : M('#3d3f42'); g.lineWidth = 1.1; g.stroke()
    const tf = condensed(15, 500)
    text(g, 89, y0 + 21, L.elide(g, r.title, tf, w - 100), tf, M('#e9e6d6'))
    let x = 79
    const part = (k: string, v: string, bold: boolean) => {
      text(g, x, y0 + 41, k, mono(12), M('#4e4a42'))
      x += width(g, k + ' ', mono(12))
      const s = v || dash()
      x += text(g, x, y0 + 41, s, mono(12, bold ? 700 : 400), bold ? M('#fefdf8') : M('#6a675f')) + 12
    }
    part(t('wire', 'A'), r.actual, true); part(t('wire', 'F'), r.forecast, false); part(t('wire', 'P'), r.previous, false)
  })
  columnHeader(g, rect(0, 0, w, 32), t('wire', 'RELEASES IN THE WINDOW'), utcLabel)
}
export function releasesTip(rel: Release[], y: number, top: number): string {
  const i = Math.floor((y + top - 33) / 52)
  if (y + top < 33 || i < 0 || i >= rel.length) return ''
  const r = rel[i]
  const v = (x: string) => x || dash()
  return t('wire', '%1 %2 · %3\nActual %4 · Forecast %5 · Previous %6', r.currency, r.title, fmtAt(r.time, 'ddd d MMM HH:mm'), v(r.actual), v(r.forecast), v(r.previous))
}

// ------------------------------------------------------------------------------------------------ wire
export function wireLayout(items: WireItem[]): { ys: number[]; tags: string[]; height: number } {
  const tags = items.map((i) => assetTag(i.text))
  const ys: number[] = []
  let y = 36
  tags.forEach((tg) => { ys.push(y); y += tg ? 52 : 33 })
  ys.push(y)
  return { ys, tags, height: y + 8 }
}
export function wireRowAt(ys: number[], n: number, y: number): number {
  if (!n || y < ys[0] || y >= ys[ys.length - 1]) return -1
  let lo = 0, hi = n - 1
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (ys[m] <= y) lo = m; else hi = m - 1 }
  return lo
}
export function paintWireBox(g: CanvasRenderingContext2D, w: number, h: number, items: WireItem[], lay: { ys: number[]; tags: string[] }, empty: string, hover: number, top: number) {
  g.fillStyle = M('#050402'); g.fillRect(0, 0, w, h)
  if (!items.length) {
    const f = mono(10, 400, 0.5)
    L.layoutLines(g, empty, f, w - 26).forEach((l, i) => text(g, 13, 44 + L.ascent(g, f) + i * 13, l, f, M('#504e46')))
  }
  const ft = mono(12), fh = condensed(15, 500)
  for (let i = Math.max(0, wireRowAt(lay.ys, items.length, top + 36)); i >= 0 && i < items.length && lay.ys[i] - top <= h; i++) {
    const it = items[i]
    const y0 = lay.ys[i] - top, rh = lay.ys[i + 1] - lay.ys[i]
    if (i === hover) { g.fillStyle = M('#16120a'); g.fillRect(0, y0, w, rh) }
    g.fillStyle = M('#14120c'); g.fillRect(0, y0 + rh - 1, w, 1)
    text(g, 11, y0 + 21, hm(it.t), ft, M('#5f5d57'))
    text(g, 49, y0 + 21, L.elide(g, it.text, fh, w - 60), fh, M('#e9e6d6'))
    const tag = lay.tags[i]
    if (tag) {
      const fc = mono(8, 700, 0.8)
      const r = rect(49, y0 + 30, width(g, tag, fc) + 12, 14)
      g.fillStyle = M('#0e0b06'); g.fillRect(r.x, r.y, r.w, r.h)
      g.strokeStyle = M('#2e2a1e'); g.lineWidth = 1; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
      L.textIn(g, r.x, r.y, r.w, r.h, tag, fc, M('#8a8572'), 'center')
    }
  }
  g.fillStyle = M('#050402'); g.fillRect(0, 0, w, 36)
  columnHeader(g, rect(0, 2, w, 33), t('wire', 'WIRE IN THE WINDOW'), items.length ? String(items.length) : '')
}
