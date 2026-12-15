import type { ReactNode } from 'react'

/** A zone the screen capture offers (shell/capture: ⌘⇧A picks zones, ⌘⇧S captures them into the last note): its
 *  children, framed together, under a name unique in the page that the capture remembers. `display: contents`, so it
 *  changes nothing in the layout: its box is the union of its children's. `label`: what the picker shows (else the
 *  first line of text inside). */
export function Zone({ name, label, children }: { name: string; label?: string; children?: ReactNode }) {
  return <div data-zone={name} data-zone-label={label} style={{ display: 'contents' }}>{children}</div>
}

/** A zone of a painted page: a panel drawn on a canvas, in the canvas's CSS px. */
export interface PaintedZone { name: string; label: string; x: number; y: number; w: number; h: number }
const painted = new WeakMap<HTMLCanvasElement, PaintedZone[]>()
/** The zones a canvas has just painted (a page drawn on one canvas has no elements to mark): called by its paint, they
 *  replace the ones it gave before. */
export function paintedZones(canvas: HTMLCanvasElement | OffscreenCanvas, zones: PaintedZone[]) {
  if (typeof HTMLCanvasElement !== 'undefined' && canvas instanceof HTMLCanvasElement) painted.set(canvas, zones)
}
/** The zones a canvas painted last. */
export const paintedZonesOf = (canvas: HTMLCanvasElement): PaintedZone[] => painted.get(canvas) ?? []
