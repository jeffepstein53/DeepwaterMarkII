// "<COUNTRY> · RELEASE HISTORY" card painted inside the calendar table's inline expansion (Qt HistoryCard): latest
// value, avg / low / high of the visible range, BARS / LINE, 5Y / 10Y / 20Y / MAX, drag to zoom, double-click to reset.
// Not a widget: the table owns the geometry, forwards the mouse and repaints when a call returns true.
import { t } from '../../../core/i18n'
import { isDefault, onAccent, isDark, mix } from '../../../core/theme'
import { niceTicks } from '../../positioning/kit/draw'
import type { CalHistory } from '../../../api/calendar'
import { M, rgba, mono, cond, W, textIn, tw, fill, frame, elide, qday, numF, hit, type Rect } from '../kit/qt'

export const CARD_H = 473
export const enum Mode { Bars, Line }
export const enum Span { Y5, Y10, Y20, Max }
const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)
const fmtV = (v: number, unit: string, d = 1) => numF(v, d) + unit
const quarter = (iso: string) => Math.floor((+iso.slice(5, 7) - 1) / 3) + 1
const phoneCard = (c: Rect) => c.w < 520
interface Btn { r: Rect; id: number; text: string }

export class HistoryCard {
  s: CalHistory | null = null
  title = ''
  country = ''
  loaded = false
  mode = Mode.Bars
  span = Span.Y20
  zoomA = -1; zoomB = -1
  hover = -1
  dragFrom = -1; dragTo = -1
  hoverBtn = -1

  setLoading(title: string, country: string) {
    this.title = title; this.country = country; this.loaded = false; this.s = null
    this.hover = -1; this.zoomA = this.zoomB = -1; this.dragFrom = this.dragTo = -1
  }
  setSeries(s: CalHistory) {
    this.s = s; this.loaded = true; this.hover = -1; this.zoomA = this.zoomB = -1; this.dragFrom = this.dragTo = -1
    if (s.title) this.title = s.title
    if (s.country) this.country = s.country
  }
  setMode(m: Mode) { this.mode = m }
  setSpan(s: Span) { this.span = s; this.zoomA = this.zoomB = -1 }
  get dragging() { return this.dragFrom >= 0 }
  private vals() { return this.s?.values ?? [] }
  private dates() { return this.s?.dates ?? [] }
  plotRect(c: Rect): Rect { return phoneCard(c) ? { x: c.x + 11, y: c.y + 112, w: c.w - 23, h: 329 } : { x: c.x + 11, y: c.y + 59, w: c.w - 23, h: 382 } }
  barsRect(c: Rect): Rect { const p = this.plotRect(c); return { x: p.x + 25, y: p.y + 14, w: p.w - 25 - 67, h: p.h - 14 - 30 } }
  visible(): [number, number] {
    const n = this.vals().length
    let a = 0, b = n
    if (n === 0) return [a, b]
    if (this.zoomA >= 0 && this.zoomB > this.zoomA) return [Math.max(0, this.zoomA), Math.min(n, this.zoomB)]
    if (this.span === Span.Max) return [a, b]
    const years = this.span === Span.Y5 ? 5 : this.span === Span.Y10 ? 10 : 20
    const last = this.dates()[n - 1]
    const from = `${+last.slice(0, 4) - years}${last.slice(4, 10)}`
    while (a < n - 1 && this.dates()[a].slice(0, 10) <= from) a++
    return [a, b]
  }
  indexAt(c: Rect, x: number) {
    const [a, b] = this.visible()
    if (b <= a) return -1
    const r = this.barsRect(c)
    const pitch = r.w / (b - a)
    return Math.max(a, Math.min(b - 1, a + Math.floor((x - r.x) / pitch)))
  }
  buttons(g: CanvasRenderingContext2D, c: Rect): Btn[] {
    const out: Btn[] = []
    const phone = phoneCard(c)
    const y = c.y + (phone ? 78 : 22), h = phone ? 26 : 19
    let x = c.x + c.w - 12
    const bf = mono(10, W.Bold, 1.6)
    const spans: [number, string][] = [[Span.Max, tn('MAX')], [Span.Y20, tn('20Y')], [Span.Y10, tn('10Y')], [Span.Y5, tn('5Y')]]
    for (const [id, s] of spans) {
      const w = Math.max(s.length === 2 ? 29 : 37, tw(g, s, bf) + 12)
      x -= w; out.push({ r: { x, y, w, h }, id: 10 + id, text: s })
    }
    x -= 9
    const ln = tn('LINE'), bars = tn('BARS')
    const lw = Math.max(45, tw(g, ln, bf) + 12), bw = Math.max(45, tw(g, bars, bf) + 12)
    if (phone) { x = c.x + 11; out.push({ r: { x: x + bw, y, w: lw, h }, id: 1, text: ln }, { r: { x, y, w: bw, h }, id: 0, text: bars }); return out }
    x -= lw; out.push({ r: { x, y, w: lw, h }, id: 1, text: ln })
    x -= bw; out.push({ r: { x, y, w: bw, h }, id: 0, text: bars })
    return out
  }
  wantsPointer(g: CanvasRenderingContext2D, c: Rect, x: number, y: number) { return this.buttons(g, c).some((b) => hit(b.r, x, y)) }
  private dl(i: number) {
    const d = this.dates()[i]
    return this.s?.quarterly ? tn('Q%1 %2', quarter(d), +d.slice(0, 4)) : qday(d, 'MMM yyyy')
  }

  paint(g: CanvasRenderingContext2D, c: Rect) {
    g.save()
    fill(g, c.x, c.y, c.w, c.h, M('#050402'))
    frame(g, c.x, c.y, c.w, c.h, M('#272218'))
    const glow = g.createLinearGradient(0, c.y, 0, c.y + 60)
    glow.addColorStop(0, rgba(24, 18, 4, 90)); glow.addColorStop(1, rgba(0, 0, 0, 0))
    g.fillStyle = glow; g.fillRect(c.x + 1, c.y + 1, c.w - 2, 59)
    const country = this.country.toUpperCase()
    const hf = mono(10, W.Bold, 2.4)
    const head = tn('%1 · RELEASE HISTORY', country)
    textIn(g, head, c.x + 11, c.y + 10, 400, 16, hf, M('#cfc496'))
    textIn(g, this.title, c.x + 11, c.y + 28, 200, 20, cond(16, W.Bold), M('#fefdf8'))
    const phone = phoneCard(c)
    const lx = phone ? c.x + 11 : c.x + Math.max(216, 11 + tw(g, head, hf) + 22)
    const vals = this.vals(), dates = this.dates(), s = this.s
    const btns = this.buttons(g, c)
    if (s && vals.length) {
      const last = dates[dates.length - 1]
      const when = s.quarterly ? tn('Q%1 %2', quarter(last), +last.slice(0, 4)) : s.recorded ? qday(last, 'dd MMM yyyy').toUpperCase() : qday(last, 'MMM yyyy').toUpperCase()
      const dec = s.unit === 'K' ? 0 : 1
      const lf = mono(9, W.Normal, 2.4)
      if (phone) {
        const lt = tn('LATEST · %1', when)
        if (c.x + 11 + tw(g, head, hf) + 16 + tw(g, lt, lf) < c.x + c.w - 12) textIn(g, lt, c.x + c.w - 312, c.y + 12, 300, 14, lf, M('#4f4d49'), 'right')
        textIn(g, fmtV(vals[vals.length - 1], s.unit, dec), c.x + c.w - 152, c.y + 27, 140, 26, mono(20, W.Bold), M('#fefdf8'), 'right')
      } else {
        textIn(g, tn('LATEST · %1', when), lx, c.y + 12, 200, 14, lf, M('#4f4d49'))
        textIn(g, fmtV(vals[vals.length - 1], s.unit, dec), lx, c.y + 27, 140, 26, mono(20, W.Bold), M('#fefdf8'))
      }
      const [a, b] = this.visible()
      let sum = 0, lo = a, hi = a
      for (let i = a; i < b; i++) { sum += vals[i]; if (vals[i] < vals[lo]) lo = i; if (vals[i] > vals[hi]) hi = i }
      if (b > a) {
        const f = mono(12), fb = mono(12, W.Bold)
        let x = phone ? lx : lx + 141
        const y = c.y + (phone ? 54 : 23), h = 18
        const limit = phone ? c.x + c.w - 12 : btns[btns.length - 1].r.x - 12
        let full = false
        const put = (s2: string, col: string, bold: boolean, gap = 6) => {
          const ff = bold ? fb : f
          if (full || x + tw(g, s2, ff) > limit) { full = true; return }
          textIn(g, s2, x, y, 300, h, ff, col)
          x += tw(g, s2, ff) + gap
        }
        put(tn('avg'), M('#a9a7a0'), false); put(fmtV(sum / (b - a), s.unit, dec), M('#fefdf8'), true, 14)
        put(tn('low'), M('#a9a7a0'), false); put(fmtV(vals[lo], s.unit, dec), M('#c89c9c'), true); put(this.dl(lo), M('#53514d'), false, 14)
        put(tn('high'), M('#a9a7a0'), false); put(fmtV(vals[hi], s.unit, dec), M('#8bc6cd'), true); put(this.dl(hi), M('#53514d'), false)
      }
    }
    for (const bt of btns) {
      const on = bt.id < 10 ? bt.id === this.mode : bt.id - 10 === this.span && this.zoomA < 0
      fill(g, bt.r.x, bt.r.y, bt.r.w, bt.r.h, on ? M('#fdd913') : this.hoverBtn === bt.id ? M('#2a2408') : M('#120f04'))
      if (!on) frame(g, bt.r.x, bt.r.y, bt.r.w, bt.r.h, M('#2b2614'))
      textIn(g, bt.text, bt.r.x, bt.r.y, bt.r.w, bt.r.h, mono(10, W.Bold, 1.6), on ? (isDefault() ? M('#1a1502') : onAccent()) : M('#8f8b7a'), 'center')
    }
    const pr = this.plotRect(c), br = this.barsRect(c)
    frame(g, pr.x, pr.y, pr.w, pr.h, M('#1c1b12'))
    const [a, b] = this.visible()
    if (!this.loaded || !vals.length) {
      const msg = !this.loaded ? tn('Loading release history…') : s?.error ?? ''
      textIn(g, msg, pr.x + 40, pr.y, pr.w - 80, pr.h, mono(11, W.Normal, 1), M('#6b685f'), 'center')
      g.restore(); return
    }
    let lo = 0, hi = 0
    for (let i = a; i < b; i++) { lo = Math.min(lo, vals[i]); hi = Math.max(hi, vals[i]) }
    if (hi - lo < 1e-9) hi = lo + 1
    const ticks = niceTicks(lo, hi, 6)
    if (ticks.length) { lo = Math.min(lo, ticks[0]); hi = Math.max(hi, ticks[ticks.length - 1]) }
    const step = ticks.length > 1 ? ticks[1] - ticks[0] : hi - lo
    if (ticks.length && ticks[0] > lo + 1e-9) { ticks.unshift(ticks[0] - step); lo = ticks[0] }
    if (ticks.length && ticks[ticks.length - 1] < hi - 1e-9) { ticks.push(ticks[ticks.length - 1] + step); hi = ticks[ticks.length - 1] }
    const Y = (v: number) => br.y + br.h - ((v - lo) / (hi - lo)) * br.h
    const dec = step < 0.1 ? 2 : step < 1 ? 1 : 0
    g.lineWidth = 1
    for (const tk of ticks) {
      const y = Math.round(Y(tk)) + 0.5
      g.strokeStyle = Math.abs(tk) < 1e-9 ? M('#5e583f') : M('#100e0a')
      g.beginPath(); g.moveTo(pr.x + 1, y); g.lineTo(br.x + br.w + 4, y); g.stroke()
      textIn(g, fmtV(tk, s!.unit, dec), c.x + c.w - 69, y - 9, 60, 18, mono(11), M('#94938f'))
    }
    const n = b - a
    const pitch = br.w / Math.max(1, n)
    const bw = Math.max(1, Math.min(pitch - (pitch > 3 ? 1.4 : 0.4), 14))
    if (this.hover >= a && this.hover < b) {
      const x = br.x + (this.hover - a + 0.5) * pitch
      fill(g, x - Math.max(4, pitch / 2 + 1), br.y - 6, Math.max(8, pitch + 2), br.h + 12, M('#25200d'))
    }
    if (this.dragFrom >= 0 && this.dragTo >= 0 && this.dragTo !== this.dragFrom) {
      const s0 = Math.min(this.dragFrom, this.dragTo), e0 = Math.max(this.dragFrom, this.dragTo)
      fill(g, br.x + (s0 - a) * pitch, br.y - 6, (e0 - s0 + 1) * pitch, br.h + 12, rgba(253, 217, 19, 34))
    }
    const zeroY = Y(0)
    if (this.mode === Mode.Bars) {
      for (let i = a; i < b; i++) {
        const v = vals[i]
        const x = br.x + (i - a + 0.5) * pitch - bw / 2
        const y = Y(v)
        const top = Math.min(y, zeroY), hh = Math.max(1, Math.abs(zeroY - y))
        if (i === this.hover) fill(g, x, top, bw, hh, M('#ffe585'))
        else if (v < 0) fill(g, x, top, bw, hh, M('#a5a9aa'))
        else {
          const gb = g.createLinearGradient(0, top, 0, top + hh)
          gb.addColorStop(0, M('#ead16e')); gb.addColorStop(1, mix(M('#8d7d31'), M('#ead16e'), 0.35))
          g.fillStyle = gb; g.fillRect(x, top, bw, hh)
        }
      }
    } else {
      g.beginPath()
      for (let i = a; i < b; i++) { const px = br.x + (i - a + 0.5) * pitch, py = Y(vals[i]); if (i === a) g.moveTo(px, py); else g.lineTo(px, py) }
      g.save()
      g.lineTo(br.x + (b - 1 - a + 0.5) * pitch, zeroY); g.lineTo(br.x + 0.5 * pitch, zeroY); g.closePath()
      const ag = g.createLinearGradient(0, br.y, 0, zeroY)
      ag.addColorStop(0, rgba(234, 209, 110, 90)); ag.addColorStop(1, rgba(234, 209, 110, 0))
      g.fillStyle = ag; g.fill()
      g.restore()
      g.beginPath()
      for (let i = a; i < b; i++) { const px = br.x + (i - a + 0.5) * pitch, py = Y(vals[i]); if (i === a) g.moveTo(px, py); else g.lineTo(px, py) }
      g.strokeStyle = M('#ead16e'); g.lineWidth = 1.6; g.lineJoin = 'round'; g.stroke()
      if (this.hover >= a && this.hover < b) {
        g.fillStyle = M('#ffe585'); g.beginPath(); g.arc(br.x + (this.hover - a + 0.5) * pitch, Y(vals[this.hover]), 3.5, 0, 7); g.fill()
      }
    }
    const every = Math.max(1, Math.ceil(64 / pitch))
    for (let i = a; i < b; i += every) {
      const x = br.x + (i - a + 0.5) * pitch
      const d = dates[i]
      const lab = s!.quarterly ? tn('Q%1 %2', quarter(d), String(+d.slice(0, 4) % 100).padStart(2, '0')) : qday(d, 'MMM yy')
      if (x + 30 > br.x + br.w + 30) break
      textIn(g, lab, x - 34, br.y + br.h + 8, 68, 16, mono(11), M('#969692'), 'center')
    }
    const da = dates[a], db = dates[b - 1]
    const fromTo = s!.quarterly ? tn('Q%1 %2 ⟶ Q%3 %4', quarter(da), +da.slice(0, 4), quarter(db), +db.slice(0, 4))
      : qday(da, 'MMM yyyy').toUpperCase() + ' ⟶ ' + qday(db, 'MMM yyyy').toUpperCase()
    const ff = mono(9, W.Normal, 1.8)
    const foot = (s!.recorded ? tn('%1 RELEASES · %2 · %3', n, fromTo, tn(s!.source).toUpperCase())
      : s!.quarterly ? tn('%1 QUARTERS · %2 · %3', n, fromTo, tn(s!.source).toUpperCase()) : tn('%1 MONTHS · %2 · %3', n, fromTo, tn(s!.source).toUpperCase()))
    if (phone) textIn(g, elide(g, foot, ff, c.w - 22), c.x + 11, c.y + 447, c.w - 22, 14, ff, M('#524f44'))
    else {
      textIn(g, elide(g, foot, ff, c.w * 0.7), c.x + 11, c.y + 447, c.w * 0.7, 14, ff, M('#524f44'))
      textIn(g, this.zoomA >= 0 ? tn('DOUBLE-CLICK TO RESET ZOOM') : tn('DRAG ON THE CHART TO ZOOM'), c.x + c.w - 400, c.y + 447, 389, 14, ff, M('#524f44'), 'right')
    }
    if (this.hover >= a && this.hover < b && this.dragFrom < 0) {
      const x = br.x + (this.hover - a + 0.5) * pitch
      const y = Y(vals[this.hover])
      const hd = dates[this.hover]
      const d = s!.quarterly ? tn('Q%1 %2', quarter(hd), +hd.slice(0, 4)) : qday(hd, 'dd MMM yyyy')
      const v = numF(vals[this.hover], s!.unit === 'K' ? 0 : 3) + s!.unit
      const f1 = mono(11), f2 = mono(11, W.Bold)
      const w = Math.max(tw(g, d, f1), tw(g, '■ ' + this.title + ' ' + v, f2)) + 26
      let bx = x + 24, by = Math.min(y, zeroY) - 82
      if (bx + w > br.x + br.w) bx = x - 24 - w
      if (by < br.y) by = br.y
      fill(g, bx, by, w, 56, M('#0d0802'))
      frame(g, bx, by, w, 56, M('#5f5123'))
      textIn(g, d, bx + 12, by + 9, w, 16, f1, M('#a3a3a1'))
      fill(g, bx + 12, by + 33, 7, 7, M('#fdd913'))
      textIn(g, this.title + '  ' + v, bx + 25, by + 28, w, 16, f2, M('#fefdf8'))
    }
    void isDark
    g.restore()
  }

  mouseMove(g: CanvasRenderingContext2D, c: Rect, x: number, y: number): boolean {
    let hb = -1
    for (const b of this.buttons(g, c)) if (hit(b.r, x, y)) hb = b.id
    let ch = hb !== this.hoverBtn
    this.hoverBtn = hb
    const br = this.barsRect(c)
    let h = -1
    if (this.vals().length && x >= br.x && x < br.x + br.w && y >= br.y - 8 && y < br.y + br.h + 8) h = this.indexAt(c, x)
    if (this.dragFrom >= 0) { const tt = this.indexAt(c, x); if (tt !== this.dragTo) { this.dragTo = tt; ch = true } }
    if (h !== this.hover) { this.hover = h; ch = true }
    return ch
  }
  mousePress(g: CanvasRenderingContext2D, c: Rect, x: number, y: number): boolean {
    for (const b of this.buttons(g, c))
      if (hit(b.r, x, y)) {
        if (b.id < 10) this.mode = b.id; else { this.span = b.id - 10; this.zoomA = this.zoomB = -1 }
        this.hover = -1; return true
      }
    const br = this.barsRect(c)
    if (this.vals().length && x >= br.x && x < br.x + br.w && y >= br.y - 8 && y < br.y + br.h + 8) { this.dragFrom = this.dragTo = this.indexAt(c, x); return true }
    return false
  }
  mouseRelease(c: Rect, x: number): boolean {
    if (this.dragFrom < 0) return false
    const to = this.indexAt(c, x)
    const s = Math.min(this.dragFrom, to), e = Math.max(this.dragFrom, to)
    if (e - s >= 3) { this.zoomA = s; this.zoomB = e + 1 }
    this.dragFrom = this.dragTo = -1
    return true
  }
  dblClick(c: Rect, x: number, y: number): boolean {
    if (!hit(this.barsRect(c), x, y) || this.zoomA < 0) return false
    this.zoomA = this.zoomB = -1; return true
  }
  leave(): boolean { const ch = this.hover >= 0 || this.hoverBtn >= 0; this.hover = -1; this.hoverBtn = -1; return ch }
  hoverFraction(f: number) { const [a, b] = this.visible(); if (b > a) this.hover = a + Math.max(0, Math.min(Math.floor(f * (b - a)), b - a - 1)) }
}
