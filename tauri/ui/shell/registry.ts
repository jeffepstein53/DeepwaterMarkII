// Page registry. A tab registers its pages in its own ui/pages/<tab>/index.ts, no shared file to edit:
//   import { registerPage } from '../../shell/registry'
//   registerPage('market/seasonality', () => import('./seasonality/SeasonalityPage'))
// The module's default export is the page component. A page is created on its first visit and kept mounted (hidden)
// afterwards, like the Qt app: it keeps its selection, filters, zoom and scroll. Pages pause their timers while hidden
// (usePageActive, useInterval and useQuotes do it for you).
import { lazy, type ComponentType, type LazyExoticComponent } from 'react'

type Loader = () => Promise<{ default: ComponentType<any> }>
const loaders = new Map<string, Loader>()
const comps = new Map<string, LazyExoticComponent<ComponentType<any>> | ComponentType<any>>()

export function registerPage(id: string, loader: Loader) {
  if (loaders.has(id)) console.warn(`[pages] ${id} registered twice`)
  loaders.set(id, loader)
  comps.delete(id)
}
export function hasPage(id: string) { return loaders.has(id) }
const loaded = new Map<string, ComponentType<any>>()
const loading = new Map<string, Promise<void>>()
/** The ids whose code load has ended (loaded, or failed: the page then shows its error as it opens). */
const settled = new Set<string>()
export function pageComponent(id: string): LazyExoticComponent<ComponentType<any>> | ComponentType<any> | null {
  const l = loaders.get(id)
  if (!l) return null
  let c = comps.get(id)
  // a page whose code is already here renders at once (no Suspense round: React 19 holds a revealed Suspense
  // boundary up to 300 ms): the shell switches to a page once its code is here (pageSettled), and a background
  // preload mounts it in one go, so the calls of its first effects carry the preload's tag (ipc.withBackground). The
  // first component handed out for an id stays its component (another one would remount the page).
  if (!c) comps.set(id, (c = loaded.get(id) ?? lazy(l)))
  return c
}
/** Loads a page's code ahead of its first visit; resolves once it is here (never rejects). One load per page. */
export function preloadPage(id: string): Promise<void> {
  const l = loaders.get(id)
  if (!l) return Promise.resolve()
  let p = loading.get(id)
  if (!p) {
    p = l().then((m) => { loaded.set(id, m.default) }).catch(() => { loading.delete(id) }).finally(() => { settled.add(id) })
    loading.set(id, p)
  }
  return p
}
/** Whether a page can be shown at once: its code is here (or its load failed, and the page shows the error). */
export function pageSettled(id: string): boolean { return !loaders.has(id) || settled.has(id) || comps.has(id) }
