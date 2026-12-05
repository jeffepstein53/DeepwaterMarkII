// The window: header + pages (one pane, or two side by side: the split view below). Navigation is saved in `ui.page`; ?page=tab/sub in the URL opens a page (tests).
import { useEffect, useRef, useState } from 'react'
import { Header } from './shell/Header'
import { PageHost } from './shell/PageHost'
import { OptionsDialog } from './shell/OptionsDialog'
import { TABS, findPage, pageId, allPageIds } from './shell/nav'
import { hiddenNow, fallback, isHidden, pageHidden, visibleMains, visibleSubs } from './shell/hidden'
import { get, set, useSetting } from './core/settings'
import { useThemeRevision } from './core/theme'
import { shellHooks } from './shell/hooks'
import { inTauri, setSplitView } from './core/ipc'
import { useEvent } from './core/page'

// page ids renamed 2026-11-18 in the Qt app (Facts → Data, Chains → Macro data, Markets → Charts Data → Technical data,
// Sources › Data → Sources graph): a saved page of an older version still opens
const RENAMED: Record<string, string> = { 'facts/chains': 'data/macro-data', 'facts/markets': 'data/technical-data',
  'data/charts-data': 'data/technical-data', 'sources/data': 'sources/sources-graph' }

export function initialPage(): string {
  const q = new URLSearchParams(location.search).get('page')
  if (q && findPage(q)) return q
  const first = pageId(TABS[0].id, TABS[0].subs[0].id)
  const saved = get<string>('ui.page', first)
  const id = RENAMED[saved] ?? saved
  const p = findPage(id) ?? findPage(first)!
  // a page the user hid since (an edited setting): the first shown one instead
  const h = hiddenNow()
  if (!isHidden(h, p.main, p.sub)) return pageId(TABS[p.main].id, TABS[p.main].subs[p.sub].id)
  const f = fallback(h, p.main, p.sub)
  return pageId(TABS[f.main].id, TABS[f.main].subs[f.sub].id)
}

/** The page after `id` among the shown ones (the header's order), for the split view's new pane. */
function nextPage(id: string): string {
  const h = hiddenNow()
  const shown = visibleMains(h).flatMap((m) => visibleSubs(h, m).map((j) => pageId(TABS[m].id, TABS[m].subs[j].id)))
  const l = shown.length > 1 ? shown : allPageIds()
  const i = l.indexOf(id)
  return l[(i + 1) % l.length] === id ? l[(i + 2) % l.length] : l[(i + 1) % l.length]
}

// The split view: Cmd+B (Ctrl+B elsewhere; View › Split view in the macOS menu) shows two pages side by side, the left
// one and a new right pane (the page left last, else the next one in the header). The header, the tab shortcuts and the
// links work on the focused pane, framed by a thin line; a press in the other pane focuses it. Cmd+Q closes the focused
// pane (the macOS menu's Quit asks the window first: src-tauri/src/lib.rs, `split_view`; Ctrl+Q elsewhere), and quits
// as before once there is one pane. A window narrower than two minimum-width pages (or under 500 px high, a phone)
// shows the focused pane alone. The split is not saved: a launch opens one pane.
const SPLIT_MIN_W = 1280
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
const wideNow = () => window.innerWidth >= SPLIT_MIN_W && window.innerHeight >= 500

export function App() {
  const [view, setView] = useState<{ panes: string[]; focus: number }>(() => ({ panes: [initialPage()], focus: 0 }))
  const viewRef = useRef(view)
  viewRef.current = view
  const left = useRef<string | null>(null)   // the page the focused pane left last: the split view's new pane
  const [wide, setWide] = useState(wideNow)
  const [options, setOptions] = useState(false)
  const [language] = useSetting<string>('ui.language', 'en')
  useThemeRevision()
  const page = view.panes[view.focus]
  const pos = findPage(page)!
  const show = (panes: string[], focus: number) => {
    const v = { panes, focus }
    viewRef.current = v
    setView(v)
    set('ui.page', panes[focus])
  }
  const navigate = (m: number, s: number) => {
    const id = pageId(TABS[m].id, TABS[m].subs[s].id)
    const { panes, focus } = viewRef.current
    if (panes[focus] === id) return
    const p = [...panes]
    const o = p.indexOf(id)
    if (o >= 0) p[o] = p[focus]   // the page is in the other pane: the two swap
    left.current = p[focus]
    p[focus] = id
    show(p, focus)
  }
  const split = () => {
    const { panes } = viewRef.current
    if (panes.length > 1 || !wideNow()) return
    const l = left.current
    show([panes[0], l && l !== panes[0] && !pageHidden(l) ? l : nextPage(panes[0])], 1)
  }
  const closePane = () => {
    const { panes, focus } = viewRef.current
    if (panes.length < 2) return
    left.current = panes[focus]
    show([panes[1 - focus]], 0)
  }
  const splitShown = view.panes.length > 1 && wide
  useEffect(() => { setSplitView(splitShown) }, [splitShown])
  useEffect(() => {
    const r = () => setWide(wideNow())
    window.addEventListener('resize', r)
    return () => window.removeEventListener('resize', r)
  }, [])
  // the macOS menu (View › Split view, Deepwater › Quit while split); elsewhere, and in a browser, the keys themselves
  useEvent<{ id: string }>('app.menu', (p) => { if (p.id === 'split') split(); else if (p.id === 'close-pane') closePane() })
  useEffect(() => {
    const menuDoes = inTauri && isMac && !/iPhone|iPad/.test(navigator.userAgent) && navigator.maxTouchPoints <= 1
    const k = (e: KeyboardEvent) => {
      if (menuDoes || !(isMac ? e.metaKey : e.ctrlKey) || e.altKey || e.shiftKey) return
      const key = e.key.toLowerCase()
      if (key === 'b') { e.preventDefault(); split() }
      else if (key === 'q' && viewRef.current.panes.length > 1 && wideNow()) { e.preventDefault(); closePane() }
    }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [])
  useEffect(() => shellHooks.register({ navigate: (id: string) => { const p = findPage(id); if (p) navigate(p.main, p.sub) }, openOptions: () => setOptions(true) }), [])
  const panes = splitShown ? view.panes : [page]
  return (
    <div className="dw-app" key={language}>
      <Header main={pos.main} sub={pos.sub} onNavigate={navigate} onOptions={() => setOptions(true)}
        onHelp={() => shellHooks.help()} onUpdate={() => shellHooks.update()} />
      <PageHost panes={panes} focus={splitShown ? view.focus : 0} onFocus={(i) => { const v = viewRef.current; if (v.panes.length > 1 && i !== v.focus) show(v.panes, i) }} />
      {options ? <OptionsDialog onClose={() => setOptions(false)} /> : null}
    </div>
  )
}
