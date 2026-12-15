// Shared state of News › News Feed (Qt FeedState): language, source chips, topic filter, search, reading queue, the
// LATEST HEADLINES order and the impact score, the translations in hand, story images (cover-cropped; the story page's
// og:image when the feed gives none; a generated tile while there is none).
import { t, lang } from '../../../core/i18n'
import { get, set } from '../../../core/settings'
import { feedCover, feedImage, translateCached, translateTexts, type Story, type FeedSnapshot, type TranslateState } from '../../../api/news'
import { M, rgba, mono, W, textIn } from '../kit/qt'

export const tn = (s: string, ...a: unknown[]) => t('news', s, ...a)
export const TOPIC_BITS = [1, 2, 4, 8, 16, 32, 64]
const TOPIC_NAMES: Record<number, string> = { 1: 'CENTRAL BANK', 2: 'INFLATION', 4: 'EMPLOYMENT', 8: 'GDP', 16: 'PMI', 32: 'RETAIL SALES', 64: 'EARNINGS' }
export const topicName = (b: number) => (TOPIC_NAMES[b] ? tn(TOPIC_NAMES[b]) : '')
export const primaryTopic = (s: Story) => TOPIC_BITS.find((b) => s.topics & b) ?? 0
export const timeOf = (s: Story) => (s.time ? Date.parse(s.time) : 0)
export const sourceLabel = (name: string) => tn(name)
const secs = (ms: number) => Math.max(0, Math.floor((Date.now() - ms) / 1000))
export function ageCompact(ms: number) { const s = secs(ms); return s < 3600 ? tn('%1M', Math.max(1, Math.floor(s / 60))) : s < 86400 ? tn('%1H', Math.floor(s / 3600)) : tn('%1D', Math.floor(s / 86400)) }
export function ageUpper(ms: number) { const s = secs(ms); return s < 3600 ? tn('%1M AGO', Math.max(1, Math.floor(s / 60))) : s < 86400 ? tn('%1H AGO', Math.floor(s / 3600)) : tn('%1D AGO', Math.floor(s / 86400)) }
export function ageLower(ms: number) { const s = secs(ms); return s < 3600 ? tn('%1m ago', Math.max(1, Math.floor(s / 60))) : s < 86400 ? tn('%1h ago', Math.floor(s / 3600)) : tn('%1d ago', Math.floor(s / 86400)) }

/** Impact score of a headline, computed by Deepwater (LATEST HEADLINES sorted by impact; its tooltip explains it):
 *  the feed's keyword rules (dw-news feed.rs classify: central bank 2, a policy decision +2, inflation / jobs / GDP 2,
 *  PMI / retail sales 1, earnings 1, figures against expectations +1, a major economy named +1) counted twice, the
 *  market words of the headline (stocks, yields, oil, dollar …, up to 4), 3 more for a central bank's own release; the
 *  sum halved every IMPACT_HALF_LIFE_H hours of age, so a fresh important story leads a day-old one. */
export const IMPACT_HALF_LIFE_H = 12
export function impactOf(s: Story, now = Date.now()) {
  const rules = s.score * 2
  const market = Math.min(s.market, 4)
  const official = s.sourceId === 'centralbanks' ? 3 : 0
  const recency = Math.pow(0.5, Math.max(0, (now - timeOf(s)) / 3600e3) / IMPACT_HALF_LIFE_H)
  return { rules, market, official, recency, total: (rules + market + official) * recency }
}
export type HeadSort = 'latest' | 'impact'

type Fn = () => void
export class FeedState {
  fr = get<string>('news.feed.lang', lang()) === 'fr'
  sourcesOff = new Set<string>()
  topic = -1
  search = ''
  queue: string[] = get<string[]>('news.feed.queue', [])
  /** LATEST HEADLINES: newest first, or by impact score (impactOf) */
  headSort: HeadSort = get<string>('news.feed.headlinesSort', 'latest') === 'impact' ? 'impact' : 'latest'
  snap: FeedSnapshot | null = null
  tr: TranslateState | null = null
  trans = new Map<string, string>()
  pending = 0
  /** texts handed to the translator and not answered yet (pulled from its cache as translations arrive) */
  private asked = new Set<string>()
  private subs = { changed: new Set<Fn>(), text: new Set<Fn>(), queue: new Set<Fn>(), headlines: new Set<Fn>() }
  onOpen: (id: string) => void = () => {}
  on(k: 'changed' | 'text' | 'queue' | 'headlines', f: Fn) { this.subs[k].add(f); return () => { this.subs[k].delete(f) } }
  emit(k: 'changed' | 'text' | 'queue' | 'headlines') { this.subs[k].forEach((f) => f()) }
  setHeadSort(m: HeadSort) { if (m === this.headSort) return; this.headSort = m; set('news.feed.headlinesSort', m); this.emit('headlines') }
  setSnapshot(s: FeedSnapshot) {
    const first = !this.snap
    this.snap = s
    if (first) {
      this.sourcesOff = new Set(get<string[]>('news.feed.sourcesOff', s.sourcesOff))
      // ids the feed no longer knows can never be shown again (it keeps four days): dropped from the queue
      if (s.stories.length) {
        const ids = new Set(s.stories.map((x) => x.id))
        const q = this.queue.filter((id) => ids.has(id))
        if (q.length !== this.queue.length) { this.queue = q; set('news.feed.queue', q) }
      }
    }
  }
  save() {
    set('news.feed.lang', this.fr ? 'fr' : 'en')
    set('news.feed.sourcesOff', [...this.sourcesOff])
    set('news.feed.queue', this.queue)
  }
  usable() { return !!this.tr?.usable }
  tx(en: string) { return this.fr ? this.trans.get(en) || en : en }
  translating() { return this.fr && this.usable() && this.pending > 0 }
  find(id: string) { return this.snap?.stories.find((s) => s.id === id) ?? null }
  sources() { return this.snap?.sources ?? [] }
  sourceError(id: string) { return this.snap?.errors[id] ?? '' }
  visibleSources(): Story[] { return (this.snap?.stories ?? []).filter((s) => !this.sourcesOff.has(s.sourceId) && !s.lifestyle) }
  filtered(): Story[] {
    const q = this.search.toLowerCase()
    let out = this.visibleSources().filter((s) => {
      if (this.topic === 0 && s.impact === 0) return false
      if (this.topic > 0 && !(s.topics & this.topic)) return false
      if (q && !s.title.toLowerCase().includes(q) && !this.tx(s.title).toLowerCase().includes(q) && !s.source.toLowerCase().includes(q)) return false
      return true
    })
    if (this.topic === 0) {
      const cut = Date.now() - 48 * 3600e3
      out = out.map((s, i) => ({ s, i })).sort((a, b) => {
        const ra = timeOf(a.s) >= cut, rb = timeOf(b.s) >= cut
        if (ra !== rb) return ra ? -1 : 1
        if (a.s.score !== b.s.score) return b.s.score - a.s.score
        return timeOf(b.s) - timeOf(a.s) || a.i - b.i
      }).map((x) => x.s)
    }
    return out
  }
  setTopic(tp: number) { this.topic = tp; this.emit('changed') }
  addToQueue(id: string) { if (!this.queue.includes(id)) { this.queue.push(id); this.save(); this.emit('queue') } }
  /** asks the translations of these texts (the cached ones at once, the others from the translator when it runs) */
  request(texts: string[], done?: Fn) {
    if (!this.fr || !this.usable()) return
    const want = [...new Set(texts)].filter((x) => x && !this.trans.has(x))
    if (!want.length) return
    translateCached(want).then((c) => {
      const missing: string[] = []
      want.forEach((x, i) => { if (c[i]) this.trans.set(x, c[i]); else missing.push(x) })
      if (c.some(Boolean)) { this.emit('text'); done?.() }
      for (let k = 0; k < missing.length; k += 50) {
        const part = missing.slice(k, k + 50).filter((x) => !this.asked.has(x))
        if (!part.length) continue
        part.forEach((x) => this.asked.add(x))
        this.pending += part.length
        translateTexts(part, 'fr').then((out) => {
          part.forEach((x, i) => { if (out[i] && out[i] !== x) this.trans.set(x, out[i]) })
        }).catch(() => {}).finally(() => { part.forEach((x) => this.asked.delete(x)); this.pending -= part.length; this.emit('text'); done?.() })
      }
    }).catch(() => {})
  }
  /** Translations arrived (event 'translate', Qt Translate::progressed): show the ones in hand without waiting for the
   *  rest of their batch. */
  pull() {
    if (!this.fr || !this.asked.size) return
    const list = [...this.asked]
    translateCached(list).then((c) => {
      let any = false
      list.forEach((x, i) => { if (c[i] && !this.trans.has(x)) { this.trans.set(x, c[i]); any = true } })
      if (any) this.emit('text')
    }).catch(() => {})
  }
}

// ------------------------------------------------------------------------------------------------ covers
// A story whose feed gives no picture gets its page's og:image (feed.cover): asked only for the stories painted on
// screen (cards, lead), the one painted last first, COVER_ASKS at a time; one left behind by a scroll for over 4 s is
// dropped until painted again. Rust fetches the page behind the site's other requests, at the site's pace, and keeps
// the result (the page 7 days on disk, the picture's address with the story).
const COVER_ASKS = 3
const covers = new Map<string, string>()
const wanted = new Map<string, { at: number; subs: Set<Fn> }>()
let asking = 0
function pumpCovers() {
  while (asking < COVER_ASKS && wanted.size) {
    let id = '', at = -1
    for (const [k, w] of wanted) if (w.at > at) { at = w.at; id = k }
    const w = wanted.get(id)!
    wanted.delete(id)
    if (Date.now() - at > 4000) continue
    asking++
    feedCover(id).then((u) => covers.set(id, u ?? '')).catch(() => covers.set(id, ''))
      .finally(() => { asking--; w.subs.forEach((f) => f()); pumpCovers() })
  }
}
/** The picture of a story: the feed's, else its page's once known ('' meanwhile, and when it has none). */
function coverOf(s: Story, onLoad: Fn): string {
  if (s.image) return s.image
  const c = covers.get(s.id)
  if (c !== undefined) return c
  // a headline wire: its pages hold no article and no picture of their own
  if (s.sourceId === 'financialjuice') return ''
  const w = wanted.get(s.id)
  if (w) { w.at = Date.now(); w.subs.add(onLoad) } else wanted.set(s.id, { at: Date.now(), subs: new Set([onLoad]) })
  pumpCovers()
  return ''
}

// ------------------------------------------------------------------------------------------------ images
interface Img { img: HTMLImageElement | null; failedAt: number; loading: boolean; subs: Set<Fn> }
const images = new Map<string, Img>()
function want(url: string, onLoad: Fn): HTMLImageElement | null {
  let e = images.get(url)
  if (e && e.failedAt && Date.now() - e.failedAt > 5 * 60e3) { images.delete(url); e = undefined }
  if (!e) {
    e = { img: null, failedAt: 0, loading: true, subs: new Set() }
    images.set(url, e)
    const ent = e
    feedImage(url).then((d) => {
      if (!d) { ent.failedAt = Date.now(); ent.loading = false; ent.subs.forEach((f) => f()); return }
      const im = new Image()
      im.onload = () => { ent.img = im; ent.loading = false; ent.subs.forEach((f) => f()); ent.subs.clear() }
      im.onerror = () => { ent.failedAt = Date.now(); ent.loading = false; ent.subs.forEach((f) => f()) }
      im.src = d
    }).catch(() => { ent.failedAt = Date.now(); ent.loading = false })
  }
  if (!e.img && e.loading) e.subs.add(onLoad)
  return e.img
}
function initials(src: string) {
  if (src.startsWith('INVESTING.')) return 'IN'
  if (src.startsWith('INVESTINGLIVE')) return 'IL'
  if (src.startsWith('YAHOO')) return 'YF'
  if (src.startsWith('MARKET')) return 'MW'
  if (src.startsWith('CENTRAL')) return 'CB'
  if (src.startsWith('FINANCIAL')) return 'FJ'
  return src.slice(0, 2)
}
/** storyPixmap: the story's image cover-cropped into (x, y, w, h), or the generated tile (also while it loads: the
 *  box keeps its size, nothing moves). */
export function drawStoryImage(g: CanvasRenderingContext2D, s: Story, x: number, y: number, w: number, h: number, onLoad: Fn) {
  const url = coverOf(s, onLoad)
  const img = url ? want(url, onLoad) : null
  if (img && img.naturalWidth) {
    const k = Math.max(w / img.naturalWidth, h / img.naturalHeight)
    const sw = w / k, sh = h / k
    g.drawImage(img, (img.naturalWidth - sw) / 2, (img.naturalHeight - sh) / 2, sw, sh, x, y, w, h)
    return
  }
  g.save()
  g.beginPath(); g.rect(x, y, w, h); g.clip()
  const gr = g.createLinearGradient(x, y, x + w, y + h)
  gr.addColorStop(0, M('#221a05')); gr.addColorStop(1, M('#0a0703'))
  g.fillStyle = gr; g.fillRect(x, y, w, h)
  g.strokeStyle = rgba(255, 220, 120, 14); g.lineWidth = 1
  g.beginPath()
  for (let k = -h; k < w; k += 9) { g.moveTo(x + k, y + h); g.lineTo(x + k + h, y) }
  g.stroke()
  g.strokeStyle = M('#5a4c1c'); g.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1)
  textIn(g, initials(s.source), x, y, w, h, mono(Math.max(10, Math.floor(h / 4)), W.Bold, 2), M('#8a7638'), 'center')
  g.restore()
}
