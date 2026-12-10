// Painted parts of News › Bank Research (Qt Columns.cpp): the page strip, the header-style dropdowns, the notes list
// grouped by day, the left column's tabs / header band / sources footer, and the bank registry.
import { t } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { mix } from '../../../core/theme'
import { typeLabel, type Bank, type Note, type Assets } from '../../../api/banks'
import { Painted, Smooth } from '../kit/painted'
import { M, rgba, mono, cond, disp, sans, W, textIn, textAt, tw, fill, dot, rrect, elide, measureCtx, qdate, qday, dayKey, todayKey, addDays, wrapLines, hit, type Rect } from '../kit/qt'
import { look, blink, blockCursor, drawLogo, iconBank, iconDoc, iconNews, iconDb, iconSignal } from './look'

export const tb = (s: string, ...a: unknown[]) => t('banks', s, ...a)

// ================================================================================================ strip
export class Strip extends Painted {
  badge = ''
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    const gr = g.createLinearGradient(0, 0, 0, H)
    gr.addColorStop(0, M('#1a1305')); gr.addColorStop(1, look.strip())
    g.fillStyle = gr; g.fillRect(0, 0, Wd, H)
    fill(g, 0, H - 1, Wd, 1, look.stripBorder())
    iconBank(g, 13, 11, 11, 11, M('#d6c27a'))
    dot(g, 37, 17, 2.6, blink.on ? look.dot() : mix(look.dot(), look.strip(), 0.5))
    let f = mono(11, W.Normal, 1.8)
    let title = tb('GLOBAL BANKING NETWORK — LIVE SURVEILLANCE')
    const bf = mono(10, W.Bold, 0.4)
    const bw = tw(g, this.badge, bf) + 22
    const showBadge = 50 + tw(g, title, f) + 20 + 14 + bw <= Wd
    if (!showBadge && 50 + tw(g, title, f) + 14 > Wd) { f = mono(10, W.Normal, 0.6); title = elide(g, title, f, Wd - 50 - 14) }
    textAt(g, title, 50, 21, f, look.dim())
    blockCursor(g, 50 + tw(g, title, f) + 2, 10, 6, 14)
    if (!showBadge) return
    const bx = Wd - 14 - bw, by = 8
    const bg = g.createLinearGradient(0, by, 0, by + 20)
    bg.addColorStop(0, M('#524604')); bg.addColorStop(1, M('#3a3103'))
    g.fillStyle = bg; g.strokeStyle = look.badgeBorder(); g.lineWidth = 1
    rrect(g, bx + 0.5, by + 0.5, bw - 1, 19, 2); g.fill(); g.stroke()
    dot(g, bx + 8, by + 10, 1.6, look.badgeText())
    textIn(g, this.badge, bx + 14, by, bw - 14, 20, bf, look.badgeText())
  }
}

// ================================================================================================ dropdown
export class DropButton extends Painted {
  labels: string[] = []
  keys: string[] = []
  cur = 0
  hover = false
  onOpen: (x: number, y: number) => void = () => {}
  setItems(l: string[], k: string[]) { const keep = this.currentKey(); this.labels = l; this.keys = k; this.cur = Math.max(0, k.indexOf(keep)); this.update() }
  setCurrentKey(key: string) { const i = this.keys.indexOf(key); if (i >= 0) { this.cur = i; this.update() } }
  currentKey() { return this.keys[this.cur] ?? '' }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, look.dropBg())
    g.strokeStyle = this.hover ? M('#3a3620') : M('#131209'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, Wd - 1, H - 1)
    const label = this.labels[this.cur] ?? ''
    let f = mono(12, W.Medium, 0.9)
    for (const c of [mono(12, W.Medium, 0.9), mono(12, W.Medium, 0), mono(11, W.Medium, 0)]) { f = c; if (tw(g, label, c) <= Wd - 36) break }
    textIn(g, elide(g, label, f, Wd - 36), 11, 0, Wd - 30, H, f, M('#f8f8f6'))
    g.strokeStyle = M('#f8f8f6'); g.lineWidth = 1.8; g.lineCap = 'round'; g.lineJoin = 'round'
    const cx = Wd - 16, cy = H / 2
    g.beginPath(); g.moveTo(cx - 4, cy - 2); g.lineTo(cx, cy + 2); g.lineTo(cx + 4, cy - 2); g.stroke()
    g.lineCap = 'butt'; g.lineJoin = 'miter'
  }
  mouseMove() { this.setCursor('pointer'); if (!this.hover) { this.hover = true; this.update() } this.showTip(this.labels[this.cur] ?? '') }
  leave() { this.hover = false; this.update() }
  mousePress() { this.onOpen(0, this.h + 2) }
}

// ================================================================================================ notes list
function ageText(ms: number) {
  const s = Math.floor((Date.now() - ms) / 1000)
  if (s < 3600) return `${Math.max(1, Math.floor(s / 60))}m`
  if (s < 48 * 3600) return `${Math.floor(s / 3600)}h`
  return `${Math.floor(s / 86400)}d`
}
function groupOf(iso: string | null) {
  const d = iso ? dayKey(iso) : '', today = todayKey()
  if (d === today) return tb('TODAY')
  if (d === addDays(today, -1)) return tb('YESTERDAY')
  if (!iso) return ''
  return qdate(iso, d.slice(0, 4) === today.slice(0, 4) ? 'ddd d MMM' : 'd MMM yyyy').toUpperCase()
}
function wrapWords(g: CanvasRenderingContext2D, text: string, f: ReturnType<typeof cond>, w: number, maxLines: number) {
  const lines: string[] = []
  let cur = ''
  for (const word of text.split(' ').filter(Boolean)) {
    const cand = cur ? cur + ' ' + word : word
    if (tw(g, cand, f) <= w || !cur) cur = cand
    else { lines.push(cur); cur = word }
  }
  if (cur) lines.push(cur)
  if (lines.length > maxLines) { const last = lines.slice(maxLines - 1).join(' '); lines.length = maxLines - 1; lines.push(elide(g, last, f, w)) }
  return lines
}
interface Item { note: number; group: string; y: number; h: number; lines: string[] }
const TITLE_X = 38
export class NoteList extends Painted {
  notes: Note[] = []
  items: Item[] = []
  selected = ''
  hover = -1
  pressed = -1
  forcedHover = -1
  bankOf: (id: string) => Bank | undefined = () => undefined
  emptyTitle = ''; emptyBody = ''; emptyLink = ''; emptyUrl = ''
  linkRect: Rect | null = null
  layoutDay = ''
  scroll = new Smooth(() => this.update(), 'cubic', 150)
  onOpen: (id: string) => void = () => {}
  setNotes(n: Note[]) { this.notes = n; this.hover = -1; this.relayout(); this.update() }
  setEmpty(t0: string, b: string, l: string, u: string) { this.emptyTitle = t0; this.emptyBody = b; this.emptyLink = l; this.emptyUrl = u; this.update() }
  relayout() {
    this.items = []
    this.layoutDay = todayKey()
    const g = measureCtx(), f = cond(16, W.DemiBold)
    const twd = this.w - TITLE_X - 12
    let y = 0, group = ''
    this.notes.forEach((n, i) => {
      const gname = groupOf(n.published)
      if (gname !== group) { group = gname; this.items.push({ note: -1, group: gname, y, h: 24, lines: [] }); y += 24 }
      const lines = wrapWords(g, n.title, f, twd, 2)
      const h = 57 + 18 * lines.length
      this.items.push({ note: i, group: '', y, h, lines }); y += h
    })
    this.scroll.max = Math.max(0, y + 10 - this.h); this.scroll.clamp()
  }
  resized() { this.relayout() }
  rowTop(row: number) { return this.items.find((it) => it.note === row)?.y ?? 0 }
  itemAt(y: number) { for (const it of this.items) if (it.note >= 0 && y >= it.y && y < it.y + it.h) return it.note; return -1 }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    if (this.layoutDay !== todayKey()) this.relayout()
    fill(g, 0, 0, Wd, H, look.leftBg())
    if (!this.notes.length) {
      textAt(g, this.emptyTitle, 12, 16 + 14, mono(10, W.Bold, 2), look.groupLabel())
      const bf = sans(12)
      const ls = this.emptyBody ? wrapLines(g, this.emptyBody, bf, Wd - 24) : []
      ls.forEach((l, i) => textAt(g, l, 12, 42 + 13 + i * 16, bf, M('#8f8b80')))
      this.linkRect = null
      if (this.emptyLink) {
        const y = 42 + ls.length * 16 + 12
        this.linkRect = { x: 12, y, w: Wd - 24, h: 18 }
        textIn(g, this.emptyLink, 12, y, Wd - 24, 18, mono(10, W.Bold, 1.5), look.gold())
      }
      return
    }
    const S = this.scroll.pos
    const fBank = disp(13, W.Bold, 0.7), fCat = mono(10, W.Normal, 0.2), fAge = mono(10), fTitle = cond(16, W.DemiBold), fFoot = mono(9, W.Normal, 0.6), fGroup = mono(10, W.Bold, 1.4)
    for (const it of this.items) {
      const y = it.y - S
      if (y + it.h < 0 || y > H) continue
      if (it.note < 0) { textAt(g, it.group, 8, y + 15, fGroup, look.groupLabel()); continue }
      const n = this.notes[it.note]
      const sel = n.id === this.selected, hov = it.note === this.hover || it.note === this.forcedHover, prs = it.note === this.pressed
      if (sel || hov) {
        const gr = g.createLinearGradient(0, 0, Wd, 0)
        if (sel) { gr.addColorStop(0, M('#3e3205')); gr.addColorStop(0.42, M('#302a0b')); gr.addColorStop(0.75, M('#231b04')); gr.addColorStop(1, M('#120802')) }
        else { gr.addColorStop(0, M('#282205')); gr.addColorStop(0.42, M('#1a1605')); gr.addColorStop(0.7, look.leftBg()); gr.addColorStop(1, look.leftBg()) }
        g.fillStyle = gr; g.fillRect(0, y, Wd, it.h)
      }
      const dx = prs || hov || sel ? -3 : 0
      fill(g, 0, y + it.h - 1, Wd, 1, look.rowSep())
      g.save(); g.translate(dx, 0)
      const b = this.bankOf(n.bankId)
      drawLogo(g, b, 8, y + 7, 18)
      const bn = b ? b.shortName : n.bankId.toUpperCase()
      textAt(g, bn, 33, y + 21, fBank, look.white())
      const cx = 33 + tw(g, bn, fBank) + 6
      const cat = !n.topic || n.type === 'FORECASTS' ? typeLabel(n.type) : n.topic.toUpperCase()
      const rightX = Wd - 11
      const catE = elide(g, cat, fCat, rightX - 40 - cx)
      const cw = tw(g, catE, fCat) + 12
      if (!sel) { g.strokeStyle = M('#1a1712'); g.fillStyle = rgba(0, 0, 0, hov ? 70 : 255); g.lineWidth = 1; g.fillRect(cx, y + 7, cw, 18); g.strokeRect(cx + 0.5, y + 7.5, cw - 1, 17) }
      textIn(g, catE, cx + 6, y + 7, cw, 18, fCat, M('#e6cf72'))
      textIn(g, ageText(n.published ? Date.parse(n.published) : 0), rightX - 60, y + 7, 60, 16, fAge, look.age(), 'right')
      it.lines.forEach((l, k) => textAt(g, l, TITLE_X, y + 43 + 18 * k, fTitle, look.white()))
      const fy = y + 43 + 18 * (it.lines.length - 1) + 21
      iconDoc(g, TITLE_X, fy - 8, 8, 9, look.dimmer())
      textAt(g, n.type === 'PODCAST' ? tb('PODCAST · LISTEN IN THE BROWSER ↗') : n.type === 'VIDEO' ? tb('VIDEO · WATCH ON YOUTUBE ↗')
        : !n.pdfUrl ? tb('WEB · OPEN IN TERMINAL') : tb('PDF · OPEN IN TERMINAL'), TITLE_X + 12, fy, fFoot, look.dimmer())
      g.restore()
    }
  }
  wheel(dy: number, x: number, y: number, e: WheelEvent) {
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy); else this.scroll.by(dy > 0 ? 80 : -80)
    this.mouseMove(x, y)
    return true
  }
  mouseMove(x: number, y: number) {
    if (!this.notes.length) { this.setCursor(this.linkRect && hit(this.linkRect, x, y) ? 'pointer' : 'default'); return }
    const h = this.itemAt(y + this.scroll.pos)
    if (h !== this.hover) { this.hover = h; this.setCursor(h >= 0 ? 'pointer' : 'default'); this.update() }
  }
  mousePress(x: number, y: number) {
    if (!this.notes.length) { if (this.linkRect && hit(this.linkRect, x, y) && this.emptyUrl) openWebLink(this.emptyUrl); return }
    this.pressed = this.itemAt(y + this.scroll.pos); this.update()
  }
  mouseRelease(x: number, y: number) {
    void x
    const r = this.itemAt(y + this.scroll.pos)
    if (r >= 0 && r === this.pressed) this.onOpen(this.notes[r].id)
    this.pressed = -1; this.update()
  }
  leave() { this.hover = -1; this.pressed = -1; this.update() }
}

// ================================================================================================ left column frame
const TABS = ['RESEARCH', 'NEWS', 'DATA', 'FILINGS']
const HEADS = ['BANK RESEARCH — DAILY PDFS', 'BANK NEWS — QUICK READS', 'SOURCES — WHO IS READ', 'FILINGS — SEC EDGAR']
export class LeftFrame extends Painted {
  tab = 0
  tabHover = -1
  phone = false
  footerText = ''
  publishedToday = 0
  librarySize = 0
  onTab: (i: number) => void = () => {}
  dy() { return this.phone ? 7 : 0 }
  tabRect(i: number): Rect {
    const xs = [0, 106, 196, 273], ws = [91, 80, 72, 89]
    const k = this.w / 362
    const f = mono(this.w < 340 ? 11 : 12, W.Bold, this.w < 340 ? 0.4 : 1.5)
    const g = measureCtx()
    const need: number[] = []
    let total = 0, fits = true
    for (let tt = 0; tt < 4; tt++) { need[tt] = 17 + tw(g, tb(TABS[tt]), f) + 6; total += need[tt]; if (need[tt] > ws[tt] * k) fits = false }
    if (fits) return { x: xs[i] * k, y: 0, w: ws[i] * k, h: 29 + this.dy() }
    const gap = Math.max(2, (this.w - 12 - total) / 3)
    let x = 6
    for (let tt = 0; tt < i; tt++) x += need[tt] + gap
    return { x, y: 0, w: need[i], h: 29 + this.dy() }
  }
  footerLines(): string[] {
    const f = mono(8, W.Normal, 1)
    const all = wrapLines(measureCtx(), this.footerText, f, this.w - 18)
    if (this.h < 760 && all.length > 3) {
      const l = all.slice(0, 3)
      l[2] = elide(measureCtx(), all.slice(2).join(' '), f, this.w - 18)
      return l
    }
    return all
  }
  footerHeight() { const n = this.footerLines().length; return this.h < 760 ? Math.max(36, Math.ceil(n * 11) + 8) : Math.max(46, Math.ceil(n * 11) + 8) }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, look.leftBg())
    fill(g, Wd - 1, 0, 1, H, look.colBorder())
    const sp = Wd < 340 ? 0.4 : 1.5, px = Wd < 340 ? 11 : 12
    for (let i = 0; i < 4; i++) {
      const r = this.tabRect(i)
      const on = i === this.tab, hov = i === this.tabHover
      if (on) {
        const gr = g.createLinearGradient(0, r.y, 0, r.y + r.h)
        gr.addColorStop(0, M('#2a1a03')); gr.addColorStop(1, M('#4c2d04'))
        g.fillStyle = gr; g.fillRect(r.x, r.y, r.w, r.h)
        fill(g, r.x, r.y + r.h - 3, r.w, 3, look.goldBright())
      }
      const c = on ? look.goldTitle() : hov ? M('#a39f86') : look.tabInactive()
      const iy = r.y + r.h / 2 - 5
      if (i === 0) iconDoc(g, r.x + 4, iy, 9, 10, c); else if (i === 1) iconNews(g, r.x + 4, iy, 9, 10, c); else if (i === 2) iconDb(g, r.x + 4, iy, 9, 10, c); else iconSignal(g, r.x + 4, iy, 9, 10, c)
      textIn(g, tb(TABS[i]), r.x + 17, r.y, r.w, r.h, mono(px, on ? W.Bold : W.Medium, sp), c)
    }
    const d = this.dy()
    fill(g, 0, 29 + d, Wd - 1, 51, look.band())
    fill(g, 0, 29 + d + 51, Wd - 1, 1, look.bandBorder())
    iconDoc(g, 13, 51 + d, 10, 12, M('#d6c27a'))
    const counts = tb('%1 today ·', this.publishedToday) + ' ' + this.librarySize
    const countsW = tw(g, counts, mono(10))
    const head = tb(HEADS[this.tab])
    const avail = (this.tab <= 1 ? Wd - 11 - countsW - 12 : Wd) - 34 - 10
    let hf = mono(10, W.Normal, 1.2)
    if (tw(g, head, hf) > avail) hf = mono(10)
    textAt(g, elide(g, head, hf, avail), 34, 52 + d, hf, M('#67624f'))
    blockCursor(g, 35, 58 + d, 7, 13)
    if (this.tab <= 1) textAt(g, counts, Wd - 11 - countsW, 52 + d, mono(10), M('#5c5a50'))
    const ff = mono(8, W.Normal, 1)
    const lines = this.footerLines()
    let y = H - this.footerHeight() + 2 + 8
    for (const l of lines) { textAt(g, l, 9, y, ff, look.footer()); y += 11 }
  }
  mouseMove(x: number, y: number) {
    if (y > this.h - this.footerHeight() && this.h < 760) this.showTip(this.footerText); else this.hideTip()
    let h = -1
    for (let i = 0; i < 4; i++) if (hit(this.tabRect(i), x, y)) h = i
    if (h !== this.tabHover) { this.tabHover = h; this.setCursor(h >= 0 ? 'pointer' : 'default'); this.update() }
  }
  leave() { this.tabHover = -1; this.update() }
  mousePress(x: number, y: number) { for (let i = 0; i < 4; i++) if (hit(this.tabRect(i), x, y)) { this.onTab(i); return } }
}

// ================================================================================================ registry
const ROW_TOP = 49
export const registryFullHeight = () => ROW_TOP + 21 * 35 + 4
export class Registry extends Painted {
  banks: Bank[] = []
  assets: Record<string, Assets> = {}
  selected = ''
  hover = -1
  scroll = new Smooth(() => this.update(), 'cubic', 150)
  onClick: (id: string) => void = () => {}
  rowH() { const fit = (this.h - ROW_TOP - 4) / 21; return Math.max(28, Math.min(this.h > 1100 ? 46 : 35, fit)) }
  maxOffset() { return Math.max(0, ROW_TOP + 21 * this.rowH() + 4 - this.h) }
  resized() { this.scroll.max = this.maxOffset(); this.scroll.clamp() }
  rowAt(y: number) { const i = Math.floor((y + this.scroll.pos - ROW_TOP) / this.rowH()); return y >= ROW_TOP && i >= 0 && i < this.banks.length ? i : -1 }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, look.rightBg())
    fill(g, 0, 0, 1, H, M('#1f1e1b'))
    dot(g, 16, 26, 2.6, blink.on ? M('#978f57') : M('#5a5536'))
    const fh = mono(10, W.Normal, 2.3)
    textAt(g, tb('BANK REGISTRY — SYSTEMIC'), 29, 19, fh, look.regHeader())
    const l2 = tb('INSTITUTIONS')
    textAt(g, l2, 29, 35, fh, look.regHeader())
    blockCursor(g, 29 + tw(g, l2, fh) + 2, 26, 7, 13)
    fill(g, 0, 47, Wd, 1, M('#3a3214'))
    const fi = mono(12), fn = disp(12, W.Bold, 0.5), fv = mono(12), fc = mono(10, W.Bold, 0.2)
    const rh = this.rowH()
    g.save(); g.beginPath(); g.rect(0, 48, Wd, H - 48); g.clip()
    this.banks.forEach((b, i) => {
      const y = ROW_TOP + i * rh - this.scroll.pos
      if (y + rh < 48 || y > H) return
      const sel = b.id === this.selected, hov = i === this.hover
      if (sel || hov) fill(g, 1, y, Wd - 1, rh, sel ? look.rowSel() : M('#14110a'))
      if (sel) fill(g, 1, y, 3, rh, look.selBar())
      fill(g, 1, y + rh - 1, Wd - 1, 1, look.regSep())
      const cy = y + rh / 2
      textIn(g, String(i + 1).padStart(2, '0'), 11, y, 24, rh, fi, look.regIndex())
      drawLogo(g, b, 34, cy - 9, 18)
      const tt = '• ' + b.ticker
      const cw = Math.max(30, tw(g, tt, fc) + 9)
      const chip = { x: Wd - 7 - cw, y: cy - 10, w: cw, h: 20 }
      const on = !!b.ticker
      const at = this.assets[b.id]?.text ?? '—'
      const vw = tw(g, at, fv)
      textIn(g, at, chip.x - 9 - vw - 2, y, vw + 2, rh, fv, look.regValue(), 'right')
      const nw = chip.x - 9 - vw - 10 - 60
      textIn(g, elide(g, b.name, fn, nw), 60, y, nw, rh, fn, look.white())
      g.strokeStyle = on ? look.chipBorder() : M('#2a2720'); g.fillStyle = on ? look.chipBg() : look.chipOffBg(); g.lineWidth = 1
      g.fillRect(chip.x, chip.y, chip.w, chip.h); g.strokeRect(chip.x + 0.5, chip.y + 0.5, chip.w - 1, chip.h - 1)
      textIn(g, on ? tt : '—', chip.x, chip.y, chip.w, chip.h, fc, on ? look.chipText() : look.chipOffText(), 'center')
    })
    g.restore()
  }
  wheel(dy: number, _x: number, _y: number, e: WheelEvent) {
    this.scroll.max = this.maxOffset()
    if (this.scroll.max <= 0) return false
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy); else this.scroll.by(dy > 0 ? 70 : -70)
    return true
  }
  mouseMove(_x: number, y: number) {
    const h = this.rowAt(y)
    if (h !== this.hover) { this.hover = h; this.setCursor(h >= 0 ? 'pointer' : 'default'); this.update() }
    if (h < 0) { this.hideTip(); return }
    const b = this.banks[h], a = this.assets[b.id]
    let tip = `${b.legalName} · ${b.cityText}\n`
    // asOf and filed are days, not instants: qday, as qdate read them a day early west of UTC
    if (a && a.value != null) tip += tb('Total assets %1 %2 bn · balance sheet %3<br>%4 filed %5 · SEC EDGAR XBRL', a.currency, (a.value / 1e9).toLocaleString('en-US', { minimumFractionDigits: 1, maximumFractionDigits: 1 }),
      a.asOf ? qday(a.asOf, 'd MMM yyyy') : '', a.form, a.filed ? qday(a.filed, 'd MMM yyyy') : '').replace('<br>', '\n')
    else tip += tb('Total assets: loading from SEC EDGAR…')
    tip += '\n' + b.fsbText + (b.ticker ? ` · NYSE: ${b.ticker}` : '')
    this.showTip(tip)
  }
  mousePress(_x: number, y: number) { const r = this.rowAt(y); if (r >= 0) this.onClick(this.banks[r].id) }
  leave() { this.hover = -1; this.update() }
}
