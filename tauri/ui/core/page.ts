// Hooks every page uses. A page is mounted on its first visit and kept (hidden) afterwards: timers, polls and
// animations must stop while it is hidden. These hooks do it from the page's visibility (PageContext, set by the shell),
// and while the window itself is out of sight (minimised, hidden, or the app in the background on a phone: useAppVisible).
import { createContext, createElement, Fragment, useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react'
import { call, on } from './ipc'

/** `active`: on screen; `focused`: on screen and the one the keyboard works on (in the split view two pages are on
 *  screen, only the framed one is focused: a page's own window-wide keys, such as Escape, wait for it). */
export interface PageInfo { id: string; active: boolean; focused: boolean }
export const PageContext = createContext<PageInfo>({ id: '', active: true, focused: true })

/** The page id ("global/overview") and whether it is on screen. */
export function usePage(): PageInfo { return useContext(PageContext) }
export function usePageActive(): boolean { return useContext(PageContext).active }
export function usePageFocused(): boolean { return useContext(PageContext).focused }

// The window on screen: false while it is minimised or hidden, or while the app is in the background (iOS, Android),
// from the webview's own visibility. Rust hears it too (`app.visibility` {visible}: dw_core::lifecycle).
const docHidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'
let appShown = !docHidden()
const shownSubs = new Set<() => void>()
if (typeof document !== 'undefined') {
  document.addEventListener('visibilitychange', () => {
    const v = !docHidden()
    if (v === appShown) return
    appShown = v
    shownSubs.forEach((f) => f())
    call('app.visibility', { visible: v }).catch(() => {})
  })
}
/** Whether the window is on screen now. */
export function appVisible(): boolean { return appShown }
/** Calls `f` each time the window comes on screen or goes out of sight; returns the unsubscribe function. */
export function onAppVisible(f: () => void): () => void { shownSubs.add(f); return () => { shownSubs.delete(f) } }
/** Whether the window is on screen, as React state. */
export function useAppVisible(): boolean { return useSyncExternalStore(onAppVisible, appVisible, () => true) }

/** setInterval that runs only while the page is visible (and once at once when it comes back if `immediate`). While the
 *  window is out of sight it waits; a tick it missed meanwhile runs as the window comes back, then the beat goes on. */
export function useInterval(cb: () => void, ms: number | null, immediate = false) {
  const active = usePageActive()
  const shown = useAppVisible()
  const ref = useRef(cb)
  ref.current = cb
  // on: the timer runs for this page visit (with this ms); last: its last tick (or its start)
  const st = useRef({ on: false, ms: 0 as number | null, immediate: false, last: 0 })
  useEffect(() => {
    const s = st.current
    if (!active || ms == null) { s.on = false; return }
    const now = performance.now()
    if (!s.on || s.ms !== ms || s.immediate !== immediate) Object.assign(s, { on: true, ms, immediate, last: immediate ? -Infinity : now })
    if (!shown) return
    const tick = () => { s.last = performance.now(); ref.current() }
    let first = s.last + ms - now
    if (first <= 0) { tick(); first = ms }
    let iv = 0
    const h = setTimeout(() => { tick(); iv = window.setInterval(tick, ms) }, first)
    return () => { clearTimeout(h); clearInterval(iv) }
  }, [active, shown, ms, immediate])
}

/** Whether the part of the page around (an InView: a widget's place) is scrolled into view; true outside any InView. */
export const InViewContext = createContext(true)
/** Wraps a widget in a positioned box (the box must be `position: absolute` or `relative`): the frame loops inside it
 *  (useAnimationFrame) wait while it is scrolled out of sight, as on a phone's Overview, one long column whose globe,
 *  tickers and gauges below the screen kept painting 15 to 30 times a second. A 200 px margin starts them just before. */
export function InView({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null)
  const [inView, setInView] = useState(true)
  useEffect(() => {
    const el = ref.current
    if (!el || typeof IntersectionObserver === 'undefined') return
    const io = new IntersectionObserver((es) => { const e = es[es.length - 1]; if (e) setInView(e.isIntersecting) }, { rootMargin: '200px' })
    io.observe(el)
    return () => io.disconnect()
  }, [])
  return createElement(Fragment, null,
    createElement(InViewContext.Provider, { value: inView }, children),
    createElement('span', { ref, 'aria-hidden': true, style: { position: 'absolute', inset: 0, pointerEvents: 'none', visibility: 'hidden' } }))
}

/** requestAnimationFrame loop while the page and the window are visible and its widget is scrolled into view (InView),
 *  capped at `fps` (≤ 30 by the Qt app's CPU rule). */
export function useAnimationFrame(cb: (t: number) => void, fps = 30, enabled = true) {
  const page = usePageActive()
  const shown = useAppVisible()
  const inView = useContext(InViewContext)
  const active = page && shown && inView
  const ref = useRef(cb)
  ref.current = cb
  useEffect(() => {
    if (!active || !enabled) return
    let raf = 0, last = 0
    const step = (t: number) => {
      if (t - last >= 1000 / fps - 1) { last = t; ref.current(t) }
      raf = requestAnimationFrame(step)
    }
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
  }, [active, fps, enabled])
}

export interface Rpc<T> { data: T | undefined; error: string | null; loading: boolean; reload: () => void }

/** Calls a Rust method when deps or args change (and `refreshMs` while visible). The data belongs to the method and
 *  args it was asked with: a reload of the same args keeps it on screen, other args show none (nor the older call's
 *  error) until theirs lands, so a failed load for a new ticker shows its error, not the last ticker's data. */
export function useRpc<T>(method: string | null, args?: unknown, deps: unknown[] = [], refreshMs: number | null = null): Rpc<T> {
  const key = JSON.stringify([method, args ?? null])
  const [res, setRes] = useState<{ key: string; data?: T; error: string | null }>({ key: '', error: null })
  const [loading, setLoading] = useState(false)
  const seq = useRef(0)
  const argsRef = useRef(args)
  argsRef.current = args
  const run = useCallback(() => {
    if (!method) return
    const n = ++seq.current
    const k = key
    setLoading(true)
    call<T>(method, argsRef.current)
      .then((v) => { if (n === seq.current) setRes({ key: k, data: v, error: null }) })
      // an error of the same args keeps their data (a failed refresh); of new args, none
      .catch((e) => { if (n === seq.current) { const error = String(e?.message ?? e); setRes((r) => (r.key === k ? { ...r, error } : { key: k, error })) } })
      .finally(() => { if (n === seq.current) setLoading(false) })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [method, key, ...deps])
  useEffect(run, [run])
  useInterval(run, refreshMs)
  // nothing asked (method null): the last answer stays
  const mine = res.key === key || !method
  return { data: mine ? res.data : undefined, error: mine ? res.error : null, loading: loading || !mine, reload: run }
}

/** Listens to a Rust event while mounted. */
export function useEvent<T>(topic: string, cb: (payload: T) => void) {
  const ref = useRef(cb)
  ref.current = cb
  useEffect(() => on<T>(topic, (p) => ref.current(p)), [topic])
}

/** useEvent for what a page shows: while the page is hidden (a preloaded page, the other tab) an event is only noted,
 *  and the handler runs once per distinct payload as the page comes back, so hidden pages do not reload on every
 *  event (the macro importer and the calendar's polls send many). */
export function useShownEvent<T>(topic: string, cb: (payload: T) => void) {
  const active = usePageActive()
  const ref = useRef(cb)
  ref.current = cb
  const activeRef = useRef(active)
  activeRef.current = active
  const missed = useRef(new Map<string, T>())
  useEffect(() => on<T>(topic, (p) => {
    if (activeRef.current) ref.current(p)
    else missed.current.set(JSON.stringify(p ?? null), p)
  }), [topic])
  useEffect(() => {
    if (!active || !missed.current.size) return
    const all = [...missed.current.values()]
    missed.current.clear()
    all.forEach((p) => ref.current(p))
  }, [active])
}

/** Page test hooks (the Qt app's DW_* env hooks): ?DW_AI_SEARCH=x in the URL, or the env var of the Tauri process. */
let envHooks: Record<string, string> = {}
export async function loadHooks() { try { envHooks = await call('app.env') } catch { envHooks = {} } }
export function hook(name: string): string | null {
  const q = new URLSearchParams(location.search).get(name)
  return q ?? envHooks[name] ?? null
}

/** Renders only its children again on a timer (a blinking cursor, a pulsing dot): the page around it is not rendered
 *  again with it. Stops with the page's timers (useInterval). `n` counts the ticks. */
export function Ticker({ ms, children }: { ms: number; children: (n: number) => ReactNode }) {
  const [n, setN] = useState(0)
  useInterval(() => setN((x) => x + 1), ms)
  return createElement(Fragment, null, children(n))
}
