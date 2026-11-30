// Hooks every page uses. A page is mounted on its first visit and kept (hidden) afterwards: timers, polls and
// animations must stop while it is hidden. These hooks do it from the page's visibility (PageContext, set by the shell).
import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react'
import { call, on } from './ipc'

export interface PageInfo { id: string; active: boolean }
export const PageContext = createContext<PageInfo>({ id: '', active: true })

/** The page id ("global/overview") and whether it is on screen. */
export function usePage(): PageInfo { return useContext(PageContext) }
export function usePageActive(): boolean { return useContext(PageContext).active }

/** setInterval that runs only while the page is visible (and once at once when it comes back if `immediate`). */
export function useInterval(cb: () => void, ms: number | null, immediate = false) {
  const active = usePageActive()
  const ref = useRef(cb)
  ref.current = cb
  useEffect(() => {
    if (!active || ms == null) return
    if (immediate) ref.current()
    const h = setInterval(() => ref.current(), ms)
    return () => clearInterval(h)
  }, [active, ms, immediate])
}

/** requestAnimationFrame loop while the page is visible, capped at `fps` (≤ 30 by the Qt app's CPU rule). */
export function useAnimationFrame(cb: (t: number) => void, fps = 30, enabled = true) {
  const active = usePageActive()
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

/** Calls a Rust method when deps change (and `refreshMs` while visible). Keeps the last data while reloading. */
export function useRpc<T>(method: string | null, args?: unknown, deps: unknown[] = [], refreshMs: number | null = null): Rpc<T> {
  const [data, setData] = useState<T | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const seq = useRef(0)
  const argsRef = useRef(args)
  argsRef.current = args
  const run = useCallback(() => {
    if (!method) return
    const n = ++seq.current
    setLoading(true)
    call<T>(method, argsRef.current)
      .then((v) => { if (n === seq.current) { setData(v); setError(null) } })
      .catch((e) => { if (n === seq.current) setError(String(e?.message ?? e)) })
      .finally(() => { if (n === seq.current) setLoading(false) })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [method, ...deps])
  useEffect(run, [run])
  useInterval(run, refreshMs)
  return { data, error, loading, reload: run }
}

/** Listens to a Rust event while mounted. */
export function useEvent<T>(topic: string, cb: (payload: T) => void) {
  const ref = useRef(cb)
  ref.current = cb
  useEffect(() => on<T>(topic, (p) => ref.current(p)), [topic])
}

/** Page test hooks (the Qt app's DW_* env hooks): ?DW_AI_SEARCH=x in the URL, or the env var of the Tauri process. */
let envHooks: Record<string, string> = {}
export async function loadHooks() { try { envHooks = await call('app.env') } catch { envHooks = {} } }
export function hook(name: string): string | null {
  const q = new URLSearchParams(location.search).get(name)
  return q ?? envHooks[name] ?? null
}
