// Deepwater's documentation (header ?, F1 / Cmd+?, Help menu): the Qt app's HelpWindow. A floating window over almost the
// whole main window. Left: the chapters (Deepwater, then one per main tab in the header's order, then Claude) and a
// search; middle: the chapter's text; right: its sections, the one being read highlighted. Chapters are Markdown files
// (public/help/<en|fr>/<id>.md, the Qt app's resources/help), English as fallback; line 1 "# Title" is the chapter's
// name; links `help:<id>` open another chapter. Narrow windows: the side columns become panels pulled over the text.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { t, lang } from '../core/i18n'
import { pal, alpha, map, onAccent, useThemeRevision } from '../core/theme'
import { openWebLink } from '../core/ipc'
import { hook } from '../core/page'
import { TABS } from './nav'
import { parse, fold, type Chapter } from './markdown'

const TITLE_H = 58, LEFT_W = 264, RIGHT_W = 252, TEXT_MAX = 860
const htr = (s: string) => t('help', s)

const cache = new Map<string, Promise<Chapter[]>>()
function loadChapters(l: string): Promise<Chapter[]> {
  let p = cache.get(l)
  if (!p) {
    const ids = ['start', ...TABS.filter((x) => !x.custom).map((x) => x.id), 'claude']   // the custom tabs have no chapter
    p = Promise.all(ids.map(async (id) => {
      let r = await fetch(`/help/${l}/${id}.md`).catch(() => null)
      if (!r || !r.ok) r = await fetch(`/help/en/${id}.md`).catch(() => null)
      if (!r || !r.ok) return null
      const ch = parse(id, await r.text())
      const div = document.createElement('div'); div.innerHTML = ch.html
      ch.text = fold(div.textContent ?? '')
      return ch
    })).then((l2) => l2.filter((x): x is Chapter => !!x))
    cache.set(l, p)
  }
  return p
}
const count = (hay: string, q: string) => { if (q.length < 2) return 0; let n = 0; for (let i = hay.indexOf(q); i >= 0; i = hay.indexOf(q, i + q.length)) n++; return n }

export function HelpWindow({ chapter, section, search, onClose }: { chapter: string; section?: string; search?: string; onClose: () => void }) {
  useThemeRevision()
  const c = pal()
  const [chapters, setChapters] = useState<Chapter[]>([])
  const [cur, setCur] = useState(chapter)
  const [query, setQuery] = useState(search ?? '')
  const [match, setMatch] = useState(-1)
  const [tocCur, setTocCur] = useState('')
  // narrow windows: 1 the chapters, 2 the sections pulled over the text (test hook DW_HELP_PANE=1|2 with --help-page)
  const [pane, setPane] = useState(() => Number(hook('DW_HELP_PANE') ?? 0) || 0)
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight })
  const text = useRef<HTMLDivElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  useEffect(() => { loadChapters(lang()).then(setChapters) }, [])
  useEffect(() => { setCur(chapter) }, [chapter])
  useEffect(() => { const f = () => setSize({ w: window.innerWidth, h: window.innerHeight }); window.addEventListener('resize', f); return () => window.removeEventListener('resize', f) }, [])
  const compact = size.w < 760
  const m = compact ? 0 : 28
  const W = size.w - 2 * m, H = size.h - 2 * m
  const leftPanel = W < 760, rightPanel = W < 980
  const q = fold(query.trim())
  const ci = Math.max(0, chapters.findIndex((x) => x.id === cur))
  const ch = chapters[ci]
  const totals = useMemo(() => chapters.map((x) => count(x.text, q)), [chapters, q])
  const total = totals.reduce((a, b) => a + b, 0)

  // matches in the text: wrapped in <mark>, the current one filled
  const marks = useRef<HTMLElement[]>([])
  useLayoutEffect(() => {
    const root = text.current
    if (!root || !ch) return
    root.innerHTML = ch.html
    marks.current = []
    if (q.length >= 2) {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
      const nodes: Text[] = []
      while (walker.nextNode()) nodes.push(walker.currentNode as Text)
      for (const n of nodes) {
        const s = n.data, f = fold(s)
        if (f.length !== s.length || !f.includes(q)) continue
        const frag = document.createDocumentFragment()
        let last = 0
        for (let i = f.indexOf(q); i >= 0; i = f.indexOf(q, i + q.length)) {
          frag.append(s.slice(last, i))
          const mk = document.createElement('mark'); mk.textContent = s.slice(i, i + q.length); frag.append(mk); marks.current.push(mk)
          last = i + q.length
        }
        frag.append(s.slice(last))
        n.replaceWith(frag)
      }
    }
  }, [ch, q])
  useEffect(() => {
    marks.current.forEach((mk, i) => { mk.style.background = i === match ? c.accent : alpha(c.accent, 70); mk.style.color = i === match ? onAccent() : 'inherit' })
    const mk = marks.current[match]
    const sc = text.current?.parentElement
    if (mk && sc) sc.scrollTop = mk.offsetTop - sc.clientHeight / 3
  }, [match, ch, q])
  // a section asked for
  useEffect(() => {
    if (!section || !ch) return
    const h = ch.headings.find((x) => fold(x.title) === fold(section))
    if (h) setTimeout(() => scrollToId(h.id), 0)
  }, [section, ch?.id])
  const scrollToId = (id: string) => {
    const el = text.current?.querySelector('#' + id) as HTMLElement | null
    const sc = text.current?.parentElement
    if (el && sc) { sc.scrollTop = el.offsetTop - 6; setTocCur(id) }
  }
  const syncToc = () => {
    const sc = text.current?.parentElement
    if (!sc || !ch) return
    const atEnd = sc.scrollTop >= sc.scrollHeight - sc.clientHeight - 1 && sc.scrollTop > 0
    const line = atEnd ? sc.scrollTop + sc.clientHeight * 0.5 : sc.scrollTop + 40
    let key = ch.headings[0]?.id ?? ''
    for (const h of ch.headings) { const el = text.current!.querySelector('#' + h.id) as HTMLElement | null; if (el && el.offsetTop <= line) key = h.id; else break }
    setTocCur(key)
  }
  useEffect(() => { if (text.current?.parentElement) text.current.parentElement.scrollTop = 0; syncToc(); setMatch(-1) }, [ch?.id])
  const show = (id: string) => { setCur(id); setPane(0) }
  // Enter: next match, round the chapters
  const step = (dir: number) => {
    if (q.length < 2) return
    const n = marks.current.length
    let next = match < 0 ? (dir > 0 ? 0 : n - 1) : match + dir
    if (next < 0 || next >= n) {
      for (let k = 1; k <= chapters.length; k++) {
        const j = ((ci + dir * k) % chapters.length + chapters.length) % chapters.length
        if (!totals[j]) continue
        setCur(chapters[j].id)
        setTimeout(() => setMatch(dir > 0 ? 0 : totals[j] - 1), 0)
        return
      }
      return
    }
    setMatch(next)
  }
  useEffect(() => {   // a search typed: the first match, here or in the first chapter that has it
    if (q.length < 2) { setMatch(-1); return }
    if (totals[ci]) setMatch(0)
    else { const j = totals.findIndex((x) => x > 0); if (j >= 0) { setCur(chapters[j].id); setTimeout(() => setMatch(0), 0) } }
  }, [q, chapters.length])
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'f') { e.preventDefault(); searchRef.current?.focus(); searchRef.current?.select(); return }
      if (e.key === 'Escape') { e.stopPropagation(); if (pane) setPane(0); else onClose() }
    }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [pane, onClose])
  const countText = q.length < 2 ? '' : total === 0 ? htr('NO MATCH') : match >= 0 ? `${match + 1} / ${marks.current.length}  ·  ${total} ${htr('IN ALL')}` : `${total} ${htr('IN ALL')}`
  const body = map('#0b0804')
  const left = (
    <div className="help-pane" style={{ width: leftPanel ? Math.min(300, W - 56) : LEFT_W, background: leftPanel ? body : 'transparent', borderRight: leftPanel ? `1px solid ${c.borderHi}` : 'none' }}>
      <input ref={searchRef} className="help-search" placeholder={htr('Search the documentation')} value={query} onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') { e.preventDefault(); step(e.shiftKey ? -1 : 1) }
          else if (e.key === 'ArrowDown') { e.preventDefault(); step(1) }
          else if (e.key === 'ArrowUp') { e.preventDefault(); step(-1) }
          else if (e.key === 'Escape' && query) { e.stopPropagation(); setQuery('') }
        }} />
      <div className="help-count">{countText}</div>
      <div className="help-label" style={{ marginTop: 18 }}>{htr('CHAPTERS')}</div>
      <div className="help-list">
        {chapters.map((x, i) => {
          const on = x.id === cur, searching = q.length >= 2, n = totals[i]
          return (
            <div key={x.id} className={`help-row ch${on ? ' on' : ''}`} title={x.title} onClick={() => show(x.id)}>
              <span className="num">{String(i).padStart(2, '0')}</span>
              <span className="name" style={{ color: searching && !n ? c.textFaint : undefined }}>{x.title.toUpperCase()}</span>
              {searching && n ? <span className="badge">{n}</span> : null}
            </div>
          )
        })}
      </div>
      {leftPanel ? null : <div className="help-foot">{htr('F1 opens the page shown · Enter: next match · Esc closes')}</div>}
    </div>
  )
  const right = (
    <div className="help-pane" style={{ width: rightPanel ? Math.min(300, W - 56) : RIGHT_W, background: rightPanel ? body : 'transparent', borderLeft: rightPanel ? `1px solid ${c.borderHi}` : 'none' }}>
      <div className="help-label" style={{ marginTop: 22 }}>{htr('IN THIS CHAPTER')}</div>
      <div className="help-list">
        {(ch?.headings ?? []).map((h) => (
          <div key={h.id} className={`help-row sec l${h.level}${tocCur === h.id ? ' on' : ''}`} title={h.title} onClick={() => { scrollToId(h.id); setPane(0) }}>{h.title}</div>
        ))}
      </div>
    </div>
  )
  const btn = (open: boolean, lines: boolean, onClick: () => void) => (
    <button className={`help-pbtn${open ? ' on' : ''}`} onClick={onClick}>
      <svg width="20" height="16" viewBox="-10 -8 20 16" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" fill="none">
        {lines ? [-5.5, 0, 5.5].map((y) => <line key={y} x1={-8} y1={y} x2={8} y2={y} />)
          : [-5.5, 0, 5.5].map((y, k) => <g key={y}><line x1={-7} y1={y} x2={-7} y2={y} /><line x1={-3} y1={y} x2={k === 1 ? 6 : 8} y2={y} /></g>)}
      </svg>
    </button>
  )
  return (
    <div className="help-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="help-win" style={{ left: m, top: m, width: W, height: H, background: body, borderColor: c.borderHi }}>
        <i className="br tl" /><i className="br br2" />
        <div className="help-title">
          {leftPanel ? btn(pane === 1, true, () => setPane(pane === 1 ? 0 : 1)) : null}
          {compact ? <span className="chap" style={{ color: c.accentText, font: '700 13px var(--mono)', letterSpacing: 2 }}>{ch?.title.toUpperCase()}</span> : <>
            <i className="dot" />
            <span className="t">{htr('DOCUMENTATION')}</span>
            {ch ? <><span className="sep">›</span><span className="chap">{ch.title.toUpperCase()}</span></> : null}
          </>}
          <span style={{ flex: 1 }} />
          {rightPanel ? btn(pane === 2, false, () => { syncToc(); setPane(pane === 2 ? 0 : 2) }) : null}
          <button className="help-x" onClick={onClose}>
            <svg width="14" height="14" viewBox="-7 -7 14 14" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><line x1={-6} y1={-6} x2={6} y2={6} /><line x1={6} y1={-6} x2={-6} y2={6} /></svg>
          </button>
        </div>
        <div className="help-main">
          {leftPanel ? null : left}
          <div className="help-text-wrap" onScroll={syncToc}>
            <div ref={text} className="help-text" style={{ maxWidth: TEXT_MAX }}
              onClick={(e) => {
                const a = (e.target as HTMLElement).closest('a') as HTMLAnchorElement | null
                if (!a) return
                e.preventDefault()
                const href = a.getAttribute('data-href') ?? ''
                if (href.startsWith('help:')) { const [cid, sec] = href.slice(5).split('#'); show(cid); if (sec) setTimeout(() => { const hh = chapters.find((x) => x.id === cid)?.headings.find((x) => fold(x.title) === fold(decodeURIComponent(sec))); if (hh) scrollToId(hh.id) }, 50) }
                else openWebLink(href)
              }} />
          </div>
          {rightPanel ? null : right}
          {pane ? <div className="help-scrim" onMouseDown={() => setPane(0)} /> : null}
          {pane === 1 && leftPanel ? <div style={{ position: 'absolute', left: 0, top: 0, bottom: 0 }}>{left}</div> : null}
          {pane === 2 && rightPanel ? <div style={{ position: 'absolute', right: 0, top: 0, bottom: 0 }}>{right}</div> : null}
        </div>
      </div>
    </div>
  )
}
