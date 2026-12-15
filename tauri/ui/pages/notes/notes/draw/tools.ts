// The geometry of the drawing tools (DrawBlock.tsx): the lasso (which strokes it takes, their box, moving them) and the
// ruler (a straightedge: where a stroke drawn along it goes). Everything in the drawing's units (thousandths of its
// width), angles in radians.
import type { Stroke } from '../../../../api/notes'

export const round1 = (v: number) => Math.round(v * 10) / 10

/** Whether (x, y) is inside the polygon [x0, y0, x1, y1…] (closed from its last point to its first). */
export function inside(poly: number[], x: number, y: number): boolean {
  let o = false
  for (let i = 0, j = poly.length - 2; i < poly.length; j = i, i += 2) {
    const xi = poly[i], yi = poly[i + 1], xj = poly[j], yj = poly[j + 1]
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) o = !o
  }
  return o
}
/** The strokes a lasso takes: those with more than half of their length inside it (measured every few units along
 *  the stroke: a clean shape has few points, far apart). */
export function lassoPick(strokes: Stroke[], poly: number[]): Stroke[] {
  if (poly.length < 6) return []
  return strokes.filter((s) => {
    const p = s.p
    if (p.length < 4) return p.length === 2 && inside(poly, p[0], p[1])
    let n = 0, all = 0
    for (let i = 0; i + 3 < p.length; i += 2) {
      const ax = p[i], ay = p[i + 1], bx = p[i + 2], by = p[i + 3]
      const steps = Math.max(1, Math.ceil(Math.hypot(bx - ax, by - ay) / 5))
      for (let j = 0; j < steps; j++) { all++; if (inside(poly, ax + ((bx - ax) * j) / steps, ay + ((by - ay) * j) / steps)) n++ }
    }
    return n * 2 > all
  })
}
export interface Box { x0: number; y0: number; x1: number; y1: number }
/** The box around strokes, their width included; null for none. */
export function strokesBox(strokes: Stroke[]): Box | null {
  let b: Box | null = null
  for (const s of strokes) {
    const r = s.w / 2
    for (let i = 0; i < s.p.length; i += 2) {
      const x = s.p[i], y = s.p[i + 1]
      if (!b) b = { x0: x - r, y0: y - r, x1: x + r, y1: y + r }
      else { b.x0 = Math.min(b.x0, x - r); b.y0 = Math.min(b.y0, y - r); b.x1 = Math.max(b.x1, x + r); b.y1 = Math.max(b.y1, y + r) }
    }
  }
  return b
}
/** A stroke moved by (dx, dy): a new one. */
export const shifted = (s: Stroke, dx: number, dy: number): Stroke => ({ ...s, p: s.p.map((v, i) => round1(v + (i % 2 ? dy : dx))) })

/** The ruler: its middle (x, y) and its angle `a`. Its thickness is fixed on the screen (RULER_PX), its length
 *  reaches across any drawing. */
export interface Ruler { x: number; y: number; a: number }
export const RULER_PX = 46
/** How close to the ruler's edge (px) a stroke must start to follow it. */
export const RULER_CATCH_PX = 26
/** The edge a stroke starting at (x, y) follows (its signed distance from the ruler's middle line, the pen's half
 *  width set beside the edge), or null when it starts away from the ruler. `k`: pixels per unit. */
export function rulerEdge(r: Ruler, x: number, y: number, k: number, penW: number): number | null {
  const nx = -Math.sin(r.a), ny = Math.cos(r.a)
  const d = (x - r.x) * nx + (y - r.y) * ny
  const half = RULER_PX / 2 / k
  if (Math.abs(d) > half + RULER_CATCH_PX / k) return null
  return Math.sign(d || 1) * (half + penW / 2)
}
/** (x, y) brought onto the line at signed distance `off` from the ruler's middle line. */
export function onRuler(r: Ruler, off: number, x: number, y: number): [number, number] {
  const ux = Math.cos(r.a), uy = Math.sin(r.a)
  const t = (x - r.x) * ux + (y - r.y) * uy
  return [round1(r.x + ux * t - uy * off), round1(r.y + uy * t + ux * off)]
}
/** An angle put on a multiple of 15° when it is within 2° of it (0°, 45°, 90° are easy to find). */
export function snap15(a: number): number {
  const q = Math.PI / 12
  const r = Math.round(a / q) * q
  return Math.abs(a - r) < (2 * Math.PI) / 180 ? r : a
}
/** The angle shown on the ruler, 0 to 179°. */
export const rulerDeg = (a: number) => ((Math.round((-a * 180) / Math.PI) % 180) + 180) % 180
