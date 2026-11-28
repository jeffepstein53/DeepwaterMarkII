// Page registry. A tab registers its pages in its own ui/pages/<tab>/index.ts, no shared file to edit:
//   import { registerPage } from '../../shell/registry'
//   registerPage('market/seasonality', () => import('./seasonality/SeasonalityPage'))
// The module's default export is the page component. A page is created on its first visit and kept mounted (hidden)
// afterwards, like the Qt app: it keeps its selection, filters, zoom and scroll. Pages pause their timers while hidden
// (usePageActive, useInterval and useQuotes do it for you).
import { lazy, type ComponentType, type LazyExoticComponent } from 'react'

type Loader = () => Promise<{ default: ComponentType<any> }>
const loaders = new Map<string, Loader>()
const comps = new Map<string, LazyExoticComponent<ComponentType<any>>>()

export function registerPage(id: string, loader: Loader) {
  if (loaders.has(id)) console.warn(`[pages] ${id} registered twice`)
  loaders.set(id, loader)
  comps.delete(id)
}
export function hasPage(id: string) { return loaders.has(id) }
export function pageComponent(id: string): LazyExoticComponent<ComponentType<any>> | null {
  const l = loaders.get(id)
  if (!l) return null
  let c = comps.get(id)
  if (!c) comps.set(id, (c = lazy(l)))
  return c
}
/** Loads a page's code ahead of its first visit. */
export function preloadPage(id: string) { loaders.get(id)?.().catch(() => {}) }
