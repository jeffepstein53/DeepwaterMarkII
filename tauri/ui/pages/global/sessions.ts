// The four FX sessions for the Global pages (dw-global sessions.*): the list, the open / next spans (refetched when a
// span opens or closes and every minute) and the user's day segments. The clock follows the DW_TZ / DW_NOW hooks.
import { useEffect, useRef, useState } from 'react'
import { loadClock, nowMs, sessions as api, userZone, type Session, type SessionsState, type SessionDay } from '../../api/global'
import { usePageActive } from '../../core/page'

let listP: Promise<Session[]> | null = null
let clockP: Promise<unknown> | null = null
// a failed load is asked again next time, not kept
export const sessionList = () => (listP ??= api.list().catch((e) => { listP = null; throw e }))
export const clockReady = () => (clockP ??= loadClock().catch(() => { clockP = null; return null }))

/** Session list + clock, loaded once. */
export function useSessionList(): { list: Session[]; ready: boolean } {
  const [list, setList] = useState<Session[]>([])
  const [ready, setReady] = useState(false)
  useEffect(() => {
    let live = true
    Promise.all([sessionList(), clockReady()]).then(([l]) => { if (live) { setList(l); setReady(true) } }).catch(() => {})
    return () => { live = false }
  }, [])
  return { list, ready }
}

/** The sessions' state, refetched while the page is visible: at the next open / close, and every minute. */
export function useSessionState(ready: boolean, withDay = false): { state: SessionsState | null; day: SessionDay | null } {
  const active = usePageActive()
  const [state, setState] = useState<SessionsState | null>(null)
  const [day, setDay] = useState<SessionDay | null>(null)
  const timer = useRef<number | null>(null)
  useEffect(() => {
    if (!ready || !active) return
    let live = true
    const load = () => {
      api.state().then((s) => {
        if (!live) return
        setState(s)
        // next boundary (an open or a close), at most a minute away
        let next = nowMs() + 60_000
        for (const x of s.sessions) {
          if (x.current) next = Math.min(next, Date.parse(x.current.close))
          if (x.next) next = Math.min(next, Date.parse(x.next.open))
        }
        const wait = Math.max(500, next - nowMs() + 300)
        timer.current = window.setTimeout(load, Math.min(wait, 60_000 - (nowMs() % 60_000) + 200))
      }).catch(() => { if (live) timer.current = window.setTimeout(load, 5000) })
      if (withDay) api.day().then((d) => { if (live) setDay(d) }).catch(() => {})
    }
    load()
    return () => { live = false; if (timer.current) clearTimeout(timer.current) }
  }, [ready, active, withDay])
  return { state, day }
}

/** Re-renders once per wall-clock second while the page is visible; returns the clock's now (ms). */
export function useSecond(): number {
  const active = usePageActive()
  const [, setSec] = useState(0)
  useEffect(() => {
    if (!active) return
    let h = 0
    const tick = () => { setSec(Math.floor(nowMs() / 1000)); h = window.setTimeout(tick, 1000 - (nowMs() % 1000) + 2) }
    tick()
    return () => clearTimeout(h)
  }, [active])
  return nowMs()
}
export { nowMs, userZone }
