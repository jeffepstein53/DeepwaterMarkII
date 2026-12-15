// Shape recognition for the drawings (DrawBlock.tsx): a rough line, arrow, rectangle, triangle, circle or ellipse turned
// into a clean one. The result is an ordinary stroke's points (api/notes.ts: Stroke.p, thousandths of the drawing's
// width), so the format does not change: a corner is a point given twice, which the painter's smoothing through the
// midpoints (DrawBlock.tsx: paintStroke) leaves sharp; a curve is many points.
//
// How: an open stroke is a line when it never strays far from the chord between its ends, an arrow when it is a line up
// to its farthest point and then a short head; a closed stroke is compared with the best ellipse (its axes from the
// points' spread) and, when it has three or four corners (Ramer–Douglas–Peucker), with that triangle or rectangle; the
// closest wins if it is close enough for its size.

export type Pts = number[]
export type ShapeKind = 'line' | 'arrow' | 'circle' | 'ellipse' | 'triangle' | 'rectangle' | 'polygon'
type P = [number, number]

const pts = (p: Pts): P[] => { const o: P[] = []; for (let i = 0; i + 1 < p.length; i += 2) o.push([p[i], p[i + 1]]); return o }
const flat = (l: P[]): Pts => l.flatMap(([x, y]) => [round1(x), round1(y)])
const round1 = (v: number) => Math.round(v * 10) / 10
const dist = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1])
const pathLen = (l: P[]) => { let s = 0; for (let i = 1; i < l.length; i++) s += dist(l[i - 1], l[i]); return s }
function segDist(p: P, a: P, b: P): number {
  const dx = b[0] - a[0], dy = b[1] - a[1], l = dx * dx + dy * dy
  const u = l ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l)) : 0
  return Math.hypot(a[0] + u * dx - p[0], a[1] + u * dy - p[1])
}
/** The distance of a point to a line (infinite) through a and b. */
function lineDist(p: P, a: P, b: P): number {
  const d = dist(a, b)
  return d ? Math.abs((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])) / d : dist(p, a)
}
function bbox(l: P[]) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity
  for (const [x, y] of l) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y) }
  return { x0, y0, x1, y1, w: x1 - x0, h: y1 - y0 }
}
/** `n` points spaced evenly along the path (a slow part of the stroke does not weigh more than a fast one). */
export function resample(l: P[], n: number): P[] {
  const total = pathLen(l)
  if (l.length < 2 || !total) return l.slice()
  const step = total / (n - 1)
  const out: P[] = [l[0]]
  let acc = 0
  for (let i = 1; i < l.length && out.length < n; i++) {
    let a = l[i - 1]
    const b = l[i]
    let d = dist(a, b)
    while (acc + d >= step && out.length < n) {
      const u = (step - acc) / d
      const q: P = [a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]
      out.push(q)
      a = q
      d = dist(a, b)
      acc = 0
    }
    acc += d
  }
  while (out.length < n) out.push(l[l.length - 1])
  return out
}
/** The corners kept by Ramer–Douglas–Peucker (tolerance `eps`). */
function rdp(l: P[], eps: number): P[] {
  if (l.length < 3) return l.slice()
  let far = 0, at = 0
  const a = l[0], b = l[l.length - 1]
  for (let i = 1; i < l.length - 1; i++) {
    const d = dist(a, b) ? lineDist(l[i], a, b) : dist(l[i], a)
    if (d > far) { far = d; at = i }
  }
  if (far <= eps) return [a, b]
  return [...rdp(l.slice(0, at + 1), eps).slice(0, -1), ...rdp(l.slice(at), eps)]
}
/** The corners of a closed path: the nearly straight ones (turning less than 35°) dropped. */
function corners(l: P[], eps: number): P[] {
  let c = rdp(l, eps)
  if (c.length > 2 && dist(c[0], c[c.length - 1]) < eps * 2) c = c.slice(0, -1)
  for (let changed = true; changed && c.length > 2;) {
    changed = false
    for (let i = 0; i < c.length; i++) {
      const p = c[(i + c.length - 1) % c.length], q = c[i], r = c[(i + 1) % c.length]
      const a1 = Math.atan2(q[1] - p[1], q[0] - p[0]), a2 = Math.atan2(r[1] - q[1], r[0] - q[0])
      let turn = Math.abs(a2 - a1)
      if (turn > Math.PI) turn = 2 * Math.PI - turn
      if (turn < (35 * Math.PI) / 180 || dist(p, q) < eps / 2) { c.splice(i, 1); changed = true; break }
    }
  }
  return c
}
/** How far the drawn points are from a shape, on average. */
function misfit(l: P[], shape: P[]): number {
  let s = 0
  for (const p of l) {
    let m = Infinity
    for (let i = 1; i < shape.length; i++) m = Math.min(m, segDist(p, shape[i - 1], shape[i]))
    s += m
  }
  return s / l.length
}
/** A closed outline through the corners, each corner given twice (sharp when painted). */
const outline = (c: P[]): P[] => [c[0], ...c.slice(1).flatMap((q) => [q, q]), c[0]]
const SNAP = (8 * Math.PI) / 180
/** An angle put on the horizontal or the vertical when it is within 8° of it. */
function snapAngle(a: number): number {
  const q = Math.PI / 2
  const r = Math.round(a / q) * q
  return Math.abs(a - r) < SNAP ? r : a
}

function ellipseOf(l: P[]): { pts: P[]; circle: P[] } {
  // the axes: the directions of the points' spread (the covariance's eigenvectors)
  let mx = 0, my = 0
  for (const [x, y] of l) { mx += x; my += y }
  mx /= l.length; my /= l.length
  let sxx = 0, syy = 0, sxy = 0
  for (const [x, y] of l) { sxx += (x - mx) ** 2; syy += (y - my) ** 2; sxy += (x - mx) * (y - my) }
  const ang = snapAngle(0.5 * Math.atan2(2 * sxy, sxx - syy))
  const ux = Math.cos(ang), uy = Math.sin(ang)
  // the extent along each axis
  let u0 = Infinity, u1 = -Infinity, v0 = Infinity, v1 = -Infinity
  for (const [x, y] of l) {
    const u = (x - mx) * ux + (y - my) * uy, v = -(x - mx) * uy + (y - my) * ux
    u0 = Math.min(u0, u); u1 = Math.max(u1, u); v0 = Math.min(v0, v); v1 = Math.max(v1, v)
  }
  const a = (u1 - u0) / 2, b = (v1 - v0) / 2, cu = (u0 + u1) / 2, cv = (v0 + v1) / 2
  const cx = mx + cu * ux - cv * uy, cy = my + cu * uy + cv * ux
  const ring = (ra: number, rb: number): P[] => {
    const o: P[] = []
    for (let i = 0; i <= 72; i++) {
      const t = (i / 72) * 2 * Math.PI, ex = ra * Math.cos(t), ey = rb * Math.sin(t)
      o.push([cx + ex * ux - ey * uy, cy + ex * uy + ey * ux])
    }
    return o
  }
  const r = (a + b) / 2
  return { pts: ring(a, b), circle: ring(r, r) }
}
/** The rectangle closest to four corners: its sides along their mean direction (snapped to the axes), around the
 *  points; a square when its sides are within 10% of each other. */
function rectangleOf(c: P[], l: P[]): P[] {
  // the mean of the four sides' directions, modulo 90° (the angles taken four times, so that 0° and 90° agree)
  let sx = 0, sy = 0
  for (let i = 0; i < 4; i++) {
    const p = c[i], q = c[(i + 1) % 4], a = Math.atan2(q[1] - p[1], q[0] - p[0])
    const w = dist(p, q)
    sx += w * Math.cos(4 * a); sy += w * Math.sin(4 * a)
  }
  const ang = snapAngle(Math.atan2(sy, sx) / 4)
  const ux = Math.cos(ang), uy = Math.sin(ang)
  let u0 = Infinity, u1 = -Infinity, v0 = Infinity, v1 = -Infinity
  for (const [x, y] of l) {
    const u = x * ux + y * uy, v = -x * uy + y * ux
    u0 = Math.min(u0, u); u1 = Math.max(u1, u); v0 = Math.min(v0, v); v1 = Math.max(v1, v)
  }
  const w = u1 - u0, h = v1 - v0
  if (Math.abs(w - h) < 0.1 * Math.max(w, h)) {
    const s = (w + h) / 2, cu = (u0 + u1) / 2, cv = (v0 + v1) / 2
    u0 = cu - s / 2; u1 = cu + s / 2; v0 = cv - s / 2; v1 = cv + s / 2
  }
  const at = (u: number, v: number): P => [u * ux - v * uy, u * uy + v * ux]
  return [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)]
}

/** The clean shape a stroke looks like, or null. */
export function recognize(p: Pts): { kind: ShapeKind; p: Pts } | null {
  const raw = pts(p)
  if (raw.length < 3) return null
  const bb = bbox(raw)
  const size = Math.max(bb.w, bb.h), diag = Math.hypot(bb.w, bb.h)
  if (size < 12) return null
  const l = resample(raw, 64)
  const L = pathLen(l)   // measured on the even points: a hand's tremble does not lengthen it
  const a = l[0], z = l[l.length - 1]
  const chord = dist(a, z)

  // a line: never far from the chord between its ends
  if (chord > 0.85 * L) {
    let dev = 0
    for (const q of l) dev = Math.max(dev, segDist(q, a, z))
    if (dev < Math.max(4, 0.07 * chord)) return { kind: 'line', p: flat([a, z]) }
  }

  // closed: its ends meet
  if (chord < 0.22 * size && L > 1.8 * size) {
    const cands: { kind: ShapeKind; pts: P[]; err: number }[] = []
    const el = ellipseOf(l)
    const eErr = misfit(l, el.pts), cErr = misfit(l, el.circle)
    cands.push(cErr < 1.25 * eErr + 0.004 * diag ? { kind: 'circle', pts: el.circle, err: cErr } : { kind: 'ellipse', pts: el.pts, err: eErr })
    const c = corners(l, 0.07 * diag)
    if (c.length === 3) { const o = outline(c); cands.push({ kind: 'triangle', pts: o, err: misfit(l, o) }) }
    if (c.length === 4) {
      const r = outline(rectangleOf(c, l)), q = outline(c)
      const rErr = misfit(l, r), qErr = misfit(l, q)
      // a rough rectangle is meant as one: a true quadrilateral only when it is clearly not a rectangle
      cands.push(rErr < 2 * qErr + 0.01 * diag ? { kind: 'rectangle', pts: r, err: rErr } : { kind: 'polygon', pts: q, err: qErr })
    }
    cands.sort((x, y) => x.err - y.err)
    const best = cands[0]
    if (best.err < 0.045 * diag) return { kind: best.kind, p: flat(best.pts) }
    return null
  }

  // an arrow: straight to its farthest point (the tip, where the pen first gets there: the head may come back to it),
  // then a short head drawn back from it
  let far = 0
  for (const q of raw) far = Math.max(far, dist(q, raw[0]))
  let t = 0
  while (t < raw.length - 1 && dist(raw[t], raw[0]) < far - Math.max(3, 0.03 * far)) t++
  const tip = raw[t], s0 = raw[0], shaft = dist(s0, tip)
  const head = raw.slice(t)
  if (t > 0 && head.length >= 2 && shaft > 20) {
    let dev = 0
    for (const q of raw.slice(0, t + 1)) dev = Math.max(dev, segDist(q, s0, tip))
    const hl = pathLen(head)
    let reach = 0, back = 0
    for (const q of head) {
      reach = Math.max(reach, dist(q, tip))
      back += (q[0] - tip[0]) * (s0[0] - tip[0]) + (q[1] - tip[1]) * (s0[1] - tip[1])
    }
    if (dev < Math.max(5, 0.08 * shaft) && hl > 0.08 * shaft && hl < 1.3 * shaft && reach < 0.5 * shaft && back > 0) {
      const len = Math.max(8, Math.min(0.35 * shaft, reach * 1.1))
      const ang = Math.atan2(s0[1] - tip[1], s0[0] - tip[0]), spread = (28 * Math.PI) / 180
      const b1: P = [tip[0] + len * Math.cos(ang + spread), tip[1] + len * Math.sin(ang + spread)]
      const b2: P = [tip[0] + len * Math.cos(ang - spread), tip[1] + len * Math.sin(ang - spread)]
      return { kind: 'arrow', p: flat([s0, tip, tip, b1, b1, tip, tip, b2]) }
    }
  }
  return null
}
