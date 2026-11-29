// The compact economic calendar under Squawk's TV (Qt CalendarPane + CalendarRows): search, week ‹ ›, country chips,
// impact chips, column header (painted here), then day headers and events with live countdowns.
import { t } from '../../../core/i18n'
import { get, set } from '../../../core/settings'
import { flagImage } from '../../../kit/Flag'
import type { CalEvent } from '../../../api/calendar'
import { Painted, Smooth } from '../kit/painted'
import { M, rgba, mono, cond, sans, W, textIn, textAt, tw, fill, dot, rrect, elide, wrapLines, measureCtx, qdate, dayKey, isoDay, addDays, todayKey, hit, type Rect } from '../kit/qt'
import { L } from './widgets'

const tw_ = (s: string, ...a: unknown[]) => t('wire', s, ...a)
export const MAJORS = ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD']
const REGION: Record<string, string> = { USD: 'US', EUR: 'EU', GBP: 'UK', JPY: 'JP', CHF: 'CH', CAD: 'CA', AUD: 'AU', NZD: 'NZ', CNY: 'CN', CNH: 'CN', SEK: 'SE', NOK: 'NO',
  MXN: 'MX', ZAR: 'ZA', TRY: 'TR', INR: 'IN', BRL: 'BR', KRW: 'KR', SGD: 'SG', HKD: 'HK', PLN: 'PL' }
export const currencyRegion = (c: string) => REGION[c.toUpperCase()] ?? c.toUpperCase()

/** wire::Release as the News calendar feeds it (Qt news/WireBridge) */
export interface Release {
  id: string; time: number; currency: string; title: string; impact: number; actual: string; forecast: string; previous: string
  frequency: string; frequencyInferred: boolean; rangeLow: string; rangeHigh: string; detail: string; allDay: boolean
}
export function releaseOf(e: CalEvent): Release {
  const impact = e.impact === 'High' ? 3 : e.impact === 'Medium' ? 2 : e.impact === 'Low' ? 1 : 0
  return { id: e.key, time: Date.parse(e.time), currency: e.currency, title: e.title, impact, actual: e.actual.text, forecast: e.forecast.text,
    previous: e.previous.text, frequency: e.period, frequencyInferred: false, rangeLow: e.low.text, rangeHigh: e.high.text,
    detail: e.describe.join(' '), allDay: e.allDay || impact === 0 }
}
const untimed = (e: Release) => e.allDay || e.impact === 0
const released = (e: Release) => !!e.actual
const impactName = (i: number) => (i >= 3 ? tw_('High') : i === 2 ? tw_('Medium') : i === 1 ? tw_('Low') : tw_('Holiday / none'))
export const listedDay = (e: Release) => (e.impact === 0 ? dayKey(e.time, 'America/New_York') : dayKey(e.time))
function countdown(s: number) {
  const two = (n: number) => String(n).padStart(2, '0')
  if (s >= 100 * 3600) return `${Math.floor(s / 86400)}d ${two(Math.floor((s % 86400) / 3600))}h`
  return `${two(Math.floor(s / 3600))}:${two(Math.floor((s % 3600) / 60))}:${two(s % 60)}`
}
export const weekLabel = (w: string) => qdate(isoDay(w), tw_('MMM d'), 'UTC') + ' – ' + qdate(isoDay(addDays(w, 6)), tw_('MMM d, yyyy'), 'UTC')
interface Cols { time: number; flag: number; ccy: number; dot: number; name: number; actual: number; forecast: number; previous: number; narrow: boolean; phone: boolean }
function cols(w: number): Cols {
  const c: Cols = { time: 10, flag: 84, ccy: 111, dot: 164, name: 175, actual: 0, forecast: 0, previous: 0, narrow: false, phone: false }
  if (w < 520) return { ...c, narrow: true, phone: true, flag: 60, ccy: 86, dot: 128, name: 60, previous: w - 10, forecast: w - 96, actual: w - 182 }
  if (w < 665) return { ...c, narrow: true, flag: 62, ccy: 88, dot: 126, name: 137, previous: w - 10, forecast: w - 72, actual: w - 134 }
  return { ...c, previous: w - 10, forecast: w - 92, actual: w - 175 }
}
const DAY_H = 37, EXPAND_H = 34
export const SEARCH_TOP = 8, WEEK_Y = 61, COUNTRY_Y = 94, IMPACT_Y = 128, HEAD_TOP = 146, HEAD_H = 25, ROWS_TOP = 178

// ================================================================================================ rows
interface Row { day: boolean; date: string; ev: Release | null }
export class CalendarRows extends Painted {
  rows: Row[] = []
  y: number[] = [0]
  expanded = new Set<string>()
  hover = -1
  eventH = 59
  empty = ''
  next = 0
  today = ''
  scroll = new Smooth(() => this.update(), 'cubic', 160)
  private flags = () => this.update()
  setRows(rows: Row[], empty: string) { this.rows = rows; this.empty = empty; this.hover = -1; this.relayout(); this.update() }
  rowHeight(i: number) { const r = this.rows[i]; return r.day ? DAY_H : this.eventH + (this.expanded.has(r.ev!.id) ? EXPAND_H : 0) }
  relayout() {
    this.y = [0]
    let y = 0
    for (let i = 0; i < this.rows.length; i++) { y += this.rowHeight(i); this.y.push(y) }
    this.scroll.max = Math.max(0, y - this.h); this.scroll.clamp()
  }
  resized() { this.eventH = this.h < 220 && this.w >= 520 ? 46 : 59; this.relayout() }
  rowAt(y: number) {
    if (!this.rows.length || y < 0 || y >= this.y[this.rows.length]) return -1
    let lo = 0, hi = this.rows.length - 1
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (this.y[m] <= y) lo = m; else hi = m - 1 }
    return lo
  }
  scrollToFirstUpcoming() {
    const now = Date.now(), today = todayKey()
    let target = -1
    for (let i = 0; i < this.rows.length; i++) {
      const r = this.rows[i]
      if (r.day && r.date === today) { target = i; break }
      if (!r.day && !untimed(r.ev!) && r.ev!.time >= now) { target = Math.max(0, i - 1); break }
    }
    this.scroll.set(target < 0 ? 0 : this.y[target])
  }
  scrollBy(dy: number) { this.scroll.by(dy) }
  tick() { this.update() }
  private nextTime() {
    const now = Date.now()
    let next = 0
    for (const r of this.rows) if (!r.day && !untimed(r.ev!) && r.ev!.time > now && (!next || r.ev!.time < next)) next = r.ev!.time
    return next
  }
  private flag(g: CanvasRenderingContext2D, ccy: string, x: number, cy: number) {
    const img = flagImage(ccy, this.flags)
    if (img.complete && img.naturalWidth) g.drawImage(img, x, cy - 6.5, 20, 13)
  }
  paintDay(g: CanvasRenderingContext2D, y0: number, date: string, w: number) {
    fill(g, 0, y0, w, DAY_H, M('#000000'))
    fill(g, 0, y0, w, 28, M('#120d06'))
    fill(g, 0, y0 + 28, w, 1, M('#332a1d'))
    fill(g, 0, y0 + 36, w, 1, M('#251e12'))
    dot(g, 13, y0 + 13, 2.3, M('#cd9f0c'))
    const s = qdate(isoDay(date), tw_('dddd, MMMM d'), 'UTC')
    const f = cond(14, W.Bold)
    textAt(g, s, 21, y0 + 18, f, M('#d9a90f'))
    if (date === todayKey()) {
      const x = 21 + tw(g, s, f) + 7
      const tt = tw_('TODAY'), bf = mono(8, W.Bold, 0.5)
      const bw = tw(g, tt, bf) + 9
      g.fillStyle = M('#3a2c03'); rrect(g, x, y0 + 5, bw, 15, 2); g.fill()
      textIn(g, tt, x, y0 + 5, bw, 15, bf, M('#e1b11d'), 'center')
    }
  }
  private chevron(g: CanvasRenderingContext2D, x: number, cy: number, open: boolean) {
    g.strokeStyle = M('#5a574f'); g.lineWidth = 1.2
    const s = open ? -1 : 1
    g.beginPath(); g.moveTo(x + 1, cy - 1.5 * s); g.lineTo(x + 4.5, cy + 1.5 * s); g.lineTo(x + 8, cy - 1.5 * s); g.stroke()
  }
  private dots(g: CanvasRenderingContext2D, nx: number, cy: number, impact: number) {
    if (impact >= 3) { dot(g, nx, cy, 3.2, M('#ffd200')); dot(g, nx + 8, cy, 3.2, M('#ffd200')); return nx + 18 }
    if (impact === 2) { dot(g, nx, cy, 3.2, M('#ffd200')); return nx + 10 }
    dot(g, nx, cy, 2.6, M('#5d5c56')); return nx + 10
  }
  private detail(ev: Release) {
    let d = ev.detail
    if (!d) {
      d = tw_('%1 · %2 impact · %3 local', ev.title, impactName(ev.impact), untimed(ev) ? qdate(ev.time, 'ddd d MMM', 'America/New_York') : qdate(ev.time, 'ddd d MMM HH:mm'))
      if (ev.rangeLow) d += tw_(" · economists' range %1 – %2", ev.rangeLow, ev.rangeHigh)
      if (ev.frequency) d += ' · ' + ev.frequency.toLowerCase() + (ev.frequencyInferred ? tw_(' (inferred)') : '')
    }
    return d
  }
  private paintDetail(g: CanvasRenderingContext2D, d: string, x: number, y: number, w: number) {
    const f = sans(11)
    wrapLines(g, d, f, w).slice(0, 2).forEach((l, i) => textAt(g, l, x, y + 11 + i * 14, f, M('#8a877e')))
  }
  paint(g: CanvasRenderingContext2D, w: number, H: number) {
    fill(g, 0, 0, w, H, M('#000000'))
    if (!this.rows.length) {
      const f = mono(11, W.Normal, 1)
      const ls = wrapLines(g, this.empty, f, w - 48)
      const cy = (H - 40) / 2
      ls.forEach((l, i) => textIn(g, l, 24, cy - (ls.length * 16) / 2 + i * 16, w - 48, 16, f, L.footer(), 'center'))
      return
    }
    const c = cols(w)
    const top = this.scroll.pos
    const now = Date.now()
    const next = this.nextTime()
    const fTime = mono(14), fTimeB = mono(14, W.Bold), fName = cond(16, W.Medium), fNum = mono(14), fNumB = mono(14, W.Bold)
    for (let i = Math.max(0, this.rowAt(top)); i >= 0 && i < this.rows.length && this.y[i] - top <= H; i++) {
      const row = this.rows[i]
      const y0 = this.y[i] - top, rh = this.y[i + 1] - this.y[i]
      if (row.day) { this.paintDay(g, y0, row.date, w); continue }
      const ev = row.ev!
      if (i === this.hover) fill(g, 0, y0, w, rh - 1, M('#1a1000'))
      fill(g, 0, y0 + rh - 1, w, 1, M('#212208'))
      const noTime = untimed(ev)
      const isNext = !noTime && !!next && ev.time === next
      const secs = Math.floor((ev.time - now) / 1000)
      const open = this.expanded.has(ev.id)
      if (c.phone) {
        const cy1 = y0 + 18, cy2 = y0 + 42
        textAt(g, noTime ? '—' : qdate(ev.time, 'HH:mm'), c.time, cy1 + 5, isNext ? fTimeB : fTime, isNext ? M('#dab31b') : M('#63625c'))
        this.flag(g, ev.currency, c.flag, cy1)
        textAt(g, ev.currency, c.ccy, cy1 + 5, mono(13), M('#8b8a81'))
        const nx = this.dots(g, c.ccy + tw(g, ev.currency, mono(13)) + 10, cy1, ev.impact)
        const nm = elide(g, ev.title, fName, w - 10 - 16 - nx)
        textAt(g, nm, nx, cy1 + 5, fName, M('#c4c3bf'))
        this.chevron(g, nx + tw(g, nm, fName) + 8, cy1, open)
        const counting = !released(ev) && secs > 0 && !noTime
        const cd = tw_('in') + ' ' + countdown(secs)
        const valueLeft = c.actual - (counting ? tw(g, cd, fNum) : 60) - 8
        const fChip = mono(9, W.Bold, 0.5), fChipR = mono(10, W.Bold)
        let x = c.name
        if (ev.frequency) {
          const tt = ev.frequency.toUpperCase(), r = { x, y: cy2 - 9, w: tw(g, tt, fChip) + 16, h: 18 }
          if (r.x + r.w <= valueLeft) { g.strokeStyle = M('#1f5560'); g.lineWidth = 1; rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.stroke(); textAt(g, tt, r.x + 8, cy2 + 3.5, fChip, M('#46c3d7')); x = r.x + r.w + 6 }
        }
        if (ev.rangeLow && ev.rangeHigh) {
          const tt = ev.rangeLow + ' – ' + ev.rangeHigh, r = { x, y: cy2 - 9, w: tw(g, tt, fChipR) + 16, h: 18 }
          if (r.x + r.w <= valueLeft) { g.strokeStyle = M('#bd9c19'); g.fillStyle = M('#140d02'); rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke(); textIn(g, tt, r.x, r.y, r.w, r.h, fChipR, M('#f0d070'), 'center') }
        }
        if (released(ev)) textIn(g, ev.actual, c.actual - 150, cy2 - 12, 150, 24, fNumB, M('#f5f2eb'), 'right')
        else if (counting) textIn(g, cd, c.actual - 170, cy2 - 12, 170, 24, fNum, M('#e0574a'), 'right')
        else textIn(g, '—', c.actual - 120, cy2 - 12, 120, 24, fNum, M('#5f5d57'), 'right')
        textIn(g, ev.forecast || '—', c.forecast - 80, cy2 - 12, 80, 24, fNum, M('#898882'), 'right')
        textIn(g, ev.previous || '—', c.previous - 80, cy2 - 12, 80, 24, fNum, M('#76756e'), 'right')
        if (open) this.paintDetail(g, this.detail(ev), c.time, y0 + this.eventH - 4, w - c.time - 12)
        continue
      }
      const cy = y0 + this.eventH / 2
      textAt(g, noTime ? '—' : qdate(ev.time, 'HH:mm'), c.time, cy + 5, isNext ? fTimeB : fTime, isNext ? M('#dab31b') : M('#63625c'))
      this.flag(g, ev.currency, c.flag, cy)
      textAt(g, ev.currency, c.ccy, cy + 5, mono(13), M('#8b8a81'))
      const nx = this.dots(g, c.dot, cy, ev.impact)
      const chipText: string[] = [], chipKind: number[] = []
      if (ev.frequency) { chipText.push(ev.frequency.toUpperCase()); chipKind.push(0) }
      if (ev.rangeLow && ev.rangeHigh) { chipText.push(ev.rangeLow + ' – ' + ev.rangeHigh); chipKind.push(1) }
      const fChip = mono(9, W.Bold, 0.5), fChipR = mono(10, W.Bold), fInf = sans(8)
      let chipsW = 0
      chipText.forEach((s, k) => { chipsW += (chipKind[k] === 0 ? tw(g, s, fChip) + (ev.frequencyInferred ? 38 : 0) : tw(g, s, fChipR)) + 16 + 6 })
      const reserve = released(ev) ? 58 : 72
      if (chipText.length && c.actual - reserve - nx - chipsW - 16 < 120) { chipText.length = 0; chipKind.length = 0; chipsW = 0 }
      const nameMax = Math.max(20, c.actual - reserve - nx - chipsW - 16)
      const nm = elide(g, ev.title, fName, nameMax)
      textAt(g, nm, nx, cy + 5, fName, M('#c4c3bf'))
      let x = nx + tw(g, nm, fName) + 8
      chipText.forEach((s, k) => {
        if (chipKind[k] === 0) {
          const tww = tw(g, s, fChip)
          const r = { x, y: cy - 9, w: tww + 16 + (ev.frequencyInferred ? 38 : 0), h: 18 }
          g.strokeStyle = M('#1f5560'); g.lineWidth = 1; rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.stroke()
          textAt(g, s, r.x + 8, cy + 3.5, fChip, M('#46c3d7'))
          if (ev.frequencyInferred) textAt(g, 'inferred', r.x + 13 + tww, cy + 3, fInf, M('#4c4a44'))
          x = r.x + r.w + 6
        } else {
          const r = { x, y: cy - 9, w: tw(g, s, fChipR) + 16, h: 18 }
          g.strokeStyle = M('#bd9c19'); g.fillStyle = M('#140d02'); g.lineWidth = 1; rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke()
          textIn(g, s, r.x, r.y, r.w, r.h, fChipR, M('#f0d070'), 'center')
          x = r.x + r.w + 6
        }
      })
      this.chevron(g, x, cy, open)
      if (released(ev)) textIn(g, ev.actual, c.actual - 120, y0, 120, this.eventH, fNumB, M('#f5f2eb'), 'right')
      else if (secs > 0 && !noTime) {
        textIn(g, tw_('in'), c.actual - 140, y0 + this.eventH / 2 - 21, 140, 20, fNum, M('#e0574a'), 'right')
        textIn(g, countdown(secs), c.actual - 140, y0 + this.eventH / 2 + 1, 140, 20, fNum, M('#e0574a'), 'right')
      } else textIn(g, '—', c.actual - 120, y0, 120, this.eventH, fNum, M('#5f5d57'), 'right')
      textIn(g, ev.forecast || '—', c.forecast - 110, y0, 110, this.eventH, fNum, M('#898882'), 'right')
      if (c.previous > 0) textIn(g, ev.previous || '—', c.previous - 110, y0, 110, this.eventH, fNum, M('#76756e'), 'right')
      if (open) this.paintDetail(g, this.detail(ev), c.name, y0 + this.eventH - 6, w - c.name - 12)
    }
    if (top > 0) {
      const r0 = this.rowAt(top)
      let dayIdx = -1, nextDay = -1
      for (let k = Math.max(0, r0); k >= 0; k--) if (this.rows[k].day) { dayIdx = k; break }
      for (let k = Math.max(0, r0) + 1; k < this.rows.length; k++) if (this.rows[k].day) { nextDay = k; break }
      if (dayIdx >= 0 && this.y[dayIdx] < top) {
        let y = 0
        if (nextDay >= 0) y = Math.min(0, this.y[nextDay] - top - 29)
        g.save(); g.beginPath(); g.rect(0, 0, w, 29 + y); g.clip()
        this.paintDay(g, y, this.rows[dayIdx].date, w)
        g.restore()
      }
    }
  }
  wheel(dy: number, x: number, y: number, e: WheelEvent) {
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy); else this.scrollBy(dy > 0 ? 100 : -100)
    this.mouseMove(x, y)
    return true
  }
  setHoverAt(_x: number, y: number) { this.hover = this.rowAt(y + this.scroll.pos); this.update() }
  mouseMove(_x: number, y: number) {
    const r = this.rowAt(y + this.scroll.pos)
    const h = r >= 0 && !this.rows[r].day ? r : -1
    if (h !== this.hover) { this.hover = h; this.update(); this.setCursor(h >= 0 ? 'pointer' : 'default') }
    if (h >= 0) {
      const ev = this.rows[h].ev!
      const v = (x: string) => x || '—'
      let title = ev.title
      if (ev.frequency) title += ' · ' + ev.frequency.toUpperCase()
      if (ev.rangeLow && ev.rangeHigh) title += ' · ' + ev.rangeLow + ' – ' + ev.rangeHigh
      this.showTip(tw_('%1 %2 · %3\nActual %4 · Forecast %5 · Previous %6', ev.currency, title,
        untimed(ev) ? qdate(ev.time, 'ddd d MMM', 'America/New_York') : qdate(ev.time, 'ddd d MMM HH:mm'), v(ev.actual), v(ev.forecast), v(ev.previous)))
    } else this.hideTip()
  }
  leave() { if (this.hover >= 0) { this.hover = -1; this.update() } }
  mousePress(_x: number, y: number) {
    const r = this.rowAt(y + this.scroll.pos)
    if (r < 0 || this.rows[r].day) return
    const id = this.rows[r].ev!.id
    if (this.expanded.has(id)) this.expanded.delete(id); else this.expanded.add(id)
    this.relayout(); this.update()
  }
}

// ================================================================================================ filters (top 178 px)
export class CalendarFilters extends Painted {
  week = ''
  countries = new Set<string>(get<string[]>('news.squawk.calCountries', []).length ? get<string[]>('news.squawk.calCountries', []) : MAJORS)
  extra: string[] = []
  impact = get<number>('news.squawk.calImpact', 0)
  counts = [-1, -1, -1, -1]
  hover = -1
  connected = true
  onWeek: (d: number) => void = () => {}
  onChanged: () => void = () => {}
  onMore: (x: number, y: number) => void = () => {}
  private flags = () => this.update()
  phone() { return this.w < 520 }
  save() { set('news.squawk.calCountries', [...this.countries]) }
  prevRect(): Rect { return this.phone() ? { x: 0, y: WEEK_Y - 16, w: 36, h: 32 } : { x: 8, y: WEEK_Y - 11, w: 20, h: 22 } }
  nextRect(): Rect {
    const tww = tw(measureCtx(), weekLabel(this.week), mono(13, W.Bold))
    return this.phone() ? { x: 35 + tww, y: WEEK_Y - 16, w: 36, h: 32 } : { x: 35 + tww + 8, y: WEEK_Y - 11, w: 20, h: 22 }
  }
  countryRects(): Rect[] {
    const out: Rect[] = []
    if (this.phone()) {
      let x = 10
      const pitch = (this.w - 10 - 80) / MAJORS.length
      for (let i = 0; i < MAJORS.length; i++) { out.push({ x, y: COUNTRY_Y - 15, w: pitch - 5, h: 30 }); x += pitch }
      return out
    }
    let x = 64
    const pitch = Math.min(59.5, (this.w - 64 - 80) / MAJORS.length)
    for (let i = 0; i < MAJORS.length; i++) { out.push({ x, y: COUNTRY_Y - 11, w: pitch - 5, h: 22 }); x += pitch }
    return out
  }
  moreRect(): Rect {
    const r = this.countryRects(), l = r[r.length - 1]
    if (this.phone()) return { x: l.x + l.w + 5, y: COUNTRY_Y - 15, w: this.w - 10 - l.x - l.w - 5, h: 30 }
    return { x: l.x + l.w + 6, y: COUNTRY_Y - 11, w: 69, h: 22 }
  }
  names() { return [tw_('All'), tw_('High'), tw_('Medium'), tw_('Low')] }
  impactRects(): Rect[] {
    const g = measureCtx(), fm = cond(14, W.Bold), fc = cond(14, W.Medium)
    const out: Rect[] = []
    let x = 47
    this.names().forEach((n, i) => {
      let w = tw(g, n, fm) + 14
      if (this.counts[i] >= 0) w += tw(g, String(this.counts[i]), fc) + 4
      out.push(this.phone() ? { x, y: IMPACT_Y - 15, w: w + 4, h: 30 } : { x, y: IMPACT_Y - 11, w, h: 22 })
      x += this.phone() ? w + 8 : w + 4
    })
    return out
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#0f0a04'))
    fill(g, 0, 0, Wd, 1, M('#241d0d'))
    for (const y of [45, 77, 111, 145]) fill(g, 0, y, Wd, 1, M('#2a2114'))
    g.strokeStyle = M('#6a6355'); g.lineWidth = 1.3
    g.beginPath(); g.arc(22, SEARCH_TOP + 14.5, 4.2, 0, 7); g.stroke()
    g.beginPath(); g.moveTo(25.2, SEARCH_TOP + 17.7); g.lineTo(28.2, SEARCH_TOP + 20.7); g.stroke()
    const chevron = (r: Rect, left: boolean, hov: boolean) => {
      g.strokeStyle = hov ? M('#d8d2c0') : M('#6f6a60'); g.lineWidth = 1.3
      const cx = r.x + r.w / 2, cy = r.y + r.h / 2, s = left ? 1 : -1
      g.beginPath(); g.moveTo(cx + 2 * s, cy - 4); g.lineTo(cx - 2 * s, cy); g.lineTo(cx + 2 * s, cy + 4); g.stroke()
    }
    chevron(this.prevRect(), true, this.hover === 20)
    textAt(g, weekLabel(this.week), 35, WEEK_Y + 5, mono(13, W.Bold), M('#a39e94'))
    chevron(this.nextRect(), false, this.hover === 21)
    const lab = mono(8, W.Normal, 1)
    if (!this.phone()) textAt(g, tw_('COUNTRIES'), 10, COUNTRY_Y + 3, lab, M('#4a473d'))
    const cr = this.countryRects()
    const flags = cr[0].w >= 50
    cr.forEach((r, i) => {
      const on = this.countries.has(MAJORS[i])
      g.strokeStyle = on ? M('#3d3012') : M('#221d12'); g.lineWidth = 1
      g.fillStyle = this.hover === i ? (on ? M('#3a2c05') : M('#16110a')) : on ? M('#2a2003') : M('#0a0704')
      rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke()
      let tx = r.x + 6
      if (flags) {
        const img = flagImage(MAJORS[i], this.flags)
        if (img.complete && img.naturalWidth) { g.globalAlpha = on ? 1 : 90 / 255; g.drawImage(img, r.x + 5, r.y + r.h / 2 - 6.5, 20, 13); g.globalAlpha = 1 }
        tx = r.x + 29
      }
      textIn(g, MAJORS[i], tx, r.y, r.x + r.w - tx, r.h, cond(13, W.Bold), on ? M('#c4bca8') : M('#5b574d'))
    })
    const mr = this.moreRect()
    g.strokeStyle = M('#2a2418'); g.fillStyle = this.hover === 8 ? M('#16110a') : M('#0a0704'); g.lineWidth = 1
    rrect(g, mr.x + 0.5, mr.y + 0.5, mr.w - 1, mr.h - 1, 2); g.fill(); g.stroke()
    const my = mr.y + mr.h / 2
    g.strokeStyle = M('#6b675e')
    g.beginPath(); g.arc(mr.x + 11, my, 4.5, 0, 7); g.stroke()
    g.beginPath(); g.moveTo(mr.x + 6.5, my); g.lineTo(mr.x + 15.5, my); g.stroke()
    const extraOn = this.extra.filter((c) => this.countries.has(c)).length
    textAt(g, extraOn ? `+${extraOn}` : tw_('More...'), mr.x + 20, my + 5, cond(14, W.Medium), M('#6b675e'))
    g.beginPath(); g.moveTo(mr.x + mr.w - 14, my - 1.5); g.lineTo(mr.x + mr.w - 11, my + 1.5); g.lineTo(mr.x + mr.w - 8, my - 1.5); g.stroke()
    textAt(g, tw_('IMPACT'), 10, IMPACT_Y + 3, lab, M('#4a473d'))
    const ir = this.impactRects()
    this.names().forEach((n, i) => {
      const on = i === this.impact, r = ir[i]
      if (on) { g.fillStyle = M('#2c2924'); rrect(g, r.x, r.y, r.w, r.h, 3); g.fill() }
      else if (this.hover === 10 + i) { g.fillStyle = M('#15120c'); rrect(g, r.x, r.y, r.w, r.h, 3); g.fill() }
      const f = cond(14, on ? W.Bold : W.Medium)
      textAt(g, n, r.x + 7, r.y + r.h / 2 + 5, f, on ? M('#d6d3cb') : M('#676257'))
      if (this.counts[i] >= 0) textAt(g, String(this.counts[i]), r.x + 7 + tw(g, n, f) + 4, r.y + r.h / 2 + 5, cond(14, W.Medium), on ? M('#4e4b45') : M('#55514a'))
    })
    fill(g, 0, ROWS_TOP - 1, Wd, 1, M('#3b351a'))
    const c = cols(Wd)
    const hf = mono(9, W.Normal, c.narrow ? 0.3 : 1.2), hc = M('#6a665d')
    const hy = HEAD_TOP + 18
    textAt(g, tw_('TIME'), c.time, hy, hf, hc)
    if (!c.phone) textAt(g, tw_('CURRENCY'), c.flag, hy, hf, hc)
    textAt(g, tw_('EVENT'), c.phone ? c.name : c.name - 12, hy, hf, hc)
    textIn(g, tw_('ACTUAL'), c.actual - 100, HEAD_TOP, 100, HEAD_H + 5, hf, hc, 'right')
    textIn(g, tw_('FORECAST'), c.forecast - 100, HEAD_TOP, 100, HEAD_H + 5, hf, hc, 'right')
    if (c.previous > 0) textIn(g, tw_('PREVIOUS'), c.previous - 100, HEAD_TOP, 100, HEAD_H + 5, hf, hc, 'right')
    void rgba
  }
  mouseMove(x: number, y: number) {
    let h = -1
    this.countryRects().forEach((r, i) => { if (hit(r, x, y)) h = i })
    if (hit(this.moreRect(), x, y)) h = 8
    this.impactRects().forEach((r, i) => { if (hit(r, x, y)) h = 10 + i })
    if (hit(this.prevRect(), x, y)) h = 20
    if (hit(this.nextRect(), x, y)) h = 21
    if (h !== this.hover) { this.hover = h; this.update(); this.setCursor(h >= 0 ? 'pointer' : 'default') }
    if (h >= 0 && h < 8 && !this.connected) this.showTip(tw_('Filters apply once the calendar is connected')); else this.hideTip()
  }
  leave() { if (this.hover !== -1) { this.hover = -1; this.update() } }
  mousePress(x: number, y: number) {
    if (hit(this.prevRect(), x, y)) return this.onWeek(-1)
    if (hit(this.nextRect(), x, y)) return this.onWeek(1)
    const cr = this.countryRects()
    for (let i = 0; i < cr.length; i++)
      if (hit(cr[i], x, y)) { if (this.countries.has(MAJORS[i])) this.countries.delete(MAJORS[i]); else this.countries.add(MAJORS[i]); this.save(); this.update(); return this.onChanged() }
    const mr = this.moreRect()
    if (hit(mr, x, y)) return this.onMore(mr.x, mr.y + mr.h + 2)
    const ir = this.impactRects()
    for (let i = 0; i < ir.length; i++) if (hit(ir[i], x, y) && i !== this.impact) { this.impact = i; set('news.squawk.calImpact', i); this.update(); return this.onChanged() }
  }
}
