// Spaces (as macOS's): several views of the window side by side out of sight, one shown at a time. Each space has its
// own pages (one pane, or two in the split view); ⌘N (Ctrl+N elsewhere, Options › Keymap) makes one at the right end and
// shows it, ⌘← / ⌘→ show the one before / after, ⌘Q closes the framed pane while split, else the space itself while
// there are several (App). The pages are the same mounted ones in every space: a page keeps its state from one to the
// other, and the same page can be in two spaces.
// Saved (setting `ui.spaces`, while there are several): each space's framed page and the space shown; the split view is
// not saved, as with one space.
import { get, set } from '../core/settings'
import { TABS, findPage, pageId } from './nav'
import { hiddenNow, fallback, isHidden, visibleMains, visibleSubs } from './hidden'

export interface Space { panes: string[]; focus: number }
export interface Spaces { list: Space[]; cur: number }

const KEY = 'ui.spaces'

// page ids renamed 2026-11-18 in the Qt app (Facts → Data, Chains → Macro data, Markets → Charts Data → Technical data,
// Sources › Data → Sources graph): a saved page of an older version still opens
const RENAMED: Record<string, string> = { 'facts/chains': 'data/macro-data', 'facts/markets': 'data/technical-data',
  'data/charts-data': 'data/technical-data', 'sources/data': 'sources/sources-graph' }

/** The first page the header shows. */
export function firstShown(h = hiddenNow()): string {
  const m = visibleMains(h)[0] ?? 0
  const s = visibleSubs(h, m)[0] ?? 0
  return pageId(TABS[m].id, TABS[m].subs[s].id)
}

/** A page that can be shown now: the page itself, its new name, the page shown instead of a hidden one, or the first
 *  page shown for a page gone (a custom tab deleted). */
export function resolvePage(id: string | null | undefined, h = hiddenNow()): string {
  const p = findPage(RENAMED[id ?? ''] ?? id ?? '')
  if (!p) return firstShown(h)
  if (!isHidden(h, p.main, p.sub)) return pageId(TABS[p.main].id, TABS[p.main].subs[p.sub].id)
  const f = fallback(h, p.main, p.sub)
  return pageId(TABS[f.main].id, TABS[f.main].subs[f.sub].id)
}

/** A space whose pages can all be shown now (two panes on the same page become one). */
export function resolveSpace(s: Space, h = hiddenNow()): Space {
  const panes = s.panes.map((id) => resolvePage(id, h))
  if (panes.length > 1 && panes[0] === panes[1]) return { panes: [panes[Math.min(s.focus, 1)]], focus: 0 }
  return { panes, focus: Math.min(Math.max(0, s.focus), panes.length - 1) }
}

/** The spaces of the last launch (one space on the saved page when there was one), each page made showable. `page`: a
 *  page asked by the URL (?page=tab/sub, tests), put in the space shown, hidden or not. */
export function loadSpaces(page?: string | null): Spaces {
  const v = get<{ pages?: unknown; cur?: unknown } | null>(KEY, null)
  const pages = Array.isArray(v?.pages) ? v!.pages.filter((p): p is string => typeof p === 'string') : []
  if (pages.length > 1) {
    const cur = typeof v?.cur === 'number' && v.cur >= 0 && v.cur < pages.length ? Math.floor(v.cur) : 0
    const list = pages.map((p) => ({ panes: [resolvePage(p)], focus: 0 }))
    if (page && findPage(page)) list[cur] = { panes: [page], focus: 0 }   // ?page= in the URL (tests)
    return { list, cur }
  }
  return { list: [{ panes: [page && findPage(page) ? page : resolvePage(get<string>('ui.page', ''))], focus: 0 }], cur: 0 }
}

/** Saves the spaces (none while there is one: `ui.page` is enough then). */
export function saveSpaces(s: Spaces) {
  const v = s.list.length > 1 ? { pages: s.list.map((sp) => sp.panes[sp.focus]), cur: s.cur } : null
  if (JSON.stringify(v) !== JSON.stringify(get(KEY, null))) set(KEY, v)
  const page = s.list[s.cur].panes[s.list[s.cur].focus]
  if (get<string>('ui.page', '') !== page) set('ui.page', page)
}
