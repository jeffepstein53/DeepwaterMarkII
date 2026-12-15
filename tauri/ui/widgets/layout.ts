// The custom tab's grid (CustomPage.tsx): where widgets go when one is placed, moved, resized or removed.
// Everything is decided on the layout as it stood when the drag began, without the widget carried: the widgets the
// pointer passes over are those the user saw (nothing that reflows under the pointer in the live preview), and the
// widget's own former place counts as free.
// A widget dropped on another one docks to the edge of it nearest the pointer (as editor groups, Golden Layout or
// Notion's columns do):
// - its left or right edge: beside it, in its rows. Into the free columns on that side when they are wide enough for the
//   widget; else one more column in its row (the widgets side by side with the same top), the row's width and the free
//   columns at its ends shared out as evenly as their minimum widths allow; else, with no room at all, under that row;
// - its top or bottom edge: a new row above or under that row, as wide as it.
// Dropped on an empty space, the empty spaces adjust by themselves:
// - a widget placed beside others takes the free span of its row around the pointer (from its left neighbour to its
//   right one, or the grid's edge) and its neighbour's height, so two widgets side by side split the width with no
//   hole; a span too narrow for it docks it to the nearer neighbour instead (never over it); under a widget with
//   nothing beside, it takes that widget's width;
// - a widget dropped over its own former place moves by whole cells where there is room, else stays;
// - resizing moves the shared edge: the widgets on the other side of it shrink or grow with it (those beside it keep
//   their height: one grows taller alone); the edge stops where a widget beside it can shrink no more;
// - a widget removed, or moved away, leaves its place to its neighbours (those on its left widen, else those on its
//   right);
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
const covers = (o: Placed, x: number, y: number) => o.x <= x && x < o.x + o.w && o.y <= y && y < o.y + o.h
/** Whether `o` shares at least one row with `p`. */
const sameRows = (o: Placed, p: Placed) => o.y < p.y + p.h && p.y < o.y + o.h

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

/** The free columns beside `w` on its `side`, in its rows: from its edge to the next widget there or the grid's edge. */
function room(others: Placed[], w: Placed, side: 'left' | 'right'): { x: number; w: number } {
  const near = others.filter((o) => o.uid !== w.uid && sameRows(o, w))
  if (side === 'right') {
    const x = w.x + w.w
    return { x, w: near.filter((o) => o.x >= x).reduce((m, o) => Math.min(m, o.x), GRID_COLS) - x }
  }
  const x = near.filter((o) => o.x + o.w <= w.x).reduce((m, o) => Math.max(m, o.x + o.w), 0)
  return { x, w: w.x - x }
}

/** `total` columns shared out between widgets of minimum widths `mins`, as evenly as those allow (null: not enough). */
export function share(total: number, mins: number[]): number[] | null {
  if (mins.reduce((s, m) => s + m, 0) > total) return null
  const fixed = mins.map(() => false)
  for (;;) {
    const open = fixed.filter((f) => !f).length
    const rest = total - mins.reduce((s, m, i) => s + (fixed[i] ? m : 0), 0)
    let extra = rest % open
    const w = mins.map((m, i) => (fixed[i] ? m : Math.floor(rest / open) + (extra-- > 0 ? 1 : 0)))
    // the widgets an even share leaves under their minimum keep their minimum; the others share what is left
    const low = w.map((x, i) => !fixed[i] && x < mins[i])
    if (!low.some(Boolean)) return w
    low.forEach((l, i) => { if (l) fixed[i] = true })
  }
}

/** The free span of the grid around the free cell `at`: the row it rises to (nothing stays under an empty space), and
 *  the nearest widgets on its left and right in that row. */
function gapAt(others: Placed[], at: { x: number; y: number }) {
  let y = at.y
  while (y > 0 && !others.some((o) => covers(o, at.x, y - 1))) y--
  const row = others.filter((o) => o.y <= y && y < o.y + o.h)
  const L = row.filter((o) => o.x + o.w <= at.x).sort((a, b) => b.x + b.w - (a.x + a.w))[0]
  const R = row.filter((o) => o.x > at.x).sort((a, b) => a.x - b.x)[0]
  return { y, L, R, x: L ? L.x + L.w : 0, w: (R ? R.x : GRID_COLS) - (L ? L.x + L.w : 0) }
}

/** `p` (its size, its top-left cell where it is dropped) fitted to the place, the free cell `at` (default its top-left)
 *  picking the free space: beside other widgets it takes its row's free span around `at` and its neighbour's top and
 *  height; under a widget with nothing beside, that widget's width; in an empty row, its own place in that row (the
 *  widgets under it go down). On a widget it is left as it is; null when the free span beside is too narrow for it. */
export function fit(others: Placed[], p: Placed, at = { x: p.x, y: p.y }): Placed | null {
  if (others.some((o) => covers(o, at.x, at.y))) return p
  const { y, L, R, x, w } = gapAt(others, at)
  if (!L && !R) {
    // under a widget: as wide as it
    const U = others.find((o) => o.y + o.h === y && o.x <= at.x && at.x < o.x + o.w)
    const q = U ? { ...p, x: U.x, w: U.w, y } : null
    if (q && fits(q)) return q
    // its top in that row (on the pointer's cell; from its own top-left only where that is free: it rises later)
    const r = { ...p, y }
    return free(r, others) || at.x !== p.x || at.y !== p.y ? r : p
  }
  if (w < minOf(p).w) return null
  const n = L ?? R!
  for (const q of [{ ...p, x, w, y: n.y, h: n.h }, { ...p, x, w, y }]) {
    if (!fits(q)) continue
    if (free(q, others)) return q
    // something under it within its height: as tall as the free space there
    const below = others.filter((o) => o.x < q.x + q.w && q.x < o.x + o.w && o.y >= q.y).reduce((m, o) => Math.min(m, o.y), Infinity)
    const r = { ...q, h: Math.min(q.h, below - q.y) }
    if (fits(r) && free(r, others)) return r
  }
  // its own height in that span: what is under it there goes down
  return { ...p, x, w, y }
}

/** The layout with `p` dropped at `at` (its top-left cell; a new widget or a moved one). */
export function place(items: Placed[], p: Placed): Placed[] {
  const others = items.filter((it) => it.uid !== p.uid)
  const q0 = clampTo(p)
  const q = fit(others, q0) ?? q0
  return tidy([...others, q], q.uid)
}

export type Edge = 'left' | 'right' | 'top' | 'bottom'

/** The widgets side by side with `w`, touching, with the same top (its row), left to right. */
function runOf(others: Placed[], w: Placed): Placed[] {
  const run = [w]
  for (let o: Placed | undefined; (o = others.find((x) => x.y === w.y && x.x + x.w === run[0].x));) run.unshift(o)
  for (let o: Placed | undefined; (o = others.find((x) => x.y === w.y && x.x === run[run.length - 1].x + run[run.length - 1].w));) run.push(o)
  return run
}

/** `p` docked to the `edge` of `w`: the widgets to place (p and those of w's row that change). */
function dock(others: Placed[], w: Placed, p: Placed, edge: Edge): Placed[] {
  const q0 = clampTo(p), m = minOf(q0)
  const run = runOf(others, w)
  const x0 = run[0].x, x1 = run[run.length - 1].x + run[run.length - 1].w
  if (edge === 'left' || edge === 'right') {
    // the free columns on that side, when wide enough: there, as tall as w (its own height if w is too short for it)
    const r = room(others, w, edge)
    if (r.w >= m.w) return [{ ...q0, x: r.x, w: r.w, y: w.y, h: w.h >= m.h ? w.h : q0.h }]
    // else one more column in w's row: its width and the free columns at its ends shared out
    const a = room(others, run[0], 'left'), b = room(others, run[run.length - 1], 'right')
    const i = run.indexOf(w) + (edge === 'right' ? 1 : 0)
    const line: Placed[] = [...run.slice(0, i), { ...q0, y: w.y, h: w.h >= m.h ? w.h : q0.h }, ...run.slice(i)]
    const widths = share(x1 + b.w - a.x, line.map((o) => minOf(o).w))
    if (widths) {
      let x = a.x
      return line.map((o, k) => { const r = { ...o, x, w: widths[k] }; x += widths[k]; return r })
    }
    // no room beside at all: under that row
    edge = 'bottom'
  }
  const bottom = run.reduce((v, o) => Math.max(v, o.y + o.h), 0)
  const y = edge === 'top' ? w.y : bottom
  const q = { ...q0, x: x0, w: x1 - x0, y }
  return [fits(q) ? q : { ...q0, x: Math.min(x0, GRID_COLS - q0.w), y }]
}

/** The layout with `p` (a new widget, or one moved: its uid in `items`) dropped with the pointer at (px, py), in
 *  cells (fractional), and its top-left cell at `at`; and the edge it docked to, if it was dropped on a widget. */
export function drop(items: Placed[], p: Placed, px: number, py: number, at: { x: number; y: number }): { layout: Placed[]; edge: Edge | null } {
  const old = items.find((it) => it.uid === p.uid)
  // the layout as the user saw it, without the widget carried (its place free)
  const rest = items.filter((it) => it.uid !== p.uid)
  px = Math.max(0, Math.min(GRID_COLS - 1e-6, px)); py = Math.max(0, py)
  const c = { x: Math.floor(px), y: Math.floor(py) }
  const done = (placed: Placed[], edge: Edge | null) => {
    const ids = new Set(placed.map((o) => o.uid))
    // the new rows first: what they land on goes down; the place a moved widget left goes to its neighbours
    let out = settle([...placed, ...rest.filter((o) => !ids.has(o.uid))], p.uid)
    if (old) out = fillGap(out, old)
    return { layout: compact(out), edge }
  }
  // over its own former place: moved by whole cells where that is free, else left as it is
  if (old && covers(old, c.x, c.y)) {
    const q = clampTo({ ...old, x: at.x, y: at.y })
    return free(q, rest) ? done([q], null) : { layout: items, edge: null }
  }
  const W = rest.find((o) => covers(o, c.x, c.y))
  if (!W) {
    const q0 = clampTo({ ...p, x: at.x, y: at.y })
    const q = fit(rest, q0, c)
    if (q) return done([q], null)
    // a free span too narrow for it: docked beside the nearer of its two neighbours
    const { L, R } = gapAt(rest, c)
    const toL = !!L && (!R || px - (L.x + L.w) <= R.x - px)
    const e: Edge = toL ? 'right' : 'left'
    return done(dock(rest, toL ? L! : R!, p, e), e)
  }
  const u = (px - W.x) / W.w, v = (py - W.y) / W.h
  const edge = ([['left', u], ['right', 1 - u], ['top', v], ['bottom', 1 - v]] as [Edge, number][]).sort((a, b) => a[1] - b[1])[0][0]
  return done(dock(rest, W, p, edge), edge)
}

/** The layout with `p` resized to `next` (its bottom-right corner dragged): the widgets across the edges it moved
 *  (on its right, under it) follow them, when they keep their minimum size and land on nothing; the others go down.
 *  The widgets beside it keep their height; its right edge pushes the left edge of those it reaches, and stops where
 *  one of them can shrink no more (none goes under it). */
export function resize(items: Placed[], p: Placed, next: Placed): Placed[] {
  const right = p.x + p.w, bottom = p.y + p.h
  const rows = (o: Placed) => o.y < bottom && p.y < o.y + o.h
  const cols = (o: Placed) => o.x < right && p.x < o.x + o.w
  const beside = items.filter((o) => o.uid !== p.uid && rows(o) && o.x >= right)
  const limit = beside.reduce((m, o) => Math.min(m, o.x + o.w - minOf(o).w), GRID_COLS)
  if (next.x + next.w > limit) next = { ...next, w: Math.max(minOf(next).w, Math.max(right, limit) - next.x) }
  let out = items.map((it) => (it.uid === p.uid ? next : it))
  const change = (uid: string, f: (o: Placed) => Placed) => {
    const o = out.find((it) => it.uid === uid)
    if (!o) return
    const q = f(o)
    if (fits(q) && free(q, out)) out = out.map((it) => (it.uid === uid ? q : it))
  }
  const dR = next.x + next.w - right, dB = next.y + next.h - bottom
  if (dR > 0) {
    // widened: the widgets it reaches on its right lose what it covers of them
    const r = right + dR
    for (const o of beside) if (o.x < r) change(o.uid, (q) => ({ ...q, x: r, w: q.x + q.w - r }))
  } else if (dR < 0) {
    // narrowed: those touching it widen into the columns it left
    for (const o of beside) if (o.x === right) change(o.uid, (q) => ({ ...q, x: q.x + dR, w: q.w - dR }))
  }
  if (dB) {
    const under = items.filter((o) => o.uid !== p.uid && o.y === bottom && cols(o))
    for (const o of under) change(o.uid, (q) => ({ ...q, y: q.y + dB, h: q.h - dB }))
  }
  return tidy(out, p.uid)
}

/** `out` with the place `r` left (a widget removed or moved away) given to its neighbours: those on its left (within
 *  its rows) widen into it, else those on its right; only into cells still free. */
function fillGap(items: Placed[], r: Placed): Placed[] {
  let out = items
  const within = (o: Placed) => o.uid !== r.uid && o.y >= r.y && o.y + o.h <= r.y + r.h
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
  return out
}

/** The layout without `uid`: its neighbours on its left (within its rows) widen into its place, else those on its
 *  right; what was under it rises. */
export function remove(items: Placed[], uid: string): Placed[] {
  const r = items.find((it) => it.uid === uid)
  const out = items.filter((it) => it.uid !== uid)
  return r ? compact(fillGap(out, r)) : out
}

/** The first place (top to bottom, left to right) where a w × h widget fits. */
export function freeSpot(items: Placed[], w: number, h: number): { x: number; y: number } {
  const bottom = items.reduce((m, it) => Math.max(m, it.y + it.h), 0)
  for (let y = 0; y <= bottom; y++) for (let x = 0; x + w <= GRID_COLS; x++) {
    if (free({ uid: '', type: '', x, y, w, h }, items)) return { x, y }
  }
  return { x: 0, y: bottom }
}
