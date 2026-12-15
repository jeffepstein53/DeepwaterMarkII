// Painted parts of News › News Feed (Qt FeedWidgets): MARKET WIRE header, headline ticker, the scrolling column (lead
// story, topic filters, cards; on phones the first latest headlines too) and the LATEST HEADLINES panel.
import { isDark } from '../../../core/theme'
import type { Story } from '../../../api/news'
import { Painted, Smooth, compact } from '../kit/painted'
import { M, rgba, mono, cond, sans, W, textIn, tw, fill, frame, dot, line, wrapMax, measureCtx, qdate, hit, type Rect } from '../kit/qt'
import { FeedState, tn, sourceLabel, topicName, primaryTopic, timeOf, ageUpper, ageLower, ageCompact, drawStoryImage, impactOf, TOPIC_BITS, IMPACT_HALF_LIFE_H, type HeadSort } from './state'

function brackets(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, c: string, len: number, tl: boolean, tr: boolean, bl: boolean, br: boolean) {
  g.strokeStyle = c; g.lineWidth = 2; g.lineCap = 'square'
  const L = x + 1, T = y + 1, R = x + w - 1, B = y + h - 1
  g.beginPath()
  if (tl) { g.moveTo(L + len, T); g.lineTo(L, T); g.lineTo(L, T + len) }
  if (tr) { g.moveTo(R - len, T); g.lineTo(R, T); g.lineTo(R, T + len) }
  if (bl) { g.moveTo(L + len, B); g.lineTo(L, B); g.lineTo(L, B - len) }
  if (br) { g.moveTo(R - len, B); g.lineTo(R, B); g.lineTo(R, B - len) }
  g.stroke(); g.lineCap = 'butt'
}

// ================================================================================================ header
interface HHit { r: Rect; id: string }
export class WireHeader extends Painted {
  count = 0
  live = true
  hover = -1
  caption = true
  hidden: string[] = []
  onMore: (x: number, y: number, ids: string[]) => void = () => {}
  constructor(private st: FeedState) { super() }
  hits(): HHit[] {
    const g = measureCtx()
    const out: HHit[] = []
    const f = mono(11, W.Bold, 0.8)
    const langW = 22 + tw(g, 'FR…', mono(11, W.Bold)) + 7
    const langX = this.w - 14 - tw(g, tn('%1 STORIES', '000'), mono(10, W.Normal, 1.5)) - 9 - langW
    const liveClock = 12 + 52 + 11 + 82, captionW = 209
    let shown = [...this.st.sources()]
    this.hidden = []
    if (compact(this.w)) {
      this.caption = false
      const rowW = (more: boolean) => shown.reduce((a, s) => a + tw(g, sourceLabel(s.name), f) + 24, 12) + (more ? 50 : 0)
      for (let pass = 0; pass < 2 && rowW(this.hidden.length > 0) > this.w - 12; pass++)
        for (let i = shown.length - 1; i >= 0 && rowW(this.hidden.length > 0) > this.w - 12; i--)
          if (pass === 1 || this.st.sourcesOff.has(shown[i].id)) { this.hidden.unshift(shown[i].id); shown.splice(i, 1) }
      let x = 12
      for (const s of shown) { const w = tw(g, sourceLabel(s.name), f) + 18; out.push({ r: { x, y: 47, w, h: 32 }, id: s.id }); x += w + 6 }
      if (this.hidden.length) out.push({ r: { x, y: 47, w: 44, h: 32 }, id: 'more' })
      out.push({ r: { x: langX, y: 6, w: langW, h: 29 }, id: 'lang' })
      return out
    }
    const chipsW = (l: typeof shown, more: boolean) => l.reduce((a, s) => a + tw(g, sourceLabel(s.name), f) + 24, 0) + (more ? 44 : 0)
    this.caption = 236 + chipsW(shown, false) + liveClock + captionW < langX
    const fits = () => 236 + chipsW(shown, this.hidden.length > 0) + liveClock + (this.caption ? captionW : 8) < langX
    for (let pass = 0; pass < 2 && !fits(); pass++)
      for (let i = shown.length - 1; i >= 0 && !fits(); i--)
        if (pass === 1 || this.st.sourcesOff.has(shown[i].id)) { this.hidden.unshift(shown[i].id); shown.splice(i, 1) }
    let x = 236
    for (const s of shown) { const w = tw(g, sourceLabel(s.name), f) + 18; out.push({ r: { x, y: 9, w, h: 23 }, id: s.id }); x += w + 6 }
    if (this.hidden.length) out.push({ r: { x, y: 9, w: 38, h: 23 }, id: 'more' })
    out.push({ r: { x: langX, y: 10, w: langW, h: 21 }, id: 'lang' })
    return out
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#040302'))
    {
      const tf = cond(31, W.Bold), s = tn('MARKET WIRE')
      const w0 = tw(g, s, tf)
      g.save(); g.translate(14, 0)
      // Qt's QFont::setStretch(100 · 142 / w0) renders this much narrower on CoreText (measured on the Qt app: ≈ (142 / w0)²)
      if (w0 > 142) g.scale(Math.max(0.6, Math.pow(142 / w0, 2)), 1)
      textIn(g, s, 0, 0, 400, 41, tf, M('#f6d24a'))
      g.restore()
    }
    const phone = compact(Wd)
    if (!phone) textIn(g, tn('SOURCES'), 178, 8, 60, 22, mono(9, W.Normal, 2), M('#b7b1a8'))
    const hs = this.hits()
    let after = 236
    hs.forEach((h, i) => {
      const r = h.r
      if (h.id === 'lang') return
      if (h.id === 'more') {
        fill(g, r.x, r.y, r.w, r.h, this.hover === i ? M('#14100a') : M('#040302'))
        frame(g, r.x, r.y, r.w, r.h, M('#2a2418'))
        textIn(g, `+${this.hidden.length}`, r.x, r.y, r.w, r.h, mono(11, W.Bold), M('#a9a59a'), 'center')
        if (!phone) after = r.x + r.w
        return
      }
      const src = this.st.sources().find((s) => s.id === h.id)
      const name = src ? sourceLabel(src.name) : h.id
      const on = !this.st.sourcesOff.has(h.id)
      const err = !!this.st.sourceError(h.id)
      fill(g, r.x, r.y, r.w, r.h, on ? (this.hover === i ? M('#352a03') : M('#231c01')) : (this.hover === i ? M('#14100a') : M('#040302')))
      frame(g, r.x, r.y, r.w, r.h, on ? M('#464127') : M('#2a2418'))
      textIn(g, name, r.x, r.y, r.w, r.h, mono(11, W.Bold, 0.8), on ? (err ? M('#c9a9a0') : M('#fdfaf0')) : M('#6d6a60'), 'center')
      if (!phone) after = r.x + r.w
    })
    if (phone) after = 156
    const liveText = this.live ? tn('LIVE') : tn('STALE')
    const lf = mono(10, W.Normal, 1)
    const live = { x: after + 12, y: 9, w: Math.max(52, tw(g, liveText, lf) + 24), h: 22 }
    frame(g, live.x, live.y, live.w, live.h, M('#2e2a1e'))
    dot(g, live.x + 10, live.y + 11, 2.6, this.live ? M('#cfab46') : M('#5b5a54'))
    textIn(g, liveText, live.x + 17, live.y, live.w, live.h, lf, M('#7f7d73'))
    const cf = mono(14, W.Medium)
    const last = hs[hs.length - 1].r
    if (!phone || live.x + live.w + 11 + tw(g, '00:00:00', cf) < last.x - 8) textIn(g, qdate(Date.now(), 'HH:mm:ss'), live.x + live.w + 11, 0, 100, 41, cf, M('#d6bb9a'))
    textIn(g, tn('%1 STORIES', this.count), Wd - 314, 0, 300, 41, mono(10, W.Normal, 1.5), M('#4d4b47'), 'right')
    const frOk = this.st.fr && this.st.usable()
    fill(g, last.x, last.y, last.w, last.h, this.hover === hs.length - 1 ? M('#3a2a0c') : M('#241806'))
    frame(g, last.x, last.y, last.w, last.h, M('#5e4b1e'))
    g.strokeStyle = M('#e5c99a'); g.lineWidth = 1
    const gx = last.x + 8, gy = last.y + last.h / 2
    line(g, gx, gy - 3, gx + 6, gy - 3); line(g, gx + 3, gy - 5, gx + 3, gy - 3); line(g, gx + 1, gy + 3, gx + 5, gy - 2); line(g, gx + 6, gy + 5, gx + 8, gy); line(g, gx + 8, gy, gx + 10, gy + 5)
    const lang = !this.st.fr ? 'EN' : !this.st.usable() ? 'EN' : this.st.translating() ? 'FR…' : 'FR'
    textIn(g, lang, last.x + 22, last.y, last.w, last.h, mono(11, W.Bold), M('#e5c99a'))
    const cap = this.st.fr && !this.st.usable() ? tn('FR UNAVAILABLE') : frOk ? tn('AUTO-TRANSLATED') : tn('ORIGINAL')
    if (this.caption) textIn(g, cap, last.x - 209, 0, 200, 41, mono(9, W.Normal, 1.2), frOk ? M('#4a4742') : M('#8a5a52'), 'right')
    fill(g, 0, H - 1, Wd, 1, M('#0a0504'))
  }
  mouseMove(x: number, y: number) {
    const hs = this.hits()
    let h = -1
    hs.forEach((s, i) => { if (hit(s.r, x, y)) h = i })
    this.setCursor(h >= 0 ? 'pointer' : 'default')
    if (h >= 0 && hs[h].id === 'lang') this.showTip(tn('Headline language: original English or French translation (on this Mac).\n%1', this.st.tr?.text ?? ''))
    else if (h >= 0 && hs[h].id === 'more') this.showTip(tn('More sources'))
    else if (h >= 0) {
      const src = this.st.sources().find((s) => s.id === hs[h].id)
      const err = this.st.sourceError(hs[h].id)
      this.showTip((src?.site ?? '') + (err ? '\n' + tn('Last error: %1', err) : '') + '\n' + tn('Click to show / hide'))
    } else this.hideTip()
    if (h !== this.hover) { this.hover = h; this.update() }
  }
  leave() { this.hover = -1; this.update() }
  mousePress(x: number, y: number) {
    for (const h of this.hits()) {
      if (!hit(h.r, x, y)) continue
      if (h.id === 'lang') { this.st.fr = !this.st.fr; this.st.save(); this.st.emit('text'); this.st.emit('changed') }
      else if (h.id === 'more') this.onMore(h.r.x, h.r.y + h.r.h + 4, [...this.hidden])
      else {
        if (this.st.sourcesOff.has(h.id)) this.st.sourcesOff.delete(h.id); else this.st.sourcesOff.add(h.id)
        this.st.save(); this.st.emit('changed')
      }
      this.update(); return
    }
  }
}

// ================================================================================================ ticker
export class Ticker extends Painted {
  stories: Story[] = []
  strip: HTMLCanvasElement | null = null
  stripW = 0
  spans: [number, string][] = []
  offset = 0
  paused = false
  constructor(private st: FeedState) { super() }
  setStories(s: Story[]) { this.stories = s.slice(0, 24); this.rebuild() }
  rebuild() {
    this.spans = []
    if (!this.stories.length) { this.strip = null; this.update(); return }
    const g0 = measureCtx()
    const fa = cond(15, W.DemiBold)
    const items = this.stories.map((s) => {
      const a = ageLower(timeOf(s))
      const split = a.endsWith(' ago')
      const it = { age: split ? a.split(' ')[0] : a, ago: split ? 'ago' : '', title: this.st.tx(s.title), w: 0 }
      it.w = tw(g0, it.age + ' ', fa) + tw(g0, it.ago, fa) + 9 + tw(g0, it.title, fa) + 16 + 9 + 16
      return it
    })
    const total = Math.min(items.reduce((a, i) => a + i.w, 0), 30000)
    const dpr = 2
    const c = document.createElement('canvas')
    c.width = Math.ceil(total * dpr); c.height = 37 * dpr
    const g = c.getContext('2d')!
    g.scale(dpr, dpr)
    fill(g, 0, 0, total, 37, M('#060302'))
    let x = 0
    const base = 24
    const draw = (s: string, xx: number, col: string) => { g.font = fa.css; g.fillStyle = col; g.textBaseline = 'alphabetic'; g.fillText(s, xx, base) }
    for (let i = 0; i < items.length && x < total; i++) {
      const it = items[i]
      this.spans.push([x, this.stories[i].id])
      draw(it.age, x, M('#bbaa82'))
      let xx = x + tw(g, it.age + ' ', fa)
      draw(it.ago, xx, M('#a08d61'))
      xx += tw(g, it.ago, fa) + 9
      draw(it.title, xx, M('#f9f8f7'))
      xx += tw(g, it.title, fa) + 16
      g.fillStyle = M('#605c54'); g.beginPath(); g.moveTo(xx + 4.5, 14); g.lineTo(xx + 9, 18.5); g.lineTo(xx + 4.5, 23); g.lineTo(xx, 18.5); g.closePath(); g.fill()
      x += it.w
    }
    this.strip = c; this.stripW = total
    if (this.offset >= total) this.offset = 0
    this.update()
  }
  step(dtMs: number) {
    if (this.paused || !this.strip) return
    this.offset += (40 * Math.min(100, dtMs)) / 1000
    if (this.offset >= this.stripW) this.offset -= this.stripW
    this.repaintNow()
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#060302'))
    if (this.strip) for (let x = -this.offset; x < Wd; x += this.stripW) g.drawImage(this.strip, x, 0, this.stripW, 37)
    else textIn(g, tn('Waiting for the first headlines…'), 14, 0, Wd, H, mono(10, W.Normal, 1), M('#5b5750'))
    fill(g, 0, 36, Wd, 1, M('#0f0602'))
  }
  mouseMove() { this.paused = true; this.setCursor('pointer') }
  leave() { this.paused = false }
  mousePress(x: number) {
    if (!this.strip) return
    const sx = (x + this.offset) % this.stripW
    let id = ''
    for (const [x0, sid] of this.spans) if (x0 <= sx) id = sid
    if (id) this.st.onOpen(id)
  }
}

// ================================================================================================ headlines (core)
interface HRow { y: number; h: number; lines: string[] }
/** The tooltip of the LATEST / IMPACT switch. */
export function sortTip(m: HeadSort) {
  return m === 'latest' ? tn('Newest first')
    : tn("By impact, computed by Deepwater: the headline's topic rules (central bank, policy decision, inflation, jobs, GDP: 2 each; PMI, retail sales, earnings: 1; figures against expectations, a major economy: +1) counted twice, its market words (up to 4), +3 for a central bank's own release; halved every %1 hours of age.", IMPACT_HALF_LIFE_H)
}
export class HeadlinesCore {
  s: Story[] = []
  rows: HRow[] = []
  maxRows = -1
  width = 0
  constructor(private st: FeedState) {}
  /** The important headlines of the last 36 hours: newest first, or by impact score (newest first on a tie). */
  setStories(all: Story[]) {
    const now = Date.now(), cut = now - 36 * 3600e3
    const impact = this.st.headSort === 'impact'
    this.s = all.filter((x) => x.impact !== 0 && timeOf(x) >= cut).map((s, i) => ({ s, i, k: impact ? impactOf(s, now).total : 0 }))
      .sort((a, b) => b.k - a.k || timeOf(b.s) - timeOf(a.s) || a.i - b.i).map((x) => x.s).slice(0, 60)
    this.relayout(this.width)
  }
  /** The LATEST / IMPACT switch at the right of the title bar (panel coordinates). */
  sortRects(Wd: number): { r: Rect; m: HeadSort }[] {
    const g = measureCtx(), f = mono(9, W.Bold, 0.8)
    const out: { r: Rect; m: HeadSort }[] = []
    let x = Wd - 8
    for (const [m, label] of [['impact', tn('IMPACT')], ['latest', tn('LATEST')]] as [HeadSort, string][]) {
      const w = tw(g, label, f) + 12
      x -= w
      out.unshift({ r: { x, y: 8, w, h: 19 }, m })
      x -= 3
    }
    return out
  }
  sortAt(Wd: number, x: number, y: number): HeadSort | null { return this.sortRects(Wd).find((c) => hit(c.r, x, y))?.m ?? null }
  /** What the impact score of a row is made of (its tooltip, sorted by impact). */
  impactTip(i: number) {
    const p = impactOf(this.s[i])
    return tn('Impact %1 = (topic rules %2 + market words %3 + central bank release %4) × recency %5', p.total.toFixed(1), p.rules, p.market, p.official, p.recency.toFixed(2))
  }
  relayout(w: number) {
    this.width = w
    this.rows = []
    const g = measureCtx(), f = sans(16, W.DemiBold)
    let y = 39
    for (const s of this.s) {
      if (this.maxRows >= 0 && this.rows.length >= this.maxRows) break
      const lines = wrapMax(g, this.st.tx(s.title), f, w - 26, 3)
      const h = 15 + 22 + (lines.length - 1) * 21.5 + 19
      this.rows.push({ y, h, lines }); y += h
    }
  }
  contentHeight() { const l = this.rows[this.rows.length - 1]; return l ? Math.round(l.y + l.h) + 6 : 120 }
  rowAt(y: number) { return this.rows.findIndex((r) => y >= r.y && y < r.y + r.h) }
  paint(g: CanvasRenderingContext2D, X: number, Y: number, Wd: number, Hh: number, scroll: number, hover: number) {
    g.save(); g.translate(X, Y)
    fill(g, 0, 0, Wd, Hh, M('#040300'))
    g.strokeStyle = M('#392f24'); g.lineWidth = 1
    line(g, 0.5, 0, 0.5, Hh); line(g, Wd - 0.5, 0, Wd - 0.5, Hh)
    g.strokeStyle = M('#2a2316'); line(g, 0, 0.5, Wd, 0.5)
    g.save(); g.beginPath(); g.rect(1, 34, Wd - 2, Hh - 34); g.clip()
    const f = sans(16, W.DemiBold), mf = mono(10, W.Normal, 0.6), mb = mono(10, W.Bold, 0.6)
    this.rows.forEach((r, i) => {
      const y = r.y - scroll
      if (y > Hh || y + r.h < 0) return
      const s = this.s[i]
      if (i === hover) fill(g, 1, y, Wd - 2, r.h, M('#120d03'))
      const high = s.impact === 2
      let x = 12
      const lbl = high ? tn('HIGH IMPACT') : tn('IMPORTANT')
      textIn(g, lbl, x, y + 8, 200, 14, mf, high ? M('#b06a6a') : M('#c7b691'))
      x += tw(g, lbl, mf)
      textIn(g, '·', x, y + 8, 30, 14, mf, M('#4f4b43'), 'center'); x += 30
      textIn(g, sourceLabel(s.source), x - 2, y + 8, 200, 14, mb, M('#fefdf9'))
      x += tw(g, sourceLabel(s.source), mb) - 2
      let age = '  ·  ' + ageUpper(timeOf(s))
      if (x + tw(g, age, mf) > Wd - 8) age = '  ·  ' + ageCompact(timeOf(s))
      textIn(g, age, x, y + 8, 200, 14, mf, M('#4f4b43'))
      let ly = y + 26
      for (const l of r.lines) { textIn(g, l, 12, ly, Wd - 20, 22, f, i === hover ? M('#f2df93') : M('#fefdf8')); ly += 21.5 }
      fill(g, 12, y + r.h - 1, Wd - 24, 1, M('#1a1508'))
    })
    if (!this.rows.length) {
      const fm = mono(10, W.Normal, 1)
      wrapMax(g, tn('No important headline in the last 36 hours'), fm, Wd - 24, 0).forEach((l, i) => textIn(g, l, 12, 40 + i * 15, Wd - 24, 15, fm, M('#5b5750')))
    }
    g.restore()
    fill(g, 1, 1, Wd - 2, 33, M('#040300'))
    dot(g, 14, 19, 2.5, M('#e1c35c'))
    const sorts = this.sortRects(Wd)
    // the title tightens before it meets the switch
    const title = tn('LATEST HEADLINES'), room = sorts[0].r.x - 21 - 8
    let tf = mono(14, W.Bold, 3.2)
    if (tw(g, title, tf) > room) tf = mono(14, W.Bold, 1)
    if (tw(g, title, tf) > room) tf = mono(12, W.Bold, 0.4)
    textIn(g, title, 21, 8, room, 22, tf, M('#f1e096'))
    const sf = mono(9, W.Bold, 0.8)
    for (const { r, m } of sorts) {
      const on = this.st.headSort === m
      fill(g, r.x, r.y, r.w, r.h, on ? M('#39310f') : M('#0e0705'))
      frame(g, r.x, r.y, r.w, r.h, on ? M('#4e4527') : M('#282317'))
      if (on) fill(g, r.x, r.y + r.h - 2, r.w, 2, M('#e0d07c'))
      textIn(g, m === 'latest' ? tn('LATEST') : tn('IMPACT'), r.x, r.y, r.w, r.h, sf, on ? M('#f9e494') : M('#8f8466'), 'center')
    }
    brackets(g, 0, 0, Wd, Hh, M('#d2b44c'), 10, true, true, false, false)
    g.restore()
  }
}

export class HeadlinesPanel extends Painted {
  core: HeadlinesCore
  scroll = new Smooth(() => this.update(), 'ease')
  hover = -1
  constructor(private st: FeedState) { super(); this.core = new HeadlinesCore(st) }
  setStories(s: Story[]) { this.core.setStories(s); if (this.hover >= this.core.s.length) this.hover = -1; this.clampScroll(); this.update() }
  relayout() { this.core.relayout(this.w); this.clampScroll() }
  private clampScroll() { const l = this.core.rows[this.core.rows.length - 1]; this.scroll.max = Math.max(0, (l ? l.y + l.h : 0) - this.h + 10); this.scroll.clamp() }
  resized() { this.relayout() }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) { this.core.paint(g, 0, 0, Wd, H, this.scroll.pos, this.hover) }
  wheel(dy: number, _x: number, _y: number, e: WheelEvent) {
    if (this.scroll.max <= 0) return false
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy); else this.scroll.by(dy > 0 ? 110 : -110)
    return true
  }
  mouseMove(x: number, y: number) {
    let h = -1
    if (y > 34) h = this.core.rowAt(y + this.scroll.pos)
    const sort = y <= 34 ? this.core.sortAt(this.w, x, y) : null
    this.setCursor(h >= 0 || sort ? 'pointer' : 'default')
    if (sort) this.showTip(sortTip(sort))
    else if (h >= 0) {
      const cut = this.core.rows[h].lines[this.core.rows[h].lines.length - 1]?.endsWith('...')
      const tip = [cut ? this.st.tx(this.core.s[h].title) : '', this.st.headSort === 'impact' ? this.core.impactTip(h) : ''].filter(Boolean).join('\n')
      if (tip) this.showTip(tip); else this.hideTip()
    } else this.hideTip()
    if (h !== this.hover) { this.hover = h; this.update() }
  }
  mousePress(x: number, y: number) {
    const sort = y <= 34 ? this.core.sortAt(this.w, x, y) : null
    if (sort) { this.st.setHeadSort(sort); this.scroll.set(0); return }
    if (this.hover >= 0 && this.hover < this.core.s.length) this.st.onOpen(this.core.s[this.hover].id)
  }
  leave() { this.hover = -1; this.update() }
}

// ================================================================================================ the scrolling column
interface Card { x: number; y: number; w: number; h: number; lines: string[] }
interface FHit { r: Rect; topic: number; text: string }
export function leadPreferredHeight(w: number, viewH = 0) {
  const iw = Math.max(240, Math.min(560, Math.round(w * 0.34)))
  let ih = Math.round((iw * 260) / 421)
  if (viewH > 0 && viewH < 560) ih = Math.min(ih, Math.max(110, Math.round(viewH * 0.3)))
  return ih + 40
}
export function leadPhoneHeight(w: number, tag: boolean) { return 39 + Math.min(180, Math.round((w - 2) * 0.45)) + 12 + (tag ? 22 : 0) + 3 * 28 + 26 + 8 }

export class Column extends Painted {
  lead: Story | null = null
  tags = false
  cards: Story[] = []
  laid: Card[] = []
  layoutW = -1
  // geometry (column coordinates)
  x0 = 0; cw = 0
  leadY = 0; leadH = 0
  hlY = -1; hlH = 0
  filterY = 0; filterH = 51
  cardsY = 0; cardsH = 0
  contentH = 0
  phone = false
  viewH = 0
  scroll = new Smooth(() => { this.update(); this.onScroll() }, 'cubic', 160)
  hoverLead = false
  hoverChip = -1
  hoverCard = -1
  hoverPlus = false
  hoverHl = -1
  hoverSort: HeadSort | null = null
  pinCard = false
  headlines: HeadlinesCore
  onScroll: () => void = () => {}
  private loaded = () => this.update()
  constructor(private st: FeedState) { super(); this.headlines = new HeadlinesCore(st) }

  // filter bar ----------------------------------------------------------------------------------
  private chipFont(tight: boolean) { return { ...cond(13, W.Bold), ls: tight ? 0.6 : 1.4 } }
  private chipHits(tight: boolean, width: number): FHit[] {
    const g = measureCtx()
    const out: FHit[] = []
    const phone = width < 520
    let x = phone ? 12 : 205, y = phone ? 56 : 10
    const ch = phone ? 34 : 31, pitch = phone ? 42 : 39
    const f = this.chipFont(tight)
    const pad = tight ? 16 : 26, gap = tight ? 6 : 8
    const items: [number, string][] = [[0, tn('TOP IMPACT')], ...TOPIC_BITS.map((b): [number, string] => [b, topicName(b)])]
    for (const [id, s] of items) {
      const w = tw(g, s, f) + pad + (id === 0 ? 12 : 0)
      if (x + w > width - 10 && x > 12) { x = 12; y += pitch }
      out.push({ r: { x, y, w, h: ch }, topic: id, text: s })
      x += w + gap
    }
    return out
  }
  private tight(width: number) { const a = this.chipHits(false, width), b = this.chipHits(true, width); return a.length > 0 && b[b.length - 1].r.y + b[b.length - 1].r.h < a[a.length - 1].r.y + a[a.length - 1].r.h }
  filterHits(width: number) { return this.chipHits(this.tight(width), width) }
  filterPreferredHeight(width: number) { const hs = this.filterHits(width); return hs.length ? Math.round(hs[hs.length - 1].r.y + hs[hs.length - 1].r.h) + 10 : 51 }
  /** the search box over the filter bar, in canvas coordinates */
  searchRect(): Rect {
    const y = this.filterY - this.scroll.pos
    return this.cw < 520 ? { x: this.x0 + 36, y: y + 16, w: this.cw - 60, h: 24 } : { x: this.x0 + 36, y: y + 13, w: 160, h: 24 }
  }

  // layout --------------------------------------------------------------------------------------
  setContent(lead: Story | null, cards: Story[], tags: boolean) { this.lead = lead; this.cards = cards; this.tags = tags; this.layoutW = -1; this.layout() }
  layout() {
    const Wd = this.w
    if (!Wd) return
    this.phone = this.isPagePhone
    const x0 = this.phone ? 8 : 0, cw = this.phone ? Wd - 16 : Wd
    this.x0 = x0; this.cw = cw
    let y = 0
    this.leadY = 0
    this.leadH = cw < 520 ? leadPhoneHeight(cw, this.st.topic >= 0) : leadPreferredHeight(cw, this.viewH)
    y = this.leadH + (this.phone ? 10 : 12)
    if (this.phone) {
      this.headlines.maxRows = 5
      this.headlines.relayout(cw)
      this.hlY = y; this.hlH = this.headlines.contentHeight(); y += this.hlH + 10
    } else this.hlY = -1
    this.filterY = y; this.filterH = this.filterPreferredHeight(cw); y += this.filterH + (this.phone ? 10 : 12)
    this.cardsY = y
    this.relayoutCards(cw)
    this.contentH = y + this.cardsH + 24
    this.scroll.max = Math.max(0, this.contentH - this.h); this.scroll.clamp()
    this.update(); this.onScroll()
  }
  isPagePhone = false
  private relayoutCards(cw: number) {
    if (this.layoutW === cw) return
    this.layoutW = cw
    this.laid = []
    const g = measureCtx()
    const phone = cw < 520
    const tf = sans(phone ? 17 : 20, W.Medium)
    const textX = phone ? 98 : 115, rightPad = phone ? 12 : 60, lineH = phone ? 23 : 27
    const cols = cw >= 1800 ? 2 : 1
    const w = (cw - (cols - 1) * 9) / cols
    let y = 0
    for (let i = 0; i < this.cards.length; i += cols) {
      let rowH = 86
      const row: Card[] = []
      for (let k = 0; k < cols && i + k < this.cards.length; k++) {
        const s = this.cards[i + k]
        const c: Card = { x: k * (w + 9), y, w, h: 0, lines: wrapMax(g, this.st.tx(s.title), tf, w - textX - rightPad, phone ? 3 : 2) }
        const tag = this.tags && !!primaryTopic(s)
        const block = (tag ? 18 : 0) + c.lines.length * lineH + 21
        rowH = Math.max(rowH, block + 24)
        row.push(c)
      }
      for (const c of row) { c.h = rowH; this.laid.push(c) }
      y += rowH + 9
    }
    this.cardsH = Math.max(0, y)
  }
  retext() { this.layoutW = -1; this.layout() }
  resized() { this.layoutW = -1; this.layout() }

  // painting ------------------------------------------------------------------------------------
  private paintLead(g: CanvasRenderingContext2D, X: number, Y: number, Wd: number, Hh: number) {
    g.save(); g.translate(X, Y)
    g.beginPath(); g.rect(0, 0, Wd, Hh); g.clip()
    fill(g, 0, 0, Wd, Hh, M('#040300'))
    const glow = g.createRadialGradient(Wd / 2, -40, 0, Wd / 2, -40, Wd * 0.55)
    glow.addColorStop(0, rgba(40, 26, 2, isDark() ? 120 : 40)); glow.addColorStop(1, rgba(0, 0, 0, 0))
    g.fillStyle = glow; g.fillRect(0, 0, Wd, Hh)
    g.lineWidth = 1
    g.strokeStyle = M('#302912'); line(g, 0, 0.5, Wd, 0.5)
    g.strokeStyle = M('#1f1a05'); line(g, 0.5, 0, 0.5, Hh); line(g, Wd - 0.5, 0, Wd - 0.5, Hh)
    g.strokeStyle = M('#2a1806'); line(g, 0, Hh - 0.5, Wd, Hh - 0.5)
    dot(g, 14, 22, 2.5, M('#d8ba63'))
    textIn(g, tn('LEAD STORY'), 21, 12, 300, 20, mono(13, W.Bold, 2.4), M('#eedfa3'))
    const s = this.lead
    const meta = (tx: number, y: number, w: number) => {
      const mf = mono(10, W.Bold, 0.8)
      textIn(g, sourceLabel(s!.source), tx, y, w, 18, mf, M('#fefefc'))
      textIn(g, '·  ' + ageUpper(timeOf(s!)), tx + tw(g, sourceLabel(s!.source), mf) + 8, y, w, 18, mono(10, W.Normal, 0.8), M('#4c4b46'))
    }
    if (s && Wd < 520) {
      const ih = Math.min(180, Math.round((Wd - 2) * 0.45))
      drawStoryImage(g, s, 1, 39, Wd - 2, ih, this.loaded)
      const tx = 14, twd = Wd - 28
      let y = 39 + ih + 12
      if (this.tags && primaryTopic(s)) { textIn(g, topicName(primaryTopic(s)), tx, y, twd, 16, mono(10, W.Bold, 2.2), M('#d3c194')); y += 22 }
      const tf = sans(22, W.DemiBold)
      for (const l of wrapMax(g, this.st.tx(s.title), tf, twd, 3)) { textIn(g, l, tx, y, twd + 20, 28, tf, this.hoverLead ? M('#f2df93') : M('#fefefc')); y += 28 }
      meta(tx, y + 4, twd)
    } else if (s) {
      let iw = Math.max(240, Math.min(560, Math.round(Wd * 0.34))), ih = Math.round((iw * 260) / 421)
      if (ih > Hh - 40) { ih = Hh - 40; iw = Math.round((ih * 421) / 260) }
      drawStoryImage(g, s, 1, 39, iw, ih, this.loaded)
      const tx = iw + 15, twd = Math.max(160, Math.min(900, Wd - tx - 60))
      const tf = sans(Wd < 900 ? 28 : 33, W.DemiBold)
      const lines = wrapMax(g, this.st.tx(s.title), tf, twd, 2)
      const tag = this.tags && !!primaryTopic(s)
      const lh = tf.px + 7
      const blockH = (tag ? 24 : 0) + lines.length * lh + 22
      let y = 39 + ih / 2 - blockH / 2
      if (tag) { textIn(g, topicName(primaryTopic(s)), tx, y, twd, 16, mono(10, W.Bold, 2.2), M('#d3c194')); y += 24 }
      for (const l of lines) { textIn(g, l, tx, y, twd + 40, lh, tf, this.hoverLead ? M('#f2df93') : M('#fefefc')); y += lh }
      meta(tx, y + 2, twd)
    } else textIn(g, tn('No story matches the filters'), 0, 0, Wd, Hh, mono(11, W.Normal, 1), M('#5b5750'), 'center')
    brackets(g, 0, 0, Wd, Hh, M('#f3eaaa'), 10, true, true, true, true)
    g.restore()
  }
  private paintFilters(g: CanvasRenderingContext2D, X: number, Y: number, Wd: number, Hh: number) {
    g.save(); g.translate(X, Y)
    fill(g, 0, 0, Wd, Hh, M('#090703'))
    frame(g, 0, 0, Wd, Hh, M('#231e14'))
    const phone = Wd < 520
    const sr = phone ? { x: 12, y: 10, w: Wd - 24, h: 36 } : { x: 12, y: 10, w: 185, h: 32 }
    const iy = phone ? 27 : 25
    frame(g, sr.x, sr.y, sr.w, sr.h, M('#252114'))
    g.strokeStyle = M('#5e5a50'); g.lineWidth = 1.2
    g.beginPath(); g.arc(25, iy, 4, 0, 7); g.stroke(); line(g, 28, iy + 3, 31, iy + 6)
    const tight = this.tight(Wd)
    this.chipHits(tight, Wd).forEach((h, i) => {
      const r = h.r
      const on = this.st.topic === h.topic
      fill(g, r.x, r.y, r.w, r.h, on ? M('#39310f') : this.hoverChip === i ? M('#17110a') : M('#0e0705'))
      frame(g, r.x, r.y, r.w, r.h, on ? M('#4e4527') : M('#282317'))
      if (on) fill(g, r.x, r.y + r.h - 2, r.w, 2, M('#e0d07c'))
      const col = on ? M('#f9e494') : M('#c0b9ad')
      let tx = r.x, tww = r.w
      if (h.topic === 0) {
        const bx = r.x + 12, by = r.y + r.h / 2
        g.strokeStyle = col; g.lineWidth = 1
        g.beginPath(); g.moveTo(bx + 3, by - 6); g.lineTo(bx - 1, by + 1); g.lineTo(bx + 2, by + 1); g.lineTo(bx, by + 6); g.lineTo(bx + 4.5, by - 1); g.lineTo(bx + 1.5, by - 1); g.closePath(); g.stroke()
        tx += 12; tww -= 12
      }
      textIn(g, h.text, tx, r.y, tww, r.h, this.chipFont(tight), col, 'center')
    })
    g.restore()
  }
  private plusRect(c: Rect): Rect { return { x: c.x + c.w - 40, y: c.y + c.h / 2 - 15.5, w: 31, h: 31 } }
  private paintCards(g: CanvasRenderingContext2D, X: number, Y: number, top: number, bottom: number) {
    const phone = this.cw < 520
    const tf = sans(phone ? 17 : 20, W.Medium), lineH = phone ? 23 : 27
    this.laid.forEach((c, i) => {
      const y0 = Y + c.y
      if (y0 > bottom || y0 + c.h < top) return
      const s = this.cards[i]
      const r = { x: X + c.x, y: y0, w: c.w, h: c.h }
      const hov = i === this.hoverCard
      fill(g, r.x, r.y, r.w, r.h, hov ? M('#1a1302') : M('#040302'))
      frame(g, r.x, r.y, r.w, r.h, hov ? M('#342e20') : M('#241e1a'))
      const th = phone ? { x: r.x + 8, y: r.y + r.h / 2 - 30, w: 80, h: 60 } : { x: r.x + 10, y: r.y + r.h / 2 - 34, w: 96, h: 68 }
      g.save()
      if ((g as any).roundRect) { g.beginPath(); (g as any).roundRect(th.x, th.y, th.w, th.h, 2); g.clip() }
      drawStoryImage(g, s, th.x, th.y, th.w, th.h, this.loaded)
      g.restore()
      const tag = this.tags && !!primaryTopic(s)
      const block = (tag ? 18 : 0) + c.lines.length * lineH + 21
      let y = r.y + r.h / 2 - block / 2
      const x = r.x + (phone ? 98 : 115)
      if (tag) { textIn(g, topicName(primaryTopic(s)), x, y, 400, 14, mono(9, W.Bold, 2), M('#cebb96')); y += 18 }
      for (const l of c.lines) { textIn(g, l, x, y, r.x + r.w - x - (phone ? 4 : 50), lineH, tf, hov ? M('#f2df93') : M('#fefefc')); y += lineH }
      const mf = mono(10, W.Bold, 0.8)
      textIn(g, sourceLabel(s.source), x, y + 3, 400, 16, mf, M('#fefefc'))
      textIn(g, '·  ' + ageUpper(timeOf(s)), x + tw(g, sourceLabel(s.source), mf) + 8, y + 3, 300, 16, mono(10, W.Normal, 0.8), M('#45443f'))
      if (hov && !phone) {
        const pr = this.plusRect(r)
        const queued = this.st.queue.includes(s.id)
        fill(g, pr.x, pr.y, pr.w, pr.h, this.hoverPlus ? M('#3a300c') : M('#1f1805'))
        frame(g, pr.x, pr.y, pr.w, pr.h, M('#7f733a'))
        g.strokeStyle = M('#dbca8e'); g.lineWidth = 1.2
        const cx = pr.x + pr.w / 2, cy = pr.y + pr.h / 2
        if (queued) { g.beginPath(); g.moveTo(cx - 4, cy); g.lineTo(cx - 1, cy + 3); g.lineTo(cx + 4, cy - 3); g.stroke() }
        else { line(g, cx - 4, cy, cx + 4, cy); line(g, cx, cy - 4, cx, cy + 4) }
      }
    })
    if (!this.laid.length) textIn(g, tn('No more stories'), X, Y, this.cw, 80, mono(11, W.Normal, 1), M('#5b5750'), 'center')
  }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#040302'))
    const S = this.scroll.pos
    this.paintLead(g, this.x0, this.leadY - S, this.cw, this.leadH)
    if (this.hlY >= 0) this.headlines.paint(g, this.x0, this.hlY - S, this.cw, this.hlH, 0, this.hoverHl)
    this.paintFilters(g, this.x0, this.filterY - S, this.cw, this.filterH)
    this.paintCards(g, this.x0, this.cardsY - S, 0, H)
  }

  // input ---------------------------------------------------------------------------------------
  wheel(dy: number, x: number, y: number, e: WheelEvent) {
    if (e.deltaMode === 0 && Math.abs(e.deltaY) < 50) this.scroll.set(this.scroll.pos + dy)
    else this.scroll.by(dy > 0 ? 120 : -120)
    this.mouseMove(x, y)
    return true
  }
  hoverAt(x: number, y: number) { this.pinCard = true; this.track(x, y) }
  mouseMove(x: number, y: number) { this.pinCard = false; this.track(x, y) }
  private track(x: number, vy: number) {
    const y = vy + this.scroll.pos
    const lx = x - this.x0
    const lead = lx >= 0 && lx < this.cw && y >= this.leadY && y < this.leadY + this.leadH
    let chip = -1
    if (y >= this.filterY && y < this.filterY + this.filterH) this.filterHits(this.cw).forEach((h, i) => { if (hit(h.r, lx, y - this.filterY)) chip = i })
    let card = -1, plus = false
    this.laid.forEach((c, i) => { if (hit(c, lx, y - this.cardsY)) { card = i; plus = this.cw >= 520 && hit(this.plusRect(c), lx, y - this.cardsY) } })
    let hl = -1
    if (this.hlY >= 0 && y >= this.hlY + 34 && y < this.hlY + this.hlH) hl = this.headlines.rowAt(y - this.hlY)
    this.hoverSort = this.hlY >= 0 && y >= this.hlY && y < this.hlY + 34 ? this.headlines.sortAt(this.cw, lx, y - this.hlY) : null
    this.setCursor(lead && this.lead ? 'pointer' : chip >= 0 || card >= 0 || hl >= 0 || this.hoverSort ? 'pointer' : 'default')
    if (this.hoverSort) this.showTip(sortTip(this.hoverSort))
    else if (hl >= 0 && this.st.headSort === 'impact') this.showTip(this.headlines.impactTip(hl))
    else if (lead && this.lead) this.showTip(this.st.tx(this.lead.title) + '\n' + sourceLabel(this.lead.source))
    else if (card >= 0 && plus) this.showTip(this.st.queue.includes(this.cards[card].id) ? tn('In the reading queue') : tn('Add to the reading queue'))
    else if (card >= 0 && this.laid[card].lines.length >= 2 && this.laid[card].lines[this.laid[card].lines.length - 1].endsWith('...')) this.showTip(this.st.tx(this.cards[card].title))
    else this.hideTip()
    if (lead !== this.hoverLead || chip !== this.hoverChip || card !== this.hoverCard || plus !== this.hoverPlus || hl !== this.hoverHl) {
      this.hoverLead = lead; this.hoverChip = chip; this.hoverCard = card; this.hoverPlus = plus; this.hoverHl = hl; this.update()
    }
  }
  mousePress(x: number, y: number) {
    this.track(x, y)
    if (this.hoverLead && this.lead) { this.st.onOpen(this.lead.id); return }
    if (this.hoverChip >= 0) { const h = this.filterHits(this.cw)[this.hoverChip]; this.st.setTopic(this.st.topic === h.topic ? -1 : h.topic); return }
    if (this.hoverSort) { this.st.setHeadSort(this.hoverSort); return }
    if (this.hoverHl >= 0) { this.st.onOpen(this.headlines.s[this.hoverHl].id); return }
    if (this.hoverCard >= 0) {
      const id = this.cards[this.hoverCard].id
      if (this.hoverPlus) { this.st.addToQueue(id); this.update(); return }
      this.st.onOpen(id)
    }
  }
  leave() { if (this.pinCard) return; this.hoverLead = false; this.hoverChip = -1; this.hoverCard = -1; this.hoverPlus = false; this.hoverHl = -1; this.update() }
}
