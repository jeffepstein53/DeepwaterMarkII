// "CURRENCY STRENGTH · UNWEIGHTED" (the Qt app's overview::StrengthPanel): the eight majors as % change since the first
// bar on screen (dw-global fxStrength), timeframes 5m 15m 1H 4H D W, FOREX universe menu, crosshair with x / y pills,
// wheel zoom anchored on the hovered bar (re-based on every zoom step), stacked end labels and pulsing last points.
import { t } from '../../../core/i18n'
import { map, currencyColor, alpha as withA, onAccent } from '../../../core/theme'
import { num } from '../../../core/format'
import { strengthValue, TIMEFRAMES, TIMEFRAME_SECONDS, type Strength } from '../../../api/global'
import { niceTicks } from '../../positioning/kit/draw'
import * as L from '../look'
import { mono, text, textCenter, textRight, width, rect, measureCtx, lightness, type R } from '../look'
import { zoned, qtFormat, type Parts } from '../time'

const M = map
export const DEFAULT_BARS = 160
export const PULSE_MS = 6000   // ring pulse period (reference ≈1 s in a 6x time-lapse)
const tfLabels = () => ['5m', '15m', '1H', '4H', 'D', 'W'].map((x) => t('global', x))

interface Vis { first: number; last: number; lo: number; hi: number; ok: boolean }

export class StrengthView {
  W = 0; H = 0
  data: Strength | null = null
  tf = 2
  loaded = 0; total = 28; error = ''
  x0 = 0; x1 = 0; viewSet = false; lastN = 0
  mouse = { x: 0, y: 0 }; hover = false; hoverTf = -1
  vis: Vis = { first: 0, last: -1, lo: -1, hi: 1, ok: false }
  ends: ([number, number] | null)[] = []
  zone = ''
  // what the overlay drew last (its pulse frames repaint only the pulses' box: see overlayRect)
  private drawnEnds: ([number, number] | null)[] = []
  private drawnHover = false
  private partsCache = new Map<number, Parts>()
  private partsZone = ''

  size() { return this.data?.times.length ?? 0 }
  daily() { return this.tf >= 4 }
  phone() { return this.W < 520 }
  subY() { return this.phone() ? 86 : 60 }
  plotRect(): R { const top = this.phone() ? 96 : 70; return rect(4, top, this.W - 111, this.H - top - 41) }
  hoverRect(): R { const p = this.plotRect(), tp = this.subY() - 18; return rect(p.x, tp, p.w, p.y + p.h - tp) }
  tfRects(): R[] {
    const g = measureCtx(), f = mono(11)
    const out: R[] = []
    let x = this.W - 17
    const labels = tfLabels()
    for (let i = labels.length - 1; i >= 0; i--) {
      const w = Math.max(width(g, labels[i], f) + 12, 20)
      out.unshift(rect(x - w, this.phone() ? 42 : 10, w, 20))
      x -= w + 3
    }
    return out
  }
  dropdownRect(): R {
    const tr = this.tfRects()
    const w = this.W >= 700 ? 110 : 76
    return this.phone() ? rect(11, tr[0].y, w, 20) : rect(tr[0].x - 10 - w, 10, w, 20)
  }
  title(): string {
    const full = t('global', 'CURRENCY STRENGTH · UNWEIGHTED')
    const room = this.phone() ? this.W - 30 : this.dropdownRect().x
    return 11 + width(measureCtx(), full, L.titleFont()) + 24 < room ? full : t('global', 'CURRENCY STRENGTH')
  }
  infoRect(): R { return rect(13 + width(measureCtx(), this.title(), L.titleFont()), 11, 14, 16) }

  // ---- data
  setData(s: Strength) {
    const n = s.times.length
    this.data = s
    this.error = s.error
    if (!this.viewSet && n > 1) this.resetView()
    else if (n > 1 && this.lastN > 1 && n !== this.lastN) {
      if (this.x1 >= this.lastN - 1.5) { this.x0 += n - this.lastN; this.x1 += n - this.lastN }
      if (this.x0 < 0 || this.x0 > n - 2) this.resetView()
    }
    this.lastN = n
  }
  ticked() {
    const n = this.size()
    if (this.lastN > 1 && n > this.lastN && this.x1 >= this.lastN - 1.5) { this.x0 += n - this.lastN; this.x1 += n - this.lastN }
    this.lastN = n
  }
  setTimeframe(i: number) { this.tf = i; this.viewSet = false; this.data = null; this.lastN = 0; this.loaded = 0; this.error = '' }
  resetView() {
    const n = this.size()
    if (n < 2) return
    this.x1 = n - 1
    const bars = DEFAULT_BARS * Math.max(1, this.plotRect().w / 643)
    this.x0 = Math.max(0, this.x1 - bars)
    this.viewSet = true
  }
  value(c: number, from: number, i: number): number | null {
    if (!this.data || from < 0 || i < 0 || from >= this.size() || i >= this.size()) return null
    return strengthValue(this.data, c, from, i)
  }
  xOf(bar: number) { const p = this.plotRect(); return p.x + ((bar - this.x0) / Math.max(1e-9, this.x1 - this.x0)) * p.w }
  barAt(x: number) { const p = this.plotRect(); return this.x0 + ((x - p.x) / p.w) * (this.x1 - this.x0) }
  visible(): Vis {
    const v: Vis = { first: 0, last: -1, lo: -1, hi: 1, ok: false }
    const n = this.size()
    if (n < 2 || !this.viewSet) return v
    v.first = Math.max(0, Math.min(Math.ceil(this.x0 - 1e-9), n - 1))
    v.last = Math.max(0, Math.min(Math.floor(this.x1 + 1e-9), n - 1))
    if (v.last <= v.first) return v
    let lo = 0, hi = 0
    for (let c = 0; c < 8; c++)
      for (let i = v.first; i <= v.last; i++) {
        const y = this.value(c, v.first, i)
        if (y == null) continue
        lo = Math.min(lo, y); hi = Math.max(hi, y)
      }
    if (hi - lo < 0.02) { hi += 0.01; lo -= 0.01 }
    const pad = (hi - lo) * 0.08
    v.lo = lo - pad; v.hi = hi + pad; v.ok = true
    return v
  }
  yOf(val: number, v: Vis) { const p = this.plotRect(); return p.y + p.h - ((val - v.lo) / (v.hi - v.lo)) * p.h }
  parts(i: number): Parts {
    const z = this.daily() ? 'UTC' : this.zone
    if (z !== this.partsZone) { this.partsCache.clear(); this.partsZone = z }
    const tm = this.data!.times[i]
    let p = this.partsCache.get(tm)
    if (!p) { p = zoned(tm * 1000, z); this.partsCache.set(tm, p) }
    return p
  }
  barTime(i: number, pill: boolean): string {
    const p = this.parts(i)
    if (pill) return qtFormat(p, this.daily() ? "dd MMM ''yy" : "dd MMM ''yy   HH:mm")
    return qtFormat(p, this.daily() ? 'dd MMM yyyy' : 'dd MMM, HH:mm').toUpperCase()
  }
  zoomAt(anchor: number, factor: number) {
    const n = this.size()
    if (n < 2) return
    const span = this.x1 - this.x0
    const maxSpan = Math.min(1100, Math.max(60, n * 1.35))
    const ns = Math.max(Math.min(40, n - 1), Math.min(span * factor, maxSpan))
    let x0 = anchor - ((anchor - this.x0) * ns) / span
    let x1 = x0 + ns
    if (x0 < 0) { x0 = 0; x1 = ns }
    const maxRight = n - 1 + ns * 0.6
    if (x1 > maxRight) { x1 = maxRight; x0 = Math.max(0, x1 - ns) }
    this.x0 = x0; this.x1 = x1
  }
  tipAt(x: number, y: number): string {
    if (!L.inR(this.infoRect(), x, y)) return ''
    return t('global', 'Strength of each major currency: the unweighted mean of its % moves against the seven others,\nmeasured from the first bar on screen (zooming re-bases every line at 0 %).\n%1\nThe eight values sum to about zero. Double-click the chart to reset the zoom.',
      this.data?.sourceNote ?? t('global', 'Computed by Deepwater from %1 Yahoo Finance pairs · %2 bars', 28, ['5m', '15m', '1H', '4H', 'D', 'W'][this.tf]))
  }

  // ---- static layer: frame, header, axes, lines, end labels
  paintStatic(g: CanvasRenderingContext2D) {
    const W = this.W, H = this.H
    L.panel(g, rect(0, 0, W, H), '#080502')
    text(g, 11, 24, this.title(), L.titleFont(), M('#ebd88a'))
    const ir = this.infoRect()
    L.infoIcon(g, ir.x + ir.w / 2 - 1, ir.y + ir.h / 2 + 0.5)
    const dd = this.dropdownRect()
    L.fillRound(g, dd.x, dd.y, dd.w, dd.h, 2, M('#231d07'))
    text(g, dd.x + 10, dd.y + dd.h / 2 + 4, 'FOREX', mono(11, 700), M('#f4d95d'))
    const cvx = dd.x + dd.w - 11, cvy = dd.y + dd.h / 2
    g.beginPath(); g.moveTo(cvx - 4, cvy - 2); g.lineTo(cvx, cvy + 2); g.lineTo(cvx + 4, cvy - 2)
    g.strokeStyle = M('#f4d95d'); g.lineWidth = 1.6; g.lineCap = 'round'; g.lineJoin = 'round'; g.stroke()
    const rs = this.tfRects(), labels = tfLabels()
    rs.forEach((r, i) => {
      const on = i === this.tf
      if (on) L.fillRound(g, r.x, r.y, r.w, r.h, 2, M('#fcd700'))
      const hov = !on && i === this.hoverTf
      textCenter(g, r.x + r.w / 2, r.y + r.h / 2 + 4, labels[i], mono(11, on || hov ? 700 : 400), on ? onAccent() : hov ? M('#f4f1ea') : M('#99968e'))
    })
    const pr = this.plotRect()
    this.vis = this.visible()
    const v = this.vis
    const sf = mono(10, 400, 2)
    let sx = 11
    sx += text(g, sx, this.subY(), t('global', '% CHANGE SINCE '), sf, M('#a9a7a0'))
    text(g, sx, this.subY(), t('global', 'THE FIRST BAR ON SCREEN'), sf, M('#f4d95d'))
    this.ends = []
    if (!v.ok) {
      const msg = this.error ? this.error.toUpperCase() : t('global', 'LOADING %1/%2 PAIRS…', this.loaded, this.total)
      textCenter(g, pr.x + pr.w / 2 + 40, pr.y + pr.h / 2, msg, mono(10, 400, 2.5), this.error ? M('#e0666b') : M('#605c55'))
      return
    }
    const n = this.size()
    const ccys = this.data!.currencies
    // end labels: sorted by value, pushed apart (17 px pitch, no gap)
    const labs: { c: number; v: number; y: number }[] = []
    const endBar = Math.min(n - 1, v.last)
    ccys.forEach((_, c) => { const val = this.value(c, v.first, endBar); if (val != null) labs.push({ c, v: val, y: this.yOf(val, v) }) })
    labs.sort((a, b) => a.y - b.y)
    const h = 17
    for (let i = 1; i < labs.length; i++) labs[i].y = Math.max(labs[i].y, labs[i - 1].y + h)
    const bottom = pr.y + pr.h + 6
    if (labs.length && labs[labs.length - 1].y + h / 2 > bottom) {
      labs[labs.length - 1].y = bottom - h / 2
      for (let i = labs.length - 2; i >= 0; i--) labs[i].y = Math.min(labs[i].y, labs[i + 1].y - h)
    }
    // y axis labels (an axis label the end labels would half cover is left out)
    const af = mono(11)
    for (const tk of niceTicks(v.lo, v.hi, 5)) {
      const y = this.yOf(tk, v)
      if (y < pr.y + 4 || y > pr.y + pr.h - 2) continue
      if (labs.some((l) => Math.abs(Math.round(l.y - h / 2) + h / 2 - y) < h / 2 + 7)) continue
      textRight(g, W - 22, y + 4, num(tk, 2) + '%', af, M('#928e88'))
    }
    // zero line
    { const y0 = Math.round(this.yOf(0, v)); g.fillStyle = M('#8f8c86'); g.fillRect(pr.x, y0, W - 72 - pr.x, 1) }
    // x axis labels: most significant boundaries first, at least 70 px apart
    {
      const cands: { i: number; level: number; text: string }[] = []
      const a = v.first, b = Math.min(n - 1, Math.floor(this.x1))
      const pxPerDay = (86400 / TIMEFRAME_SECONDS[TIMEFRAMES[this.tf]]) * pr.w / Math.max(1e-9, this.x1 - this.x0)
      let prev = this.parts(Math.max(0, a - 1))
      const mfmt = (p: Parts) => qtFormat(p, 'MMM')
      const sameDate = (x: Parts, y: Parts) => x.y === y.y && x.mo === y.mo && x.d === y.d
      for (let i = a; i <= b; i++) {
        const tp = this.parts(i)
        if (i === 0) { prev = tp; continue }
        let level = -1, txt = ''
        if (tp.y !== prev.y) { level = 6; txt = String(tp.y) }
        else if (tp.mo !== prev.mo) { level = 5; txt = mfmt(tp) }
        else if (this.tf === 5) level = -1
        else if (!sameDate(tp, prev)) { level = this.daily() ? (tp.dow < prev.dow ? 4 : 2) : 4; txt = String(tp.d) }
        else if (!this.daily()) {
          const hh = tp.h, m = tp.mi
          if (tp.h !== prev.h || m === 0) level = hh % 12 === 0 && m === 0 ? 3 : hh % 6 === 0 && m === 0 ? 2 : hh % 3 === 0 && m === 0 ? 1 : m === 0 ? 0 : -1
          if (level < 0 && m % 30 === 0 && m !== prev.mi) level = 0
          if (level < 0 && m % 15 === 0) level = 0
          txt = `${String(hh).padStart(2, '0')}:${String(m).padStart(2, '0')}`
          if (level >= 0 && m !== 0 && m % 30 !== 0) level = -1
        }
        prev = tp
        if (level === 4) {
          let len = 0
          for (let k = i; k < n && len < 99; k++, len++) if (!sameDate(this.parts(k), tp)) break
          const perDay = 86400 / TIMEFRAME_SECONDS[TIMEFRAMES[this.tf]]
          if (len < perDay / 3) level = 1
        }
        if (level >= 0 && level < 4 && !this.daily() && pxPerDay < 200) level = -1
        if (level >= 0) cands.push({ i, level, text: txt })
      }
      cands.sort((x, y) => y.level - x.level)
      const placed: number[] = []
      for (const c of cands) {
        const x = this.xOf(c.i)
        if (x < pr.x + 8 || x > pr.x + pr.w - 8) continue
        if (placed.some((q) => Math.abs(q - x) < 70)) continue
        placed.push(x)
        textCenter(g, x, H - 17, c.text, af, M('#8d8a83'))
      }
    }
    // lines
    const drawLast = Math.min(n - 1, Math.ceil(this.x1))
    g.save()
    g.beginPath(); g.rect(pr.x, pr.y - 2, pr.w, pr.h + 4); g.clip()
    for (let c = ccys.length - 1; c >= 0; c--) {
      g.beginPath()
      let started = false
      for (let i = v.first; i <= drawLast; i++) {
        const y = this.value(c, v.first, i)
        if (y == null) continue
        if (!started) { g.moveTo(this.xOf(i), this.yOf(y, v)); started = true } else g.lineTo(this.xOf(i), this.yOf(y, v))
      }
      g.strokeStyle = currencyColor(ccys[c]); g.lineWidth = 1.8; g.lineJoin = 'round'; g.lineCap = 'butt'; g.stroke()
    }
    g.restore()
    // end labels
    const lf = mono(11, 700)
    const lx = W - 104
    for (const l of labs) {
      const col = currencyColor(ccys[l.c])
      const txt = lightness(col) > 0.6 ? '#3a3200' : '#ffffff'
      const top = Math.round(l.y - h / 2)
      L.fillRound(g, lx, top, 88, h, 1, col)
      g.fillStyle = 'rgba(0,0,0,0.47)'; g.fillRect(lx + 32, top, 1, h)
      text(g, lx + 4, top + h / 2 + 4, ccys[l.c], lf, txt)
      textRight(g, lx + 88 - 4, top + h / 2 + 4, num(l.v, 2) + '%', lf, txt)
    }
    // last points (pulsing rings are drawn per frame)
    if (this.xOf(n - 1) < pr.x + pr.w - 10)
      ccys.forEach((_, c) => { const val = this.value(c, v.first, n - 1); this.ends.push(val != null ? [this.xOf(n - 1), this.yOf(val, v)] : null) })
  }

  // ---- per frame: pulsing rings, crosshair
  /** The box a pulse frame must paint again: the end pulses, now and as last drawn; undefined when the overlay must be
   *  painted whole (a hover crosshair now or on the last paint). */
  overlayRect(): R | undefined {
    if (this.hover || this.drawnHover) return undefined
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity
    for (const at of [...this.ends, ...this.drawnEnds]) if (at) { x0 = Math.min(x0, at[0]); y0 = Math.min(y0, at[1]); x1 = Math.max(x1, at[0]); y1 = Math.max(y1, at[1]) }
    const m = 16   // the pulse ring grows to 14 px, plus its line
    return x0 > x1 ? rect(0, 0, 0, 0) : rect(x0 - m, y0 - m, x1 - x0 + 2 * m, y1 - y0 + 2 * m)
  }
  paintOverlay(g: CanvasRenderingContext2D) {
    this.drawnEnds = []; this.drawnHover = false
    const v = this.vis
    if (!v.ok || !this.data) return
    this.drawnEnds = this.ends.slice()
    const ccys = this.data.currencies
    const pr = this.plotRect()
    const ph = (Date.now() % PULSE_MS) / PULSE_MS
    this.ends.forEach((at, c) => {
      if (!at) return
      const col = currencyColor(ccys[c])
      L.disc(g, at[0], at[1], 9, M('rgba(10,10,10,0.784)'))
      L.ring(g, at[0], at[1], 9, withA(col, 128), 1.5)
      L.ring(g, at[0], at[1], 9 + 5 * ph, withA(col, Math.floor(110 * (1 - ph))), 1.2)
      L.disc(g, at[0], at[1], 3, col)
    })
    if (!this.hover || !L.inR(this.hoverRect(), this.mouse.x, this.mouse.y)) return
    this.drawnHover = true
    const n = this.size()
    const hb = Math.max(v.first, Math.min(Math.round(this.barAt(this.mouse.x)), Math.min(n - 1, v.last)))
    const x = Math.round(this.xOf(hb)) + 0.5
    L.line(g, x, pr.y, x, pr.y + pr.h + 8, M('rgba(200,176,74,0.608)'), 1, 'butt', [4, 3])
    const my = Math.round(this.mouse.y) + 0.5
    L.line(g, pr.x, my, this.W - 12, my, M('#6b5a1e'), 1, 'butt', [4, 4])
    ccys.forEach((_, c) => {
      const val = this.value(c, v.first, hb)
      if (val == null) return
      L.disc(g, x, this.yOf(val, v), 4, currencyColor(ccys[c]))
      L.ring(g, x, this.yOf(val, v), 4, M('#0a0a0a'), 1)
    })
    const pf = mono(11, 700)
    const xt = this.barTime(hb, true)
    const pw = width(g, xt, pf) + 20
    const px = Math.max(pr.x, Math.min(x - pw / 2, pr.x + pr.w - pw))
    L.fillRound(g, px, this.H - 32, pw, 22, 2, M('#4b3d0a'))
    text(g, px + 10, this.H - 32 + 11 + 4, xt, pf, M('#f2eedc'))
    const yv = v.lo + ((pr.y + pr.h - this.mouse.y) / pr.h) * (v.hi - v.lo)
    const yr = rect(this.W - 70, my - 9, 58, 18)
    L.boxRound(g, yr.x, yr.y, yr.w, yr.h, 2, M('#4c3c04'), M('#8a7a3a'))
    textRight(g, yr.x + yr.w - 5, yr.y + yr.h / 2 + 4, num(yv, 2) + '%', pf, M('#ffffff'))
    const sf = mono(10, 400, 2)
    const sx = 11 + width(g, t('global', '% CHANGE SINCE ') + t('global', 'THE FIRST BAR ON SCREEN'), sf)
    text(g, sx + 4, this.subY(), '· ' + this.barTime(hb, false), sf, M('#fffef9'))
  }
}
