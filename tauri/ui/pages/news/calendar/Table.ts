// The week table of News › Calendar (Qt CalendarTable): sticky column header and day headers, rows, inline expansion
// with the indicator description and its release history card. Painted in one canvas with its own smooth scrolling.
// Phones / short windows ("full" mode): the page scrolls; the table paints the band the page shows (setBand) with the
// headers pinned at its top.
import { t, lang } from '../../../core/i18n'
import { flagImage } from '../../../kit/Flag'
import { calendarHistory, type CalEvent, type CalValue } from '../../../api/calendar'
import { Painted, Smooth } from '../kit/painted'
import { M, mono, cond, W, textIn, tw, fill, line, dot, measureCtx, wrapLines, qdate, dayKey, isoDay, todayKey, hit, type Rect } from '../kit/qt'
import { HistoryCard, CARD_H, type Mode, type Span } from './HistoryCard'

export const enum Col { Time, Currency, EventCol, Actual, Forecast, Previous, Surprise, Min, Max }
const HEADER_H = 34, ROW_H = 37, STICKY_H = 36, PHONE_ROW_H = 60
const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)
export const has = (v: CalValue) => !!v.text
export const num = (v: CalValue) => v.v != null && Number.isFinite(v.v)
const MULT: Record<string, number> = { K: 1e3, M: 1e6, B: 1e9, T: 1e12 }
export const scaled = (v: CalValue) => (v.v ?? NaN) * (MULT[v.suffix.toUpperCase()] ?? 1)
/** The day an event is listed under: a holiday keeps its New York date, otherwise the local one. */
export const listedDay = (e: CalEvent) => (e.allDay ? dayKey(e.time, 'America/New_York') : dayKey(e.time))
export function dayTitle(day: string): string {
  if (lang() === 'fr') { const s = qdate(isoDay(day), 'dddd d MMMM', 'UTC'); return s ? s[0].toUpperCase() + s.slice(1) : s }
  return qdate(isoDay(day), 'dddd, MMMM d', 'UTC')
}
function periodLabel(p: string) { return ['ANNUAL', 'MONTHLY', 'QUARTERLY', '3-MONTH'].includes(p) ? tn(p) : p }
export function descParas(e: CalEvent): string[] { return [...e.describe, ...[e.alsoText, e.otherText, e.revisedText, e.detailsText].filter(Boolean)] }

interface Item { kind: 'group' | 'row' | 'expand'; y: number; h: number; ev: number; day: string; first: boolean }

export class Table extends Painted {
  events: CalEvent[] = []
  items: Item[] = []
  note = ''
  scroll = new Smooth(() => this.update(), 'ease')
  hoverItem = -1
  hoverCol = -1
  expanded = ''
  card = new HistoryCard()
  cardPress = false
  focusKey = ''
  focusCol = -1
  pin = false
  full = false
  viewTop = 0
  viewH = 0
  /** full mode: the table's height and where the canvas's top is in it */
  tableH = 0
  off = 0
  openToday = false
  onValueClicked: (e: CalEvent, col: number) => void = () => {}
  onContentChanged: () => void = () => {}
  onOpenAt: (y: number) => void = () => {}
  private flagsLoaded = () => this.update()

  get H() { return this.full ? this.tableH : this.h }
  phone() { return this.w < 520 }
  rowH() { return this.phone() ? PHONE_ROW_H : ROW_H }
  scrollPos() { return this.full ? this.viewTop : this.scroll.pos }
  headY() { return this.full ? this.viewTop : 0 }
  contentY(y: number) { return y - HEADER_H - this.headY() + this.scrollPos() }
  contentHeight() { const l = this.items[this.items.length - 1]; return l ? l.y + l.h : 0 }
  fullHeight() { return Math.round(HEADER_H + this.contentHeight() + 8) }
  maxScroll() { return this.full ? 0 : Math.max(0, this.contentHeight() - (this.h - HEADER_H) + 8) }
  proseWidth() { return Math.min(this.w - 28, 1200) }

  setEvents(ev: CalEvent[]) {
    this.hoverItem = -1
    this.events = ev.map((e, i) => ({ e, i, d: listedDay(e) })).sort((a, b) => (a.d < b.d ? -1 : a.d > b.d ? 1 : a.i - b.i)).map((x) => x.e)
    this.relayout()
    if (this.expanded && !this.expandItem()) this.expanded = ''
    this.scroll.max = this.maxScroll(); this.scroll.clamp()
    this.update()
    this.onContentChanged()
    if (this.openToday && this.items.length) {
      this.openToday = false
      const today = todayKey()
      for (const it of this.items)
        if (it.kind === 'group' && it.day >= today) {
          if (it.first) break
          if (this.full) this.onOpenAt(it.y); else this.scroll.set(it.y)
          break
        }
    }
  }
  setNote(n: string) { this.note = n; this.update() }
  setFocusCell(key: string, col: number) { this.focusKey = key; this.focusCol = col; this.update() }
  // finger scrolling (Qt: the table is a scroll area, given a QScroller on a touch screen); full mode: the page scrolls
  fingerScroller() {
    return { get: () => this.scroll.pos, max: () => this.maxScroll(), set: (v: number) => { this.scroll.max = this.maxScroll(); this.scroll.set(v) } }
  }
  setFull(on: boolean) { if (on === this.full) return; this.full = on; this.scroll.set(0); this.viewTop = 0; this.viewH = 0; this.update() }
  setBand(top: number, h: number) { top = Math.max(0, top); if (top === this.viewTop && h === this.viewH) return; this.viewTop = top; this.viewH = h; this.update() }
  resized() { this.relayout(); this.scroll.max = this.maxScroll(); this.scroll.clamp(); this.scroll.target = this.scroll.pos }

  shown(col: number) {
    if (col < Col.Actual) return true
    if (this.phone()) return col === Col.Actual || col === Col.Forecast || col === Col.Previous
    if (this.full && (col === Col.Min || col === Col.Max)) return false
    const room = this.w - 228 - 250, f = this.scale()
    if (col === Col.Min || col === Col.Max) return 593 * f <= room
    if (col === Col.Surprise) return 361 * f <= room
    return true
  }
  scale() {
    const Wd = this.w
    const f = Wd <= 1147 ? Math.max(0.8, Math.min(1, (Wd - 228 - 300) / (1147 - 228 - 300))) : Math.max(1, Math.min(1.6, 1 + (Wd - 1920) / 1500))
    return Math.max(0.65, Math.min(f, (Wd - 228 - 10 - 380) / 592))
  }
  rightOf(col: number) {
    if (this.phone()) { const x = this.w - 10; return col === Col.Previous ? x : col === Col.Forecast ? x - 86 : col === Col.Actual ? x - 172 : -1000 }
    const f = this.scale()
    const order = [Col.Max, Col.Min, Col.Surprise, Col.Previous, Col.Forecast, Col.Actual], gap = [0, 116, 116, 111, 124, 126]
    let x = this.w - 10, first = true
    for (let k = 0; k < 6; k++) {
      const c = order[k]
      if (!this.shown(c)) continue
      if (!first) x -= gap[k] * f
      first = false
      if (c === col) return x
    }
    return -1000
  }
  relayout() {
    this.items = []
    let y = 0, cur = ''
    const g = measureCtx(), df = cond(15, W.Medium)
    this.events.forEach((e, i) => {
      const d = listedDay(e)
      if (d !== cur) { const gi: Item = { kind: 'group', y, h: this.items.length ? 31 : STICKY_H, ev: -1, day: d, first: !this.items.length }; this.items.push(gi); y += gi.h; cur = d }
      this.items.push({ kind: 'row', y, h: this.rowH(), ev: i, day: d, first: false })
      y += this.rowH()
      if (e.key === this.expanded) {
        let h = 13
        for (const p of descParas(e)) h += wrapLines(g, p, df, this.proseWidth()).length * 20 + 27
        h += CARD_H - 19 + 11
        this.items.push({ kind: 'expand', y, h, ev: i, day: d, first: false })
        y += h
      }
    })
  }
  expandItem() { return this.items.find((it) => it.kind === 'expand') ?? null }
  toggleExpand(key: string) {
    this.expanded = this.expanded === key ? '' : key
    this.cardPress = false
    this.relayout()
    const ex = this.expandItem()
    if (ex) {
      const ev = this.events[ex.ev]
      this.card.setLoading(ev.name, ev.country)
      const k = ev.key
      calendarHistory(k).then((s) => { if (this.expanded !== k) return; this.card.setSeries(s); this.update() })
        .catch((err) => { if (this.expanded !== k) return; this.card.setSeries({ title: ev.name, country: ev.country, unit: '', source: '', dates: [], values: [], recorded: false, quarterly: false, error: String(err?.message ?? err) }); this.update() })
    }
    this.scroll.max = this.maxScroll(); this.scroll.to(this.scroll.target)
    this.update()
    this.onContentChanged()
  }
  scrollToKey(key: string) {
    for (const it of this.items)
      if (it.kind === 'row' && this.events[it.ev].key === key) {
        const top = it.y - this.scroll.pos, view = this.h - HEADER_H
        if (top < STICKY_H || top > view - 200) this.scroll.set(it.y - view / 3)
        return
      }
  }
  scrollBy(dy: number) { this.scroll.by(dy) }
  setChartMode(mode: Mode, span: Span) { this.card.setMode(mode); this.card.setSpan(span); this.update() }
  hoverChart(f: number) { if (this.expandItem()) { this.card.hoverFraction(f); this.update() } }
  hoverAt(x: number, y: number) { this.pin = true; this.updateHover(x, y) }

  cellRect(it: Item, col: number): Rect | null {
    if (this.phone()) {
      if (col >= Col.Actual) return this.shown(col) ? { x: this.rightOf(col) - 82, y: it.y + 29, w: 86, h: 28 } : null
      if (col === Col.EventCol) return { x: 0, y: it.y, w: this.w, h: it.h }
      return null
    }
    const s = Math.min(1, this.scale())
    if (col >= Col.Actual) return this.shown(col) ? { x: this.rightOf(col) - 111 * s, y: it.y + 5.5, w: 113 * s, h: 25 } : null
    if (col === Col.EventCol) return { x: 222, y: it.y, w: this.rightOf(Col.Actual) - 125 * s - 222, h: it.h }
    return null
  }
  cardRect(e: Item): Rect { return { x: 14, y: e.y + e.h - 11 - CARD_H, w: this.w - 28, h: CARD_H } }
  itemAt(cy: number) { return this.items.findIndex((it) => cy >= it.y && cy < it.y + it.h) }
  private groupIndex(idx: number) { let n = 0; for (let k = 1; k <= idx && k < this.items.length; k++) if (this.items[k].kind === 'group') n++; return n }

  // ---------------------------------------------------------------------------------------------- painting
  paintGroup(g: CanvasRenderingContext2D, day: string, y: number, sticky: boolean) {
    const Wd = this.w
    if (sticky) {
      fill(g, 0, y, Wd, 28, M('#140f05')); fill(g, 0, y + 28, Wd, 1, M('#2f2821')); fill(g, 0, y + 29, Wd, 5, M('#070301'))
      fill(g, 0, y + 34, Wd, 1, M('#242017')); fill(g, 0, y + 35, Wd, 1, M('#040302'))
    } else {
      fill(g, 0, y, Wd, 1, M('#312d18')); fill(g, 0, y + 1, Wd, 28, M('#140f05')); fill(g, 0, y + 29, Wd, 1, M('#252210')); fill(g, 0, y + 30, Wd, 1, M('#2d291d'))
    }
    textIn(g, dayTitle(day), 10, y + (sticky ? 0 : 1), Wd, 28, cond(14, W.DemiBold), M('#b4afa6'))
  }
  private chevron(g: CanvasRenderingContext2D, x: number, cy: number, up: boolean) {
    g.strokeStyle = M('#555451'); g.lineWidth = 1.2
    const c = { x, y: cy + (up ? -1 : 1) }
    g.beginPath()
    if (up) { g.moveTo(c.x - 3.5, c.y + 2); g.lineTo(c.x, c.y - 1.5); g.lineTo(c.x + 3.5, c.y + 2) }
    else { g.moveTo(c.x - 3.5, c.y - 2); g.lineTo(c.x, c.y + 1.5); g.lineTo(c.x + 3.5, c.y - 2) }
    g.stroke()
  }
  private arrow(g: CanvasRenderingContext2D, ax: number, cy: number, dir: number) {
    g.strokeStyle = dir > 0 ? M('#73acb0') : M('#c07a78'); g.lineWidth = 1.2
    g.beginPath()
    if (dir > 0) { g.moveTo(ax, cy + 4); g.lineTo(ax, cy - 3); g.moveTo(ax - 2.5, cy - 0.5); g.lineTo(ax, cy - 3); g.lineTo(ax + 2.5, cy - 0.5) }
    else { g.moveTo(ax, cy - 3); g.lineTo(ax, cy + 4); g.moveTo(ax - 2.5, cy + 1.5); g.lineTo(ax, cy + 4); g.lineTo(ax + 2.5, cy + 1.5) }
    g.stroke()
  }
  private flag(g: CanvasRenderingContext2D, ccy: string, x: number, cy: number) {
    if (ccy !== 'ALL') {
      const img = flagImage(ccy, this.flagsLoaded)
      if (img.complete && img.naturalWidth) g.drawImage(img, x, cy - 6.5, 20, 13)
    } else { g.strokeStyle = M('#3a372f'); g.lineWidth = 1; g.strokeRect(x + 0.5, cy - 6, 19, 12) }
  }
  paintRow(g: CanvasRenderingContext2D, it: Item, y: number, pinned: boolean) {
    const e = this.events[it.ev]
    const Wd = this.w, cy = y + 18
    const idx = this.items.indexOf(it)
    const hi = this.items[this.hoverItem]
    const hover = idx === this.hoverItem || (pinned && !!hi && hi.ev === it.ev && hi.kind === 'row')
    const lighter = this.groupIndex(idx) % 2 === 1
    fill(g, 0, y, Wd, ROW_H - 1, hover || e.key === this.expanded ? M('#251f0b') : lighter ? M('#110f0b') : M('#040302'))
    fill(g, 0, y + ROW_H - 1, Wd, 1, M('#1a1b0a'))
    textIn(g, e.allDay ? tn('All Day') : qdate(e.time, 'HH:mm'), 10, y, 90, 36, mono(13), M('#7c7971'))
    this.flag(g, e.currency, 103, cy)
    textIn(g, e.currency, 130, y, 80, 36, mono(13, W.Medium), M('#b2ada0'))
    const dots = e.impact === 'High' ? 3 : e.impact === 'Medium' ? 2 : 1
    const dc = e.impact === 'High' || e.impact === 'Medium' ? M('#f4da29') : M('#5d5c56')
    for (let i = 0; i < dots; i++) dot(g, 231 + i * 9, cy, 3, dc)
    let x = 228 + dots * 9 + 4
    const sc = Math.min(1, this.scale())
    const maxRight = this.rightOf(Col.Actual) - 125 * sc
    const nf = cond(15, W.Medium), tf = mono(9, W.Bold, 0.8), tf2 = cond(12, W.Medium)
    const period = periodLabel(e.period)
    const tagW = e.period ? tw(g, period, tf) + tw(g, e.periodRaw, tf2) + 18 : 0
    const room = maxRight - x - (tagW ? tagW + 8 : 0) - 22
    let name = e.name
    if (tw(g, name, nf) > room) { while (name && tw(g, name + '...', nf) > room) name = name.slice(0, -1); name = name.trim() + '...' }
    textIn(g, name, x, y, room + 30, 36, nf, M('#d3d2cb'))
    x += tw(g, name, nf) + 8
    if (tagW > 0) {
      const tr = { x, y: cy - 9 }
      g.strokeStyle = M('#2a2412'); g.lineWidth = 1; g.strokeRect(tr.x + 0.5, tr.y + 0.5, tagW - 1, 17)
      textIn(g, period, tr.x + 6, tr.y, tagW, 18, tf, M('#49b6d0'))
      textIn(g, e.periodRaw, tr.x + 9 + tw(g, period, tf), tr.y, tagW, 18, tf2, M('#4f4836'))
      x = tr.x + tagW + 9
    }
    this.chevron(g, x + 4, cy, e.key === this.expanded)
    const vf = mono(14), vb = mono(14, W.Bold)
    const put = (col: number, s: string, c: string, bold: boolean, rightPad = 0) => {
      if (!this.shown(col)) return
      textIn(g, s, this.rightOf(col) - 200 - rightPad, y, 200, 36, bold ? vb : vf, c, 'right')
    }
    if (has(e.actual)) {
      put(Col.Actual, e.actual.text + (e.other ? '?' : ''), M('#fbfaf3'), true, 12)
      if (e.direction) this.arrow(g, this.rightOf(Col.Actual) - 4, cy, e.direction)
    } else put(Col.Actual, '—', M('#fbfaf3'), true, 12)
    put(Col.Forecast, has(e.forecast) ? e.forecast.text : '—', has(e.forecast) ? M('#b4afa4') : M('#4c4b46'), false)
    put(Col.Previous, has(e.revised) ? e.revised.text + '*' : has(e.previous) ? e.previous.text : '—', has(e.previous) ? M('#7f7c75') : M('#4c4b46'), false)
    const s = e.surprise
    const sok = s != null && Number.isFinite(s)
    put(Col.Surprise, sok ? e.surpriseText : '—', !sok ? M('#4c4b46') : s! > 0 ? M('#8abfc5') : s! < 0 ? M('#d06f6f') : M('#b4afa4'), false)
    for (const col of [Col.Min, Col.Max]) {
      if (!this.shown(col)) continue
      const v = col === Col.Min ? e.low : e.high
      if (!has(v)) { put(col, '—', M('#4c4b46'), false); continue }
      put(col, v.text, M('#f5dea3'), true)
      const w = tw(g, v.text, vb)
      g.strokeStyle = M('#bab093'); g.lineWidth = 1; g.setLineDash([1, 2])
      line(g, this.rightOf(col) - w, cy + 10.5, this.rightOf(col), cy + 10.5)
      g.setLineDash([])
    }
    if (e.key === this.focusKey && this.focusCol >= Col.Actual && this.shown(this.focusCol)) {
      g.strokeStyle = M('#c9b26a'); g.lineWidth = 1; g.strokeRect(this.rightOf(this.focusCol) - 111 + 0.5, y + 5.5 + 0.5, 112, 24)
    }
  }
  paintRowPhone(g: CanvasRenderingContext2D, it: Item, y: number) {
    const e = this.events[it.ev]
    const Wd = this.w, h = it.h, cy1 = y + 16, cy2 = y + 43
    const idx = this.items.indexOf(it)
    fill(g, 0, y, Wd, h - 1, idx === this.hoverItem || e.key === this.expanded ? M('#251f0b') : this.groupIndex(idx) % 2 === 1 ? M('#110f0b') : M('#040302'))
    fill(g, 0, y + h - 1, Wd, 1, M('#1a1b0a'))
    textIn(g, e.allDay ? '—' : qdate(e.time, 'HH:mm'), 10, cy1 - 10, 46, 20, mono(13), M('#7c7971'))
    this.flag(g, e.currency, 56, cy1)
    const cf = mono(13, W.Medium)
    textIn(g, e.currency, 82, cy1 - 10, 50, 20, cf, M('#b2ada0'))
    const dotX = 82 + tw(g, e.currency, cf) + 10
    const dots = e.impact === 'High' ? 3 : e.impact === 'Medium' ? 2 : 1
    for (let i = 0; i < dots; i++) dot(g, dotX + i * 9, cy1, 3, e.impact === 'High' || e.impact === 'Medium' ? M('#f4da29') : M('#5d5c56'))
    const nx = dotX + dots * 9 + 3
    const nf = cond(15, W.Medium)
    let name = e.name
    const maxW = Wd - 10 - 18 - nx
    if (tw(g, name, nf) > maxW) { while (name && tw(g, name + '…', nf) > maxW) name = name.slice(0, -1); name += '…' }
    textIn(g, name, nx, cy1 - 11, Wd - nx, 22, nf, M('#d3d2cb'))
    this.chevron(g, nx + tw(g, name, nf) + 12, cy1, e.key === this.expanded)
    const leftRoom = this.rightOf(Col.Actual) - 82 - 6 - 56
    if (e.allDay) {
      let s = tn('All Day'); const f = mono(11)
      while (s && tw(g, s, f) > leftRoom) s = s.slice(0, -1)
      textIn(g, s, 56, cy2 - 10, leftRoom, 20, f, M('#7c7971'))
    } else if (e.period) {
      const tf = mono(9, W.Bold, 0.8), tf2 = cond(12, W.Medium)
      const period = periodLabel(e.period)
      let tagW = tw(g, period, tf) + tw(g, e.periodRaw, tf2) + 18
      const raw = tagW <= leftRoom
      if (!raw) tagW = tw(g, period, tf) + 13
      if (tagW <= leftRoom) {
        g.strokeStyle = M('#2a2412'); g.lineWidth = 1; g.strokeRect(56.5, cy2 - 9 + 0.5, tagW - 1, 17)
        textIn(g, period, 62, cy2 - 9, tagW, 18, tf, M('#49b6d0'))
        if (raw) textIn(g, e.periodRaw, 56 + 9 + tw(g, period, tf), cy2 - 9, tagW, 18, tf2, M('#4f4836'))
      }
    }
    const vf = mono(14), vb = mono(14, W.Bold)
    const put = (col: number, s: string, c: string, bold: boolean, rightPad = 0) => textIn(g, s, this.rightOf(col) - 200 - rightPad, cy2 - 12, 200, 24, bold ? vb : vf, c, 'right')
    if (has(e.actual)) { put(Col.Actual, e.actual.text + (e.other ? '?' : ''), M('#fbfaf3'), true, 12); if (e.direction) this.arrow(g, this.rightOf(Col.Actual) - 4, cy2, e.direction) }
    else put(Col.Actual, '—', M('#fbfaf3'), true, 12)
    put(Col.Forecast, has(e.forecast) ? e.forecast.text : '—', has(e.forecast) ? M('#b4afa4') : M('#4c4b46'), false)
    put(Col.Previous, has(e.revised) ? e.revised.text + '*' : has(e.previous) ? e.previous.text : '—', has(e.previous) ? M('#7f7c75') : M('#4c4b46'), false)
    if (e.key === this.focusKey && this.focusCol >= Col.Actual && this.shown(this.focusCol)) {
      const fr = this.cellRect(it, this.focusCol)!
      g.strokeStyle = M('#c9b26a'); g.lineWidth = 1; g.strokeRect(fr.x + 0.5, fr.y - it.y + y + 2.5, fr.w - 1, fr.h - 5)
    }
  }
  paintExpand(g: CanvasRenderingContext2D, it: Item, y: number) {
    const e = this.events[it.ev]
    fill(g, 0, y, this.w, it.h, M('#140d08'))
    fill(g, 0, y + it.h - 1, this.w, 1, M('#1a1b0a'))
    const df = cond(15, W.Medium)
    let ty = y + 13
    for (const p of descParas(e)) {
      const lines = wrapLines(g, p, df, this.proseWidth())
      lines.forEach((l, i) => textIn(g, l, 14, ty + i * 20, this.proseWidth(), 20, df, M('#8b8681')))
      ty += lines.length * 20 + 27
    }
    const card = this.cardRect(it)
    card.y = card.y - it.y + y
    this.card.paint(g, card)
  }
  paint(g: CanvasRenderingContext2D, Wd: number) {
    const H = this.H
    if (this.full) g.translate(0, -this.off)
    fill(g, 0, this.off, Wd, this.h, M('#040302'))
    const S = this.scrollPos(), hdr = this.headY(), bottom = this.full && this.viewH > 0 ? Math.min(H, hdr + this.viewH) : H
    const top = hdr + HEADER_H
    g.save()
    g.beginPath(); g.rect(0, top, Wd, H - top); g.clip()
    const off = top - S
    for (const it of this.items) {
      const y = it.y + off
      if (y + it.h < top || y > bottom) continue
      if (it.kind === 'group') this.paintGroup(g, it.day, y, it.first)
      else if (it.kind === 'row') { if (this.phone()) this.paintRowPhone(g, it, y); else this.paintRow(g, it, y, false) }
      else this.paintExpand(g, it, y)
    }
    if (!this.items.length) {
      const msg = this.note || tn('Loading the calendar…')
      const f = mono(11, W.Normal, 1)
      const lines = wrapLines(g, msg, f, Wd - 120)
      const vis = this.full && this.viewH > 0 ? Math.min(H, top + this.viewH - HEADER_H) : H
      const y0 = top + (vis - top) / 2 - (lines.length * 16) / 2
      lines.forEach((l, i) => textIn(g, l, 60, y0 + i * 16, Wd - 120, 16, f, M('#6b685f'), 'center'))
    }
    if (this.items.length && S > 0.5) {
      let gi = -1, next = -1
      for (let i = 0; i < this.items.length; i++) {
        if (this.items[i].kind !== 'group') continue
        if (this.items[i].y <= S) gi = i; else { next = i; break }
      }
      if (gi >= 0) {
        let sy = top
        if (next >= 0) sy = Math.min(sy, this.items[next].y + off - STICKY_H)
        let pinned = false
        const ex = this.expandItem()
        if (ex && ex.day === this.items[gi].day && !this.phone()) {
          const row = this.items[this.items.indexOf(ex) - 1]
          const rowY = row.y + off, pinY = top + 20
          if (rowY < pinY && ex.y + ex.h + off > pinY + ROW_H + 40) { this.paintRow(g, row, pinY, true); pinned = true }
        }
        if (pinned) {
          fill(g, 0, sy, Wd, 28, M('#140f05')); fill(g, 0, sy + 28, Wd, 1, M('#2f2821'))
          textIn(g, dayTitle(this.items[gi].day), 10, sy, Wd, 28, cond(14, W.DemiBold), M('#b4afa6'))
        } else this.paintGroup(g, this.items[gi].day, sy, true)
      }
    }
    g.restore()
    g.save()
    g.translate(0, hdr)
    fill(g, 0, 0, Wd, HEADER_H, M('#0f0a02'))
    fill(g, 0, 0, Wd, 1, M('#2b261a'))
    fill(g, 0, HEADER_H - 2, Wd, 1, M('#2d2a17'))
    fill(g, 0, HEADER_H - 1, Wd, 1, M('#2b261a'))
    const hf = mono(9, W.Normal, 0.8), hc = M('#7c786f')
    textIn(g, tn('TIME'), 10, 1, Wd, HEADER_H - 3, hf, hc)
    if (!this.phone()) textIn(g, tn('CURRENCY'), 103, 1, Wd, HEADER_H - 3, hf, hc)
    textIn(g, tn('EVENT'), this.phone() ? 56 : 228, 1, Wd, HEADER_H - 3, hf, hc)
    const cols: [number, string][] = [[Col.Actual, 'ACTUAL'], [Col.Forecast, 'FORECAST'], [Col.Previous, 'PREVIOUS'], [Col.Surprise, 'SURPRISE'], [Col.Min, 'MIN'], [Col.Max, 'MAX']]
    for (const [c, s] of cols) if (this.shown(c)) textIn(g, tn(s), this.rightOf(c) - 150, 1, 150, HEADER_H - 3, hf, hc, 'right')
    g.restore()
  }

  // ---------------------------------------------------------------------------------------------- input
  private pinnedRowAt(y: number): number | null {
    const ex = this.expandItem()
    if (!ex || this.phone()) return null
    const ri = this.items.indexOf(ex) - 1
    const S = this.scrollPos(), hdr = this.headY()
    const rowY = this.items[ri].y + hdr + HEADER_H - S, pinY = hdr + HEADER_H + 20
    if (rowY < pinY && ex.y + ex.h + hdr + HEADER_H - S > pinY + ROW_H + 40 && y >= pinY + 9 && y < pinY + ROW_H) return this.items[ri].y + (y - pinY)
    return null
  }
  updateHover(x: number, y: number) {
    let hi = -1, hc = -1, onCard = false, cur = 'default'
    const S = this.scrollPos(), hdr = this.headY()
    const g = measureCtx()
    if (y >= hdr + HEADER_H) {
      let cy = this.contentY(y)
      const p = this.pinnedRowAt(y)
      if (p != null) cy = p
      if (S > 0.5 && y < hdr + HEADER_H + 29) cy = -1
      const i = this.itemAt(cy)
      if (i >= 0 && this.items[i].kind === 'row') {
        hi = i
        for (let col = Col.Actual; col <= Col.Max; col++) { const r = this.cellRect(this.items[i], col); if (r && hit(r, x, cy)) hc = col }
        const er = this.cellRect(this.items[i], Col.EventCol)
        if (hc < 0 && er && hit(er, x, cy)) hc = Col.EventCol
        if (hc >= 0) cur = 'pointer'
        const e = this.events[this.items[i].ev]
        const narrow = !this.shown(Col.Surprise) || !this.shown(Col.Min)
        if ((hc === Col.Min || hc === Col.Max) && !e.hasRange)
          this.showTip(tn("No economists' range: no free source publishes the survey's minimum and maximum (Econoday's terms forbid reuse). Click for the release details."))
        else if (hc === Col.Actual && e.released)
          this.showTip(tn('Actual from %1, recorded %2%3', e.actualSourceText, e.actualAt ? qdate(e.actualAt, 'ddd d MMM, HH:mm') : '', e.actualDetail ? '\n' + e.actualDetailText : '')
            + (e.also.length ? '\n' + e.alsoText : '') + (e.other ? '\n' + e.otherText : ''))
        else if (hc === Col.Previous && has(e.revised)) this.showTip(e.revisedText)
        else if (hc === Col.Forecast && has(e.forecast)) this.showTip(tn('Consensus forecast: %1', e.forecastSource))
        else if (hc === Col.EventCol && !narrow) this.showTip(tn('%1 · %2  (%3 impact)', e.currency, e.title, e.impactName))
        else if (narrow) {
          const tt: string[] = []
          if (!this.shown(Col.Surprise)) tt.push(tn('Surprise %1', e.surpriseText || '—'))
          if (!this.shown(Col.Min)) tt.push(tn("Economists' range %1", e.hasRange ? e.low.text + ' – ' + e.high.text : tn('— (no free source)')))
          this.showTip(e.title + '\n' + tt.join('\n'))
        } else this.hideTip()
      } else if (i >= 0 && this.items[i].kind === 'expand') {
        const card = this.cardRect(this.items[i])
        onCard = true
        if (this.card.mouseMove(g, card, x, cy)) this.update()
        if (this.card.wantsPointer(g, card, x, cy)) cur = 'pointer'
        else if (hit(card, x, cy)) cur = 'crosshair'
        this.hideTip()
      } else this.hideTip()
    } else this.hideTip()
    if (!onCard && (hi < 0 || this.items[hi].kind !== 'row')) { if (this.card.leave()) this.update() }
    this.setCursor(cur)
    if (hi !== this.hoverItem || hc !== this.hoverCol) { this.hoverItem = hi; this.hoverCol = hc; this.update() }
  }
  mouseMove(x: number, y: number) {
    y += this.off
    this.pin = false
    if (this.cardPress) {
      const ex = this.expandItem()
      if (ex && this.card.mouseMove(measureCtx(), this.cardRect(ex), x, this.contentY(y))) this.update()
      return
    }
    this.updateHover(x, y)
  }
  mousePress(x: number, y: number) {
    y += this.off
    const ex = this.expandItem()
    if (ex) {
      const cy = this.contentY(y)
      if (y > this.headY() + HEADER_H + 36 && hit(this.cardRect(ex), x, cy)) {
        if (this.card.mousePress(measureCtx(), this.cardRect(ex), x, cy)) { this.cardPress = this.card.dragging; this.update() }
        return
      }
    }
    this.updateHover(x, y)
    if (this.hoverItem < 0 || this.hoverCol < 0) return
    const ev = this.events[this.items[this.hoverItem].ev]
    if (this.hoverCol === Col.EventCol) this.toggleExpand(ev.key)
    else if (this.hoverCol >= Col.Actual) this.onValueClicked(ev, this.hoverCol)
  }
  mouseRelease(x: number) {
    if (!this.cardPress) return
    this.cardPress = false
    const ex = this.expandItem()
    if (ex && this.card.mouseRelease(this.cardRect(ex), x)) this.update()
  }
  dblClick(x: number, y: number) {
    y += this.off
    const ex = this.expandItem()
    if (ex && this.card.dblClick(this.cardRect(ex), x, this.contentY(y))) this.update()
  }
  wheel(dy: number, x: number, y: number, e: WheelEvent) {
    if (this.full) return false
    this.scroll.max = this.maxScroll()
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy)
    else this.scroll.by(dy > 0 ? 113 : -113)
    this.updateHover(x, y)
    return true
  }
  leave() {
    if (this.pin) return
    this.hoverItem = this.hoverCol = -1
    this.card.leave()
    this.update()
  }
}
