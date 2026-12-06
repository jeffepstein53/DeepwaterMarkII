// The custom tab's grid (CustomPage.tsx): where widgets go when one is placed, moved, resized or removed.
// A widget dropped on another one docks to the edge of it nearest the pointer (as editor groups, Golden Layout or
// Notion's columns do):
// - its left or right edge: one more column in its row (the widgets side by side with the same top), the row's width
//   shared out evenly (when each keeps its minimum width; else that widget alone is split in two);
// - its top or bottom edge: a new row above or under that row, as wide as it.
// Dropped on an empty space, the empty spaces adjust by themselves:
// - a widget placed beside others takes the free span of its row (from its left neighbour to its right one, or the
//   grid's edge) and its neighbour's height, so two widgets side by side split the width with no hole; under a
//   widget with nothing beside, it takes that widget's width;
// - resizing moves the shared edge: the widgets on the other side of it shrink or grow with it (those beside it keep
//   their height: one grows taller alone);
// - a widget removed leaves its place to its neighbours (those on its left widen, else those on its right);
// - everything rises as far as free space allows (no vertical hole), the widgets a moved one lands on go down.
import { GRID_COLS, widgetDef } from './registry'
import type { Placed } from '../shell/customtabs'

export const overlap = (a: Placed, b: Placed) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
const minOf = (p: Placed) => {
  const d = widgetDef(p.type)
  return { w: d?.min.w ?? 2, h: d?.min.h ?? 2 }
}
/** Within the grid and at least its widget's minimum size. */
export function clampTo(p: Placed): Placed {
  const m = minOf(p)
  const w = Math.max(m.w, Math.min(GRID_COLS, p.w)), h = Math.max(m.h, Math.min(200, p.h))
  return { ...p, w, h, x: Math.max(0, Math.min(GRID_COLS - w, p.x)), y: Math.max(0, p.y) }
}
const fits = (p: Placed) => { const m = minOf(p); return p.w >= m.w && p.h >= m.h && p.x >= 0 && p.x + p.w <= GRID_COLS && p.y >= 0 }
const free = (p: Placed, others: Placed[]) => !others.some((o) => o.uid !== p.uid && overlap(p, o))

/** `moved` keeps its place, the widgets it lands on go down under what is above them. */
function settle(items: Placed[], moved?: string): Placed[] {
  const order = [...items].sort((a, b) => (a.uid === moved ? -1 : b.uid === moved ? 1 : a.y - b.y || a.x - b.x))
  const out: Placed[] = []
  for (const it of order) {
    let p = it, hit: Placed | undefined
    while ((hit = out.find((o) => overlap(p, o)))) p = { ...p, y: hit.y + hit.h }
    out.push(p)
  }
  return out
}
/** Every widget rises as far as free space allows, top to bottom. */
export function compact(items: Placed[]): Placed[] {
  const out: Placed[] = []
  for (const it of [...items].sort((a, b) => a.y - b.y || a.x - b.x)) {
    const p = { ...it }
    while (p.y > 0 && free({ ...p, y: p.y - 1 }, out)) p.y--
    out.push(p)
  }
  return out
}
const tidy = (items: Placed[], moved?: string) => compact(settle(items, moved))

/** `p` (its size, its top-left cell where it is dropped) fitted to the place: on a free cell beside other widgets it
 *  takes its row's free span and its neighbour's top and height; on another widget, or on an empty row, it is left
 *  as it is (the widgets under it go down). */
export function fit(others: Placed[], p: Placed): Placed {
  const cell = (x: number, y: number) => others.some((o) => o.x <= x && x < o.x + o.w && o.y <= y && y < o.y + o.h)
  if (cell(p.x, p.y)) return p
  // the row it will rise to (nothing stays under an empty space)
  let y = p.y
  while (y > 0 && !cell(p.x, y - 1)) y--
  const row = others.filter((o) => o.y <= y && y < o.y + o.h)
  const L = row.filter((o) => o.x + o.w <= p.x).sort((a, b) => b.x + b.w - (a.x + a.w))[0]
  const R = row.filter((o) => o.x > p.x).sort((a, b) => a.x - b.x)[0]
  if (!L && !R) {
    // under a widget: as wide as it
    const U = others.find((o) => o.y + o.h === y && o.x <= p.x && p.x < o.x + o.w)
    const q = U ? { ...p, x: U.x, w: U.w, y } : null
    return q && fits(q) && free(q, others) ? q : p
  }
  const x = L ? L.x + L.w : 0, w = (R ? R.x : GRID_COLS) - x
  const n = L ?? R!
  for (const q of [{ ...p, x, w, y: n.y, h: n.h }, { ...p, x, w, y }]) {
    if (!fits(q)) continue
    if (free(q, others)) return q
    // something under it within its height: as tall as the free space there
    const below = others.filter((o) => o.x < q.x + q.w && q.x < o.x + o.w && o.y >= q.y).reduce((m, o) => Math.min(m, o.y), Infinity)
    const r = { ...q, h: Math.min(q.h, below - q.y) }
    if (fits(r) && free(r, others)) return r
  }
  return p
}

/** The layout with `p` dropped at `at` (its top-left cell; a new widget or a moved one). */
export function place(items: Placed[], p: Placed): Placed[] {
  const others = items.filter((it) => it.uid !== p.uid)
  const q = fit(others, clampTo(p))
  return tidy([...others, q], q.uid)
}

export type Edge = 'left' | 'right' | 'top' | 'bottom'
/** The layout with `p` (a new widget, or one moved: its uid in `items`) dropped with the pointer at (px, py), in
 *  cells (fractional), and its top-left cell at `at`; and the edge it docked to, if it was dropped on a widget. */
export function drop(items: Placed[], p: Placed, px: number, py: number, at: { x: number; y: number }): { layout: Placed[]; edge: Edge | null } {
  // a moved widget first leaves its place (its neighbours close the gap)
  const others = items.some((it) => it.uid === p.uid) ? remove(items, p.uid) : items
  const W = others.find((o) => px >= o.x && px < o.x + o.w && py >= o.y && py < o.y + o.h)
  if (!W) {
    const q = fit(others, clampTo({ ...p, x: at.x, y: at.y }))
    return { layout: tidy([...others, q], q.uid), edge: null }
  }
  const u = (px - W.x) / W.w, v = (py - W.y) / W.h
  const edge = ([['left', u], ['right', 1 - u], ['top', v], ['bottom', 1 - v]] as [Edge, number][]).sort((a, b) => a[1] - b[1])[0][0]
  // its row: the widgets side by side with it, touching, with the same top
  const run = [W]
  for (let o: Placed | undefined; (o = others.find((x) => x.y === W.y && x.x + x.w === run[0].x));) run.unshift(o)
  for (let o: Placed | undefined; (o = others.find((x) => x.y === W.y && x.x === run[run.length - 1].x + run[run.length - 1].w));) run.push(o)
  const x0 = run[0].x, x1 = run[run.length - 1].x + run[run.length - 1].w
  const q0 = clampTo(p)
  let placed: Placed[] | null = null
  if (edge === 'left' || edge === 'right') {
    const i = run.indexOf(W) + (edge === 'right' ? 1 : 0)
    const n = run.length + 1, total = x1 - x0
    const line: Placed[] = [...run.slice(0, i), { ...q0, y: W.y, h: W.h }, ...run.slice(i)]
    let x = x0
    const even = line.map((o, k) => { const w = Math.floor(total / n) + (k < total % n ? 1 : 0); const r = { ...o, x, w }; x += w; return r })
    if (even.every(fits)) placed = even
    else {
      // that widget alone split in two
      const a = Math.ceil(W.w / 2), b = W.w - a
      const w2 = edge === 'left' ? [{ ...q0, x: W.x, y: W.y, w: b, h: W.h }, { ...W, x: W.x + b, w: a }] : [{ ...W, w: a }, { ...q0, x: W.x + a, y: W.y, w: b, h: W.h }]
      if (w2.every(fits)) placed = w2
    }
  } else {
    const bottom = run.reduce((m, o) => Math.max(m, o.y + o.h), 0)
    const q = { ...q0, x: x0, w: x1 - x0, y: edge === 'top' ? W.y : bottom }
    if (fits(q)) placed = [q]
  }
  if (!placed) return { layout: place(others, { ...p, x: at.x, y: at.y }), edge: null }
  const ids = new Set(placed.map((o) => o.uid))
  // the new rows go first: what they land on goes down
  return { layout: compact(settle([...placed, ...others.filter((o) => !ids.has(o.uid))], p.uid)), edge }
}

/** The layout with `p` resized to `next` (its bottom-right corner dragged): the widgets across the edges it moved
 *  (on its right, under it) follow them, when they keep their minimum size and land on nothing; the others go down.
 *  The widgets beside it keep their height. */
export function resize(items: Placed[], p: Placed, next: Placed): Placed[] {
  let out = items.map((it) => (it.uid === p.uid ? next : it))
  const change = (uid: string, f: (o: Placed) => Placed) => {
    const o = out.find((it) => it.uid === uid)
    if (!o) return
    const q = f(o)
    if (fits(q) && free(q, out)) out = out.map((it) => (it.uid === uid ? q : it))
  }
  const right = p.x + p.w, bottom = p.y + p.h
  const dR = next.x + next.w - right, dB = next.y + next.h - bottom
  const rows = (o: Placed) => o.y < bottom && p.y < o.y + o.h
  const cols = (o: Placed) => o.x < right && p.x < o.x + o.w
  if (dR) {
    // shrinking first frees the cells the others grow into
    const across = items.filter((o) => o.uid !== p.uid && o.x === right && rows(o))
    for (const o of across) change(o.uid, (q) => ({ ...q, x: q.x + dR, w: q.w - dR }))
  }
  if (dB) {
    const under = items.filter((o) => o.uid !== p.uid && o.y === bottom && cols(o))
    for (const o of under) change(o.uid, (q) => ({ ...q, y: q.y + dB, h: q.h - dB }))
  }
  return tidy(out, p.uid)
}

/** The layout without `uid`: its neighbours on its left (within its rows) widen into its place, else those on its
 *  right; what was under it rises. */
export function remove(items: Placed[], uid: string): Placed[] {
  const r = items.find((it) => it.uid === uid)
  let out = items.filter((it) => it.uid !== uid)
  if (!r) return out
  const within = (o: Placed) => o.y >= r.y && o.y + o.h <= r.y + r.h
  const grow = (list: Placed[], f: (o: Placed) => Placed) => {
    let n = 0
    for (const o of list) {
      const q = f(o)
      if (free(q, out)) { out = out.map((it) => (it.uid === o.uid ? q : it)); n++ }
    }
    return n
  }
  if (!grow(out.filter((o) => o.x + o.w === r.x && within(o)), (o) => ({ ...o, w: o.w + r.w })))
    grow(out.filter((o) => o.x === r.x + r.w && within(o)), (o) => ({ ...o, x: r.x, w: o.w + r.w }))
  return compact(out)
}

/** The first place (top to bottom, left to right) where a w × h widget fits. */
export function freeSpot(items: Placed[], w: number, h: number): { x: number; y: number } {
  const bottom = items.reduce((m, it) => Math.max(m, it.y + it.h), 0)
  for (let y = 0; y <= bottom; y++) for (let x = 0; x + w <= GRID_COLS; x++) {
    if (free({ uid: '', type: '', x, y, w, h }, items)) return { x, y }
  }
  return { x: 0, y: bottom }
}
