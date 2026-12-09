// Widget registry: every panel of the interface that can be placed on a custom tab (shell/customtabs.ts). A tab
// registers its widgets in its own ui/pages/<tab>/widgets.ts (imported by ui/pages/index.ts), no shared file to edit:
//   registerWidget({ id: 'global/risk', category: 'global', title: 'Risk Sentiment', description: '…',
//     size: { w: 8, h: 10 }, min: { w: 5, h: 7 }, load: () => import('./overview/widgets').then((m) => ({ default: m.RiskWidget })) })
// Sizes are in grid cells (GRID_COLS across the tab, GRID_ROW px high). The code of a widget loads when it is first
// placed or shown (load). The component gets its box's size in CSS px (WidgetProps) and fills it; it loads its own
// data and pauses while its tab is hidden (the page hooks: usePageActive, useInterval, useAnimationFrame, useQuotes).
// Titles and descriptions are English; t('widgets', …) translates them.
import { createContext, lazy, useContext, type ComponentType, type LazyExoticComponent } from 'react'
import { usePage } from '../core/page'
import type { LinkKind, LinkMode } from './links'

/** The custom tab's grid: columns across its width, and the height of one row (px). */
export const GRID_COLS = 24
export const GRID_ROW = 24

export interface WidgetProps { w: number; h: number }
export interface WidgetDef {
  id: string
  /** the main tab it comes from (nav.ts ids: global, news, economy…) or a registerCategory id: the picker's sections */
  category: string
  title: string
  description: string
  /** in grid cells */
  size: { w: number; h: number }
  min: { w: number; h: number }
  load: () => Promise<{ default: ComponentType<WidgetProps> }>
  /** the kinds it can be linked by on a custom tab, and how (ui/widgets/links.ts) */
  links?: Partial<Record<LinkKind, LinkMode>>
}

/** A section of the widget panel that is not a header tab (the Bias widgets): shown before the tabs' sections. */
export interface WidgetCategory { id: string; /** English; t('widgets', …) translates it */ label: string }
const cats: WidgetCategory[] = []
export function registerCategory(c: WidgetCategory) { if (!cats.some((x) => x.id === c.id)) cats.push(c) }
export const widgetCategories = (): WidgetCategory[] => [...cats]

const defs = new Map<string, WidgetDef>()
const comps = new Map<string, LazyExoticComponent<ComponentType<WidgetProps>>>()

export function registerWidget(d: WidgetDef) {
  if (defs.has(d.id)) console.warn(`[widgets] ${d.id} registered twice`)
  defs.set(d.id, d)
}
export const widgetDef = (id: string): WidgetDef | undefined => defs.get(id)
/** In registration order (each tab's file lists its widgets in the order of its page). */
export const widgetDefs = (): WidgetDef[] => [...defs.values()]
export function widgetComponent(id: string): LazyExoticComponent<ComponentType<WidgetProps>> | null {
  const d = defs.get(id)
  if (!d) return null
  let c = comps.get(id)
  if (!c) comps.set(id, (c = lazy(d.load)))
  return c
}

/** The widget being drawn: its instance id on its tab ('' on a built-in page, which draws the same widgets). */
export const WidgetContext = createContext<{ uid: string; /** its groups' bus channels (links.ts) */ links?: Partial<Record<LinkKind, string>> }>({ uid: '' })
/** An owner name for the Rust services a widget keeps alive (wire.setActive, centralbanks.setActive…): one per widget
 *  instance, so two instances (or the page and a custom tab) hold and let go of them on their own. */
export function useWidgetOwner(name: string): string {
  const { id } = usePage()
  const { uid } = useContext(WidgetContext)
  return uid ? `${id}#${name}#${uid}` : `${id}#${name}`
}
