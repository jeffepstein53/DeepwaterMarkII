// SQUAWK panel of the Overview (the Qt app's overview::SquawkPanel): header (LIVE tag, description, EN/FR translate
// toggle, item count), scrolling wire line, filter tabs (ALL / DATA / MOVERS / RELEASES), feed list (hover rows, live
// ages, wheel scroll), footer "Terminal Data · time".
import { t } from '../../../core/i18n'
import { map } from '../../../core/theme'
import { num, pct, dash } from '../../../core/format'
import * as L from '../look'
import { mono, sans, condensed, text, textCenter, width, wrap, rect, inR, disc, measureCtx, type R, type Font } from '../look'
import { hms } from '../time'

const M = map
export interface SquawkItem {
  kind: 0 | 1 | 2   // Headline, Mover, Release
  t: number         // UTC ms
  text: string
  textFr: string
  name: string; changePct: number | null; price: number | null; priceDecimals: number
  id: string
}
export interface SquawkFeed {
  items: SquawkItem[]; newest: number | null; live: boolean; status: string; sourceNote: string; translateNote: string
}
export const WIRE_SPEED = 58   // px/s (reference: 348 px/s in a 6x time-lapse)

/** "12m ago" in the interface language. */
export function ago(tm: number, now: number): string {
  const s = Math.max(0, Math.floor((now - tm) / 1000))
  if (s < 60) return t('global', '%1s ago', s)
  if (s < 3600) return t('global', '%1m ago', Math.floor(s / 60))
  if (s < 86400) return t('global', '%1h ago', Math.floor(s / 3600))
  return t('global', '%1d ago', Math.floor(s / 86400))
}
const descText = () => t('global', 'DATA headlines + real-time price moves + fresh data releases')
const tabLabels = () => [t('global', 'ALL'), t('global', 'DATA'), t('global', '◇ MOVERS'), t('global', 'RELEASES')]

export function itemText(it: SquawkItem, fr: boolean): string {
  return it.kind === 1 ? it.name + ' ' + pct(it.changePct, 2) + t('global', ' — now ') + num(it.price, it.priceDecimals) : fr && it.textFr ? it.textFr : it.text
}

/** Geometry of the panel for a size, language mode and feed (the Qt panel's rect functions), with the caches. */
export class SquawkGeo {
  W = 0; H = 0; fr = false
  private descKey = ''; private desc: string[] = []; descCut = false
  private wrapKey = ''; private wrapped: string[][] = []
  feed: SquawkFeed = { items: [], newest: null, live: false, status: '', sourceNote: '', translateNote: '' }
  feedGen = 0
  tab = 1
  scroll = 0
  set(W: number, H: number, fr: boolean) { this.W = W; this.H = H; this.fr = fr }
  shortHeader() { return this.H < 850 }
  showAutoLabel() { return this.fr && !this.shortHeader() && this.W - 109 - 74 - 151 >= 60 }
  descLines(): string[] {
    const key = `${this.W}|${this.fr}|${this.shortHeader()}|${L.fontsRevision()}`
    if (key !== this.descKey) {
      this.descKey = key
      const g = measureCtx(), f = condensed(12, 500)
      const frW = width(g, t('global', 'price moves +'), f) + 1
      const w = this.showAutoLabel() ? Math.min(frW, Math.max(40, this.W - 109 - 74 - 151)) : Math.max(60, this.W - 109 - 8 - 151)
      this.desc = wrap(g, descText(), f, w)
      this.descCut = false
      if (this.shortHeader() && this.desc.length > 3) {
        const rest = this.desc.slice(2).join(' ')
        this.desc = [...this.desc.slice(0, 2), L.elide(g, rest, f, w)]
        this.descCut = true
      }
    }
    return this.desc
  }
  headerH() { return Math.max(71, this.descLines().length * 19 + 15) }
  wireRect(): R { return rect(1, this.headerH() + 1, this.W - 2, 35) }
  tabsRect(): R { return rect(1, this.headerH() + 37, this.W - 2, 42) }
  listRect(): R { return rect(0, this.headerH() + 80, this.W, this.H - this.headerH() - 80 - 31) }
  buttonRect(): R { return rect(this.W - 109, this.headerH() / 2 + 1 - 14, 44, 28) }
  compactTabs(): boolean {
    const g = measureCtx(), lf = mono(12, 600), cf = mono(12)
    let x = 11
    for (const l of tabLabels()) x += width(g, l, lf) + 16 + 5 + width(g, '000', cf) + 4
    return x > this.W - 6
  }
  counts(): number[] {
    const c = [this.feed.items.length, 0, 0, 0]
    for (const it of this.feed.items) c[1 + it.kind]++
    return c
  }
  tabRects(): R[] {
    const g = measureCtx()
    const compact = this.compactTabs()
    const lf = mono(compact ? 11 : 12, 600), cf = mono(compact ? 11 : 12)
    const pad = compact ? 10 : 16, gap = compact ? 2 : 4
    const counts = this.counts(), have = this.feed.items.length > 0
    const out: R[] = []
    let x = compact ? 6 : 11
    const tr = this.tabsRect()
    tabLabels().forEach((l, i) => {
      let w = width(g, l, lf) + pad
      if (have) w += 5 + width(g, String(counts[i]), cf)
      out.push(rect(x, tr.y + tr.h / 2 - 13, w, 26))
      x += w + gap
    })
    return out
  }
  feedTextX(): number { return Math.max(179, 89 + width(measureCtx(), t('global', '%1h ago', 23), mono(12)) + 32) }
  wrappedLines(): string[][] {
    const w = this.W - 11 - this.feedTextX()
    const key = `${w}|${this.fr}|${this.feedGen}|${L.fontsRevision()}`
    if (key !== this.wrapKey) {
      this.wrapKey = key
      const g = measureCtx(), xf = condensed(15, 500)
      this.wrapped = this.feed.items.map((it) => wrap(g, itemText(it, this.fr), xf, w))
    }
    return this.wrapped
  }
  filtered(): number[] {
    const idx: number[] = []
    this.feed.items.forEach((it, i) => {
      const k = it.kind
      if (this.tab === 0 || (this.tab === 1 && k === 0) || (this.tab === 2 && k === 1) || (this.tab === 3 && k === 2)) idx.push(i)
    })
    return idx
  }
  rowAt(y: number): number {
    const lr = this.listRect()
    if (y < lr.y || y >= lr.y + lr.h) return -1
    const idx = this.filtered(), wr = this.wrappedLines()
    let yy = lr.y - this.scroll
    for (let k = 0; k < idx.length && yy < lr.y + lr.h; k++) {
      const h = wr[idx[k]].length * 21 + 24
      if (y >= yy && y < yy + h) return k
      yy += h
    }
    return -1
  }
  contentH(): number { const wr = this.wrappedLines(); return this.filtered().reduce((a, k) => a + wr[k].length * 21 + 24, 0) }
  maxScroll(): number { return Math.max(0, this.contentH() - this.listRect().h) }
  tipAt(x: number, y: number): string {
    if (inR(this.buttonRect(), x, y)) return (t('global', 'EN / FR: machine translation of the headlines (on this Mac).') + '\n' + this.feed.translateNote).trim()
    if (y > this.H - 31) return this.feed.sourceNote.trim()
    if (y < this.headerH() && x >= 151 && x < this.buttonRect().x) {
      this.descLines()
      if (this.descCut || this.shortHeader()) return descText() + (this.fr ? '\n' + t('global', 'AUTO-') + t('global', 'TRANSLATED') : '')
    }
    return ''
  }
}

export interface SquawkHover { button: boolean; tab: number; row: number }

export function paintSquawk(g: CanvasRenderingContext2D, geo: SquawkGeo, hover: SquawkHover, now: number) {
  const W = geo.W, H = geo.H, f = geo.feed
  L.panel(g, rect(0, 0, W, H), '#020202')
  const hh = geo.headerH(), hc = hh / 2 + 1
  // ---- header
  g.beginPath(); g.moveTo(13, hc); g.bezierCurveTo(15, hc - 3, 16, hc + 3, 18, hc); g.bezierCurveTo(19, hc - 2, 20, hc + 2, 21, hc)
  g.strokeStyle = M('#6b6045'); g.lineWidth = 1; g.stroke()
  disc(g, 27.5, hc, 2.6, M('#fcd700'))
  text(g, 38, hc + 6, 'SQUAWK', mono(16, 700, 1.5), M('#f7db85'))
  L.fillRound(g, 112, hc - 9, 33, 17, 3, f.live ? M('#36320f') : M('#1b1a14'))
  textCenter(g, 112 + 16.5, hc - 9 + 8.5 + 3.5, t('global', 'LIVE'), mono(10, 700), f.live ? M('#e6cb4a') : M('#5e5b50'))
  const df = condensed(12, 500)
  const lines = geo.descLines()
  let y = hc - ((lines.length - 1) * 19) / 2 + 4.5
  for (const l of lines) { text(g, 151, y, l, df, M('#6b6f71')); y += 19 }
  if (geo.showAutoLabel()) {
    const af = mono(10, 400, 0.8)
    text(g, W - 182, hc - 5, t('global', 'AUTO-'), af, M('#646464'))
    text(g, W - 182, hc + 14, t('global', 'TRANSLATED'), af, M('#646464'))
  }
  const br = geo.buttonRect()
  L.boxRound(g, br.x, br.y, br.w, br.h, 3, geo.fr ? M('#2c2508') : M('#060606'), geo.fr ? M('#4a3f10') : hover.button ? M('#5c5c5c') : M('#1b1b1b'))
  const tc = geo.fr ? M('#ffe477') : M('#9a9a9a')
  const cyb = br.y + br.h / 2
  text(g, br.x + 8, cyb + 1, '文', sans(7), tc)
  text(g, br.x + 12, cyb + 5, 'A', mono(8, 700), tc)
  text(g, br.x + 22, cyb + 4.5, geo.fr ? 'FR' : 'EN', mono(12, 700), tc)
  const cf = mono(13, 400, 1)
  text(g, W - 54, hc - 3, f.items.length ? String(f.items.length) : dash(), cf, M('#626564'))
  text(g, W - 54, hc + 16, t('global', 'ITEMS'), cf, M('#626564'))
  g.fillStyle = M('#101010'); g.fillRect(1, hh, W - 2, 1)
  // ---- wire (the scrolling line is a canvas of its own, over this one)
  const wr = geo.wireRect()
  g.fillStyle = M('#020202'); g.fillRect(wr.x, wr.y, wr.w, wr.h)
  g.fillStyle = M('#101010'); g.fillRect(1, wr.y + wr.h, W - 2, 1)
  // ---- filter tabs
  {
    const counts = geo.counts(), rs = geo.tabRects(), compact = geo.compactTabs()
    const lf = mono(compact ? 11 : 12, 600), cf2 = mono(compact ? 11 : 12)
    const tpad = compact ? 5 : 8
    tabLabels().forEach((l, i) => {
      const on = i === geo.tab
      if (on) L.fillRound(g, rs[i].x, rs[i].y, rs[i].w, rs[i].h, 3, M('#332b03'))
      const base = rs[i].y + rs[i].h / 2 + 4.5
      const lc = on ? M('#ffe278') : i === hover.tab ? M('#c9c6bc') : M('#83878a')
      const w = text(g, rs[i].x + tpad, base, l, lf, lc)
      if (f.items.length) text(g, rs[i].x + tpad + w + 5, base, String(counts[i]), cf2, on ? M('#66614a') : M('#646367'))
    })
  }
  // ---- feed list
  const lr = geo.listRect()
  g.save()
  g.beginPath(); g.rect(lr.x, lr.y, lr.w, lr.h); g.clip()
  g.fillStyle = M('#6b6045'); g.fillRect(0, lr.y, 1, lr.h)
  g.fillStyle = M('#4e3e03'); g.fillRect(1, lr.y, 1, lr.h)
  const idx = geo.filtered()
  if (!idx.length) {
    const msg = !f.items.length ? (f.status ? f.status.toUpperCase() : t('global', 'CONNECTING…')) : t('global', 'NO ITEM IN THIS FILTER')
    textCenter(g, lr.x + lr.w / 2, lr.y + 60, msg, mono(10, 400, 2.5), M('#4c4e4e'))
  }
  const tf = mono(13), af = mono(12), xf = condensed(15, 500)
  const fx = geo.feedTextX()
  const wrapped = geo.wrappedLines()
  y = lr.y - geo.scroll
  for (let k = 0; k < idx.length && y < lr.y + lr.h; k++) {
    const it = f.items[idx[k]]
    const ls = wrapped[idx[k]]
    const h = ls.length * 21 + 24
    if (y + h >= lr.y) {
      g.fillStyle = k === hover.row ? M('#111111') : M('#010101'); g.fillRect(2, y, W - 3, h)
      const b0 = y + 12 + 15
      text(g, 16, b0, hms(it.t), tf, M('#8c8f8e'))
      text(g, 89, b0, ago(it.t, now), af, M('#575b5c'))
      const icx = fx - 16, icy = b0 - 5
      if (it.kind === 0) {
        disc(g, icx, icy, 6, M('#f0db8f'))
        L.ring(g, icx, icy, 3, M('#5a4a10'), 1.2)
      } else if (it.kind === 1) {
        const c = (it.changePct ?? 0) >= 0 ? M('#4fd1da') : M('#e0666b')
        g.beginPath(); g.moveTo(icx, icy - 5); g.lineTo(icx + 5, icy); g.lineTo(icx, icy + 5); g.lineTo(icx - 5, icy); g.closePath()
        g.strokeStyle = c; g.lineWidth = 1.3; g.stroke()
      } else {
        g.fillStyle = M('#4fd1da')
        g.fillRect(icx - 5, icy + 1, 2.5, 4); g.fillRect(icx - 1, icy - 2, 2.5, 7); g.fillRect(icx + 3, icy - 5, 2.5, 10)
      }
      let ly = b0
      for (const l of ls) { text(g, fx, ly, l, xf, M('#e8e6e4')); ly += 21 }
      g.fillStyle = M('#171717'); g.fillRect(2, y + h - 1, W - 3, 1)
    }
    y += h
  }
  g.restore()
  // ---- footer
  const fy = H - 31
  g.fillStyle = M('#1a1a1a'); g.fillRect(1, fy, W - 2, 1)
  text(g, 7, H - 12, t('global', 'Terminal Data · %1', f.newest != null ? hms(f.newest) : dash()), sans(10), M('#656867'))
  const lb = rect(W - 58, H - 26, 46, 20)
  L.boxRound(g, lb.x, lb.y, lb.w, lb.h, 3, f.live ? M('#342a03') : M('#12110d'), f.live ? M('#968612') : M('#3a3833'))
  const lc = f.live ? M('#f8e169') : M('#5e5b50')
  disc(g, lb.x + 7, lb.y + lb.h / 2, 2, lc)
  text(g, lb.x + 12, lb.y + lb.h / 2 + 4, t('global', 'LIVE'), mono(11, 700), lc)
}

// ---- the scrolling wire line
interface WSpan { x: number; s: string; f: Font; c: string }
export interface WireStrip { w: number; spans: WSpan[] }
export function buildWire(items: SquawkItem[], fr: boolean): WireStrip | null {
  if (!items.length) return null
  const g = measureCtx()
  const f = mono(14), fb = mono(14, 700)
  const up = M('#4fd1da'), down = M('#e0666b'), white = M('#ffffff')
  const spans: WSpan[] = []
  let total = 0
  for (const it of items) {
    const s: { s: string; f: Font; c: string }[] = [{ s: hms(it.t), f, c: M('#5c5c5c') }]
    if (it.kind === 1) {
      const c = (it.changePct ?? 0) >= 0 ? up : down
      s.push({ s: ' • ', f, c }, { s: it.name, f: fb, c: white }, { s: ' ' + pct(it.changePct, 2), f, c },
        { s: t('global', ' — now '), f, c: white }, { s: num(it.price, it.priceDecimals), f: fb, c: white })
    } else s.push({ s: ' • ', f, c: white }, { s: fr && it.textFr ? it.textFr : it.text, f, c: white })
    const w = s.reduce((a, x) => a + width(g, x.s, x.f), 0)
    if (total + w + 40 > 14000) break   // within the Qt strip's limit
    let x = total
    for (const p of s) { spans.push({ x, ...p }); x += width(g, p.s, p.f) }
    total += w + 40
  }
  return { w: Math.ceil(total), spans }
}
export function paintWire(g: CanvasRenderingContext2D, w: number, h: number, strip: WireStrip | null, offset: number, status: string) {
  g.fillStyle = M('#020202'); g.fillRect(0, 0, w, h)
  if (strip && strip.w > 0) {
    const dpr = window.devicePixelRatio || 1
    let x0 = -Math.round(offset * dpr) / dpr
    while (x0 < w) {
      for (const s of strip.spans) {
        if (x0 + s.x > w) break
        if (x0 + s.x + 2000 < 0) continue
        text(g, x0 + s.x, 22.5, s.s, s.f, s.c)
      }
      x0 += strip.w
    }
  } else text(g, 13, h / 2 + 4, status ? status.toUpperCase() : t('global', 'CONNECTING TO THE WIRE…'), mono(10, 400, 2.5), M('#4c4e4e'))
}
