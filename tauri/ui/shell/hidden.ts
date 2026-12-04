// Tabs and sub-tabs the user hid (the header's edit mode, the phone menu's): setting `ui.hidden`, a list of main tab ids
// ("geo") and page ids ("news/squawk"). A hidden tab or sub-tab leaves the header, the phone menu, the ⌘1…⌘9 / ⌘[ ⌘]
// shortcuts and the background preloads. Its page still opens from a link (shellHooks.navigate, a notification, ?page=):
// the header then shows it, marked, while you are on it. At least one main tab, and one sub-tab in each shown tab, stay
// shown; a sub-tab hidden inside a hidden tab stays hidden when the tab comes back.
import { get, set, useSetting } from '../core/settings'
import { TABS, pageId, findPage } from './nav'

const KEY = 'ui.hidden'
export const hiddenNow = (): string[] => get<string[]>(KEY, [])
export const useHidden = (): string[] => useSetting<string[]>(KEY, [])[0]
const save = (h: string[]) => set(KEY, h.length ? h : null)

/** The sub-tabs of tab `m` not hidden on their own (whether the tab itself is hidden or not). */
export function visibleSubs(h: string[], m: number): number[] {
  const tb = TABS[m]
  return tb.subs.map((_, j) => j).filter((j) => !h.includes(pageId(tb.id, tb.subs[j].id)))
}
/** The main tabs shown (never none: a setting that hides them all shows them all). */
export function visibleMains(h: string[]): number[] {
  const l = TABS.map((_, i) => i).filter((i) => !h.includes(TABS[i].id) && visibleSubs(h, i).length > 0)
  return l.length ? l : TABS.map((_, i) => i)
}
export function isHidden(h: string[], m: number, s: number): boolean {
  return !visibleMains(h).includes(m) || !visibleSubs(h, m).includes(s)
}
export function pageHidden(id: string, h = hiddenNow()): boolean {
  const p = findPage(id)
  return !!p && isHidden(h, p.main, p.sub)
}
export const canHideMain = (h: string[], m: number) => visibleMains(h).some((i) => i !== m)
export const canHideSub = (h: string[], m: number, s: number) => visibleSubs(h, m).some((j) => j !== s)

/** The page to show instead of a hidden one: another shown sub-tab of the same tab, else the first shown tab. */
export function fallback(h: string[], m: number, s: number): { main: number; sub: number } {
  const mains = visibleMains(h)
  if (mains.includes(m)) {
    const subs = visibleSubs(h, m)
    if (subs.length) return { main: m, sub: subs.find((j) => j > s) ?? subs[subs.length - 1] }
  }
  const next = mains.find((i) => i > m) ?? mains[0]
  return { main: next, sub: visibleSubs(h, next)[0] ?? 0 }
}

export const mainKey = (m: number) => TABS[m].id
export const subKey = (m: number, s: number) => pageId(TABS[m].id, TABS[m].subs[s].id)
export function hide(key: string) { const h = hiddenNow(); if (!h.includes(key)) save([...h, key]) }
export function show(key: string) {
  let h = hiddenNow().filter((k) => k !== key)
  const m = TABS.findIndex((tb) => tb.id === key)
  // a tab coming back with none of its sub-tabs shown (a setting edited by hand) brings them back too
  if (m >= 0 && !visibleSubs(h, m).length) h = h.filter((k) => !k.startsWith(key + '/'))
  save(h)
}
export function showAll() { save([]) }

/** What the "+" lists, in the tabs' order: the hidden main tabs, and the hidden sub-tabs of the shown ones. */
export function restorable(h: string[]): { key: string; main: number; sub?: number }[] {
  const out: { key: string; main: number; sub?: number }[] = []
  const mains = visibleMains(h)
  TABS.forEach((tb, i) => {
    if (!mains.includes(i)) { out.push({ key: tb.id, main: i }); return }
    tb.subs.forEach((s, j) => { const k = pageId(tb.id, s.id); if (h.includes(k)) out.push({ key: k, main: i, sub: j }) })
  })
  return out
}
