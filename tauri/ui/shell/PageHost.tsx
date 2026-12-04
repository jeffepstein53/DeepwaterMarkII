// Pages: created on first visit and kept mounted (hidden) afterwards, like the Qt app's stacked widget, so a page keeps
// its selection, filters, zoom and scroll. PageContext tells each page whether it is on screen.
// Background preload (the Qt app's MainWindow::preloadNext): the pages that load dozens of requests when first shown are
// built hidden one by one a few seconds after launch (1.5 s apart), so their first visit finds the data there. A hidden
// page's timers and polls stay paused (usePageActive); only its first loads run. Those loads are background requests
// (the Qt app's net::BackgroundScope): the page is mounted in one go inside ipc.withBackground, so the calls of its first
// effects carry its id, and their requests wait behind the shown page's; opening a page promotes them (net.promote).
import { Suspense, useEffect, useMemo, useRef, useState, Component, type ReactNode } from 'react'
import { flushSync } from 'react-dom'
import { PageContext, appVisible, onAppVisible } from '../core/page'
import { installTouch, touchPageShown } from '../core/touch'
import { t } from '../core/i18n'
import { call, withBackground } from '../core/ipc'
import { pageComponent, hasPage, preloadPage, pageSettled } from './registry'
import { TABS, findPage } from './nav'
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
  return <div className="dw-placeholder">{s ? `${t('nav', s.label)} — ${t('nav', s.description)}` : id}</div>
}

/** Measured on the Qt app (2026-11-19, fresh profile): the pages with the most requests on their first show. */
export const PRELOAD_PAGES = ['global/overview', 'market/technical-heatmap', 'economy/rates', 'economy/macro', 'market/fundamental-heatmap',
  'global/session-recap', 'market/markets-watch', 'news/bank-research']

let mountHidden: ((id: string) => void) | null = null
const mounted = new Set<string>()
let preloadGen = 0
/** Builds the preload pages hidden, one every 1.5 s, starting after `delayMs` (a new call restarts the chain). */
export function schedulePreloads(delayMs: number) {
  const gen = ++preloadGen
  let i = 0
  const next = () => {
    if (gen !== preloadGen) return
    // the window out of sight (minimised, an app in the background): the next page waits for it to come back
    if (!appVisible()) { const off = onAppVisible(() => { if (appVisible()) { off(); setTimeout(next, 1500) } }); return }
    while (i < PRELOAD_PAGES.length) {
      const id = PRELOAD_PAGES[i++]
      if (!hasPage(id) || mounted.has(id) || pageHidden(id)) continue   // already built (visited): it loaded when shown; hidden by the user
      preloadPage(id).then(() => {
        if (gen !== preloadGen) return
        if (!mounted.has(id)) withBackground(id, () => flushSync(() => mountHidden?.(id)))
        setTimeout(next, 1500)   // one page per step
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

export function PageHost({ current }: { current: string }) {
  const [visited, setVisited] = useState<string[]>([])
  // the page shown: `current` once its code is here. A first visit loads the page's code first (a few ms) while the
  // previous page stays up, then the page mounts in one go: a lazy component would suspend, and React 19 holds the
  // revealed content of a Suspense boundary for up to 300 ms.
  const [, codeArrived] = useState(0)
  const shownRef = useRef(current)
  if (pageSettled(current)) shownRef.current = current
  const shown = shownRef.current
  useEffect(() => {
    if (pageSettled(current)) return
    let live = true
    preloadPage(current).then(() => { if (live) codeArrived((n) => n + 1) })
    return () => { live = false }
  }, [current])
  // finger input (core/touch): DW_TOUCH_SIM, the webview's mouse events after a handled touch, the touch focus rule
  // (MainWindow::open: nothing takes the focus as a page shows, so no keyboard opens over it until the user taps a field)
  useEffect(() => { installTouch() }, [])
  useEffect(() => { touchPageShown() }, [shown])
  useEffect(() => {
    mountHidden = (id) => setVisited((v) => (v.includes(id) ? v : [...v, id]))
    const h = setTimeout(keepPaperOrdersWatched, 3000)
    return () => { mountHidden = null; mounted.clear(); clearTimeout(h) }
  }, [])
  const list = useMemo(() => (visited.includes(shown) ? visited : [...visited, shown]), [visited, shown])
  if (list !== visited) queueMicrotask(() => setVisited(list))
  for (const id of list) mounted.add(id)
  // what was being preloaded for this page goes ahead of the other pages' preloads now
  useEffect(() => { call('net.promote', { tag: current }).catch(() => {}) }, [current])
  return (
    <div className="dw-pages">
      {list.map((id) => {
        const C = pageComponent(id)
        const active = id === shown
        return (
          <div key={id} className="dw-page" hidden={!active} data-page={id}>
            <PageContext.Provider value={{ id, active }}>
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
