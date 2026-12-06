// The header's edit mode (the pencil), shared with the custom tabs: while it is on, the header shows its ✕ and +, and a
// custom tab's widgets can be moved, resized and removed, with the widget panel open beside them. Esc or the pencil
// leaves it.
import { useSyncExternalStore } from 'react'

let on = false
const subs = new Set<() => void>()
export const editingNow = () => on
export function setEditing(v: boolean) {
  if (v === on) return
  on = v
  subs.forEach((f) => f())
}
export function useEditing(): [boolean, (v: boolean) => void] {
  const v = useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => on)
  return [v, setEditing]
}
