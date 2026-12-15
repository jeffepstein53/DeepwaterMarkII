// The News Feed reader (Qt Reader.cpp): top bar (BACK TO FEED, the reading queue, the AUTOMATED READ switch), the
// article (meta, EN/FR chip, title, image, body, a note on where the text comes from, "Read on <site>") and the
// AUTOMATED READ panel (rule-based key points, mentions, live quotes, tone; animated orb; find box), hidden until its
// switch is pressed (setting news.feed.autoRead).
// The article: the story's page read by Deepwater (feed.article, dw-news article.rs) when the feed gives a summary only;
// the feed's text is shown at once and while the page loads, and stays when the page cannot be read (the note says why).
// Its pictures come through feed.image as data: URLs (the window's CSP takes no remote picture), when scrolled near.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { openWebLink } from '../../../core/ipc'
import { useInterval, usePageActive } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { useQuotes, instruments, type Instrument, type Quote } from '../../../core/quotes'
import { isDefault, onAccent, isDark, map, useThemeRevision, alpha } from '../../../core/theme'
import { pct, price } from '../../../core/format'
import { autoRead, feedArticle, feedImage, type Article as PageArticle, type AutoRead, type Story } from '../../../api/news'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, Painted, useWidget, useSize, compact } from '../kit/painted'
import { M, rgba, mono, cond, disp, W, textIn, tw, fill, frame, line, elide, wrapLines, measureCtx, hit, type Rect } from '../kit/qt'
import { FeedState, tn, sourceLabel, timeOf, ageUpper, drawStoryImage } from './state'

// ================================================================================================ article helpers
const ALLOWED = new Set(['P', 'H2', 'H3', 'H4', 'UL', 'OL', 'LI', 'B', 'STRONG', 'I', 'EM', 'A', 'BR', 'BLOCKQUOTE', 'FIGURE', 'FIGCAPTION', 'IMG', 'PRE', 'CODE', 'SUB', 'SUP'])
/** The feed's or the article's HTML (sanitised again here, whatever Rust sent): text, paragraphs, sub-heads, lists,
 *  quotes, emphasis, http(s) links kept as data-href, pictures as an http(s) data-src only (never a src: feed.image
 *  hands back the data: URL to show). Nothing else, no attribute else. */
function cleanHtml(html: string): DocumentFragment {
  const src = new DOMParser().parseFromString(`<body>${html}</body>`, 'text/html').body
  const out = document.createDocumentFragment()
  const walk = (from: Node, to: Node) => {
    from.childNodes.forEach((n) => {
      if (n.nodeType === Node.TEXT_NODE) { to.appendChild(document.createTextNode(n.textContent ?? '')); return }
      if (n.nodeType !== Node.ELEMENT_NODE) return
      const el = n as Element
      if (['SCRIPT', 'STYLE', 'IFRAME', 'OBJECT', 'NOSCRIPT', 'FORM'].includes(el.tagName)) return
      if (!ALLOWED.has(el.tagName)) { walk(el, to); return }
      const tag = el.tagName === 'H2' || el.tagName === 'H4' ? 'H3' : el.tagName
      const c = document.createElement(tag)
      if (tag === 'A') { const h = el.getAttribute('href') ?? ''; c.setAttribute('data-href', h) }
      if (tag === 'IMG') {
        const u = el.getAttribute('data-src') ?? ''
        if (!/^https?:\/\//i.test(u)) return
        c.setAttribute('data-src', u)
        c.setAttribute('alt', el.getAttribute('alt') ?? '')
        for (const k of ['data-w', 'data-h']) { const v = el.getAttribute(k) ?? ''; if (/^\d{1,5}$/.test(v)) c.setAttribute(k, v) }
      }
      walk(el, c)
      to.appendChild(c)
    })
  }
  walk(src, out)
  return out
}
/** The HTML the reader shows: the article read from the page, else the feed's text (its summary when it has none). */
function bodyHtml(s: Story, art: PageArticle | null) { return art?.html || s.contentHtml }
/** English paragraphs of the story (plain), and which are sub-heads (Qt ArticleWidget::setStory) */
function paragraphs(s: Story, html = s.contentHtml): { paras: string[]; heads: boolean[] } {
  const frag = cleanHtml(html || `<p>${s.summary.replace(/[<&]/g, (c) => (c === '<' ? '&lt;' : '&amp;'))}</p>`)
  const paras: string[] = [], heads: boolean[] = []
  const box = document.createElement('div'); box.appendChild(frag)
  // block texts as QTextDocument makes them: paragraphs, sub-heads, list items, and loose text between them
  let run = ''
  const flush = () => { const tx = run.replace(/\s+/g, ' ').trim(); if (tx) { paras.push(tx); heads.push(tx.length < 70 && !tx.endsWith('.') && !tx.endsWith(':')) } run = '' }
  const walk = (n: Node) => n.childNodes.forEach((c) => {
    if (c.nodeType === Node.TEXT_NODE) { run += c.textContent ?? ''; return }
    if (c.nodeType !== Node.ELEMENT_NODE) return
    const el = c as Element
    if (el.tagName === 'BR') { flush(); return }
    if (['UL', 'OL', 'BLOCKQUOTE', 'FIGURE'].includes(el.tagName)) { flush(); walk(el); return }
    if (['P', 'H3', 'LI', 'FIGCAPTION', 'PRE'].includes(el.tagName)) {
      flush()
      const tx = (el.textContent ?? '').replace(/\s+/g, ' ').trim()
      if (tx) {
        paras.push(tx)
        const first = el.firstElementChild
        const bold = !!first && /^(B|STRONG)$/.test(first.tagName) && first.textContent?.trim() === el.textContent?.trim()
        heads.push(el.tagName === 'H3' || bold || (el.tagName !== 'FIGCAPTION' && tx.length < 70 && !tx.endsWith('.') && !tx.endsWith(':')))
      }
      return
    }
    run += el.textContent ?? ''
  })
  walk(box); flush()
  return { paras, heads }
}
function host(link: string) { try { return new URL(link).host.replace(/^www\./, '') } catch { return '' } }

class StoryImage extends Painted {
  s: Story | null = null
  paint(g: CanvasRenderingContext2D, w: number, h: number) {
    if (!this.s) return
    drawStoryImage(g, this.s, 0, 0, w, h, () => this.update())
    frame(g, 0, 0, w, h, M('#2a2a28'))
  }
}

/** Why the page could not be read, as the note says it. */
function reasonText(r: PageArticle['reason']) {
  switch (r) {
    case 'robots': return tn("the site's robots.txt closes its pages to programs")
    case 'blocked': return tn('the site refused the request')
    case 'paywall': return tn("a subscribers' article")
    case 'notFound': return tn('page not found')
    case 'network': return tn('network error; tried again in a few minutes')
    case 'otherSite': return tn('the link leads to a site Deepwater does not read')
    case 'notHtml': return tn('not a web page')
    case 'consent': return tn('the site asks for cookie consent first')
    default: return tn('no article text found on the page')
  }
}
/** Where the text shown comes from: [note, is it a warning]. */
function sourceNote(story: Story, art: PageArticle | null, loading: boolean, site: string): [string, boolean] {
  if (loading) return [tn('Loading the full article from %1…', site), false]
  if (!art) return [story.contentHtml ? tn("Text as published in the source's feed.") : tn('The feed carries a summary only; the full article opens in your browser.'), false]
  switch (art.status) {
    case 'feed': return [tn("Text as published in the source's feed."), false]
    case 'full': return [tn('Article read from %1 by Deepwater; pictures, charts and later updates are on the original page.', site), false]
    case 'partial': return [art.reason === 'paywall' ? tn("Subscribers' article: its opening only. The rest is on %1.", site) : tn('Part of the article only: the page gave less text than expected.'), true]
    default: return [story.contentHtml ? tn("The full article could not be read here (%1): the feed's text is shown.", reasonText(art.reason)) : tn("The full article could not be read here (%1): the feed's summary is shown.", reasonText(art.reason)), true]
  }
}

/** Loads the article's pictures (data-src) through feed.image when scrolled near; a picture that cannot be had goes. */
function loadPictures(el: HTMLElement, root: HTMLElement | null) {
  const imgs = [...el.querySelectorAll<HTMLImageElement>('img[data-src]')]
  if (!imgs.length) return () => {}
  let alive = true
  const load = (im: HTMLImageElement) => {
    feedImage(im.dataset.src ?? '').then((d) => {
      if (!alive) return
      // only a picture Rust checked and encoded: never a remote address
      if (d && d.startsWith('data:image/')) { im.onload = () => { if (!im.dataset.w) im.style.aspectRatio = 'auto'; im.classList.add('loaded') }; im.src = d }
      else (im.closest('figure') ?? im).remove()
    }).catch(() => { if (alive) (im.closest('figure') ?? im).remove() })
  }
  const io = new IntersectionObserver((ents) => ents.forEach((e) => { if (e.isIntersecting) { io.unobserve(e.target); load(e.target as HTMLImageElement) } }), { root, rootMargin: '600px 0px' })
  for (const im of imgs) {
    const w = +(im.dataset.w ?? 0), h = +(im.dataset.h ?? 0)
    // the picture's own proportions when the page gives them, else 16:9 until it is in (no jump of the text below)
    im.style.aspectRatio = w > 0 && h > 0 ? `${w} / ${h}` : '16 / 9'
    io.observe(im)
  }
  return () => { alive = false; io.disconnect() }
}

function Article({ st, story, art, loading, find, scrollRef, width }: { st: FeedState; story: Story; art: PageArticle | null; loading: boolean; find: string; scrollRef: React.RefObject<HTMLDivElement | null>; width: number }) {
  useThemeRevision()
  const [, bump] = useState(0)
  useEffect(() => st.on('text', () => bump((n) => n + 1)), [st])
  const img = useWidget(() => new StoryImage())
  // the feed's picture, else the page's (og:image)
  const shown = useMemo(() => (story.image || !art?.image ? story : { ...story, image: art.image }), [story, art])
  img.s = shown
  const body = useRef<HTMLDivElement>(null)
  const html = bodyHtml(story, art)
  const { paras, heads } = useMemo(() => paragraphs(story, html), [story, html])
  const fr = st.fr && st.usable()
  const pending = fr && ([story.title, ...paras].some((x) => !st.trans.has(x)))
  useEffect(() => { if (st.fr) st.request([story.title, ...paras]) }, [st, story, paras, st.fr])
  const colW = width < 520 ? width - 32 : Math.min(861, width - 80)
  const titlePx = colW < 480 ? 28 : colW < 700 ? 38 : 46
  const title = st.fr ? st.tx(story.title) : story.title
  const titleLines = wrapLines(measureCtx(), title, { css: `700 ${titlePx}px Inter, system-ui, sans-serif`, ls: 0, px: titlePx }, colW)
  const imgH = shown.image ? Math.round((colW * 451) / 860) : 0
  // body: the article's HTML (EN) or the paragraphs (FR translations where in hand)
  useLayoutEffect(() => {
    const el = body.current
    if (!el) return
    el.textContent = ''
    if (!fr && html) el.appendChild(cleanHtml(html))
    else paras.forEach((p, i) => { const b = document.createElement(heads[i] ? 'h3' : 'p'); b.textContent = fr ? st.trans.get(p) || p : p; el.appendChild(b) })
    if (!html && !fr && !paras.length) { const b = document.createElement('p'); b.textContent = story.summary; el.appendChild(b) }
    // find: highlight every match, the first one scrolled into view (120 px from the top)
    const w = find.trim()
    if (w.length >= 2) {
      const re = new RegExp(w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi')
      const texts: Text[] = []
      const tw0 = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
      while (tw0.nextNode()) texts.push(tw0.currentNode as Text)
      let first: HTMLElement | null = null
      for (const tnode of texts) {
        const s = tnode.textContent ?? ''
        if (!re.test(s)) continue
        re.lastIndex = 0
        const frag = document.createDocumentFragment()
        let last = 0, m: RegExpExecArray | null
        while ((m = re.exec(s))) {
          frag.appendChild(document.createTextNode(s.slice(last, m.index)))
          const mk = document.createElement('mark'); mk.textContent = m[0]; frag.appendChild(mk)
          if (!first) first = mk
          last = m.index + m[0].length
        }
        frag.appendChild(document.createTextNode(s.slice(last)))
        tnode.replaceWith(frag)
      }
      if (first && scrollRef.current) {
        const sc = scrollRef.current
        sc.scrollTop = (first.closest('p,h3,li') as HTMLElement ?? first).getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop - 120
      }
    }
    return loadPictures(el, scrollRef.current)
  }, [story, html, fr, paras, heads, find, st.trans.size, scrollRef])
  const [hoverChip, setHoverChip] = useState(false)
  const lang = fr ? (pending ? 'FR...' : 'FR') : 'EN'
  const cap = st.fr && !st.usable() ? tn('FR UNAVAILABLE') : st.fr ? tn('AUTO-TRANSLATED') : tn('ORIGINAL')
  const toggle = () => { st.fr = !st.fr; st.save(); if (st.fr) st.request([story.title, ...paras]); st.emit('text'); bump((n) => n + 1) }
  const onBody = (e: React.MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a')
    if (a) { e.preventDefault(); openWebLink(a.getAttribute('data-href') ?? '', story.link) }
  }
  const author = story.author || art?.author || ''
  const meta = '·  ' + (author ? author.toUpperCase() : ageUpper(timeOf(story)))
  const site = art?.host || host(story.link)
  const [note, warn] = sourceNote(story, art, loading, site)
  const noteStyle = { font: '10px var(--mono)', color: warn ? map('#c9a06a') : map('#5b5750') }
  return (
    <div className="nw-article" style={{ width: colW, marginLeft: (width - colW) / 2, '--body': map('#e4e3e0'), '--link': map('#e8c998'), '--head': map('#ffffff'), '--mark-bg': map('#6b5a10'), '--mark-fg': map('#fff4c2'), '--quote': map('#5a4a12'), '--cap': map('#8a867c'), '--imgbg': map('#0c0a06') } as React.CSSProperties}>
      <div style={{ position: 'relative', height: 54 }}>
        <span style={{ position: 'absolute', top: 17, height: 18, font: '700 11px var(--mono)', lineHeight: '18px', letterSpacing: 0.8, color: map('#e8c998'), whiteSpace: 'pre' }}>{sourceLabel(story.source)}
          <span style={{ marginLeft: 8, fontWeight: 400, color: map('#727169') }}>{meta}</span></span>
        <button className="nw-langchip" style={{ left: colW - 153, background: hoverChip ? map('#4a3d03') : map('#382f01'), borderColor: map('#5a4a12'), color: map('#f2d37a') }}
          onMouseEnter={() => setHoverChip(true)} onMouseLeave={() => setHoverChip(false)} onClick={toggle}>
          <svg width="12" height="12" viewBox="0 0 12 12" style={{ position: 'absolute', left: 8, top: 10 }}><path d="M1 3.5H7M2 9.5L6 4.5M7 11.5L9 6.5L11 11.5" stroke="currentColor" strokeWidth="1" fill="none" /></svg>
          <span style={{ position: 'absolute', left: 17, top: 0, height: 31, display: 'flex', alignItems: 'center' }}>{lang}</span>
        </button>
        <span style={{ position: 'absolute', left: colW - 153 + 63, top: 15, height: 33, display: 'flex', alignItems: 'center', font: '9px var(--mono)', letterSpacing: 0.3, color: st.fr && !st.usable() ? map('#8a5a52') : map('#494742'), whiteSpace: 'nowrap' }}>{cap}</span>
      </div>
      <h1 style={{ font: `700 ${titlePx}px var(--sans)`, color: map('#f5f3ee'), margin: 0, lineHeight: `${titlePx + 8}px` }}>{titleLines.map((l, i) => <div key={i}>{l}</div>)}</h1>
      <div style={{ width: 55, height: 3, marginTop: 8, background: map('#f1d699') }} />
      <div style={{ height: 18 }} />
      {imgH ? <Canvas widget={img} style={{ width: colW, height: imgH, marginBottom: 28 }} /> : <div style={{ height: 6 }} />}
      {warn || loading ? <div className="nw-note" style={{ ...noteStyle, borderColor: warn ? map('#5a4220') : map('#2a2418'), background: warn ? map('#1a1206') : 'transparent' }}>{note}</div> : null}
      <div ref={body} className="nw-body" onClick={onBody} style={{ marginTop: 3 }} />
      <div style={{ height: 3 }} />
      <div style={{ display: 'flex', flexDirection: width < 520 ? 'column' : 'row', alignItems: width < 520 ? 'flex-start' : 'center', gap: width < 520 ? 8 : 14 }}>
        <button className="nw-readon" style={{ background: map('#120e03'), borderColor: map('#6b5d1a'), color: map('#f3e4a5'), '--hov': map('#2e2604') } as React.CSSProperties}
          onClick={() => openWebLink(story.link)}>{tn('READ ON %1  ↗', site.toUpperCase())}</button>
        {/* a warning or the loading note already shows above the text: said once */}
        <span style={noteStyle}>{warn || loading ? '' : note}{art?.status === 'full' || art?.status === 'partial' ? (warn ? '' : '  ') + tn('Source: %1', [sourceLabel(story.source), art.site].filter((x, i, a) => x && a.indexOf(x) === i).join(' · ')) : ''}</span>
      </div>
      <div style={{ height: 58 }} />
    </div>
  )
}

// ================================================================================================ automated read
export class AutoReadPanel extends Painted {
  r: AutoRead | null = null
  loaded = false
  french = false
  phase = 0
  quotes = new Map<string, Quote>()
  inst = new Map<string, Instrument>()
  constructor(private st: FeedState) { super() }
  orbBoxH() { return this.h < 560 ? 130 : 201 }
  private paintOrb(g: CanvasRenderingContext2D, cx: number, cy: number, r: number) {
    const glow = g.createRadialGradient(cx, cy, 0, cx, cy, r * 1.5)
    glow.addColorStop(0, rgba(210, 140, 45, 0)); glow.addColorStop(0.6, rgba(210, 140, 45, 150)); glow.addColorStop(0.7, rgba(160, 95, 25, 70))
    glow.addColorStop(0.85, isDark() ? rgba(90, 50, 10, 25) : rgba(210, 140, 45, 0)); glow.addColorStop(1, rgba(0, 0, 0, 0))
    g.fillStyle = glow; g.beginPath(); g.arc(cx, cy, r * 1.5, 0, 7); g.fill()
    const body = g.createRadialGradient(cx, cy, 0, cx, cy, r)
    body.addColorStop(0, M('#6b3a1a')); body.addColorStop(0.7, M('#5a2e12')); body.addColorStop(0.9, M('#4a250c')); body.addColorStop(0.965, M('#8c5218')); body.addColorStop(1, M('#d08a30'))
    g.fillStyle = body; g.beginPath(); g.arc(cx, cy, r, 0, 7); g.fill()
    for (let i = 0; i < 26; i++) {
      const a = i * 2.3999, rr = r * 0.75 * Math.sqrt((i * 0.381966) % 1)
      const qx = cx + Math.cos(a) * rr, qy = cy + Math.sin(a) * rr
      const bl = g.createRadialGradient(qx, qy, 0, qx, qy, r * 0.22)
      bl.addColorStop(0, rgba(30, 12, 4, 70)); bl.addColorStop(1, rgba(30, 12, 4, 0))
      g.fillStyle = bl; g.beginPath(); g.arc(qx, qy, r * 0.22, 0, 7); g.fill()
    }
    const small = r < 60
    const s = tn('AUTO READ')
    let px = small ? 12 : 17
    while (px > 9 && tw(g, s, disp(px, W.DemiBold, small ? 0.8 : 1.5)) > 2 * r * 0.84) px--
    textIn(g, s, cx - r, cy - (small ? 15 : 22), 2 * r, small ? 18 : 26, disp(px, W.DemiBold, small ? 0.8 : 1.5), M('#f6e7cb'), 'center')
    textIn(g, tn('RULES · NO LLM'), cx - r, cy + (small ? 4 : 6), 2 * r, 14, mono(small ? 6 : 7, W.Bold, small ? 0.8 : 1.6), M('#af9b80'), 'center')
    for (let i = 0; i < 36; i++) {
      const a = i * 2.39996 + this.phase * (0.25 + (i % 5) * 0.04)
      const rr = r * (1.02 + 0.25 * ((i * 0.618) % 1))
      const al = 30 + Math.floor(60 * (0.5 + 0.5 * Math.sin(this.phase * 3 + i)))
      g.fillStyle = rgba(255, 196, 110, al); g.beginPath(); g.arc(cx + Math.cos(a) * rr, cy + Math.sin(a) * rr, 1, 0, 7); g.fill()
    }
  }
  display(sym: string) { const i = this.inst.get(sym); return i && i.category === 'Forex' ? `${i.base}/${i.quote}` : i ? i.symbol : sym }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, M('#080603'))
    frame(g, 0, 0, Wd, H, M('#272215'))
    g.fillStyle = M('#eedda2'); g.beginPath(); g.arc(12, 16, 2.5, 0, 7); g.fill()
    textIn(g, tn('AUTOMATED READ'), 20, 6, 200, 20, cond(12, W.DemiBold), M('#aca89e'))
    fill(g, Wd - 66, 7, 57, 18, M('#2f110f')); frame(g, Wd - 66, 7, 57, 18, M('#4a1c18'))
    textIn(g, tn('NO LLM'), Wd - 66, 7, 57, 18, cond(11, W.DemiBold), M('#b76e6c'), 'center')
    textIn(g, this.loaded ? tn('ARTICLE LOADED') : tn('WAITING'), Wd - 220, 6, 148, 20, cond(11, W.DemiBold), M('#ad9e7a'), 'right')
    const oh = this.orbBoxH()
    fill(g, 1, 32, Wd - 2, oh, M('#0b0804'))
    g.strokeStyle = M('#1f1a10'); g.lineWidth = 1; line(g, 1, 32 + oh + 0.5, Wd - 1, 32 + oh + 0.5); line(g, 1, 32.5, Wd - 1, 32.5)
    g.save(); g.beginPath(); g.rect(1, 33, Wd - 2, oh - 1); g.clip()
    this.paintOrb(g, Wd / 2, 32 + oh / 2 - 2, oh > 150 ? 72 : 44)
    g.restore()
    let y = 32 + oh + 11
    const x = 9, w = Wd - 18
    textIn(g, tn('Rule-based read: figures, banks, markets.'), x, y, w, 18, cond(14, W.Medium), M('#b7b5b0'))
    y += 28
    const label = (s: string) => { textIn(g, s, x, y, w, 14, mono(9, W.Bold, 2), M('#8f8466')); y += 19 }
    const bottom = H - 46
    const bf = cond(14, W.Medium)
    const r = this.r
    if (r && r.points.length && y + 19 + wrapLines(g, r.points[0], bf, w - 12).length * 17 < bottom - 40) {
      label(tn('KEY POINTS'))
      const maxPoints = H > 820 ? 5 : 3
      let shown = 0
      for (const p0 of r.points) {
        const p = this.french ? this.st.trans.get(p0) || p0 : p0
        const lines = wrapLines(g, p, bf, w - 12)
        if (shown >= maxPoints || (shown > 0 && y + lines.length * 17 > bottom - 160)) break
        shown++
        fill(g, x, y + 7, 4, 4, M('#d9c884'))
        for (const l of lines) { textIn(g, l, x + 12, y, w - 12, 17, bf, M('#d6d2c6')); y += 17 }
        y += 5
      }
      y += 6
    }
    if (r && (r.banks.length || r.countries.length)) {
      label(tn('MENTIONED'))
      const f = mono(10, W.Bold, 0.5)
      let cx = x
      for (const b0 of [...r.banks, ...r.countries]) {
        const bank = r.banks.includes(b0)
        const b = (bank ? b0 : tn(b0)).toUpperCase()
        const cw = tw(g, b, f) + 14
        if (cx + cw > x + w) { cx = x; y += 24 }
        fill(g, cx, y, cw, 19, bank ? M('#483e01') : M('#14110a'))
        frame(g, cx, y, cw, 19, bank ? M('#6b5d1a') : M('#2a2418'))
        textIn(g, b, cx, y, cw, 19, f, bank ? M('#f3e4a5') : M('#a9a59a'), 'center')
        cx += cw + 6
      }
      y += 31
    }
    if (r && r.symbols.length && y + 19 + 23 <= bottom - 40) {
      label(tn('LIVE QUOTES'))
      for (const s of r.symbols) {
        if (y + 22 > bottom - 40) break
        const q = this.quotes.get(s.toUpperCase())
        const ok = q && q.price != null
        textIn(g, this.display(s), x, y, 120, 20, mono(11, W.Bold), M('#e9e5d8'))
        textIn(g, ok ? price(q!.price, s) : '—', x + 90, y, 110, 20, mono(11), M('#a9a7a0'), 'right')
        const cp = q?.changePct
        textIn(g, ok && cp != null ? pct(cp) : '—', x + 200, y, w - 200, 20, mono(11), ok && cp != null ? (cp >= 0 ? M('#8bc6cd') : M('#d69997')) : M('#5b5750'), 'right')
        fill(g, x, y + 21, w, 1, M('#15120a'))
        y += 23
      }
      y += 10
    }
    if (r && y + 19 + 51 < bottom) {
      label(tn('TONE'))
      const f = mono(10)
      textIn(g, r.tone > 0 ? tn('HAWKISH / STRONG LEANING') : r.tone < 0 ? tn('DOVISH / WEAK LEANING') : tn('NEUTRAL'), x, y, w, 16, f, r.tone > 0 ? M('#8bc6cd') : r.tone < 0 ? M('#d69997') : M('#a9a59a'))
      y += 17
      if (r.toneWords) { textIn(g, r.toneWords, x, y, w, 16, f, M('#6b685f')); y += 17 }
      textIn(g, tn('~%1 MIN READ · %2 WORDS', r.readMinutes, r.words), x, y, w, 16, f, M('#6b685f'))
    }
    const b = { x: Wd - 33, y: H - 33 }
    fill(g, b.x, b.y, 24, 24, M('#2a2405')); frame(g, b.x, b.y, 24, 24, M('#5e5320'))
    g.strokeStyle = M('#d9c884'); g.lineWidth = 1.3
    g.beginPath(); g.arc(b.x + 10.5, b.y + 10.5, 4, 0, 7); g.stroke(); line(g, b.x + 13.5, b.y + 13.5, b.x + 17, b.y + 17)
    fill(g, 1, H - 42, Wd - 2, 1, M('#1a160c'))
  }
}

// ================================================================================================ top bar
interface Chip { r: Rect; x: Rect | null; id: string }
class ReaderBar extends Painted {
  current = ''
  hover = -1; hoverX = false; hoverBack = false; hoverPanel = false
  /** the AUTOMATED READ panel shown (its switch at the bar's right end) */
  panelOn = false
  onPanel: () => void = () => {}
  onBack: () => void = () => {}
  onOpen: (id: string) => void = () => {}
  onMore: (x: number, y: number, shown: string[]) => void = () => {}
  constructor(private st: FeedState) { super() }
  backRect(): Rect { const w = Math.max(119, tw(measureCtx(), tn('BACK TO FEED'), mono(11, W.Bold, 0.6)) + 40); return { x: 10, y: 8, w, h: 30 } }
  queueX() { const b = this.backRect(); return b.x + b.w + 8 + tw(measureCtx(), tn('QUEUE'), mono(9, W.Normal, 2)) + 8 }
  panelRect(): Rect { return { x: this.w - 12 - 31, y: 8, w: 31, h: 31 } }
  chips(): Chip[] {
    const out: Chip[] = []
    let x = this.queueX()
    const g = measureCtx(), f = cond(14, W.Medium)
    const q = this.st.queue
    for (let i = 0; i < q.length; i++) {
      const s = this.st.find(q[i])
      if (!s) continue
      const tx = `${out.length + 1}. ${this.st.tx(s.title)}`
      const twd = Math.min(tw(g, tx, f), 245)
      const r = { x, y: 8, w: twd + 40, h: 31 }
      if (r.x + r.w > this.w - 12 - 50 - 41) {
        let rest = 0
        for (let k = i; k < q.length; k++) if (this.st.find(q[k])) rest++
        out.push({ r: { x, y: 8, w: 44, h: 31 }, x: null, id: '__more:' + rest })
        break
      }
      out.push({ r, x: { x: r.x + r.w - 22, y: r.y, w: 20, h: r.h }, id: s.id })
      x = r.x + r.w + 6
    }
    return out
  }
  paint(g: CanvasRenderingContext2D, Wd: number) {
    fill(g, 0, 0, Wd, 46, M('#0f0a02'))
    fill(g, 0, 46, Wd, 1, M('#201f14'))
    const back = this.backRect()
    const ink = isDefault() ? M('#1d1702') : onAccent()
    fill(g, back.x, back.y, back.w, back.h, this.hoverBack ? M('#ffe44a') : M('#fed90b'))
    textIn(g, tn('BACK TO FEED'), back.x + 29, back.y, back.w, back.h, mono(11, W.Bold, 0.6), ink)
    g.strokeStyle = ink; g.lineWidth = 1.4
    const ax = back.x + 12, ay = back.y + back.h / 2
    line(g, ax, ay, ax + 8, ay); line(g, ax, ay, ax + 3.5, ay - 3.5); line(g, ax, ay, ax + 3.5, ay + 3.5)
    textIn(g, tn('QUEUE'), back.x + back.w + 8, 8, 60, 30, mono(9, W.Normal, 2), M('#878279'))
    const cs = this.chips()
    const f = cond(14, W.Medium)
    cs.forEach((c, i) => {
      const r = c.r
      if (c.id.startsWith('__more:')) {
        fill(g, r.x, r.y, r.w, r.h, this.hover === i ? M('#2a2405') : M('#191403'))
        frame(g, r.x, r.y, r.w, r.h, M('#3a3418'))
        textIn(g, '+' + c.id.slice(7), r.x, r.y, r.w, r.h, mono(11, W.Bold), M('#d9c37f'), 'center')
        return
      }
      const cur = c.id === this.current
      fill(g, r.x, r.y, r.w, r.h, cur ? M('#3f3706') : this.hover === i ? M('#2a2405') : M('#191403'))
      frame(g, r.x, r.y, r.w, r.h, cur ? M('#534c25') : M('#3a3418'))
      const s = this.st.find(c.id)
      textIn(g, elide(g, `${i + 1}. ${s ? this.st.tx(s.title) : ''}`, f, r.w - 34, '...'), r.x + 10, r.y, r.w - 34, r.h, f, cur ? M('#d9c37f') : M('#a8996a'))
      g.strokeStyle = this.hover === i && this.hoverX ? M('#f3e4a5') : M('#8f835a'); g.lineWidth = 1.1
      const xc = c.x!.x + c.x!.w / 2, yc = c.x!.y + c.x!.h / 2
      line(g, xc - 3, yc - 3, xc + 3, yc + 3); line(g, xc + 3, yc - 3, xc - 3, yc + 3)
    })
    if (!cs.length) {
      const ew = Math.min(400, Wd - this.queueX() - 8 - 43)
      textIn(g, elide(g, tn('empty — add stories with + on the cards'), mono(10), ew), this.queueX(), 8, ew, 30, mono(10), M('#4f4b43'))
    }
    // the AUTOMATED READ switch: a small orb, lit while the panel shows
    const p = this.panelRect()
    fill(g, p.x, p.y, p.w, p.h, this.panelOn ? M('#3f3706') : this.hoverPanel ? M('#2a2405') : M('#191403'))
    frame(g, p.x, p.y, p.w, p.h, this.panelOn ? M('#7f733a') : M('#3a3418'))
    const cx = p.x + p.w / 2, cy = p.y + p.h / 2
    const orb = g.createRadialGradient(cx, cy, 0, cx, cy, 7)
    orb.addColorStop(0, this.panelOn ? M('#f6e7cb') : M('#8f835a')); orb.addColorStop(0.55, this.panelOn ? M('#d08a30') : M('#5a4c1c')); orb.addColorStop(1, rgba(0, 0, 0, 0))
    g.fillStyle = orb; g.beginPath(); g.arc(cx, cy, 7, 0, 7); g.fill()
    g.strokeStyle = this.panelOn ? M('#f3e4a5') : M('#8f835a'); g.lineWidth = 1
    g.beginPath(); g.arc(cx, cy, 9.5, -0.6, 0.6); g.stroke(); g.beginPath(); g.arc(cx, cy, 9.5, Math.PI - 0.6, Math.PI + 0.6); g.stroke()
  }
  mouseMove(x: number, y: number) {
    let h = -1, hx = false
    this.chips().forEach((c, i) => { if (hit(c.r, x, y)) { h = i; hx = !!c.x && hit(c.x, x, y) } })
    const hb = hit(this.backRect(), x, y)
    const hp = hit(this.panelRect(), x, y)
    this.setCursor(h >= 0 || hb || hp ? 'pointer' : 'default')
    if (hp) this.showTip(this.panelOn ? tn('Hide the automated read') : tn('Show the automated read: key points, mentions, live quotes and tone, by rules (no LLM)')); else this.hideTip()
    if (h !== this.hover || hx !== this.hoverX || hb !== this.hoverBack || hp !== this.hoverPanel) { this.hover = h; this.hoverX = hx; this.hoverBack = hb; this.hoverPanel = hp; this.update() }
  }
  leave() { this.hover = -1; this.hoverX = this.hoverBack = this.hoverPanel = false; this.hideTip(); this.update() }
  mousePress(x: number, y: number) {
    if (hit(this.backRect(), x, y)) { this.onBack(); return }
    // the tip named the other state: gone until the mouse moves again
    if (hit(this.panelRect(), x, y)) { this.hideTip(); this.onPanel(); return }
    const cs = this.chips()
    for (const c of cs) {
      if (!hit(c.r, x, y)) continue
      if (c.id.startsWith('__more:')) { this.onMore(c.r.x, c.r.y + c.r.h + 4, cs.map((o) => o.id)); return }
      if (c.x && hit(c.x, x, y)) { this.st.queue = this.st.queue.filter((q) => q !== c.id); this.st.save(); this.st.emit('queue'); this.update() }
      else this.onOpen(c.id)
      return
    }
  }
}

// ================================================================================================ the reader view
export function ReaderView({ st, story, onBack, onOpen, hooks }: { st: FeedState; story: Story; onBack: () => void; onOpen: (id: string) => void; hooks: { scroll?: number; find?: string } }) {
  useThemeRevision()
  usePageActive()
  const [root, Wd, H] = useSize<HTMLDivElement>()
  const bar = useWidget(() => new ReaderBar(st))
  const panel = useWidget(() => new AutoReadPanel(st))
  const scrollRef = useRef<HTMLDivElement>(null)
  const [find, setFind] = useState('')
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null)
  const [, bump] = useState(0)
  // the AUTOMATED READ panel: off until its switch is pressed (it takes a column, or a third of a phone's height)
  const [panelOn, setPanelOn] = useState(() => get<boolean>('news.feed.autoRead', false))
  // the story's article read from its page (the feed's text meanwhile)
  const [art, setArt] = useState<{ id: string; a: PageArticle | null; loading: boolean }>({ id: '', a: null, loading: false })
  const cur = art.id === story.id ? art : { id: story.id, a: null, loading: true }
  useEffect(() => {
    let alive = true
    setArt({ id: story.id, a: null, loading: true })
    feedArticle(story.id).then((a) => { if (alive) setArt({ id: story.id, a, loading: false }) }).catch(() => { if (alive) setArt({ id: story.id, a: null, loading: false }) })
    return () => { alive = false }
  }, [story.id])
  bar.current = story.id
  bar.panelOn = panelOn
  bar.onPanel = () => { const on = !panelOn; set('news.feed.autoRead', on); setPanelOn(on); if (!on) setFind('') }
  useEffect(() => bar.update(), [panelOn, bar])
  bar.onBack = onBack
  bar.onOpen = onOpen
  bar.onMore = (x, y, shown) => {
    const r = root.current?.getBoundingClientRect()
    const items: MenuItem[] = []
    let n = 0
    for (const id of st.queue) {
      const s = st.find(id)
      if (!s) continue
      n++
      if (shown.includes(id)) continue
      items.push({ label: elide(measureCtx(), `${n}. ${st.tx(s.title)}`, mono(12), 420), onPick: () => onOpen(id) })
    }
    setMenu({ x: (r?.left ?? 0) + x, y: (r?.top ?? 0) + y, items })
  }
  useEffect(() => { const a = st.on('queue', () => bar.update()), b = st.on('text', () => { bar.update(); panel.french = st.fr; if (st.fr && panel.r) st.request(panel.r.points); panel.update(); bump((n) => n + 1) }); return () => { a(); b() } }, [st, bar, panel])
  useEffect(() => { setFind(''); if (scrollRef.current) scrollRef.current.scrollTop = 0 }, [story])
  // the automated read of the article's own text (the body when it is longer than the summary), while the panel shows
  const readHtml = cur.loading ? null : bodyHtml(story, cur.a)
  useEffect(() => {
    panel.r = null; panel.loaded = false; panel.french = st.fr; panel.update()
    if (!panelOn || readHtml == null) return
    let alive = true
    const { paras } = paragraphs(story, readHtml)
    const body = paras.join('\n')
    autoRead(story.title, body.length > story.summary.length ? body : story.summary).then((r) => {
      if (!alive) return
      panel.r = r; panel.loaded = true
      if (st.fr) st.request(r.points)
      panel.update(); bump((n) => n + 1)
    }).catch(() => {})
    return () => { alive = false }
  }, [story, readHtml, panelOn, panel, st])
  useEffect(() => { instruments().then((l) => { panel.inst = new Map(l.map((i) => [i.symbol.toUpperCase(), i])); panel.update() }).catch(() => {}) }, [panel])
  const syms = (panel.r?.symbols ?? []).filter((s) => panel.inst.size === 0 || panel.inst.has(s.toUpperCase()))
  const quotes = useQuotes(syms)
  panel.quotes = quotes
  useEffect(() => { panel.update() })
  useInterval(() => { panel.phase += 0.05; panel.update() }, panelOn ? 83 : null)
  useEffect(() => {
    if (hooks.scroll != null) setTimeout(() => { if (scrollRef.current) scrollRef.current.scrollTop = hooks.scroll! }, 1500)
    // the find box is the panel's: shown for this reading (not saved)
    if (hooks.find) { setPanelOn(true); setTimeout(() => setFind(hooks.find!), 1500) }
  }, [hooks.scroll, hooks.find])
  const phone = compact(Wd)
  const pw = Math.max(300, Math.min(420, Math.round(Wd * 0.2025)))
  const divider = panelOn ? Wd - pw - 17 : Wd
  const phH = panelOn ? Math.max(220, Math.min(340, Math.round(H * 0.36))) : -8
  const artW = phone ? Wd : divider
  const pr = phone ? { x: 6, y: H - phH - 6, w: Wd - 12, h: phH } : { x: Wd - pw - 8, y: 55, w: pw, h: H - 55 - 8 }
  return (
    <div ref={root} className="nw-page" style={{ background: map('#000000') }}>
      {Wd > 0 ? <>
        <Canvas widget={bar} style={{ position: 'absolute', left: 0, top: 0, width: Wd, height: 47 }} />
        {!phone && panelOn ? <div style={{ position: 'absolute', left: divider, top: 47, width: 1, height: H - 47, background: map('#16140d') }} /> : null}
        <div ref={scrollRef} className="nw-scroll" style={{ position: 'absolute', left: 0, top: 47, width: artW, height: phone ? H - 47 - phH - 8 : H - 47, background: map('#000000') }}>
          <Article st={st} story={story} art={cur.a} loading={cur.loading} find={find} scrollRef={scrollRef} width={artW} />
        </div>
        {panelOn ? <div style={{ position: 'absolute', left: pr.x, top: pr.y, width: pr.w, height: pr.h }}>
          <Canvas widget={panel} style={{ width: '100%', height: '100%' }} />
          <input className="nw-find" value={find} placeholder={tn('Find in this article...')} spellCheck={false} onChange={(e) => setFind(e.target.value)}
            style={{ left: 7, top: pr.h - 34, width: pr.w - 46, height: 27, background: map('#0a0805'), borderColor: map('#272215'), color: map('#e8e3d6'), '--ph': alpha(map('#e8e3d6'), 128), '--focus': map('#5e4f1c') } as React.CSSProperties} />
        </div> : null}
      </> : null}
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} /> : null}
    </div>
  )
}
