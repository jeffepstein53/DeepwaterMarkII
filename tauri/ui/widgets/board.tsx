// What a custom tab's page (CustomPage) shares with the constructors drawn on it (ui/widgets/ctor): the sub-tab's
// placed widgets and links, the edit mode, and how to change them. A constructor outside a custom tab (the panel's
// preview) gets null and shows itself empty.
import { Component, createContext, type ReactNode } from 'react'
import { set } from '../core/settings'
import { DECK, newUid, type Placed } from '../shell/customtabs'
import { linkPost, type Link, type LinkKind, type LinkMode } from './links'
import { widgetDef } from './registry'

export interface Board {
  tabId: string
  subId: string
  editing: boolean
  /** the sub-tab's widgets (a Deck's own in its `items`) and links */
  items: Placed[]
  links: Link[]
  /** saves the sub-tab's widgets; `added`: a widget just put on it (it links itself to the tab's only Market selector) */
  save: (next: Placed[], added?: string) => void
  /** a widget's groups' bus channels */
  channels: (uid: string) => Partial<Record<LinkKind, string>> | undefined
  /** the Deck a widget is being dragged into (its uid), for its highlight */
  deckTarget: string | null
}
export const BoardContext = createContext<Board | null>(null)

/** A widget's error shown in its place (the others keep working). */
export class Boundary extends Component<{ children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { error: String((e as Error)?.message ?? e) } }
  render() { return this.state.error ? <div className="dw-wg-error">{this.state.error}</div> : this.props.children }
}

/** A list widget linked by stock: a click on a ticker cell (`.wq-sym`) sends that stock to its group (and does nothing
 *  else). */
export function sendSym(e: React.MouseEvent, uid: string, ch: string | undefined) {
  const el = ch ? (e.target as HTMLElement).closest('.wq-sym') : null
  const s = el?.textContent?.trim().split(/\s+/)[0].toUpperCase() ?? ''
  if (!ch || !/^[A-Z][A-Z0-9.\-]{0,9}$/.test(s)) return
  e.stopPropagation(); e.preventDefault()
  linkPost(ch, s, uid)
}

/** The width of a Deck's menu: a column of names, or of numbers when the Deck is narrow. */
export const deckRail = (w: number) => (w < 380 ? 34 : 148)

/** How a placed widget takes part in each link kind: its own (WidgetDef.links), or for a Deck its widgets' together
 *  ('both' when one of them shows the kind, 'send' when they only send it). */
export function linksOf(p: Placed | undefined): Partial<Record<LinkKind, LinkMode>> | undefined {
  if (!p) return undefined
  if (p.type !== DECK) return widgetDef(p.type)?.links
  const out: Partial<Record<LinkKind, LinkMode>> = {}
  for (const it of p.items ?? []) {
    const l = widgetDef(it.type)?.links
    for (const k of Object.keys(l ?? {}) as LinkKind[]) if (out[k] !== 'both') out[k] = l![k]
  }
  return Object.keys(out).length ? out : undefined
}

/** A widget put into a Deck: a new one (`type`), or one of the grid (`uid`, taken off it); the Deck then shows it. */
export function intoDeck(items: Placed[], deck: string, add: { uid?: string; type: string }): Placed[] {
  const uid = add.uid ?? newUid()
  set(`widgets.${deck}.current`, uid)
  return items.filter((p) => p.uid !== add.uid)
    .map((p) => (p.uid === deck && p.type === DECK ? { ...p, items: [...(p.items ?? []), { uid, type: add.type }] } : p))
}
