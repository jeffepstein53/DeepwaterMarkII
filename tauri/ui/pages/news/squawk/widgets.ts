// Painted parts of News › Squawk, left column (Qt SquawkWidgets): title row, price-move ticker, ALL / DATA / MOVERS /
// RELEASES tabs, the wire list and the footer. Colours: the squawk's measured tokens (Qt SquawkLook), theme-mapped.
import { t } from '../../../core/i18n'
import { isDark, roles, alpha } from '../../../core/theme'
import { openWebLink } from '../../../core/ipc'
import { num as fnum, pct } from '../../../core/format'
import type { WireItem, WireMove } from '../../../api/wire'
import type { Instrument } from '../../../core/quotes'
import { Painted, Smooth } from '../kit/painted'
import { M, mono, cond, sans, W, textIn, textAt, tw, fill, dot, rrect, elide, wrapLines, measureCtx, qdate, hit, type Rect } from '../kit/qt'

export const tw_ = (s: string, ...a: unknown[]) => t('wire', s, ...a)
/** the Qt SquawkLook tokens, mapped to the theme each time */
export const L = {
  page: () => M('#030201'), head: () => M('#0f0a04'), ticker: () => M('#080603'), divider: () => M('#1b1806'), edge: () => M('#6f5b14'),
  sep: () => M('#211d12'), sepStrong: () => M('#2d2a1e'), hover: () => M('#1a1002'), amber: () => M('#fcd700'), amberText: () => M('#e5b112'),
  amberDim: () => M('#332802'), amberPill: () => M('#3d2901'), time: () => M('#dededc'), age: () => M('#403e38'), body: () => M('#bbbab6'),
  subtitle: () => M('#5c584f'), items: () => M('#4f4c43'), tabOff: () => M('#78756e'), tabOffCount: () => M('#4c4940'), tabHover: () => M('#a09d95'),
  tabOn: () => M('#dfbf4d'), tabOnCount: () => M('#6a5c30'), tickText: () => M('#dbd9d8'), up: () => M('#3ec0d6'), down: () => M('#e0605a'),
  coin: () => M('#c6aa3c'), coinCore: () => M('#bb9300'), tabs: () => M('#080603'), rule: () => M('#2c2517'), tabHoverBg: () => M('#17110a'),
  footer: () => M('#4e4d46'), livePill: () => M('#332600'), liveText: () => M('#ceaf49'), btnBorder: () => M('#292410'), btnText: () => M('#767266'),
}
// QColor::lighter / darker (HSV value scaled)
function hsvScale(c: string, f: number): string {
  const h = c.startsWith('#') ? c.slice(1) : ''
  if (!h) return c
  let r = parseInt(h.slice(0, 2), 16), g = parseInt(h.slice(2, 4), 16), b = parseInt(h.slice(4, 6), 16)
  const mx = Math.max(r, g, b)
  if (mx === 0) return c
  const k = Math.min(255, mx * f) / mx
  r = Math.round(Math.min(255, r * k)); g = Math.round(Math.min(255, g * k)); b = Math.round(Math.min(255, b * k))
  return '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')
}
export const lighter = (c: string, p: number) => hsvScale(c, p / 100)
export const darker = (c: string, p: number) => hsvScale(c, 100 / p)

export function livePillWidth(g: CanvasRenderingContext2D) { return tw(g, tw_('LIVE'), mono(10, W.Bold, 0.5)) + 22 }
export function livePill(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
  g.save()
  g.strokeStyle = alpha(L.amberText(), 170); g.lineWidth = 1; g.fillStyle = L.livePill()
  rrect(g, x + 0.5, y + 0.5, w - 1, h - 1, 3); g.fill(); g.stroke()
  dot(g, x + 9, y + h / 2, 2.2, L.amberText())
  textIn(g, tw_('LIVE'), x + 15, y, w - 15, h, mono(10, W.Bold, 0.5), L.liveText())
  g.restore()
}
const PHONE_W = 520
const tapRect = (r: Rect, width: number, bandH: number): Rect => (width < PHONE_W ? { x: r.x - 4, y: 0, w: r.w + 8, h: bandH } : r)

// ================================================================================================ header
export class Header extends Painted {
  count = 0
  lang = 'EN'
  available = false
  hoverLang = false
  onToggle: () => void = () => {}
  langRect(): Rect {
    const items = tw_('%1 ITEMS', this.count)
    const right = this.w - 13 - tw(measureCtx(), items, mono(11, W.Normal, 2)) - 6
    return { x: right - 50, y: 9, w: 50, h: 22 }
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.head())
    fill(g, 0, 44, Wd, 1, L.rule())
    const cx = 19, cy = 20
    dot(g, cx, cy, 1.8, M('#d7c27c'))
    g.strokeStyle = M('#c9b06a'); g.lineWidth = 1.3; g.lineCap = 'round'
    for (let k = 0; k < 2; k++) {
      const r = 3.8 + k * 2.9
      g.beginPath(); g.arc(cx, cy, r, (135 * Math.PI) / 180, (225 * Math.PI) / 180); g.stroke()
      g.beginPath(); g.arc(cx, cy, r, (-45 * Math.PI) / 180, (45 * Math.PI) / 180); g.stroke()
    }
    g.lineCap = 'butt'
    dot(g, 34.5, 20.5, 2.3, L.amberText())
    textAt(g, 'SQUAWK', 44, 25, mono(13, W.Bold, 3.2), L.amberText())
    const liveT = tw_('LIVE'), lf = mono(10, W.Bold)
    const live = { x: 119, y: 12, w: tw(g, liveT, lf) + 7, h: 16 }
    g.fillStyle = L.amberDim(); rrect(g, live.x, live.y, live.w, live.h, 2); g.fill()
    textIn(g, liveT, live.x, live.y, live.w, live.h, lf, M('#d4ac14'), 'center')
    const subX = live.x + live.w + 7
    const sub = tw_('DATA headlines + real-time price moves + fresh data releases')
    const lr = this.langRect()
    const room = lr.x - 12 - subX
    const sf = cond(12, W.Normal)
    if (room > 40) textAt(g, elide(g, sub, sf, room), subX, 24.5, sf, L.subtitle())
    g.strokeStyle = this.hoverLang ? alpha(L.amberText(), 140) : L.btnBorder(); g.lineWidth = 1
    g.strokeRect(lr.x + 0.5, lr.y + 0.5, lr.w - 1, lr.h - 1)
    textAt(g, '文A', lr.x + 7, lr.y + lr.h / 2 + 4, sans(10, W.DemiBold), this.available ? lighter(L.btnText(), 115) : L.btnText())
    textAt(g, this.lang, lr.x + 29, lr.y + lr.h / 2 + 4, mono(11, W.Bold, 1), this.lang === 'FR' ? L.amberText() : L.btnText())
    textIn(g, tw_('%1 ITEMS', this.count), 0, 0, Wd - 13, H, mono(11, W.Normal, 2), L.items(), 'right')
  }
  mouseMove(x: number, y: number) {
    const h = hit(tapRect(this.langRect(), this.w, this.h), x, y)
    if (h !== this.hoverLang) { this.hoverLang = h; this.update(); this.setCursor(h ? 'pointer' : 'default') }
    if (h) this.showTip(this.available ? tw_('Translate headlines (EN ⇄ FR)') : tw_('Headline translation is not connected yet'))
    else {
      const sub = tw_('DATA headlines + real-time price moves + fresh data releases')
      const g = measureCtx(), subX = 119 + tw(g, tw_('LIVE'), mono(10, W.Bold)) + 14
      const room = this.langRect().x - 12 - subX
      if (y < 44 && x > subX && x < subX + room && elide(g, sub, cond(12), room) !== sub) this.showTip(sub); else this.hideTip()
    }
  }
  leave() { this.hoverLang = false; this.update() }
  mousePress(x: number, y: number) { if (hit(tapRect(this.langRect(), this.w, this.h), x, y)) this.onToggle() }
}

// ================================================================================================ ticker
interface Seg { t: string; c: string; bold: boolean }
export class MoveTicker extends Painted {
  moves: WireMove[] = []
  strip: HTMLCanvasElement | null = null
  stripW = 0
  offset = 0
  empty = ''
  setMoves(m: WireMove[]) { this.moves = m; this.rebuild(); this.update() }
  resized() { this.rebuild() }
  rebuild() {
    if (!this.moves.length) {
      this.strip = null
      this.empty = tw_('No price move beyond its threshold right now · indices 1% · stocks & commodities 2% · crypto 3% · FX majors 0.5%')
      return
    }
    const g0 = measureCtx()
    const fb = mono(13, W.Bold), fr = mono(13, W.Medium)
    const items: Seg[][] = []
    let total = 0
    for (const m of this.moves) {
      const sc = m.changePct >= 0 ? L.up() : L.down()
      const s: Seg[] = [{ t: m.since ? qdate(m.since, 'HH:mm:ss') : '', c: L.tickText(), bold: true }, { t: '•', c: sc, bold: true }, { t: m.name + ' ', c: L.tickText(), bold: true },
        { t: pct(m.changePct), c: sc, bold: false }, { t: tw_(' — now %1', fnum(m.price, m.decimals)), c: M('#d2d0d0'), bold: true }]
      for (const x of s) total += x.t === '•' ? 0 : tw(g0, x.t, x.bold ? fb : fr)
      total += 34 + 16
      items.push(s)
    }
    const reps = Math.max(1, Math.ceil(this.w / Math.max(1, total)))
    const Wd = total * reps, dpr = window.devicePixelRatio || 2
    const c = document.createElement('canvas')
    c.width = Math.ceil(Wd * dpr); c.height = Math.ceil(33 * dpr)
    const g = c.getContext('2d')!
    g.scale(dpr, dpr)
    let x = 0
    for (let r = 0; r < reps; r++)
      for (const s of items) {
        for (const seg of s) {
          if (seg.t === '•') { dot(g, x + 8, 16.5, 2, seg.c); x += 16; continue }
          textAt(g, seg.t, x, 21, seg.bold ? fb : fr, seg.c)
          x += tw(g, seg.t, seg.bold ? fb : fr)
        }
        x += 34
      }
    this.strip = c; this.stripW = Wd
    if (this.offset >= Wd) this.offset = 0
  }
  step(dt: number) {
    if (!this.strip) return
    this.offset = (this.offset + 48 * Math.min(dt / 1000, 0.25)) % this.stripW
    this.repaintNow()
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.ticker())
    fill(g, 0, H - 1, Wd, 1, M('#29251b'))
    if (!this.strip) { textIn(g, elide(g, this.empty, mono(11), Wd - 28), 14, 0, Wd - 28, H - 2, mono(11), L.footer()); return }
    for (let x = -this.offset; x < Wd; x += this.stripW) g.drawImage(this.strip, x, 0, this.stripW, 33)
  }
}

// ================================================================================================ tabs
const TAB_NAMES = ['ALL', 'DATA', 'MOVERS', 'RELEASES']
export class FilterTabs extends Painted {
  counts = [-1, -1, -1, -1]
  cur = 1
  hover = -1
  onChange: (i: number) => void = () => {}
  rects(): Rect[] {
    const g = measureCtx(), fl = mono(12, W.Medium), fc = mono(12)
    const out: Rect[] = []
    let x = 11
    for (let i = 0; i < 4; i++) {
      let w = tw(g, tw_(TAB_NAMES[i]), fl) + 14
      if (i === 2) w += 11
      if (this.counts[i] >= 0) w += tw(g, String(this.counts[i]), fc) + 5
      out.push({ x, y: 9, w, h: 23 }); x += w + 5
    }
    return out
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.tabs())
    fill(g, 0, H - 1, Wd, 1, L.sepStrong())
    const fl = mono(12, W.Medium), fc = mono(12)
    this.rects().forEach((r, i) => {
      const on = i === this.cur, hov = i === this.hover
      if (on) { g.fillStyle = L.amberPill(); rrect(g, r.x, r.y, r.w, r.h, 2); g.fill() }
      else if (hov) { g.fillStyle = L.tabHoverBg(); rrect(g, r.x, r.y, r.w, r.h, 2); g.fill() }
      let x = r.x + 7
      const base = r.y + r.h / 2 + 4.5
      const lc = on ? L.tabOn() : hov ? L.tabHover() : L.tabOff()
      if (i === 2) {
        const cx = x + 3.5, cy = r.y + r.h / 2
        g.fillStyle = alpha(lc, 200)
        g.beginPath(); g.moveTo(cx + 1, cy - 5); g.lineTo(cx - 3, cy + 0.8); g.lineTo(cx - 0.3, cy + 0.8); g.lineTo(cx - 1.2, cy + 5); g.lineTo(cx + 3, cy - 1); g.lineTo(cx + 0.3, cy - 1); g.closePath(); g.fill()
        x += 11
      }
      textAt(g, tw_(TAB_NAMES[i]), x, base, fl, lc)
      x += tw(g, tw_(TAB_NAMES[i]), fl) + 5
      if (this.counts[i] >= 0) textAt(g, String(this.counts[i]), x, base, fc, on ? L.tabOnCount() : L.tabOffCount())
    })
  }
  setHoverAt(x: number, y: number) { this.hover = this.rects().findIndex((r) => hit(r, x, y)); this.update() }
  mouseMove(x: number, y: number) {
    const h = this.rects().findIndex((r) => hit(tapRect(r, this.w, this.h), x, y))
    if (h !== this.hover) { this.hover = h; this.update(); this.setCursor(h >= 0 ? 'pointer' : 'default') }
  }
  leave() { this.hover = -1; this.update() }
  mousePress(x: number, y: number) {
    const i = this.rects().findIndex((r) => hit(tapRect(r, this.w, this.h), x, y))
    if (i >= 0 && i !== this.cur) { this.cur = i; this.update(); this.onChange(i) }
  }
}

// ================================================================================================ wire list
const TEXT_X = 178, TIME_X = 15, AGE_X = 88, COIN_X = 162, RIGHT_PAD = 46, PHONE_META_H = 24
const phoneList = (w: number) => w < PHONE_W
const textX = (w: number) => (phoneList(w) ? TIME_X : TEXT_X)
const textWidth = (w: number) => (phoneList(w) ? Math.max(120, w - TIME_X - 16) : Math.max(120, w - TEXT_X - RIGHT_PAD))
export function wireAge(ms: number) {
  const s = Math.floor((Date.now() - ms) / 1000)
  if (s < 60) return tw_('just now')
  if (s < 3600) return tw_('%1m ago', Math.floor(s / 60))
  if (s < 86400) return tw_('%1h ago', Math.floor(s / 3600))
  return tw_('%1d ago', Math.floor(s / 86400))
}
function coin(g: CanvasRenderingContext2D, cx: number, cy: number, it: WireItem) {
  let fl = L.coin(), core = L.coinCore()
  if (it.kind === 'Mover') { fl = (it.changePct ?? 0) >= 0 ? L.up() : L.down(); core = darker(fl, 140) }
  const gr = g.createRadialGradient(cx - 1.5, cy - 1.5, 0, cx - 1.5, cy - 1.5, 8)
  gr.addColorStop(0, lighter(fl, 125)); gr.addColorStop(1, core)
  g.fillStyle = gr; g.beginPath(); g.arc(cx, cy, 6.5, 0, 7); g.fill()
  g.fillStyle = M('#1a1203')
  g.beginPath()
  if (it.kind === 'Headline') {
    g.moveTo(cx + 0.8, cy - 4.2); g.lineTo(cx - 2.6, cy + 0.6); g.lineTo(cx - 0.2, cy + 0.6); g.lineTo(cx - 1, cy + 4.2); g.lineTo(cx + 2.6, cy - 0.8); g.lineTo(cx + 0.2, cy - 0.8); g.closePath(); g.fill()
  } else if (it.kind === 'Mover') {
    const s = (it.changePct ?? 0) >= 0 ? -1 : 1
    g.moveTo(cx, cy + 3.6 * s); g.lineTo(cx - 3.4, cy - 1.2 * s); g.lineTo(cx + 3.4, cy - 1.2 * s); g.closePath(); g.fill()
  } else { g.fillRect(cx - 3.2, cy - 0.5, 1.6, 3.5); g.fillRect(cx - 0.8, cy - 3.2, 1.6, 6.2); g.fillRect(cx + 1.6, cy - 1.8, 1.6, 4.8) }
}
export class WireList extends Painted {
  items: WireItem[] = []
  y: number[] = [0]
  lines: string[][] = []
  hover = -1
  tr: Map<string, string> | null = null
  empty = ''
  inst = new Map<string, Instrument>()
  scroll = new Smooth(() => this.update(), 'cubic', 160)
  textOf(i: WireItem) {
    if (this.tr && i.kind === 'Headline') { const x = this.tr.get(i.id); if (x) return x }
    if (i.kind === 'Release') {
      const v = (x: string) => x || '-'
      const title = i.text.split(' Actual ')[0]
      return tw_('%1 Actual %2 (Forecast %3, Previous %4)', title, v(i.actual), v(i.forecast), v(i.previous))
    }
    return i.text
  }
  rowAt(y: number) {
    if (!this.items.length || y < 0 || y >= this.y[this.items.length]) return -1
    let lo = 0, hi = this.items.length - 1
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (this.y[m] <= y) lo = m; else hi = m - 1 }
    return lo
  }
  setItems(items: WireItem[]) {
    const oldTop = this.scroll.pos
    let anchorId = '', anchorOff = 0
    if (oldTop > 0 && this.items.length) { const r = this.rowAt(oldTop); if (r >= 0) { anchorId = this.items[r].id; anchorOff = oldTop - this.y[r] } }
    const hoverId = this.hover >= 0 ? this.items[this.hover]?.id : ''
    this.items = items
    this.hover = -1
    this.relayout()
    if (anchorId) { const i = items.findIndex((x) => x.id === anchorId); if (i >= 0) this.scroll.set(this.y[i] + anchorOff) }
    if (hoverId) this.hover = items.findIndex((x) => x.id === hoverId)
    this.update()
  }
  setTranslations(tr: Map<string, string> | null) { this.tr = tr; this.relayout(); this.update() }
  relayout() {
    const w = this.w
    const g = measureCtx(), f = cond(16, W.Medium)
    const tW = textWidth(w)
    this.y = [0]; this.lines = []
    let y = 0
    for (const it of this.items) {
      const ls = it.kind === 'Mover' && it.changePct != null ? [''] : wrapLines(g, this.textOf(it), f, tW)
      this.lines.push(ls)
      y += 19 + Math.max(1, ls.length) * 20 + (phoneList(w) ? PHONE_META_H : 0)
      this.y.push(y)
    }
    this.scroll.max = Math.max(0, y - this.h); this.scroll.clamp()
  }
  resized() { this.relayout() }
  scrollToTop() { this.scroll.to(0) }
  scrollBy(dy: number) { this.scroll.by(dy) }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.page())
    if (!this.items.length) {
      const f = mono(11, W.Normal, 1)
      const ls = wrapLines(g, this.empty, f, Wd - 60)
      ls.forEach((l, i) => textIn(g, l, 30, H / 2 - (ls.length * 16) / 2 + i * 16, Wd - 60, 16, f, L.footer(), 'center'))
      return
    }
    const top = this.scroll.pos
    const ft = mono(13, W.Bold), fa = mono(11), fh = cond(16, W.Medium)
    const tx = textX(Wd), dy = phoneList(Wd) ? PHONE_META_H : 0
    for (let r = Math.max(0, this.rowAt(top)); r >= 0 && r < this.items.length && this.y[r] - top < H; r++) {
      const it = this.items[r]
      const y0 = this.y[r] - top, rh = this.y[r + 1] - this.y[r]
      if (r === this.hover) fill(g, 0, y0, Wd, rh - 1, L.hover())
      fill(g, 0, y0 + rh - 1, Wd, 1, L.sep())
      const base = y0 + 24
      textAt(g, qdate(it.t, 'HH:mm:ss'), TIME_X, base, ft, L.time())
      textAt(g, wireAge(it.t), AGE_X, base - 0.5, fa, isDark() ? L.age() : roles().textDim)
      coin(g, COIN_X, base - 7, it)
      const tb = base + dy
      if (it.kind === 'Mover' && it.changePct != null) {
        const ins = this.inst.get(it.symbol.toUpperCase())
        const name = (ins ? ins.name : it.symbol) + ' '
        const pc = pct(it.changePct)
        const rest = tw_(' — now %1', fnum(it.price, ins ? ins.decimals : 2))
        let x = tx
        textAt(g, name, x, tb, fh, L.body()); x += tw(g, name, fh)
        textAt(g, pc, x, tb, fh, it.changePct >= 0 ? L.up() : L.down()); x += tw(g, pc, fh)
        textAt(g, rest, x, tb, fh, L.body())
      } else this.lines[r].forEach((l, i) => textAt(g, l, tx, tb + i * 20.8, fh, L.body()))
    }
    fill(g, 1, 0, 1, H, alpha(L.edge(), 200))
  }
  wheel(dy: number, x: number, y: number, e: WheelEvent) {
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy)
    else this.scrollBy(dy > 0 ? 100 : -100)
    this.mouseMove(x, y)
    return true
  }
  setHoverAt(x: number, y: number) { this.hover = this.rowAt(y + this.scroll.pos); this.update(); void x }
  mouseMove(_x: number, y: number) {
    const r = this.rowAt(y + this.scroll.pos)
    if (r !== this.hover) { this.hover = r; this.update(); this.setCursor(r >= 0 && this.items[r].url ? 'pointer' : 'default') }
    if (r >= 0) {
      const it = this.items[r]
      let tip = `${it.source} · ${qdate(it.t, 'ddd d MMM HH:mm:ss')}`
      if (it.kind === 'Mover') tip += '\n' + tw_('Price move computed by Deepwater from Yahoo quotes (change vs previous close)')
      if (this.tr?.has(it.id) && this.tr.get(it.id) !== it.text) tip += '\n' + tw_('Original: %1', it.text)
      if (it.url) tip += '\n' + tw_('Click to open the source')
      this.showTip(tip)
    } else this.hideTip()
  }
  mousePress(_x: number, y: number) { const r = this.rowAt(y + this.scroll.pos); if (r >= 0 && this.items[r].url) openWebLink(this.items[r].url) }
  leave() { if (this.hover >= 0) { this.hover = -1; this.update() } }
}

// ================================================================================================ footer
export class SquawkFooter extends Painted {
  stamp: string | null = null
  live = false
  setStamp(s: string | null, live: boolean) { this.stamp = s; this.live = live; this.update() }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.page())
    fill(g, 0, 0, Wd, 1, L.sep())
    textIn(g, tw_('Terminal Data · %1', this.stamp ? qdate(this.stamp, 'HH:mm:ss') : '—'), 7, 0, Wd - 80, H, sans(10), L.footer())
    if (this.live) { const lw = livePillWidth(g); livePill(g, Wd - 8 - lw, 6, lw, 18) }
  }
}
