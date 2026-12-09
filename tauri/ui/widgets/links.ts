// Linked widgets: on a custom tab, widgets that show the same kind of thing (a stock, an index, an instrument) can be
// linked in the edit mode, by dragging a widget's node onto another widget (CustomPage). The widgets linked for a kind
// form a group (the links' connected parts); what one of them chooses, the others show. The kinds, and the widgets that
// take part (their WidgetDef `links`), were chosen for the values to mean the same thing on both ends:
//   stock       a US ticker (Nasdaq): the one-stock Equities widgets and Beta show it ('both'); the lists (movers,
//               heatmap, industries, corporate calendar, signals, performance, pairs, compare, 13F, Congress) send the
//               ticker clicked ('send': a click on a ticker cell, `.wq-sym`, or the heatmap's rectangle)
//   index       S&P 500, Nasdaq 100, Dow Jones: Sector performance and Stock heatmap
//   instrument  a symbol of the instruments list (EURUSD, XAUUSD…): Seasonality, Liquidity, Risk calculator, Technical
//               heatmap, Fundamental (a pair of two majors: its two currencies), Technical data (its recorded pairs),
//               COT (the symbols with a CFTC contract: EURUSD = the euro's), Retail sentiment (opens that market's
//               view), and the Bias lists (useLinkedRow: the row clicked is sent, the one received selected)
// Left out on purpose: sectors (Sector performance uses GICS, the Industry explorer Nasdaq's classification: the names
// differ), central banks (one widget only picks a bank). A value a widget cannot show is turned down (useLinked accept).
// Stored with the sub-tab (customtabs Board.links: [{ kind, a, b }], widget uids); a widget removed takes its links.
// At run time a group is a channel of an in-memory bus: useLinked wraps a widget's [value, setter] (a value set by the
// user goes to the group, one from the group is set without going back), useLinkSend gives a sender's function.
// A SOURCE (the Market selector constructor, ui/widgets/ctor) only drives its groups: useLinkSource posts its value
// when it changes or a group appears, and answers the ASK a widget of the group sends as it starts listening (a widget
// shown again in a Deck, one added later): so the widgets of a source's group always show its value.
import { useContext, useEffect, useRef, useState } from 'react'
import { WidgetContext } from './registry'

export type LinkKind = 'stock' | 'index' | 'instrument'
/** 'both': shows the group's value and sends its own; 'send': only sends (a list: the item clicked). */
export type LinkMode = 'both' | 'send'
export interface Link { kind: LinkKind; a: string; b: string }
/** English; t('widgets', …) translates them. */
export const LINK_KINDS: { id: LinkKind; label: string; tip: string }[] = [
  { id: 'stock', label: 'Stock', tip: 'A US stock: the one a widget shows, or the one clicked in a list, is shown by the widgets linked to it.' },
  { id: 'index', label: 'Index', tip: 'S&P 500, Nasdaq 100 or Dow Jones: the index chosen in one widget is chosen in the others.' },
  { id: 'instrument', label: 'Instrument', tip: 'A pair, commodity or index of the instruments list (EURUSD, XAUUSD…): the one chosen in one widget is chosen in the others.' },
]
export const isLinkKind = (k: unknown): k is LinkKind => LINK_KINDS.some((x) => x.id === k)
/** A group's colour, by its place on the sub-tab. */
export const GROUP_COLORS = ['#f5c542', '#4cc9f0', '#f06292', '#7bd389', '#b388ff', '#ff9f43', '#e0e0e0']

/** For each widget and kind: its group (a key the same for every widget of the group) and the group's colour index. */
export function linkGroups(links: Link[]): Map<string, Partial<Record<LinkKind, { key: string; color: number }>>> {
  const parent = new Map<string, string>()
  const root = (x: string): string => { let r = x; while (parent.get(r) !== r) r = parent.get(r)!; parent.set(x, r); return r }
  for (const l of links) {
    const a = `${l.kind}|${l.a}`, b = `${l.kind}|${l.b}`
    for (const n of [a, b]) if (!parent.has(n)) parent.set(n, n)
    const ra = root(a), rb = root(b)
    if (ra !== rb) parent.set(ra < rb ? rb : ra, ra < rb ? ra : rb)
  }
  const roots = [...new Set([...parent.keys()].map(root))].sort()
  const out = new Map<string, Partial<Record<LinkKind, { key: string; color: number }>>>()
  for (const n of parent.keys()) {
    const [kind, uid] = n.split('|') as [LinkKind, string]
    const r = root(n)
    const m = out.get(uid) ?? {}
    m[kind] = { key: r, color: roots.indexOf(r) % GROUP_COLORS.length }
    out.set(uid, m)
  }
  return out
}

type Msg = { v: string; from: string } | { pull: string } | { ask: string }
const bus = new Map<string, Set<(m: Msg) => void>>()
function listen(ch: string, f: (m: Msg) => void) {
  let s = bus.get(ch)
  if (!s) bus.set(ch, (s = new Set()))
  s.add(f)
  return () => { s!.delete(f); if (!s!.size) bus.delete(ch) }
}
/** Sends a value to a group (`from`: the sender, which does not get it back). */
export function linkPost(ch: string, v: string, from: string) { bus.get(ch)?.forEach((f) => f({ v, from })) }
/** Asks a widget of a group to send its value again (a link just made: the widget dragged from gives its value). */
export function linkPull(ch: string, uid: string) { bus.get(ch)?.forEach((f) => f({ pull: uid })) }
/** The bus channel of a group on a page. */
export const linkChannel = (page: string, key: string) => `${page}#${key}`

/** A widget's value of a kind, shared with the widgets linked to it: the setter given back sends what the user picks to
 *  the group; a value from the group is set with the widget's own setter (unless `accept` turns it down: null). Outside a
 *  group (no link, or a tab's page) it is the state given. */
export function useLinked<T extends string>(kind: LinkKind, state: [T, (v: T) => void], accept?: (v: string) => T | null | undefined): [T, (v: T) => void] {
  const { uid, links } = useContext(WidgetContext)
  const ch = links?.[kind]
  const [v, set] = state
  const cur = useRef(v); cur.current = v
  const setRef = useRef(set); setRef.current = set
  const acc = useRef(accept); acc.current = accept
  useEffect(() => {
    if (!ch) return
    const off = listen(ch, (m) => {
      if ('pull' in m) { if (m.pull === uid && cur.current) linkPost(ch, cur.current, uid); return }
      if ('ask' in m) return
      if (m.from === uid) return
      const x = acc.current ? acc.current(m.v) : (m.v as T)
      if (x != null && x !== cur.current) setRef.current(x)
    })
    // a source of the group answers with its value
    bus.get(ch)?.forEach((f) => f({ ask: uid }))
    return off
  }, [ch, uid])
  return [v, (x: T) => { set(x); if (ch) linkPost(ch, x, uid) }]
}
/** A list widget's row linked by `kind` both ways: the row clicked is sent to the group, and the value the group sends
 *  (a Market selector's market, another list's row) is selected and scrolled to in its list (`[data-uid] .sel`). The send function
 *  is null when the widget is in no group of that kind. */
export function useLinkedRow(kind: LinkKind): [string, ((v: string) => void) | null] {
  const { uid, links } = useContext(WidgetContext)
  const [sel, setSel] = useState('')
  const [, pick] = useLinked(kind, [sel, setSel])
  useEffect(() => {
    if (!sel || !uid) return
    const id = window.setTimeout(() => {
      // only the list's own scroller moves (scrollIntoView would also shift the widget in its frame)
      const row = document.querySelector<HTMLElement>(`[data-uid="${CSS.escape(uid)}"] .sel`)
      let box = row?.parentElement ?? null
      while (box && !/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement
      if (!row || !box) return
      const r = row.getBoundingClientRect(), b = box.getBoundingClientRect()
      const head = row.closest('table')?.tHead?.offsetHeight ?? 0
      if (r.top < b.top + head) box.scrollTop -= b.top + head - r.top
      else if (r.bottom > b.bottom) box.scrollTop += r.bottom - b.bottom
    }, 80)
    return () => clearTimeout(id)
  }, [sel, uid])
  return [sel, links?.[kind] ? pick : null]
}
/** A sender's function for a kind (a list widget: the item clicked), null when the widget is in no group of it. */
export function useLinkSend(kind: LinkKind): ((v: string) => void) | null {
  const { uid, links } = useContext(WidgetContext)
  const ch = links?.[kind]
  return ch ? (v: string) => linkPost(ch, v, uid) : null
}

/** A source's value for a kind (the Market selector): posted to its group when it changes, when the group appears, and
 *  in answer to a widget of the group that asks (it starts listening). `value` '' or null: nothing for this kind. */
export function useLinkSource(kind: LinkKind, value: string | null) {
  const { uid, links } = useContext(WidgetContext)
  const ch = links?.[kind]
  const cur = useRef(value); cur.current = value
  useEffect(() => {
    if (!ch) return
    return listen(ch, (m) => {
      if ((('ask' in m) || ('pull' in m && m.pull === uid)) && cur.current) linkPost(ch, cur.current, uid)
    })
  }, [ch, uid])
  useEffect(() => { if (ch && value) linkPost(ch, value, uid) }, [ch, value, uid])
}
