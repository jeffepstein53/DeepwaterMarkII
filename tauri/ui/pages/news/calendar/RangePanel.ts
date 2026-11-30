// Right-hand detail panel of News › Calendar (Qt RangePanel): economists' range, banks' own forecasts, consensus /
// range / previous / actual boxes, legend and sources (links). Opened from a value cell of the table.
import { t } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import type { CalEvent, CalValue } from '../../../api/calendar'
import { Painted } from '../kit/painted'
import { M, mono, W, textIn, tw, fill, line, dot, rrect, elide, wrapLines, qdate, hit, type Rect } from '../kit/qt'
import { has, num, scaled } from './Table'

const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)
interface Link { r: Rect; url: string; full: string }

export class RangePanel extends Painted {
  e: CalEvent | null = null
  hoverLink = -1
  hoverClose = false
  pin = false
  offY = 0
  contentH = 0
  links: Link[] = []
  onClose: () => void = () => {}
  // a finger drags the panel (Qt: when ui::touch::enabled(), past 8 px; no glide), a tap still opens a link or closes
  fingerScroller() {
    return { get: () => this.offY, max: () => Math.max(0, this.contentH - this.h), kinetic: false, slop: 8,
      set: (v: number) => { if (v !== this.offY) { this.offY = v; this.update() } } }
  }
  setEvent(e: CalEvent) { this.e = e; this.hoverLink = -1; this.update() }
  closeHit(): Rect { return this.w < 520 ? { x: 0, y: 0, w: 48, h: 34 } : { x: 12, y: 4, w: 22, h: 20 } }

  paint(g: CanvasRenderingContext2D, Wd: number, Hh: number) {
    const R = Wd - 17
    fill(g, 0, 0, Wd, Hh, M('#0a0905'))
    fill(g, 0, 0, 1, Hh, M('#242017'))
    this.links = []
    const e = this.e
    if (!e) return
    g.translate(0, -this.offY)
    g.strokeStyle = this.hoverClose ? M('#cfc392') : M('#5b5a54'); g.lineWidth = 1.3
    line(g, 19, 10, 27, 18); line(g, 27, 10, 19, 18)
    const day = e.allDay ? qdate(e.time, 'ddd d MMM', 'America/New_York') : qdate(e.time, 'ddd d MMM')
    textIn(g, day + (e.allDay ? '' : ', ' + qdate(e.time, 'HH:mm')), 40, 4, Wd - 60, 20, mono(12), M('#817f77'))
    fill(g, 0, 33, Wd, 1, M('#191711'))
    const vals: number[] = []
    for (const v of [e.low, e.high, e.previous, e.forecast, e.actual]) if (num(v)) vals.push(scaled(v))
    for (const b of e.banks) if (num(b.value)) vals.push(scaled(b.value))
    let lo = 0, hi = 1
    const range = e.hasRange
    if (range) { lo = scaled(e.low); hi = scaled(e.high) }
    else if (vals.length) { lo = Math.min(...vals); hi = Math.max(...vals) }
    if (hi - lo < 1e-12) { const d = Math.max(Math.abs(lo) * 0.1, 0.1); lo -= d; hi += d }
    const bx0 = 176, bx1 = Math.max(bx0 + 60, Wd - 102), tx0 = 152, tx1 = bx1 + 26
    const X = (v: number) => Math.max(tx0 + 1, Math.min(tx1 - 1, bx0 + ((v - lo) / (hi - lo)) * (bx1 - bx0)))
    const txt = (v: CalValue) => (has(v) ? v.text : '—')
    const lab = mono(11, W.Bold, 2.2)
    textIn(g, tn("ECONOMISTS' RANGE"), 17, 51, 300, 20, lab, M('#e1d6a5'))
    textIn(g, range ? e.low.text + ' → ' + e.high.text : '—', R - 220, 50, 220, 22, mono(14, W.Bold), M('#fdfcf9'), 'right')
    g.fillStyle = M('#21201a'); rrect(g, tx0, 90, tx1 - tx0, 4, 2); g.fill()
    if (range) {
      const gr = g.createLinearGradient(bx0, 0, bx1, 0)
      gr.addColorStop(0, M('#c46757')); gr.addColorStop(0.25, M('#ce9239')); gr.addColorStop(0.5, M('#d8af1c')); gr.addColorStop(0.75, M('#89ae6c')); gr.addColorStop(1, M('#22a5b2'))
      g.fillStyle = gr; rrect(g, bx0, 87, bx1 - bx0, 10, 5); g.fill()
    }
    const marker = (v: number, c: string, dashed: boolean, y0: number, y1: number) => {
      const x = Math.round(X(v))
      g.strokeStyle = c
      if (dashed) { g.lineWidth = 1.2; g.setLineDash([3.6, 2.4]) } else { g.lineWidth = 2; g.setLineDash([]) }
      g.lineCap = 'butt'
      line(g, x, y0, x, y1)
      g.setLineDash([])
    }
    if (num(e.previous)) marker(scaled(e.previous), M('#a3a19b'), true, 78, 108)
    if (num(e.actual)) marker(scaled(e.actual), M('#fdfcf9'), false, 78, 108)
    if (num(e.forecast)) marker(scaled(e.forecast), M('#eedd9b'), false, 78, 108)
    if (range) {
      textIn(g, tn('low %1', e.low.text), bx0 + 3, 112, 120, 16, mono(10), M('#52514a'))
      textIn(g, tn('high %1', e.high.text), bx1 - 120, 112, 120, 16, mono(10), M('#52514a'), 'right')
    } else textIn(g, vals.length ? tn("no economists' survey range published for free") : tn('no figures for this release'), 17, 112, Wd - 34, 16, mono(10), M('#52514a'))
    if (has(e.actual)) {
      const f = mono(10, W.Bold), s = tn('actual %1', e.actual.text), w = tw(g, s, f)
      const cx = Math.max(17 + w / 2, Math.min(R - w / 2, X(scaled(e.actual))))
      fill(g, cx - w / 2 - 3, 112, w + 6, 16, M('#0a0905'))
      textIn(g, s, cx - w / 2 - 3, 112, w + 6, 16, f, M('#fdfcf9'), 'center')
    }
    textIn(g, tn("BANKS' OWN FORECASTS"), 17, 137, 300, 20, lab, M('#e1d6a5'))
    let y = 163
    if (!e.banks.length) { textIn(g, tn('No bank forecast found for this release'), 17, y, Wd - 34, 22, mono(11), M('#52514a')); y += 30 }
    for (const b of e.banks) {
      textIn(g, b.bank, 10, y, 132, 22, mono(13), M('#d7d6d2'), 'right')
      fill(g, tx0, y, tx1 - tx0, 22, M('#15140d'))
      if (num(b.value)) {
        const gr = g.createLinearGradient(tx0, 0, X(scaled(b.value)), 0)
        gr.addColorStop(0, M('#484010')); gr.addColorStop(1, M('#cfb210'))
        g.fillStyle = gr; g.fillRect(tx0, y, X(scaled(b.value)) - tx0, 22)
      }
      if (num(e.previous)) marker(scaled(e.previous), M('#8d8a6f'), true, y, y + 22)
      if (num(e.actual)) marker(scaled(e.actual), M('#fdfcf9'), false, y, y + 22)
      const above = num(b.value) && num(e.forecast) && scaled(b.value) > scaled(e.forecast)
      const below = num(b.value) && num(e.forecast) && scaled(b.value) < scaled(e.forecast)
      textIn(g, has(b.value) ? b.value.text : '—', R - 80, y, 80, 22, mono(14, W.Bold), above ? M('#8fccd6') : below ? M('#f69a96') : M('#eedf9f'), 'right')
      y += 30
    }
    y = Math.max(y + 6, 199)
    const bw = (Wd - 34 - 9) / 2
    const boxes: [string, string, string][] = [[tn('CONSENSUS'), txt(e.forecast), M('#eee0a9')], [tn('RANGE'), range ? e.low.text + ' - ' + e.high.text : '—', M('#fdfcf9')],
      [tn('PREVIOUS'), txt(e.previous), M('#a2a29c')], [tn('ACTUAL'), txt(e.actual), M('#fdfcf9')]]
    boxes.forEach(([l, v, c], i) => {
      const rx = 17 + (i % 2) * (bw + 9), ry = y + Math.floor(i / 2) * 61
      fill(g, rx, ry, bw, 53, M('#080605'))
      g.strokeStyle = M('#1a1a17'); g.lineWidth = 1; g.strokeRect(rx + 0.5, ry + 0.5, bw - 1, 52)
      textIn(g, l, rx + 10, ry + 7, bw, 14, mono(9, W.Normal, 2.2), M('#50514a'))
      textIn(g, v, rx + 10, ry + 24, bw - 14, 22, mono(14, W.Bold), v === '—' ? M('#52514a') : c)
    })
    y += 61 + 53 + 8
    {
      const f = mono(Wd < 440 ? 10 : 11)
      let x = 17
      const ly = y + 10
      const item = (s: string, glyph: (gx: number) => void, gw: number) => { glyph(x); x += gw; textIn(g, s, x, ly - 8, 400, 16, f, M('#807e77')); x += tw(g, s, f) + (Wd < 440 ? 6 : 9) }
      item(tn('consensus'), (gx) => fill(g, gx, ly - 6, 2.5, 12, M('#fbeaaa')), 6)
      item(tn('previous'), (gx) => { g.strokeStyle = M('#91908d'); g.lineWidth = 1; g.setLineDash([2, 2]); line(g, gx + 1, ly - 6, gx + 1, ly + 6); g.setLineDash([]) }, 5)
      item(tn('actual'), (gx) => fill(g, gx, ly - 6, 2.5, 12, M('#fdfcf9')), 6)
      item(tn('below ·'), (gx) => dot(g, gx + 3, ly, 3, M('#f69a96')), 9)
      item(tn('above consensus'), (gx) => dot(g, gx + 3, ly, 3, M('#8fccd6')), 9)
    }
    y += 30
    fill(g, 17, y, Wd - 34, 1, M('#191711'))
    y += 12
    textIn(g, tn('SOURCES'), 17, y, 200, 16, mono(10, W.Normal, 2.2), M('#5b5a54'))
    y += 22
    const sf = mono(12)
    const source = (s: string, url: string, right: string) => {
      const idx = this.links.length
      const hov = idx === this.hoverLink && !!url
      let x = 17
      g.strokeStyle = hov ? M('#cfc392') : M('#807e77'); g.lineWidth = 1
      g.strokeRect(x + 0.5, y + 6.5, 7, 7); line(g, x + 4, y + 9.5, x + 9, y + 4.5)
      x += 14
      const maxW = R - x - (right ? 60 : 0)
      const el = elide(g, s, sf, maxW)
      textIn(g, el, x, y, maxW, 20, sf, hov ? M('#cfc392') : M('#807e77'))
      if (right) textIn(g, right, R - 60, y, 60, 20, sf, M('#54534d'), 'right')
      this.links.push({ r: { x: 17, y, w: R - 17, h: 20 }, url, full: el !== s ? s : '' })
      y += 20
    }
    if (has(e.forecast) || has(e.previous)) source(tn('ForexFactory weekly calendar · %1: %2 — consensus & previous', e.currency, e.title), 'https://www.forexfactory.com/calendar', '')
    if (has(e.actual))
      source(tn('Actual · %1 · %2recorded %3', e.actualSourceText, e.actualDetail ? e.actualDetailText + ' · ' : '', e.actualAt ? qdate(e.actualAt, 'd MMM HH:mm') : ''),
        e.actualSource.startsWith('Myfxbook') ? 'https://www.myfxbook.com/forex-economic-calendar' : '', '')
    for (const s of [e.alsoText, e.otherText, e.revisedText]) if (s) source(s, '', '')
    for (const b of e.banks) source(b.bank + ' — ' + b.source, b.url, b.published ? qdate(b.published, 'd MMM') : '')
    if (!range) {
      y += 8
      const f = mono(10)
      wrapLines(g, tn("Economists' minimum and maximum come from paid consensus surveys (Econoday, Bloomberg, Reuters). No free source publishes them, so the range stays empty."), f, R - 17)
        .slice(0, 4).forEach((l, i) => textIn(g, l, 17, y + i * 16, R - 17, 16, f, M('#52514a')))
      y += 64
    }
    this.contentH = y + 12
    const maxOff = Math.max(0, this.contentH - Hh)
    if (this.offY > maxOff) { this.offY = maxOff; this.update() }
  }
  wheel(dy: number) {
    const maxOff = Math.max(0, this.contentH - this.h)
    const n = Math.max(0, Math.min(maxOff, this.offY + dy * 0.6))
    if (n !== this.offY) { this.offY = n; this.update() }
    return true
  }
  updateHover(vx: number, vy: number) {
    const y = vy + this.offY
    let h = -1, tip = ''
    this.links.forEach((l, i) => { if (hit(l.r, vx, y)) { if (l.url) h = i; if (l.full) tip = l.full } })
    if (tip) this.showTip(tip); else this.hideTip()
    const hc = hit(this.closeHit(), vx, y)
    this.setCursor(h >= 0 || hc ? 'pointer' : 'default')
    if (h !== this.hoverLink || hc !== this.hoverClose) { this.hoverLink = h; this.hoverClose = hc; this.update() }
  }
  hoverAt(x: number, y: number) { this.pin = true; this.updateHover(x, y) }
  mouseMove(x: number, y: number) { this.pin = false; this.updateHover(x, y) }
  mousePress(x: number, y: number) {
    this.updateHover(x, y)
    if (this.hoverClose) { this.onClose(); return }
    if (this.hoverLink >= 0) openWebLink(this.links[this.hoverLink].url)
  }
  leave() { if (this.pin) return; this.hoverLink = -1; this.hoverClose = false; this.update() }
}
