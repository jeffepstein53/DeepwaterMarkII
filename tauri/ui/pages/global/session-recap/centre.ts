// The session file of Global › Session Recap (port of the Qt app's wire::recap::CentreView): title + meta, AUTOMATED
// READ card (EN/FR), WINDOW TIMELINE (traced market, release and wire lanes, hover readout) and MOVES OF THE WINDOW
// (4x3 cards, click to trace). One painted, scrolling view.
import { t } from '../../../core/i18n'
import { map, alpha as withA, isDefault, onAccent } from '../../../core/theme'
import { num, pct, dash } from '../../../core/format'
import type { WireItem } from '../../../api/wire'
import { flagImage } from '../../../kit'
import * as L from '../look'
import { mono, condensed, text, textRight, width, rect, measureCtx, paragraph, type R } from '../look'
import { fmtAt, offsetLabel, zoned, fmtDay, addDays } from '../time'
import { ASSETS, assetName, compose, statOk, winTitle, winCode, winFlag, winLive, bucketMinutes, type Window, type Stat, type Release, type Read } from './model'

const M = map
const MARGIN = 21, TIMELINE_H = 413, CARD_H = 137
const posText = () => M('#7bb9be'), negText = () => M('#bf8d8f'), posCard = () => M('#93d6dc'), negCard = () => M('#e39f9b')
const posLine = () => M('#1bdbeb'), negLine = () => M('#fd7f83'), posSpark = () => M('#3ed3e0'), negSpark = () => M('#e08c8b')
const gold = () => M('#cdc392'), body = () => M('#a6a59f'), secText = () => M('#b4afa6'), mid = () => M('#84837f')
const titleFont = () => condensed(37, 700, 3.4)
const leadFont = () => condensed(17, 500)
const secFont = () => condensed(15, 500)
const phoneTitleFont = () => condensed(28, 700, 2)
const phoneHeadFont = () => condensed(22, 600)
const pctText = (v: number) => (Number.isFinite(v) ? pct(v) : dash())
const signText = (v: number) => (v >= 0 ? posText() : negText())
const nOk = (v: number) => Number.isFinite(v)

interface Geo {
  w: number; phone: boolean; dy: number; headExtra: number; head: number; gridTwoLines: boolean; gridSubLines: number
  secTextX: number[]; secTextW: number[]; secTextDY: number[]; secPctW: number[]
  card: R; timeline: R; plot: R; grid: R; secTop: number[]; secH: number[]; secX: number[]; secRight: number[]
  extra: number; leadH: number; height: number; chips: R[]; cards: R[]; en: R; fr: R
}

export class CentreView {
  w: Window | null = null
  st: Stat[] = []
  rel: Release[] = []
  wire: WireItem[] = []
  connected = false; loading = true
  read: Read = { headline: '', lead: '', sections: [] }
  lang = 'EN'
  traced = -1
  userTraced = false
  hoverX = -1
  geo: Geo = this.relayout(0)
  scroll = 0
  viewH = 0

  setWindow(w: Window, st: Stat[], rel: Release[], heads: WireItem[], connected: boolean, loading: boolean, width: number) {
    const same = !!this.w && w && this.key(w) === this.key(this.w)
    this.w = w; this.st = st; this.rel = rel; this.wire = heads; this.connected = connected; this.loading = loading
    if (!same) this.userTraced = false
    if (!same || !this.userTraced || this.traced < 0 || this.traced >= st.length || !statOk(st[this.traced])) {
      const ch = this.chipAssets()
      this.traced = ch.length ? ch[0] : -1
    }
    this.read = compose(w, st, rel, heads, this.lang)
    this.geo = this.relayout(width)
  }
  private key(w: Window) { return w.week ? 'W' + w.monday : w.session!.key }
  setTraced(a: number) { if (a >= 0 && a < this.st.length) { this.traced = a; this.userTraced = true } }
  setLang(l: string, width: number) { this.lang = l; this.read = compose(this.w, this.st, this.rel, this.wire, l); this.geo = this.relayout(width) }
  chipAssets(): number[] {
    const idx: number[] = []
    this.st.forEach((s, i) => { if (statOk(s)) idx.push(i) })
    idx.sort((a, b) => Math.abs(this.st[b].chg) - Math.abs(this.st[a].chg))
    return idx.slice(0, 6)
  }
  gridSubtitle() { return this.w?.week ? t('wire', '15-min bars, Mon–Fri · open ⟶ close · click to trace') : t('wire', '15-min bars · open ⟶ close · click to trace') }
  maxScroll() { return Math.max(0, this.geo.height - this.viewH) }

  // Phone upright (view < 520 px wide): the meta line wraps under the date, the headline wraps instead of being elided,
  // each section stacks its assets above its text, the chips wrap on finger-sized rows above the chart, the EN/FR
  // toggle grows. Wider views keep the reference geometry.
  relayout(wd: number): Geo {
    const m = measureCtx()
    const phone = wd > 0 && wd < 520
    const Lx = MARGIN, Rx = wd - MARGIN
    const dy = phone ? 18 : 0
    const card = rect(Lx, 136 + dy, Rx - Lx, 0)
    const headExtra = phone ? Math.max(0, paragraph(null, this.read.headline, phoneHeadFont(), 0, 0, card.w - 36, 28) - 1) * 28 : 0
    const leadW = Math.min(card.w >= 1500 ? 900 : 660, card.w - 36)
    const leadLines = paragraph(null, this.read.lead, leadFont(), 0, 0, leadW, 26)
    const y0 = card.y + 107 + headExtra + (leadLines - 1) * 26 + 39
    const ncol = card.w >= 1500 ? 2 : 1
    const colW = Math.floor((card.w - 36 - (ncol - 1) * 40) / ncol)
    const secs = this.read.sections
    const perCol = Math.floor((secs.length + ncol - 1) / ncol)
    const g: Geo = { w: wd, phone, dy, headExtra, head: 0, gridTwoLines: false, gridSubLines: 1, secTextX: [], secTextW: [], secTextDY: [], secPctW: [],
      card, timeline: rect(0, 0, 0, 0), plot: rect(0, 0, 0, 0), grid: rect(0, 0, 0, 0), secTop: [], secH: [], secX: [], secRight: [], extra: 0,
      leadH: leadLines * 26, height: 0, chips: [], cards: [], en: rect(0, 0, 0, 0), fr: rect(0, 0, 0, 0) }
    secs.forEach((_, k) => { const col = Math.floor(k / Math.max(1, perCol)); const x = card.x + 18 + col * (colW + 40); g.secX.push(x); g.secRight.push(x + colW) })
    const colY = Array(ncol).fill(y0)
    secs.forEach((s, k) => {
      const col = Math.floor(k / Math.max(1, perCol))
      let textX = g.secX[k] + 186, textW = Math.min(900, g.secRight[k] - 7 - textX), textDY = 5, pctW = textX - 16 - g.secX[k]
      if (phone) { const n = s.assets.length; textX = g.secX[k]; textW = g.secRight[k] - textX; textDY = (n > 0 ? 22 + (n - 1) * 19 : 0) + 26; pctW = Math.min(220, textW) }
      const lines = paragraph(null, s.text, secFont(), 0, 0, textW, 23)
      const h = phone ? textDY + (lines - 1) * 23 + 37 : Math.max(22 + (s.assets.length - 1) * 19, (lines - 1) * 23 + 5) + 37
      g.secTop.push(colY[col]); g.secH.push(h)
      g.secTextX.push(textX); g.secTextW.push(textW); g.secTextDY.push(textDY); g.secPctW.push(pctW)
      colY[col] += h
    })
    let y = y0
    for (const v of colY) y = Math.max(y, v)
    card.h = y - 3 - card.y + 1
    g.extra = Math.max(0, Math.min(Math.floor((wd - 900) / 7), 150))
    const fc = mono(11)
    const ttop = card.y + card.h - 1 + 14
    if (phone) {
      let cx = Lx + 13, cy = ttop + 40
      for (const a of this.chipAssets()) {
        const w = width(m, assetName(a) + ' ' + pctText(this.st[a].chg), fc) + 16
        if (cx + w > Rx - 13 && cx > Lx + 13) { cx = Lx + 13; cy += 34 }
        g.chips.push(rect(cx, cy, w, 28))
        cx += w + 8
      }
      if (g.chips.length) g.head = Math.floor(cy + 34 - (ttop + 40))
    }
    g.timeline = rect(Lx, ttop, Rx - Lx, TIMELINE_H + g.extra + g.head)
    g.plot = rect(g.timeline.x + 15, g.timeline.y + 69 + g.head, g.timeline.w - 84, 250 + g.extra)
    if (!phone) {
      let cx = g.timeline.x + 13 + width(m, t('wire', 'WINDOW TIMELINE'), mono(10, 400, 2.2)) + 14
      for (const a of this.chipAssets()) {
        const w = width(m, assetName(a) + ' ' + pctText(this.st[a].chg), fc) + 12
        if (cx + w > g.timeline.x + g.timeline.w - 1 - 10) break
        g.chips.push(rect(cx, g.timeline.y + 16, w, 19))
        cx += w + 6
      }
    }
    {
      const tw = width(m, t('wire', 'MOVES OF THE WINDOW') + ' ', mono(10, 400, 2.3)) + 2 + width(m, this.gridSubtitle(), mono(10))
      g.gridTwoLines = Lx + tw > Rx
      if (g.gridTwoLines) g.gridSubLines = paragraph(null, this.gridSubtitle(), mono(10), 0, 0, Rx - Lx, 16)
    }
    const tlBottom = g.timeline.y + g.timeline.h - 1
    const gt = tlBottom + 39 + (g.gridTwoLines ? 16 * g.gridSubLines : 0)
    let cols = 4, cw = Math.floor((Rx - Lx - 3 * 8) / 4)
    if (cw < 150) { cols = 2; cw = Math.floor((Rx - Lx - 8) / 2) }
    const rows = 12 / cols
    const ch = Math.max(CARD_H, Math.min(Math.floor(cw * 0.42), 220))
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) g.cards.push(rect(Lx + c * (cw + 8), gt + r * (ch + 9), cw, ch))
    g.grid = rect(Lx, gt, Rx - Lx, rows * ch + (rows - 1) * 9)
    g.height = g.grid.y + g.grid.h - 1 + 26
    const cr = card.x + card.w - 1
    if (phone) { g.en = rect(cr - 103, card.y + 12, 40, 30); g.fr = rect(cr - 59, card.y + 12, 40, 30) }
    else { g.en = rect(cr - 79, card.y + 19, 29, 20); g.fr = rect(cr - 47, card.y + 19, 27, 20) }
    return g
  }

  xOf(tm: number): number { const r = this.geo.plot, a = this.w!.start / 1000, b = this.w!.end / 1000; return r.x + ((tm - a) / Math.max(1, b - a)) * r.w }
  points(a: number, r: R, lo: number, hi: number): [number, number][] {
    if (a < 0 || a >= this.st.length || !statOk(this.st[a]) || !this.w) return []
    const s = this.st[a]
    const t0 = this.w.start / 1000, t1 = this.w.end / 1000
    const X = (tm: number) => r.x + ((Math.max(t0, Math.min(tm, t1)) - t0) / Math.max(1, t1 - t0)) * r.w
    const Y = (v: number) => r.y + r.h - ((v - lo) / Math.max(1e-12, hi - lo)) * r.h
    const out: [number, number][] = [[X(s.t[0]), Y(s.open)]]
    s.t.forEach((tm, i) => out.push([X(tm + 900), Y(s.c[i])]))
    return out
  }
  hoverIndex(): number {
    if (this.hoverX < 0 || this.traced < 0 || !statOk(this.st[this.traced])) return -1
    const s = this.st[this.traced]
    let best = -1, bd = 1e9
    for (let i = 0; i <= s.t.length; i++) {
      const x = this.xOf(i === 0 ? s.t[0] : s.t[i - 1] + 900)
      if (Math.abs(x - this.hoverX) < bd) { bd = Math.abs(x - this.hoverX); best = i }
    }
    return best
  }

  // ------------------------------------------------------------------------------------------ painting
  paint(g: CanvasRenderingContext2D, vw: number, vh: number, repaint: () => void) {
    g.fillStyle = M('#060503'); g.fillRect(0, 0, vw, vh)
    if (!this.w) return
    g.save()
    g.translate(0, -this.scroll)
    this.paintTitle(g, vw, repaint)
    this.paintRead(g)
    this.paintTimeline(g)
    this.paintGrid(g)
    g.restore()
  }
  private paintTitle(g: CanvasRenderingContext2D, vw: number, repaint: () => void) {
    const w = this.w!, Lx = MARGIN
    const code = w.week ? t('wire', 'WEEK') : winCode(w)
    text(g, Lx, 32, t('wire', 'SESSION FILE · %1', code), mono(10, 400, 3.2), M('#585855'))
    let tx = Lx
    if (!w.week) { const im = flagImage(winFlag(w), repaint); if (im.complete && im.naturalWidth) g.drawImage(im, Lx, 54, 22, 15); tx = Lx + 31 }
    const tf = this.geo.phone ? phoneTitleFont() : titleFont()
    let title = winTitle(w)
    if (w.week) title += '  ·  ' + fmtDay(w.monday, t('wire', 'd MMM')).toUpperCase() + ' – ' + fmtDay(addDays(w.monday, 4), t('wire', 'd MMM')).toUpperCase()
    if (this.geo.phone && w.week && width(g, title, tf) > vw - Lx - tx) title = winTitle(w)
    text(g, tx, 75, L.elide(g, title, tf, vw - Lx - tx), tf, M('#fbfbf8'))
    const fm = mono(12)
    let x = Lx, ly = 100
    const put = (s: string, c: string) => { x += text(g, x, ly, s, fm, c) }
    let when: string
    if (w.week) when = fmtAt(w.start, t('wire', 'ddd d MMM HH:mm')) + ' → ' + fmtAt(w.end, t('wire', 'ddd d MMM HH:mm'))
    else when = fmtDay(w.session!.date, t('wire', 'ddd d MMM')) + ' · ' + fmtAt(w.start, 'HH:mm') + '-' + fmtAt(w.end, 'HH:mm')
    put(when + ' ' + offsetLabel(w.start), mid())
    let gap = '   '
    if (this.geo.phone) { x = Lx; ly = 118; gap = '' }
    let up = 0, dn = 0
    for (const s of this.st) if (statOk(s)) { if (s.chg >= 0) up++; else dn++ }
    put(gap + t('wire', 'Breadth') + ' ', mid())
    put(`${up}↑`, posText()); put(' ', mid()); put(`${dn}↓`, negText())
    put('   ' + (this.connected ? t('wire', this.rel.length === 1 ? '%1 release' : '%1 releases', this.rel.length) : t('wire', '— releases')), mid())
    put('   ' + t('wire', this.wire.length === 1 ? '%1 headline' : '%1 headlines', this.wire.length), mid())
    const live = winLive(w)
    const stt = live ? t('wire', 'LIVE') : t('wire', 'CLOSED')
    const fp = mono(9, 400, 1.6)
    let pill = rect(x + 24, 86, width(g, stt, fp) + 16, 18)
    if (this.geo.phone || pill.x + pill.w > vw - Lx) pill = rect(vw - Lx - pill.w, 20, pill.w, pill.h)
    L.boxRound(g, pill.x, pill.y, pill.w, pill.h, 2, live ? M('#342a03') : M('#181818'), live ? M('#968612') : M('#3d3d3a'))
    L.textIn(g, pill.x, pill.y, pill.w, pill.h, stt, fp, live ? M('#f8e169') : M('#5f605b'), 'center')
    const lg = g.createLinearGradient(Lx, 0, Lx + (vw - 2 * Lx) * 0.82, 0)
    lg.addColorStop(0, gold()); lg.addColorStop(0.55, withA(gold(), 110)); lg.addColorStop(1, withA(gold(), 0))
    g.fillStyle = lg; g.fillRect(Lx, 119 + this.geo.dy, vw - 2 * Lx, 2)
  }
  private paintRead(g: CanvasRenderingContext2D) {
    const geo = this.geo, c = geo.card
    const bg = g.createLinearGradient(0, c.y, 0, c.y + c.h)
    bg.addColorStop(0, M('#171708')); bg.addColorStop(0.35, M('#0c0c0a')); bg.addColorStop(1, M('#0b0d0b'))
    g.fillStyle = bg; g.fillRect(c.x, c.y, c.w, c.h)
    g.strokeStyle = M('#4d4a39'); g.lineWidth = 1; g.strokeRect(c.x + 0.5, c.y + 0.5, c.w - 1, c.h - 1)
    const x0 = c.x + 18
    star(g, x0 + 5, c.y + 28, 5, 3, M('#a07a1c'), 1.2)
    const hf = mono(10, 400, 3.4)
    text(g, x0 + 17, c.y + 32, t('wire', 'AUTOMATED READ'), hf, M('#4c493c'))
    {
      const rf = mono(9, 400, 2.6)
      const room = geo.en.x - 12 - (x0 + 17 + width(g, t('wire', 'AUTOMATED READ'), hf) + 16)
      let r = winLive(this.w!) ? t('wire', 'UPDATED LIVE · RULES ON THE DATA BELOW') : t('wire', 'COMPUTED BY DEEPWATER · RULES ON THE DATA BELOW')
      if (width(g, r, rf) > room) r = r.slice(r.indexOf('·') + 2)
      if (width(g, r, rf) <= room) L.textIn(g, geo.en.x - 12 - room, c.y + 19, room, 20, r, rf, M('#45433b'), 'right')
    }
    const en = this.lang !== 'FR'
    const onC = isDefault() ? '#1a1400' : onAccent()
    const on = en ? geo.en : geo.fr
    g.fillStyle = M('#fed41c'); g.fillRect(on.x, on.y, on.w, on.h)
    const bf = mono(11, 700, 1.5)
    L.textIn(g, geo.en.x, geo.en.y, geo.en.w, geo.en.h, 'EN', bf, en ? onC : M('#79776b'), 'center')
    L.textIn(g, geo.fr.x, geo.fr.y, geo.fr.w, geo.fr.h, 'FR', bf, !en ? onC : M('#79776b'), 'center')
    if (geo.phone) paragraph(g, this.read.headline, phoneHeadFont(), x0, c.y + 73, c.w - 36, 28, M('#f8f6ee'))
    else { const hf2 = condensed(26, 600); text(g, x0, c.y + 73, L.elide(g, this.read.headline, hf2, c.w - 40), hf2, M('#f8f6ee')) }
    paragraph(g, this.read.lead, leadFont(), x0, c.y + 107 + geo.headExtra, Math.min(c.w >= 1500 ? 900 : 660, c.w - 36), 26, body())
    this.read.sections.forEach((s, k) => {
      const top = geo.secTop[k], sx = geo.secX[k]
      if (top > geo.secTop[0] || (k > 0 && geo.secX[k] === geo.secX[k - 1])) { g.fillStyle = M('#18170f'); g.fillRect(sx, top - 22, geo.secRight[k] - sx, 1) }
      text(g, sx, top, s.label, mono(11, 700, 3), M('#d8b445'))
      let ly = top + 22
      for (const a of s.assets) {
        text(g, sx, ly, assetName(a), mono(12), M('#828278'))
        const ch = this.st[a]?.chg ?? NaN
        L.textIn(g, sx, ly - 13, geo.secPctW[k], 16, pctText(ch), mono(12), nOk(ch) ? signText(ch) : M('#5f5d57'), 'right')
        ly += 19
      }
      paragraph(g, s.text, secFont(), geo.secTextX[k], top + geo.secTextDY[k], geo.secTextW[k], 23, secText())
    })
  }
  private paintTimeline(g: CanvasRenderingContext2D) {
    const geo = this.geo, T = geo.timeline, w = this.w!
    const Tr = T.x + T.w - 1, Tb = T.y + T.h - 1
    g.fillStyle = M('#0d0802'); g.fillRect(T.x, T.y, T.w, T.h)
    g.strokeStyle = M('#3a3522'); g.lineWidth = 1; g.strokeRect(T.x + 0.5, T.y + 0.5, T.w - 1, T.h - 1)
    drawBrackets(g, T.x + 3, T.y + 3, T.w - 6, T.h - 6, M('#918a73'), 10, true, false)
    drawBrackets(g, T.x + 3, T.y + 3, T.w - 6, T.h - 6, M('#5a4f2c'), 10, false, true)
    text(g, T.x + 13, T.y + 29, t('wire', 'WINDOW TIMELINE'), mono(10, 400, 2.2), M('#5b5750'))
    for (const y of [325, 353, 383]) { g.fillStyle = M('#211c10'); g.fillRect(T.x + 1, T.y + y + geo.extra + geo.head, T.w - 2, 1) }
    const ch = this.chipAssets()
    geo.chips.forEach((r, k) => {
      const a = ch[k]
      const on = a === this.traced
      g.fillStyle = on ? M('#39340b') : M('#0d0a04'); g.fillRect(r.x, r.y, r.w, r.h)
      g.strokeStyle = on ? M('#4a4413') : M('#2a2a22'); g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
      const f = mono(11, on ? 700 : 400)
      const n = assetName(a) + ' '
      text(g, r.x + 6, r.y + r.h / 2 + 4, n, f, on ? M('#e3d8a5') : M('#807d76'))
      text(g, r.x + 6 + width(g, n, f), r.y + r.h / 2 + 4, pctText(this.st[a].chg), mono(11), signText(this.st[a].chg))
    })
    // legend
    {
      const f = mono(10)
      const tz = offsetLabel(w.start)
      let x = Tr - 15 - width(g, tz, f)
      const by = T.y + 54 + geo.head
      text(g, x, by, tz, f, M('#535048'))
      const item = (s: string, kind: number) => {
        x -= width(g, s, f) + 14
        text(g, x + 9, by, s, f, M('#535048'))
        const cx = x + 3, cy = by - 4
        if (kind === 2) { g.fillStyle = M('#dfdcda'); g.fillRect(cx - 1.5, cy - 4.5, 3, 9); return }
        L.poly(g, [[cx, cy - 4], [cx + 4, cy], [cx, cy + 4], [cx - 4, cy]], kind === 0 ? M('#e8da9b') : M('#585451'))
      }
      item(t('wire', 'headline'), 2); item(t('wire', 'medium'), 1); item(t('wire', 'high impact'), 0)
    }
    const plot = geo.plot
    // vertical gridlines + time labels (local hours; days for a week)
    {
      const ls = zoned(w.start)
      let tm = w.week ? new Date(ls.y, ls.mo - 1, ls.d, 0, 0).getTime() : new Date(ls.y, ls.mo - 1, ls.d, ls.h, 0).getTime()
      const f = mono(10)
      let lastR = -1e9, guard = 0
      for (; tm <= w.end && ++guard < 2000; tm = w.week ? nextLocalDay(tm) : tm + 3600_000) {
        if (tm <= w.start) continue
        const x = this.xOf(tm / 1000)
        g.fillStyle = M('#1e1912'); g.fillRect(x, plot.y, 1, plot.h)
        const lab = w.week ? fmtAt(tm, 'ddd d').toUpperCase() : fmtAt(tm, 'HH:mm')
        const tw = width(g, lab, f)
        const lx = Math.max(T.x + 6, Math.min(x - tw / 2, Math.max(T.x + 6, plot.x + plot.w - tw)))
        if (geo.phone && lx < lastR + 6) continue
        lastR = lx + tw
        text(g, lx, T.y + 398 + geo.extra + geo.head, lab, f, M('#504c45'))
      }
    }
    if (this.traced >= 0 && statOk(this.st[this.traced])) {
      const s = this.st[this.traced], as = ASSETS[this.traced]
      let lo = Math.min(s.lo, s.open), hi = Math.max(s.hi, s.open)
      if (hi - lo < 1e-9) { hi += 1; lo -= 1 }
      const r = rect(plot.x, plot.y + 16, plot.w, 213 + geo.extra)
      const pts = this.points(this.traced, r, lo, hi)
      const upS = s.chg >= 0
      const lc = upS ? posLine() : negLine()
      const pb = plot.y + plot.h
      g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)))
      g.lineTo(pts[pts.length - 1][0], pb); g.lineTo(pts[0][0], pb); g.closePath()
      const fill = g.createLinearGradient(0, plot.y, 0, pb)
      fill.addColorStop(0, upS ? M('rgba(15,72,74,0.784)') : M('rgba(84,24,28,0.784)'))
      fill.addColorStop(1, upS ? M('rgba(15,49,49,0.118)') : M('rgba(50,14,16,0.118)'))
      g.fillStyle = fill; g.fill()
      const yo = r.y + r.h - ((s.open - lo) / (hi - lo)) * r.h
      L.line(g, plot.x, yo, plot.x + plot.w, yo, M('#414441'), 1, 'butt', [4, 2])
      g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y))); g.strokeStyle = lc; g.lineWidth = 1.5; g.lineJoin = 'miter'; g.stroke()
      L.disc(g, pts[pts.length - 1][0], pts[pts.length - 1][1], 4.5, lc)
      {
        const f = mono(10, 400, 1.5)
        const tt = t('wire', 'OPEN %1', num(s.open, as.decimals))
        const a = L.ascent(g, f), d = L.descent(g, f)
        g.fillStyle = M('rgba(10,9,7,0.843)'); g.fillRect(plot.x + 6, yo - 6 - a - 1, width(g, tt, f) + 6, a + d + 1)
        text(g, plot.x + 9, yo - 6, tt, f, M('#6a736b'))
      }
      text(g, plot.x + plot.w + 7, r.y + 4, num(hi, as.decimals), mono(11), M('#7b7972'))
      text(g, plot.x + plot.w + 7, r.y + r.h + 4, num(lo, as.decimals), mono(11), M('#7b7972'))
      const hix = this.hoverIndex()
      if (hix >= 0 && hix < pts.length) {
        const [hx, hy] = pts[hix]
        L.line(g, this.hoverX, plot.y, this.hoverX, T.y + 383 + geo.extra + geo.head, M('rgba(220,218,210,0.588)'), 1)
        L.disc(g, hx, hy, 3.5, lc)
        const v = hix === 0 ? s.open : s.c[hix - 1]
        const tt = hix === 0 ? s.t[0] : s.t[hix - 1] + 900
        const tlab = fmtAt(tt * 1000, w.week ? 'ddd HH:mm' : 'HH:mm') + ' ' + offsetLabel(w.start)
        const vlab = num(v, as.decimals), clab = pct((v / s.open - 1) * 100)
        const f1 = mono(11), f2 = mono(11, 700)
        const bw = width(g, tlab + '  ', f1) + width(g, vlab + '  ', f2) + width(g, clab, f1) + 18
        let box = rect(this.hoverX + 8, plot.y + 5, bw, 23)
        if (box.x + box.w > Tr - 4) box = rect(this.hoverX - 8 - bw, box.y, bw, 23)
        g.fillStyle = M('rgba(12,12,12,0.922)'); g.fillRect(box.x, box.y, box.w, box.h)
        g.strokeStyle = M('#262626'); g.strokeRect(box.x + 0.5, box.y + 0.5, box.w - 1, box.h - 1)
        let x = box.x + 9
        const by = box.y + box.h / 2 + 4
        text(g, x, by, tlab, f1, M('#7b7972')); x += width(g, tlab + '  ', f1)
        text(g, x, by, vlab, f2, M('#fefdf8')); x += width(g, vlab + '  ', f2)
        text(g, x, by, clab, f1, signText(v - s.open))
      }
    } else {
      const f = mono(11, 400, 1)
      const msg = this.loading ? t('wire', 'Loading 15-minute bars…') : t('wire', "No 15-minute bars for this window (market holiday, or older than Yahoo's 60 days).")
      const lines = L.layoutLines(g, msg, f, plot.w)
      const lh = f.px * 1.32
      lines.forEach((l, i) => L.textIn(g, plot.x, plot.y + plot.h / 2 - (lines.length * lh) / 2 + i * lh, plot.w, lh, l, f, M('#5b5750'), 'center'))
    }
    // releases lane
    const ry = T.y + 339 + geo.extra + geo.head
    L.textIn(g, Tr - 120, ry - 8, 107, 14, t('wire', 'RELEASES'), mono(9, 400, 2), M('#4e4a42'), 'right')
    const byTime = new Map<number, [number, number]>()
    for (const r of this.rel) { const k = Math.floor(r.time / 1000); const v = byTime.get(k) ?? [0, 0]; byTime.set(k, [v[0] + 1, Math.max(v[1], r.impact)]) }
    for (const [k, [n, imp]] of [...byTime].sort((a, b) => a[0] - b[0])) {
      const cx = this.xOf(k)
      L.poly(g, [[cx, ry - 6], [cx + 6, ry], [cx, ry + 6], [cx - 6, ry]], imp >= 3 ? M('#e8da9b') : M('#52565d'))
      if (n > 1) text(g, cx + 7, ry - 5, String(n), mono(9), M('#726f68'))
    }
    if (!this.connected) text(g, plot.x + 4, ry + 4, t('wire', 'calendar connecting…'), mono(9, 400, 1), M('#45423b'))
    // wire lane
    const wb = T.y + 381 + geo.extra + geo.head
    L.textIn(g, Tr - 120, wb - 16, 107, 14, t('wire', 'WIRE'), mono(9, 400, 2), M('#4e4a42'), 'right')
    const buckets = new Map<number, number>()
    const bs = bucketMinutes(w) * 60
    for (const it of this.wire) { const k = Math.floor(Math.floor(it.t / 1000) / bs); buckets.set(k, (buckets.get(k) ?? 0) + 1) }
    let maxN = 1
    for (const n of buckets.values()) maxN = Math.max(maxN, n)
    let lastNumR = -1e9
    for (const [k, n] of [...buckets].sort((a, b) => a[0] - b[0])) {
      const x = this.xOf(k * bs + bs / 2)
      const h = 9 + 9 * Math.sqrt(n / maxN)
      L.fillRound(g, x - 1.5, wb - h, 3, h, 1.5, M('#a2a1a1'))
      if (geo.phone && n >= 2) {
        if (x + 2 < lastNumR + 3) continue
        lastNumR = x + 2 + width(g, String(n), mono(9))
      }
      if (n >= 2) text(g, x + 2, wb - h - 2, String(n), mono(9), M('#726f68'))
    }
    if (!this.wire.length) text(g, plot.x + 4, wb - 4, t('wire', 'no headline archived for this window'), mono(9, 400, 1), M('#45423b'))
    void Tb
  }
  private paintGrid(g: CanvasRenderingContext2D) {
    const geo = this.geo
    const ty = geo.timeline.y + geo.timeline.h - 1 + 27
    const movesT = t('wire', 'MOVES OF THE WINDOW')
    const tf = mono(10, 400, 2.3)
    text(g, geo.grid.x, ty, movesT, tf, M('#595953'))
    const tw = width(g, movesT + ' ', tf)
    if (geo.gridTwoLines) paragraph(g, this.gridSubtitle(), mono(10), geo.grid.x, ty + 16, geo.grid.w, 16, M('#51514e'))
    else text(g, geo.grid.x + tw + 2, ty, this.gridSubtitle(), mono(10), M('#51514e'))
    geo.cards.forEach((c, i) => {
      if (i >= ASSETS.length) return
      const a = ASSETS[i], s = this.st[i]
      const sel = i === this.traced
      g.fillStyle = M('#0d0802'); g.fillRect(c.x, c.y, c.w, c.h)
      g.strokeStyle = sel ? M('#d2c38d') : M('#3f392a'); g.lineWidth = 1; g.strokeRect(c.x + 0.5, c.y + 0.5, c.w - 1, c.h - 1)
      text(g, c.x + 10, c.y + 26, assetName(i).toUpperCase(), condensed(14, 700, 0.5), M('#fefdf8'))
      L.textIn(g, c.x, c.y + 10, c.w - 10, 20, pctText(s?.chg ?? NaN), mono(14, 700), statOk(s) ? (s.chg >= 0 ? posCard() : negCard()) : M('#5f5d57'), 'right')
      const sr = rect(c.x + 10, c.y + 38, c.w - 20, c.h - 73)
      if (statOk(s)) {
        const lo = Math.min(s.lo, s.open), hi0 = Math.max(s.hi, s.open)
        const hi = hi0 + (hi0 - lo < 1e-12 ? 1 : 0)
        const pts = this.points(i, sr, lo, hi)
        const up = s.chg >= 0
        const lc = up ? posSpark() : negSpark()
        const sb = sr.y + sr.h
        g.beginPath(); pts.forEach(([x, y], k) => (k ? g.lineTo(x, y) : g.moveTo(x, y)))
        g.lineTo(pts[pts.length - 1][0], sb + 4); g.lineTo(pts[0][0], sb + 4); g.closePath()
        const f = g.createLinearGradient(0, sr.y, 0, sb + 4)
        f.addColorStop(0, up ? M('rgba(18,70,74,0.667)') : M('rgba(80,26,28,0.667)')); f.addColorStop(1, M('rgba(13,8,2,0)'))
        g.fillStyle = f; g.fill()
        const yo = sb - ((s.open - lo) / (hi - lo)) * sr.h
        L.line(g, sr.x, yo, sr.x + sr.w, yo, M('#3a3a3a'), 1, 'butt', [1, 2])
        g.beginPath(); pts.forEach(([x, y], k) => (k ? g.lineTo(x, y) : g.moveTo(x, y))); g.strokeStyle = lc; g.lineWidth = 1.3; g.stroke()
        L.disc(g, pts[pts.length - 1][0], pts[pts.length - 1][1], 3, up ? lc : M('#fe8d8f'))
      } else L.textIn(g, sr.x, sr.y, sr.w, sr.h, this.loading ? t('wire', 'loading…') : t('wire', 'no bars'), mono(9, 400, 1), M('#45423b'), 'center')
      const cb = c.y + c.h - 1
      text(g, c.x + 10, cb - 11, t('wire', 'O') + ' ' + (statOk(s) ? num(s.open, a.decimals) : dash()), mono(11), M('#545049'))
      L.textIn(g, c.x, cb - 23, c.w - 10, 16, t('wire', 'C') + ' ' + (statOk(s) ? num(s.close, a.decimals) : dash()), mono(11), M('#7d7a74'), 'right')
    })
  }
}

function nextLocalDay(tm: number): number { const d = new Date(tm); return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime() }

/** ✣ (four diagonal strokes and a small cross). */
export function star(g: CanvasRenderingContext2D, cx: number, cy: number, arm: number, cross: number, c: string, w: number) {
  for (let k = 0; k < 4; k++) { const a = (k * Math.PI) / 2 + Math.PI / 4; L.line(g, cx, cy, cx + Math.cos(a) * arm, cy + Math.sin(a) * arm, c, w) }
  L.line(g, cx - cross, cy, cx + cross, cy, c, w); L.line(g, cx, cy - cross, cx, cy + cross, c, w)
}
/** ui::drawBrackets. */
export function drawBrackets(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string, len: number, tl: boolean, br: boolean) {
  const q = { l: x + 1, t: y + 1, r: x + w - 1, b: y + h - 1 }
  g.strokeStyle = c; g.lineWidth = 2; g.lineCap = 'square'
  g.beginPath()
  if (tl) { g.moveTo(q.l + len, q.t); g.lineTo(q.l, q.t); g.lineTo(q.l, q.t + len) }
  if (br) { g.moveTo(q.r - len, q.b); g.lineTo(q.r, q.b); g.lineTo(q.r, q.b - len) }
  g.stroke(); g.lineCap = 'butt'
}
