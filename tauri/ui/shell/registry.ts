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
export function pageComponent(id: string): LazyExoticComponent<ComponentType<any>> | ComponentType<any> | null {
  const l = loaders.get(id)
  if (!l) return null
  let c = comps.get(id)
  // a page whose code is already here renders at once (no Suspense round): a background preload mounts it in one go,
  // so the calls of its first effects carry the preload's tag (ipc.withBackground). The first component handed out for
  // an id stays its component (another one would remount the page).
  if (!c) comps.set(id, (c = loaded.get(id) ?? lazy(l)))
  return c
}
/** Loads a page's code ahead of its first visit; resolves once it is here (never rejects). */
export function preloadPage(id: string): Promise<void> {
  const l = loaders.get(id)
  if (!l) return Promise.resolve()
  return l().then((m) => { loaded.set(id, m.default) }).catch(() => {})
}
