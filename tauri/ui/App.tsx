// The window: header + pages (one pane, or two side by side: the split view below), in spaces (shell/spaces.ts: ⌘N
// makes one, ⌘← / ⌘→ go from one to the next). Navigation is saved in `ui.page` (and `ui.spaces`); ?page=tab/sub in the
// URL opens a page (tests).
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Header } from './shell/Header'
import { PageHost } from './shell/PageHost'
import { OptionsDialog } from './shell/OptionsDialog'
import { SideDrawer } from './shell/SideDrawer'
import { TABS, findPage, pageId, allPageIds, subLabel, tabLabel } from './shell/nav'
import { hiddenNow, pageHidden, visibleMains, visibleSubs } from './shell/hidden'
import { useSetting } from './core/settings'
import { useThemeRevision } from './core/theme'
import { shellHooks } from './shell/hooks'
import { setSplitView } from './core/ipc'
import { handle } from './shell/keymap'
import { onPresetLoaded } from './shell/presets'
import { CUSTOM_KEY, syncCustomTabs, useCustomTabsRevision } from './shell/customtabs'
import { type Spaces, firstShown, loadSpaces, resolveSpace, saveSpaces } from './shell/spaces'
import { t } from './core/i18n'

const urlPage = () => new URLSearchParams(location.search).get('page')
/** The page shown at launch: the saved one (in the space shown), or the URL's; a page the user hid since (an edited
 *  setting) gives way to the one shown instead (shell/spaces.ts). */
export function initialPage(): string {
  const s = loadSpaces(urlPage())
  const sp = s.list[s.cur]
  return sp.panes[sp.focus]
}

/** The page after `id` among the shown ones (the header's order), for the split view's new pane. */
function nextPage(id: string): string {
  const h = hiddenNow()
  const shown = visibleMains(h).flatMap((m) => visibleSubs(h, m).map((j) => pageId(TABS[m].id, TABS[m].subs[j].id)))
  const l = shown.length > 1 ? shown : allPageIds()
  const i = l.indexOf(id)
  return l[(i + 1) % l.length] === id ? l[(i + 2) % l.length] : l[(i + 1) % l.length]
}

// The split view: Cmd+B (Ctrl+B elsewhere, or the keys chosen in Options › Keymap; View › Split view in the macOS menu) shows two pages side by side, the left
// one and a new right pane (the page left last, else the next one in the header). The header, the tab shortcuts and the
// links work on the focused pane, framed by a thin line; a press in the other pane focuses it. Cmd+Q closes the focused
// pane (the macOS menu's Quit asks the window first: src-tauri/src/lib.rs, `split_view`; Ctrl+Q elsewhere), and quits
// as before once there is one pane. A window narrower than two minimum-width pages (or under 500 px high, a phone)
// shows the focused pane alone. The split is not saved: a launch opens one pane.
// Each space (shell/spaces.ts) has its own panes, split or not: ⌘N makes a new one at the right end on the first page of
// the header, ⌘← / ⌘→ (not in a text field: there they move the caret) show the one before / after, the pages sliding
// in from the side, and a bar at the bottom names each space's page for a moment. ⌘Q closes the framed pane while split,
// else the space shown while there are several (the one before it is shown), else quits.
const SPLIT_MIN_W = 1280
const MAX_SPACES = 16
const wideNow = () => window.innerWidth >= SPLIT_MIN_W && window.innerHeight >= 500
const typing = () => !!(document.activeElement as HTMLElement | null)?.closest?.('input, textarea, select, [contenteditable=""], [contenteditable="true"]')

export function App() {
  const [spaces, setSpaces] = useState<Spaces>(() => loadSpaces(urlPage()))
  const spacesRef = useRef(spaces)
  spacesRef.current = spaces
  const view = spaces.list[spaces.cur]
  const viewRef = { get current() { const s = spacesRef.current; return s.list[s.cur] } }
  const lefts = useRef<(string | null)[]>([])   // per space, the page its focused pane left last: the split view's new pane
  const left = { get current() { return lefts.current[spacesRef.current.cur] ?? null }, set current(v: string | null) { lefts.current[spacesRef.current.cur] = v } }
  const commit = (s: Spaces) => {
    spacesRef.current = s
    setSpaces(s)
    saveSpaces(s)
  }
  // the move between spaces: the pages slide in from the side they come from (or a nudge at either end), the bar shows
  const motion = useRef(0)
  const [hud, setHud] = useState(0)
  const moved = (d: number) => { motion.current = d; setHud((n) => n + 1) }
  useLayoutEffect(() => {
    const d = motion.current
    motion.current = 0
    const el = document.querySelector<HTMLElement>('.dw-body > .dw-pages')
    if (!d || !el || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const edge = Math.abs(d) > 1   // ±2: no space that way
    el.animate(edge
      ? [{ transform: 'none' }, { transform: `translateX(${-Math.sign(d) * 18}px)` }, { transform: 'none' }]
      : [{ transform: `translateX(${d * 6}%)`, opacity: 0.35 }, { transform: 'none', opacity: 1 }],
    { duration: edge ? 200 : 240, easing: 'cubic-bezier(.2,.8,.2,1)' })
  }, [hud])
  const go = (d: 1 | -1): boolean => {
    const s = spacesRef.current
    if (s.list.length < 2) return false
    const n = s.cur + d
    if (n < 0 || n >= s.list.length) { moved(d * 2); return true }
    const list = s.list.slice()
    list[n] = resolveSpace(list[n])   // a page hidden or deleted meanwhile
    commit({ list, cur: n })
    moved(d)
    return true
  }
  const newSpace = () => {
    const s = spacesRef.current
    if (s.list.length >= MAX_SPACES) { moved(2); return }
    lefts.current.length = s.list.length
    commit({ list: [...s.list, { panes: [firstShown()], focus: 0 }], cur: s.list.length })
    moved(1)
  }
  const closeSpace = () => {
    const s = spacesRef.current
    if (s.list.length < 2) return
    const list = s.list.filter((_, i) => i !== s.cur)
    lefts.current.splice(s.cur, 1)
    const cur = Math.max(0, s.cur - 1)
    list[cur] = resolveSpace(list[cur])
    commit({ list, cur })
    moved(s.cur > 0 ? -1 : 1)
  }
  const [wide, setWide] = useState(wideNow)
  const [options, setOptions] = useState(false)
  const [language] = useSetting<string>('ui.language', 'en')
  useThemeRevision()
  // the custom tabs (shell/customtabs.ts) follow their setting (made, renamed, deleted here, or by a preset); a pane on a
  // tab deleted goes to the first shown page
  const [customs] = useSetting<unknown>(CUSTOM_KEY, null)
  // the side drawer on: the pages keep clear of its handles' strip at that edge (its open panel still floats over them)
  const [drawerOn] = useSetting<boolean>('ui.drawer', false)
  const [drawerSide] = useSetting<'left' | 'right'>('ui.drawer.side', 'right')
  useLayoutEffect(() => { syncCustomTabs() }, [customs])
  useCustomTabsRevision()
  useEffect(() => {
    const { panes } = viewRef.current
    if (panes.every((id) => findPage(id))) return
    const ok = panes.filter((id) => findPage(id))
    show(ok.length ? ok : [firstShown()], 0)
  })
  const page = view.panes[view.focus]
  const pos = findPage(page) ?? findPage(firstShown())!
  const show = (panes: string[], focus: number) => {
    const s = spacesRef.current
    const list = s.list.slice()
    list[s.cur] = { panes, focus }
    commit({ list, cur: s.cur })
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
  // the macOS menu's Quit asks the window first while there is a pane or a space to close
  const closable = splitShown || spaces.list.length > 1
  useEffect(() => { setSplitView(closable) }, [closable])
  useEffect(() => {
    const r = () => setWide(wideNow())
    window.addEventListener('resize', r)
    return () => window.removeEventListener('resize', r)
  }, [])
  // the keymap's keys (Cmd+B, Cmd+Q by default: Options › Keymap); the macOS menu runs its own (shell/keymap)
  useEffect(() => {
    const offs = [handle('split', () => { split() }),
      // one pane in one space: not done here (the macOS menu's Quit quits by itself; elsewhere the key goes on as usual)
      handle('close-pane', () => {
        if (viewRef.current.panes.length > 1 && wideNow()) closePane()
        else if (spacesRef.current.list.length > 1) closeSpace()
        else return false
      }),
      handle('space.new', () => { newSpace() }),
      handle('space.next', () => !typing() && go(1)),
      handle('space.prev', () => !typing() && go(-1))]
    return () => offs.forEach((f) => f())
  }, [])
  // a preset loaded (Options › Presets): its hidden tabs, filters and watchlist are in the settings; a pane on a page it
  // hides moves to the next shown one, then the header and the pages are built again (they read their filters anew)
  const [presetGen, setPresetGen] = useState(0)
  useEffect(() => onPresetLoaded(() => {
    const h = hiddenNow(), s = spacesRef.current
    commit({ list: s.list.map((sp) => resolveSpace(sp, h)), cur: s.cur })
    setPresetGen((n) => n + 1)
  }), [])
  useEffect(() => shellHooks.register({ navigate: (id: string) => { const p = findPage(id); if (p) navigate(p.main, p.sub) }, openOptions: () => setOptions(true) }), [])
  const panes = splitShown ? view.panes : [page]
  return (
    <div className="dw-app" key={language}>
      <Header key={`h${presetGen}`} main={pos.main} sub={pos.sub} onNavigate={navigate} onOptions={() => setOptions(true)}
        onHelp={() => shellHooks.help()} onUpdate={() => shellHooks.update()} />
      <div className={`dw-body${drawerOn ? ` drawer-${drawerSide}` : ''}`}>
        <PageHost key={`p${presetGen}`} panes={panes} focus={splitShown ? view.focus : 0} onFocus={(i) => { const v = viewRef.current; if (v.panes.length > 1 && i !== v.focus) show(v.panes, i) }} />
        <SideDrawer />
      </div>
      <SpacesBar spaces={spaces} gen={hud} />
      {options ? <OptionsDialog onClose={() => setOptions(false)} /> : null}
    </div>
  )
}

/** The bar at the bottom shown for a moment as the spaces change: each space's page(s), the one shown lit. */
function SpacesBar({ spaces, gen }: { spaces: Spaces; gen: number }) {
  const [on, setOn] = useState(false)
  useEffect(() => {
    if (!gen) return
    setOn(true)
    const h = setTimeout(() => setOn(false), 1100)
    return () => clearTimeout(h)
  }, [gen])
  if (!gen) return null
  const name = (id: string) => {
    const p = findPage(id)
    if (!p) return id
    const tb = TABS[p.main]
    return subLabel(tb, tb.subs[p.sub]) || tabLabel(tb)
  }
  return (
    <div className={`dw-spaces${on ? ' on' : ''}`} aria-hidden="true">
      {spaces.list.map((sp, i) => (
        <span key={i} className={i === spaces.cur ? 'cur' : undefined}>
          <b>{t('app', 'Space %1', i + 1)}</b>{sp.panes.map(name).join(' | ')}
        </span>
      ))}
    </div>
  )
}
