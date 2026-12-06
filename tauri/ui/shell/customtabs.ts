// Custom tabs: tabs the user makes in the header's edit mode (the + › NEW TAB) and fills with widgets from every tab
// (ui/widgets). Setting `ui.customTabs`: [{ id: "my-…", label, widgets: [{ uid, type, x, y, w, h }] }], positions and
// sizes in grid cells (widgets/registry GRID_COLS, GRID_ROW). Each one is a main tab of the header, after the built-in
// ones, with one page `<id>/board` (widgets/CustomPage): nav.ts TABS is kept in step with the setting (syncCustomTabs),
// so the header, the hidden tabs, the shortcuts and the split view treat them as any other tab. Presets carry them.
import { useSyncExternalStore } from 'react'
import { get, set } from '../core/settings'
import { TABS, BUILTIN_TABS, pageId, type MainTab } from './nav'
import { registerPage, hasPage } from './registry'

export interface Placed { uid: string; type: string; x: number; y: number; w: number; h: number }
export interface CustomTab { id: string; label: string; widgets: Placed[] }

export const CUSTOM_KEY = 'ui.customTabs'
export const BOARD = 'board'
export const isCustomTab = (mainId: string) => mainId.startsWith('my-')
export const boardPage = (id: string) => pageId(id, BOARD)

const num = (v: unknown, lo: number, hi: number, def: number) => (typeof v === 'number' && Number.isFinite(v) ? Math.max(lo, Math.min(hi, Math.round(v))) : def)

/** The custom tabs saved (a setting edited by hand: what can be read of it). */
export function customTabs(): CustomTab[] {
  const v = get<unknown>(CUSTOM_KEY, [])
  if (!Array.isArray(v)) return []
  const seen = new Set<string>()
  const out: CustomTab[] = []
  for (const x of v as any[]) {
    if (!x || typeof x.id !== 'string' || !isCustomTab(x.id) || seen.has(x.id)) continue
    seen.add(x.id)
    const uids = new Set<string>()
    const widgets: Placed[] = (Array.isArray(x.widgets) ? x.widgets : []).filter((p: any) => p && typeof p.type === 'string' && typeof p.uid === 'string' && !uids.has(p.uid) && uids.add(p.uid))
      .map((p: any) => ({ uid: p.uid, type: p.type, x: num(p.x, 0, 23, 0), y: num(p.y, 0, 10000, 0), w: num(p.w, 1, 24, 6), h: num(p.h, 1, 200, 8) }))
    out.push({ id: x.id, label: typeof x.label === 'string' && x.label.trim() ? x.label.trim().slice(0, 40) : 'My tab', widgets })
  }
  return out
}
export const customTab = (id: string) => customTabs().find((x) => x.id === id) ?? null

let loader: (() => Promise<{ default: any }>) | null = null
/** The page module of a custom tab (widgets/CustomPage), set by ui/widgets/index.ts. */
export function setBoardLoader(l: () => Promise<{ default: any }>) { loader = l }

let rev = 0
const subs = new Set<() => void>()
/** Puts the custom tabs in nav.ts TABS (after the built-in ones) and registers their pages; true when they changed. */
export function syncCustomTabs(): boolean {
  const list = customTabs()
  const next: MainTab[] = list.map((c) => ({ id: c.id, label: c.label, custom: true,
    subs: [{ id: BOARD, label: c.label, description: 'Your own tab: widgets from every tab, placed as you like. The pencil edits it; in that mode the tab under the pencil opens the widget list.' }] }))
  const cur = TABS.slice(BUILTIN_TABS)
  const same = cur.length === next.length && cur.every((tb, i) => tb.id === next[i].id && tb.label === next[i].label)
  if (same) return false
  TABS.length = BUILTIN_TABS
  TABS.push(...next)
  for (const c of list) if (!hasPage(boardPage(c.id)) && loader) registerPage(boardPage(c.id), loader)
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
  save([...customTabs(), { id, label, widgets: [] }])
  return boardPage(id)
}
export function renameTab(id: string, label: string) {
  const l = label.trim().slice(0, 40)
  if (!l) return
  save(customTabs().map((c) => (c.id === id ? { ...c, label: l } : c)))
}
export function deleteTab(id: string) { save(customTabs().filter((c) => c.id !== id)) }
export function setWidgets(id: string, widgets: Placed[]) {
  set(CUSTOM_KEY, customTabs().map((c) => (c.id === id ? { ...c, widgets } : c)))
}
export const newUid = () => newId('w')
/** The next free name: "My tab", "My tab 2"… */
export function nextLabel(base: string): string {
  const used = new Set(customTabs().map((c) => c.label.toLowerCase()))
  if (!used.has(base.toLowerCase())) return base
  for (let i = 2; ; i++) if (!used.has(`${base} ${i}`.toLowerCase())) return `${base} ${i}`
}
