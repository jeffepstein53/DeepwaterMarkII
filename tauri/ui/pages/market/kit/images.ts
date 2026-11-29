// Images painted on canvases (flags, coin logos): loaded once, cached; a component that paints them re-renders when one
// arrives (useImages).
import { useEffect, useState } from 'react'
import { iso2 } from '../../../kit/Flag'
import { rrect, type G } from './qp'

const imgs = new Map<string, HTMLImageElement>()
const subs = new Set<() => void>()
let rev = 0
function image(url: string): HTMLImageElement {
  let i = imgs.get(url)
  if (!i) {
    i = new Image()
    i.onload = i.onerror = () => { rev++; subs.forEach((f) => f()) }
    i.src = url
    imgs.set(url, i)
  }
  return i
}
/** Re-renders when an image finishes loading. */
export function useImages(): number {
  const [n, set] = useState(rev)
  useEffect(() => { const f = () => set(rev); subs.add(f); return () => { subs.delete(f) } }, [])
  return n
}
export const ready = (i: HTMLImageElement) => i.complete && i.naturalWidth > 0

/** ui::flag: the country's SVG stretched into w×h, corners rounded 1.5 px. Accepts ISO-2, currency or ISO-3. */
export function drawFlag(g: G, code: string, x: number, y: number, w: number, h: number): boolean {
  const c = code.toUpperCase()
  const iso = c === 'EA' || c === 'EZ' ? 'eu' : iso2(code)
  const i = image(`/flags/${iso}.svg`)
  if (!ready(i)) return false
  g.save(); rrect(g, x, y, w, h, 1.5); g.clip(); g.drawImage(i, x, y, w, h); g.restore()
  return true
}
export function hasFlag(code: string): boolean { return !!code }
/** A coin logo (public/watch/crypto/<coin>.svg); false when missing. */
export function drawSvg(g: G, url: string, x: number, y: number, w: number, h: number): 'ok' | 'loading' | 'missing' {
  const i = image(url)
  if (ready(i)) { g.drawImage(i, x, y, w, h); return 'ok' }
  return i.complete ? 'missing' : 'loading'
}
