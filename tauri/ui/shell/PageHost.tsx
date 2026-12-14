// Pages: created on first visit and kept mounted (hidden) afterwards, like the Qt app's stacked widget, so a page keeps
// its selection, filters, zoom and scroll. PageContext tells each page whether it is on screen, and whether it is the one
// the keyboard works on (`focused`). The split view (App, Cmd+B) shows two pages side by side, one per pane: the same
// mounted pages, placed in a grid column, so a page keeps its state as it goes in or out of a pane.
// Background preload (the Qt app's MainWindow::preloadNext): the pages that load dozens of requests when first shown are
// built hidden one by one a few seconds after launch (1.5 s apart), so their first visit finds the data there. A hidden
// page's timers and polls stay paused (usePageActive); only its first loads run. Those loads are background requests
// (the Qt app's net::BackgroundScope): the page is mounted in one go inside ipc.withBackground, so the calls of its first
// effects carry its id, and their requests wait behind the shown page's; opening a page promotes them (net.promote).
import { Suspense, useEffect, useMemo, useRef, useState, Component, type ReactNode } from 'react'
import { flushSync } from 'react-dom'
import { PageContext, appVisible, onAppVisible } from '../core/page'
import { installTouch, touchPageShown, mobileOs } from '../core/touch'
import { t } from '../core/i18n'
import { call, withBackground } from '../core/ipc'
import { pageComponent, hasPage, preloadPage, pageSettled } from './registry'
import { TABS, findPage, subLabel, subDescription } from './nav'
import { pageHidden } from './hidden'

class Boundary extends Component<{ id: string; children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { error: String((e as Error)?.stack ?? e) } }
  render() {
    if (this.state.error) return <div className="dw-placeholder" data-error="1" style={{ color: 'var(--down)', whiteSpace: 'pre-wrap', textAlign: 'left' }}>{`${this.props.id}\n${this.state.error}`}</div>
    return this.props.children
  }
}

function Placeholder({ id }: { id: string }) {
  const p = findPage(id)
  const s = p ? TABS[p.main].subs[p.sub] : null
  return <div className="dw-placeholder">{s && p ? `${subLabel(TABS[p.main], s)} — ${subDescription(s)}` : id}</div>
}

/** Measured on the Qt app (2026-11-19, fresh profile): the pages with the most requests on their first show. Phones
 *  build these only (memory). */
export const PRELOAD_PAGES = ['global/overview', 'market/technical-heatmap', 'economy/rates', 'economy/macro', 'market/fundamental-heatmap',
  'global/session-recap', 'market/markets-watch', 'news/bank-research']
/** On a computer, then the other pages whose data the background daemon keeps ready (their first visit is then as
 *  quick as a tab switch): a trading terminal opens with every data page built. */
const PRELOAD_MORE = ['news/calendar', 'news/news-feed', 'positioning/risk-sentiment', 'positioning/cot', 'positioning/bank-positioning',
  'market/seasonality', 'news/squawk', 'positioning/retail-sentiment', 'global/market-hours']

let mountHidden: ((id: string) => void) | null = null
const mounted = new Set<string>()
let preloadGen = 0
/** Builds the preload pages hidden, one every `stepMs`, starting after `delayMs` (a new call restarts the chain):
 *  `first` (the pages of the other spaces), then PRELOAD_PAGES, then on a computer PRELOAD_MORE. */
export function schedulePreloads(delayMs: number, stepMs = 1500, first: string[] = []) {
  const gen = ++preloadGen
  let i = 0
  const pages = [...new Set([...first, ...PRELOAD_PAGES, ...(mobileOs() ? [] : PRELOAD_MORE)])]
  const next = () => {
    if (gen !== preloadGen) return
    // the window out of sight (minimised, an app in the background): the next page waits for it to come back
    if (!appVisible()) { const off = onAppVisible(() => { if (appVisible()) { off(); setTimeout(next, 1500) } }); return }
    while (i < pages.length) {
      const id = pages[i++]
      if (!hasPage(id) || mounted.has(id) || pageHidden(id)) continue   // already built (visited): it loaded when shown; hidden by the user
      preloadPage(id).then(() => {
        if (gen !== preloadGen) return
        if (!mounted.has(id)) withBackground(id, () => flushSync(() => mountHidden?.(id)))
        setTimeout(next, stepMs)   // one page per step
      })
      return
    }
  }
  setTimeout(next, delayMs)
}

/** Paper orders fill from the Charts page's quotes and pages are made on first visit: when the saved paper account has
 *  working orders, the Charts page is made now (hidden), so its stops, targets and limits fire without a visit (the Qt
 *  app's MainWindow::keepPaperOrdersWatched, 3 s after launch). */
async function keepPaperOrdersWatched() {
  const id = 'charts/charts'
  if (!hasPage(id)) return
  try {
    const st = await call<Record<string, any>>('charts.stateGet')
    if (Array.isArray(st?.paper?.orders) && st.paper.orders.length) mountHidden?.(id)
  } catch { /* no Charts state yet */ }
}

/** `panes`: the page of each pane, left to right (one, or two in the split view: App, Cmd+B); `focus`: the pane the
 *  header and the keyboard work on, framed by a thin line while split; a press in a pane focuses it (`onFocus`). */
export function PageHost({ panes, focus, onFocus }: { panes: string[]; focus: number; onFocus: (i: number) => void }) {
  const [visited, setVisited] = useState<string[]>([])
  // the page shown in each pane: its asked page once that page's code is here. A first visit loads the page's code first
  // (a few ms) while the pane's previous page stays up, then the page mounts in one go: a lazy component would suspend,
  // and React 19 holds the revealed content of a Suspense boundary for up to 300 ms.
  const [, codeArrived] = useState(0)
  const shownRef = useRef<(string | null)[]>(panes.slice())   // the first page at launch: at once (Suspense)
  const shown = panes.map((id, i) => {
    if (pageSettled(id)) shownRef.current[i] = id
    const s = shownRef.current[i] ?? null
    return s && !panes.some((p, j) => j !== i && p === s) ? s : null   // a page is never in two panes
  })
  shownRef.current.length = panes.length
  const key = panes.join('|')
  useEffect(() => {
    let live = true
    for (const id of panes) if (!pageSettled(id)) preloadPage(id).then(() => { if (live) codeArrived((n) => n + 1) })
    return () => { live = false }
  }, [key])
  const split = panes.length > 1
  // finger input (core/touch): DW_TOUCH_SIM, the webview's mouse events after a handled touch, the touch focus rule
  // (MainWindow::open: nothing takes the focus as a page shows, so no keyboard opens over it until the user taps a field)
  useEffect(() => { installTouch() }, [])
  useEffect(() => { touchPageShown() }, [shown[focus]])
  useEffect(() => {
    mountHidden = (id) => setVisited((v) => (v.includes(id) ? v : [...v, id]))
    const h = setTimeout(keepPaperOrdersWatched, 3000)
    return () => { mountHidden = null; mounted.clear(); clearTimeout(h) }
  }, [])
  const missing = shown.filter((id): id is string => !!id && !visited.includes(id))
  const list = useMemo(() => (missing.length ? [...visited, ...missing] : visited), [visited, missing.join()])
  if (list !== visited) queueMicrotask(() => setVisited(list))
  for (const id of list) mounted.add(id)
  // what was being preloaded for the pages on screen goes ahead of the other pages' preloads now
  useEffect(() => { for (const id of panes) call('net.promote', { tag: id }).catch(() => {}) }, [key])
  return (
    <div className={`dw-pages${split ? ' split' : ''}`} style={split ? { gridTemplateColumns: `repeat(${panes.length}, minmax(0, 1fr))` } : undefined}>
      {list.map((id) => {
        const C = pageComponent(id)
        const pane = shown.indexOf(id)
        const active = pane >= 0
        const focused = active && (!split || pane === focus)
        return (
          <div key={id} className={`dw-page${split && focused ? ' focus' : ''}`} hidden={!active} data-page={id} data-pane={split && active ? pane : undefined}
            style={split && active ? { gridColumn: pane + 1 } : undefined}
            onPointerDownCapture={split && active && !focused ? () => onFocus(pane) : undefined}>
            <PageContext.Provider value={{ id, active, focused }}>
              <Boundary id={id}>
                <Suspense fallback={null}>{C ? <C /> : <Placeholder id={id} />}</Suspense>
              </Boundary>
            </PageContext.Provider>
          </div>
        )
      })}
    </div>
  )
}
