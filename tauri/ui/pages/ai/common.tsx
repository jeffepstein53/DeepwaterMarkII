// Shared bits of the AI pages: the "ai" context translator, byte sizes, the page width hook, Qt's %n plurals.
import { useCallback, useEffect, useRef, useState, type RefObject } from 'react'
import { t } from '../../core/i18n'
import { compact } from '../../core/format'

export const tr = (s: string, ...a: unknown[]) => t('ai', s, ...a)
/** Qt's "%n …(s)" strings: the French form, %n filled. */
export const trn = (s: string, n: number) => t('ai', s).split('%n').join(String(n)).replace(/\(s\)/g, n === 1 ? '' : 's')

export function bytes(b: number): string {
  if (!(b > 0)) return '—'
  if (b >= 1e9) return (b / 1e9).toFixed(2) + ' GB'
  if (b >= 1e6) return (b / 1e6).toFixed(1) + ' MB'
  if (b >= 1e3) return (b / 1e3).toFixed(0) + ' KB'
  return `${b} B`
}
export const count = (n: number) => (n >= 1000 ? compact(n, 1) : String(n))

/** The element's size, followed (a callback ref: the element may come and go). */
export function useSize<T extends HTMLElement>(): [(el: T | null) => void, number, number] {
  const ro = useRef<ResizeObserver | null>(null)
  const [s, setS] = useState<[number, number]>([0, 0])
  const set = useCallback((el: T | null) => {
    ro.current?.disconnect()
    ro.current = null
    if (!el) return
    const o = new ResizeObserver(() => setS((p) => (p[0] === el.clientWidth && p[1] === el.clientHeight ? p : [el.clientWidth, el.clientHeight])))
    o.observe(el)
    ro.current = o
    setS([el.clientWidth, el.clientHeight])
  }, [])
  useEffect(() => () => ro.current?.disconnect(), [])
  return [set, s[0], s[1]]
}
export type { RefObject }

/** ui::compact: the phone layout below this width (or below 420 px high, a phone turned sideways). */
export const compactWidth = (w: number, min = 0) => w > 0 && (w < 700 || (min > 0 && w < min))
