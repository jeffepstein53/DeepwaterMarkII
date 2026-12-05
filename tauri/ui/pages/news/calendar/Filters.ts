// Top of News › Calendar (Qt CalendarFilters): search box frame (the <input> sits over it), week navigator, COUNTRIES
// chips (+ More… menu), IMPACT toggles (High, Medium, Low: each shown or hidden on its own, so they combine; one at
// least stays on). Short windows: IMPACT beside the week; phones: chips wrap on full-width rows.
import { t, lang } from '../../../core/i18n'
import { get, set } from '../../../core/settings'
import { flagImage } from '../../../kit/Flag'
import { Painted } from '../kit/painted'
import { M, mono, cond, W, textIn, tw, fill, frame, line, hit, measureCtx, qday, addDays, type Rect } from '../kit/qt'

export const MAJORS = ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD']
export const HEIGHT = 143, COMPACT_HEIGHT = 109
const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)

/** "Nov 8 - Nov 14, 2026" / "8 nov. - 14 nov. 2026" */
export function weekText(w: string): string {
  if (!w) return ''
  if (lang() === 'fr') return qday(w, 'd MMM') + ' - ' + qday(addDays(w, 6), 'd MMM yyyy')
  return qday(w, 'MMM d') + ' - ' + qday(addDays(w, 6), 'MMM d, yyyy')
}
interface Hit { r: Rect; kind: number; id: string }

/** `news.calendar.impacts` ([1, 2, 3]: every level); before it, `news.calendar.impact` held one choice (0 all, or a level). */
function savedLevels(): number[] {
  const v = get<number[] | null>('news.calendar.impacts', null)
  const l = Array.isArray(v) ? v.filter((k) => k === 1 || k === 2 || k === 3) : []
  if (l.length) return l
  const old = get<number>('news.calendar.impact', 0)
  return old >= 1 && old <= 3 ? [old] : [1, 2, 3]
}   // kind: 0 prev, 1 next, 2 chip, 3 more, 4 impact

export class Filters extends Painted {
  week = ''
  off = new Set<string>(get<string[]>('news.calendar.countriesOff', []))
  others: string[] = []
  counts = [0, 0, 0, 0]
  /** The impact levels shown: 1 high, 2 medium, 3 low. */
  levels = new Set<number>(savedLevels())
  hover = -1
  compact = false
  phone = false
  onChanged: () => void = () => {}
  onWeekStep: (d: number) => void = () => {}
  onMore: (x: number, y: number) => void = () => {}
  flagsLoaded = () => this.update()

  /** Whether events of impact level k (1 high, 2 medium, 3 low) are shown. */
  shows(k: number) { return this.levels.has(k) }
  accepts(ccy: string) { return MAJORS.includes(ccy) ? !this.off.has(ccy) : !this.off.has('OTHER:' + ccy) }
  height() { return this.phone ? this.phoneHeight(this.w) : this.compact ? COMPACT_HEIGHT : HEIGHT }
  save() { set('news.calendar.countriesOff', [...this.off]) }
  toggleOther(o: string, on: boolean) { if (on) this.off.delete('OTHER:' + o); else this.off.add('OTHER:' + o); this.save(); this.update(); this.onChanged() }
  names() { return ['', tn('High'), tn('Medium'), tn('Low')] }   // by level (1 high … 3 low)
  phoneHeight(w: number) { const hs = this.phoneHits(w); return Math.round(hs[hs.length - 1].r.y + hs[hs.length - 1].r.h) + 7 }
  private phoneHits(Wd: number): Hit[] {
    const g = measureCtx()
    const out: Hit[] = []
    const twk = tw(g, weekText(this.week), mono(13, W.DemiBold))
    out.push({ r: { x: 3, y: 43, w: 36, h: 32 }, kind: 0, id: '' }, { r: { x: 36 + twk + 13 - 18, y: 43, w: 36, h: 32 }, kind: 1, id: '' })
    const cf = cond(12, W.Bold)
    let x = 10, y = 81
    const place = (w: number): Rect => { if (x > 10 && x + w > Wd - 10) { x = 10; y += 36 } const r = { x, y, w, h: 30 }; x += w + 6; return r }
    for (const c of MAJORS) out.push({ r: place(5 + 21 + 4 + tw(g, c, cf) + 9), kind: 2, id: c })
    out.push({ r: place(80), kind: 3, id: '' })
    const iy = y + 30 + 9
    x = 48
    const sf = cond(13, W.Medium)
    const n = this.names()
    for (let i = 1; i < 4; i++) {
      const w = tw(g, n[i], sf) + tw(g, String(this.counts[i]), sf) + 4 + 18
      out.push({ r: { x, y: iy, w, h: 30 }, kind: 4, id: String(i) })
      x += w + 4   // lit ones side by side stay apart
    }
    return out
  }
  impactX() {
    if (!this.compact) return 10
    return 36 + tw(measureCtx(), weekText(this.week), mono(13, W.DemiBold)) + 4 + 18 + 34
  }
  impactY() { return this.compact ? 49 : 116 }
  hits(): Hit[] {
    if (this.phone) return this.phoneHits(this.w)
    const g = measureCtx()
    const out: Hit[] = []
    const twk = tw(g, weekText(this.week), mono(13, W.DemiBold))
    out.push({ r: { x: 12, y: 49, w: 18, h: 20 }, kind: 0, id: '' }, { r: { x: 36 + twk + 4, y: 49, w: 18, h: 20 }, kind: 1, id: '' })
    let x = 65
    const cf = cond(12, W.Bold)
    for (const c of MAJORS) { const w = 5 + 21 + 4 + tw(g, c, cf) + 7; out.push({ r: { x, y: 81, w, h: 22 }, kind: 2, id: c }); x += w + 6 }
    out.push({ r: { x, y: 81, w: 80, h: 22 }, kind: 3, id: '' })
    x = this.impactX() + 38
    const sf = cond(13, W.Medium)
    const n = this.names()
    for (let i = 1; i < 4; i++) {
      const w = tw(g, n[i], sf) + tw(g, String(this.counts[i]), sf) + 4 + 14
      out.push({ r: { x, y: this.impactY(), w, h: 20 }, kind: 4, id: String(i) })
      x += w + 4
    }
    return out
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#0f0a02'))
    fill(g, 9, 7, Wd - 19, 29, M('#150d06'))
    g.strokeStyle = M('#342e22'); g.lineWidth = 1; g.strokeRect(9.5, 7.5, Wd - 20, 28)
    g.strokeStyle = M('#5e5a50'); g.lineWidth = 1.3
    g.beginPath(); g.arc(23, 20.5, 4.2, 0, 7); g.stroke(); line(g, 26, 23.5, 29, 26.5)
    const hs = this.hits()
    if (this.phone) {
      fill(g, 0, 43, Wd, 1, M('#2d281b')); fill(g, 0, 75, Wd, 1, M('#2d281b'))
      const ih = hs.find((h) => h.kind === 4)
      if (ih) fill(g, 0, ih.r.y - 5, Wd, 1, M('#2d281b'))
    } else for (const y of [43, 75, 109]) if (y < H) fill(g, 0, y, Wd, 1, M('#2d281b'))
    textIn(g, weekText(this.week), 36, 49, 400, 20, mono(13, W.DemiBold), M('#b8b3aa'))
    for (let i = 0; i < 2; i++) {
      const r = hs[i].r, cx = r.x + r.w / 2, cy = r.y + r.h / 2
      g.strokeStyle = this.hover === i ? M('#e8d491') : M('#76766e'); g.lineWidth = 1.3
      const d = i === 0 ? 1 : -1
      g.beginPath(); g.moveTo(cx + d * 2, cy - 4); g.lineTo(cx - d * 2, cy); g.lineTo(cx + d * 2, cy + 4); g.stroke()
    }
    const lab = mono(8, W.Normal, 0.4)
    if (!this.phone) textIn(g, tn('COUNTRIES'), 10, 81, 60, 22, lab, M('#534f47'))
    const cf = cond(12, W.Bold)
    const nm = this.names()
    hs.forEach((h, i) => {
      const r = h.r
      if (h.kind === 2) {
        const on = !this.off.has(h.id)
        fill(g, r.x, r.y, r.w, r.h, on ? (this.hover === i ? M('#271d06') : M('#120b00')) : (this.hover === i ? M('#14100a') : M('#0f0a02')))
        frame(g, r.x, r.y, r.w, r.h, on ? M('#413609') : M('#2a2418'))
        g.globalAlpha = on ? 1 : 0.35
        const img = flagImage(h.id, this.flagsLoaded)
        if (img.complete && img.naturalWidth) g.drawImage(img, r.x + 5, r.y + r.h / 2 - 7, 21, 14)
        g.globalAlpha = 1
        textIn(g, h.id, r.x + 30, r.y, r.w, r.h, cf, on ? M('#e2decb') : M('#6d6a60'))
      } else if (h.kind === 3) {
        const offOthers = this.others.filter((o) => this.off.has('OTHER:' + o)).length
        fill(g, r.x, r.y, r.w, r.h, this.hover === i ? M('#14100a') : M('#0f0a02'))
        frame(g, r.x, r.y, r.w, r.h, M('#2a2418'))
        const cy = r.y + r.h / 2
        g.strokeStyle = M('#6d6a60'); g.lineWidth = 1
        g.beginPath(); g.arc(r.x + 11, cy, 4, 0, 7); g.stroke(); line(g, r.x + 8.5, cy + 2.5, r.x + 13.5, cy - 2.5)
        const c = r.x + r.w - 11
        g.beginPath(); g.moveTo(c - 3, cy - 1.5); g.lineTo(c, cy + 1.5); g.lineTo(c + 3, cy - 1.5); g.stroke()
        textIn(g, offOthers ? tn('More (%1)', this.others.length - offOthers) : tn('More...'), r.x + 20, r.y, 50, r.h, cond(13, W.Medium), M('#6d6a60'))
      } else if (h.kind === 4) {
        const k = +h.id, on = this.levels.has(k)
        if (on) fill(g, r.x, r.y, r.w, r.h, M('#343027'))
        else if (this.hover === i) fill(g, r.x, r.y, r.w, r.h, M('#1a160c'))
        const sf = cond(13, on ? W.DemiBold : W.Medium)
        textIn(g, nm[k], r.x + 7, r.y, r.w, r.h, sf, on ? M('#e1e0d5') : M('#6b685f'))
        textIn(g, String(this.counts[k]), r.x + 7 + tw(g, nm[k], sf) + 4, r.y, 60, r.h, sf, on ? M('#6a675e') : M('#4a473f'))
      }
    })
    if (this.phone) { const ih = hs.find((h) => h.kind === 4); if (ih) textIn(g, tn('IMPACT'), 10, ih.r.y, 40, ih.r.h, lab, M('#534f47')) }
    else textIn(g, tn('IMPACT'), this.impactX(), this.impactY(), 40, 21, lab, M('#534f47'))
  }
  mouseMove(x: number, y: number) {
    const hs = this.hits()
    let h = -1
    hs.forEach((s, i) => { if (hit(s.r, x, y)) h = i })
    this.setCursor(h >= 0 ? 'pointer' : 'default')
    if (h !== this.hover) { this.hover = h; this.update() }
  }
  leave() { this.hover = -1; this.update() }
  mousePress(x: number, y: number) {
    for (const h of this.hits()) {
      if (!hit(h.r, x, y)) continue
      if (h.kind === 0) this.onWeekStep(-1)
      else if (h.kind === 1) this.onWeekStep(1)
      else if (h.kind === 2) {
        if (this.off.has(h.id)) this.off.delete(h.id); else this.off.add(h.id)
        this.save(); this.update(); this.onChanged()
      } else if (h.kind === 3) this.onMore(h.r.x, h.r.y + h.r.h + 4)
      else if (h.kind === 4) {
        const k = +h.id
        if (this.levels.has(k)) { if (this.levels.size === 1) return; this.levels.delete(k) }   // the last one shown stays
        else this.levels.add(k)
        set('news.calendar.impacts', [...this.levels].sort())
        set('news.calendar.impact', null)
        this.update(); this.onChanged()
      }
      return
    }
  }
}
