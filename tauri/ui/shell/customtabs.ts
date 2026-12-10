// Custom tabs: tabs the user makes in the header's edit mode (the + › NEW TAB) and fills with widgets from every tab
// (ui/widgets). Setting `ui.customTabs`: [{ id: "my-…", label, subs: [{ id, label, widgets: [{ uid, type, x, y, w, h }] }] }],
// positions and sizes in grid cells (widgets/registry GRID_COLS, GRID_ROW). Each one is a main tab of the header, after
// the built-in ones, and each of its sub-tabs a page `<id>/<sub id>` (widgets/CustomPage); the first sub-tab is "board"
// and, with no name of its own, shows the tab's. Sub-tabs are added (the + after them), renamed (a double click) and
// deleted (their ✕, a second click confirms) in the edit mode. The first version had one board per tab
// ({ id, label, widgets }): read as a tab with that one sub-tab. nav.ts TABS is kept in step with the setting
// (syncCustomTabs), so the header, the hidden tabs, the shortcuts and the split view treat them as any other tab.
// Presets carry them.
// Constructors (ui/widgets/ctor) are placed like widgets; a Deck (type "ctor/deck") holds widgets of its own in `items`
// ([{ uid, type, label? }], shown one at a time by its menu); their uids are unique on the sub-tab with the others'.
import { useSyncExternalStore } from 'react'
import { get, set } from '../core/settings'
import { TABS, BUILTIN_TABS, pageId, type MainTab } from './nav'
import { registerPage, hasPage } from './registry'
import { isLinkKind, type Link } from '../widgets/links'

/** A widget inside a Deck: `label` empty = the widget's title. */
export interface DeckItem { uid: string; type: string; label?: string }
export interface Placed { uid: string; type: string; x: number; y: number; w: number; h: number; /** a Deck's widgets */ items?: DeckItem[] }
/** A sub-tab: its widgets, and the links between them (widgets/links.ts); `label` empty: the tab's name. */
export interface Board { id: string; label: string; widgets: Placed[]; links?: Link[] }
export interface CustomTab { id: string; label: string; subs: Board[] }

export const CUSTOM_KEY = 'ui.customTabs'
export const BOARD = 'board'
/** The Deck constructor's widget type (ui/widgets/ctor). */
export const DECK = 'ctor/deck'
export const isCustomTab = (mainId: string) => mainId.startsWith('my-')
export const boardPage = (id: string) => pageId(id, BOARD)

const num = (v: unknown, lo: number, hi: number, def: number) => (typeof v === 'number' && Number.isFinite(v) ? Math.max(lo, Math.min(hi, Math.round(v))) : def)

/** The custom tabs saved (a setting edited by hand: what can be read of it). */
export function customTabs(): CustomTab[] {
  return readTabs(get<unknown>(CUSTOM_KEY, []))
}
/** A sub-tab's widgets and its links between two of them (a widget gone takes its links; the same link once). */
function placedAndLinks(widgets: Placed[], v: unknown): { widgets: Placed[]; links?: Link[] } {
  const here = new Set(widgets.map((p) => p.uid))
  const seen = new Set<string>()
  const links = (Array.isArray(v) ? v : []).filter((l: any) => l && isLinkKind(l.kind) && here.has(l.a) && here.has(l.b) && l.a !== l.b)
    .map((l: any): Link => ({ kind: l.kind, a: l.a, b: l.b }))
    .filter((l) => { const k = `${l.kind}|${[l.a, l.b].sort().join('|')}`; return !seen.has(k) && !!seen.add(k) })
  return links.length ? { widgets, links } : { widgets }
}
export function readTabs(v: unknown): CustomTab[] {
  if (!Array.isArray(v)) return []
  const seen = new Set<string>()
  const out: CustomTab[] = []
  for (const x of v as any[]) {
    if (!x || typeof x.id !== 'string' || !isCustomTab(x.id) || seen.has(x.id)) continue
    seen.add(x.id)
    const uids = new Set<string>()
    const fresh = (p: any) => p && typeof p.type === 'string' && typeof p.uid === 'string' && !uids.has(p.uid) && !!uids.add(p.uid)
    const deckItems = (v: unknown): DeckItem[] => (Array.isArray(v) ? v : []).filter((it: any) => fresh(it) && !it.type.startsWith('ctor/'))
      .map((it: any) => ({ uid: it.uid, type: it.type, ...(typeof it.label === 'string' && it.label.trim() ? { label: it.label.trim().slice(0, 40) } : {}) }))
    const widgets = (v: unknown): Placed[] => (Array.isArray(v) ? v : []).filter(fresh)
      .map((p: any) => ({ uid: p.uid, type: p.type, x: num(p.x, 0, 23, 0), y: num(p.y, 0, 10000, 0), w: num(p.w, 1, 24, 6), h: num(p.h, 1, 200, 8),
        ...(p.type === DECK ? { items: deckItems(p.items) } : {}) }))
    const ids = new Set<string>()
    const subs: Board[] = (Array.isArray(x.subs) ? x.subs : []).filter((b: any) => b && typeof b.id === 'string' && /^[a-z0-9-]{1,40}$/.test(b.id) && !ids.has(b.id) && ids.add(b.id))
      .map((b: any) => ({ id: b.id, label: typeof b.label === 'string' ? b.label.trim().slice(0, 40) : '', ...placedAndLinks(widgets(b.widgets), b.links) }))
    // the first version's one board
    if (!subs.length) subs.push({ id: BOARD, label: '', widgets: widgets(x.widgets) })
    out.push({ id: x.id, label: typeof x.label === 'string' && x.label.trim() ? x.label.trim().slice(0, 40) : 'My tab', subs })
  }
  return out
}
export const customTab = (id: string) => customTabs().find((x) => x.id === id) ?? null
/** A custom tab's sub-tab (null: no longer there). */
export const customBoard = (id: string, sub: string) => customTab(id)?.subs.find((b) => b.id === sub) ?? null
/** A sub-tab's name: its own, else the tab's. */
export const boardLabel = (c: CustomTab, b: Board) => b.label || c.label

let loader: (() => Promise<{ default: any }>) | null = null
/** The page module of a custom tab (widgets/CustomPage), set by ui/widgets/index.ts. */
export function setBoardLoader(l: () => Promise<{ default: any }>) { loader = l }

let rev = 0
const subs = new Set<() => void>()
/** Puts the custom tabs in nav.ts TABS (after the built-in ones) and registers their pages; true when they changed. */
export function syncCustomTabs(): boolean {
  const list = customTabs()
  const next: MainTab[] = list.map((c) => ({ id: c.id, label: c.label, custom: true,
    subs: c.subs.map((b) => ({ id: b.id, label: boardLabel(c, b), description: 'Your own tab: widgets from every tab, placed as you like. The pencil edits it; in that mode the tab under the pencil opens the widget list, the + after the sub-tabs adds one.' })) }))
  const cur = TABS.slice(BUILTIN_TABS)
  const key = (tb: MainTab) => `${tb.id}\u0000${tb.label}\u0000${tb.subs.map((s) => `${s.id}\u0001${s.label}`).join('\u0002')}`
  const same = cur.length === next.length && cur.every((tb, i) => key(tb) === key(next[i]))
  if (same) return false
  TABS.length = BUILTIN_TABS
  TABS.push(...next)
  for (const c of list) for (const b of c.subs) if (!hasPage(pageId(c.id, b.id)) && loader) registerPage(pageId(c.id, b.id), loader)
  rev++
  subs.forEach((f) => f())
  return true
}
/** Re-renders on a change of the custom tabs (their list or names); the value is a revision. */
export function useCustomTabsRevision(): number {
  return useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => rev)
}

const save = (list: CustomTab[]) => { set(CUSTOM_KEY, list.length ? list : null); syncCustomTabs() }
const newId = (prefix: string) => `${prefix}${Date.now().toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`

/** A new empty tab, at the end; its page id. */
export function createTab(label: string): string {
  const id = newId('my-')
  save([...customTabs(), { id, label, subs: [{ id: BOARD, label: '', widgets: [] }] }])
  return boardPage(id)
}
/** A new empty sub-tab at the end of a custom tab; its page id (null: no such tab). */
export function addSub(id: string, label: string): string | null {
  const sub = newId('s')
  let found = false
  save(customTabs().map((c) => (c.id === id ? (found = true, { ...c, subs: [...c.subs, { id: sub, label, widgets: [] }] }) : c)))
  return found ? pageId(id, sub) : null
}
export function renameSub(id: string, sub: string, label: string) {
  const l = label.trim().slice(0, 40)
  if (!l) return
  // the first sub-tab named as the tab: it follows the tab's name again
  save(customTabs().map((c) => (c.id === id ? { ...c, subs: c.subs.map((b) => (b.id === sub ? { ...b, label: l === c.label ? '' : l } : b)) } : c)))
}
/** Deletes a sub-tab and its widgets (never a tab's last one: the tab is deleted instead). */
export function deleteSub(id: string, sub: string) {
  save(customTabs().map((c) => (c.id === id && c.subs.length > 1 ? { ...c, subs: c.subs.filter((b) => b.id !== sub) } : c)))
}
export function renameTab(id: string, label: string) {
  const l = label.trim().slice(0, 40)
  if (!l) return
  save(customTabs().map((c) => (c.id === id ? { ...c, label: l } : c)))
}
/** Deletes a tab and its widgets; the last TRASH_MAX deleted are kept to be brought back (restoreTab). */
export function deleteTab(id: string) {
  const c = customTab(id)
  if (c) set(TRASH_KEY, [{ tab: c, deleted: Date.now() }, ...deletedTabs().filter((d) => d.tab.id !== id)].slice(0, TRASH_MAX))
  save(customTabs().filter((x) => x.id !== id))
}

/** The deleted tabs kept (setting `ui.customTabsTrash`: [{ tab, deleted }], newest first): the + list's backup brings
 *  one back whole, sub-tabs and widgets. Not in the presets: a preset loaded does not empty it. */
export const TRASH_KEY = 'ui.customTabsTrash'
export const TRASH_MAX = 5
export interface DeletedTab { tab: CustomTab; deleted: number }
export function deletedTabs(): DeletedTab[] {
  const v = get<unknown>(TRASH_KEY, [])
  if (!Array.isArray(v)) return []
  const out: DeletedTab[] = []
  for (const d of v as any[]) {
    const tab = d ? readTabs([d.tab])[0] : undefined
    if (tab && !out.some((x) => x.tab.id === tab.id)) out.push({ tab, deleted: typeof d.deleted === 'number' ? d.deleted : 0 })
  }
  return out.slice(0, TRASH_MAX)
}
/** Brings a deleted tab back at the end of the custom tabs, as it was; its first page id (null: no longer kept). */
export function restoreTab(id: string): string | null {
  const list = deletedTabs()
  const d = list.find((x) => x.tab.id === id)
  if (!d) return null
  const rest = list.filter((x) => x !== d)
  set(TRASH_KEY, rest.length ? rest : null)
  // the id taken again since (a preset that had the tab): the tab comes back under a new one
  const tab = customTab(id) ? { ...d.tab, id: newId('my-') } : d.tab
  save([...customTabs(), tab])
  return pageId(tab.id, tab.subs[0].id)
}
export function setWidgets(id: string, sub: string, widgets: Placed[]) {
  set(CUSTOM_KEY, customTabs().map((c) => (c.id === id ? { ...c, subs: c.subs.map((b) => (b.id === sub ? { ...b, widgets } : b)) } : c)))
}
/** A sub-tab's links (widgets/links.ts). */
export function setLinks(id: string, sub: string, links: Link[]) {
  set(CUSTOM_KEY, customTabs().map((c) => (c.id === id ? { ...c, subs: c.subs.map((b) => (b.id === sub ? { ...b, links: links.length ? links : undefined } : b)) } : c)))
}
export const newUid = () => newId('w')
/** A custom tab's next free sub-tab name: "Sub-tab 2", "Sub-tab 3"… */
export function nextSubLabel(id: string, base: string): string {
  const c = customTab(id)
  const used = new Set((c?.subs ?? []).map((b) => boardLabel(c!, b).toLowerCase()))
  for (let i = Math.max(2, (c?.subs.length ?? 0) + 1); ; i++) if (!used.has(`${base} ${i}`.toLowerCase())) return `${base} ${i}`
}
/** The next free name: "My tab", "My tab 2"… */
export function nextLabel(base: string): string {
  const used = new Set(customTabs().map((c) => c.label.toLowerCase()))
  if (!used.has(base.toLowerCase())) return base
  for (let i = 2; ; i++) if (!used.has(`${base} ${i}`.toLowerCase())) return `${base} ${i}`
}
