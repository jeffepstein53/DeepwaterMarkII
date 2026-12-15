// The custom tab's grid (tauri/ui/widgets/layout.ts): where a widget lands when it is dropped, moved or resized. The
// drops are given as CustomPage.tsx computes them: the pointer in cells (fractional) and the widget's top-left cell. From
// tauri/:
//   node --import ./src-tauri/crates/dw-charts/tests/ui/register.mjs --test src-tauri/crates/dw-charts/tests/ui/
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { registerWidget, GRID_COLS } from '../../../../../ui/widgets/registry.ts'
import { clampTo, drop, resize, remove, share, compact } from '../../../../../ui/widgets/layout.ts'

// sizes and minimums of real widgets (Risk Sentiment, Sessions timeline, Session clock, a Market watch, Session cards)
const T = {
  S: { size: { w: 8, h: 10 }, min: { w: 5, h: 7 } },
  M: { size: { w: 12, h: 18 }, min: { w: 6, h: 10 } },
  L: { size: { w: 18, h: 30 }, min: { w: 10, h: 16 } },
  F: { size: { w: 24, h: 8 }, min: { w: 5, h: 6 } },
}
for (const [id, d] of Object.entries(T)) registerWidget({ id: `t/${id}`, category: 'test', title: id, description: '', ...d, load: async () => ({ default: () => null }) })
const W = (uid, t, x, y, w = T[t].size.w, h = T[t].size.h) => ({ uid, type: `t/${t}`, x, y, w, h })
const ghost = (t) => W('__ghost', t, 0, 0)
const by = (l, uid) => l.find((p) => p.uid === uid)
/** A new widget from the panel: its top-left cell at the pointer (CustomPage's carry). */
const fromPanel = (items, t, px, py) => drop(items, ghost(t), px, py, { x: Math.floor(px), y: Math.floor(py) }).layout
/** A widget moved by (dx, dy) cells from a grab point (gx, gy), in cells, inside it (CustomPage's grab). */
const moved = (items, uid, gx, gy, dx, dy) => { const p = by(items, uid); return drop(items, p, gx + dx, gy + dy, { x: p.x + Math.round(dx), y: p.y + Math.round(dy) }).layout }

function check(l, what = '') {
  for (const a of l) {
    const m = T[a.type.slice(2)].min
    assert.ok(a.x >= 0 && a.y >= 0 && a.x + a.w <= GRID_COLS, `${what} ${a.uid} inside the grid`)
    assert.ok(a.w >= m.w && a.h >= m.h, `${what} ${a.uid} keeps its minimum size`)
    for (const b of l) if (a !== b) assert.ok(!(a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h), `${what} ${a.uid} and ${b.uid} overlap`)
  }
  assert.deepEqual(compact(l).map((p) => p.y).sort(), l.map((p) => p.y).sort(), `${what} nothing can rise`)
}
const besideRight = (l, a, b) => { const A = by(l, a), B = by(l, b); return A.y === B.y && A.x === B.x + B.w }

test('share: as even as the minimum widths allow', () => {
  assert.deepEqual(share(24, [5, 5, 5]), [8, 8, 8])
  assert.deepEqual(share(25, [5, 5, 5]), [9, 8, 8])
  assert.deepEqual(share(24, [14, 5]), [14, 10])
  assert.deepEqual(share(24, [10, 10, 4]), [10, 10, 4])
  assert.equal(share(24, [10, 10, 5]), null)
  assert.equal(share(20, [10, 11]), null)
})

test('a widget dropped right of a small one, the pointer on its edge or just past it: side by side, the small one untouched', () => {
  // the old code split B (8 wide) in two, failed on its minimum width and put the new widget over B, pushing B down
  const items = [W('B', 'S', 0, 0)]
  for (const px of [7.4, 7.9, 8.1, 8.6, 12]) for (const t of ['S', 'M', 'L']) {
    const l = fromPanel(items, t, px, 3)
    check(l, `${t} at ${px}`)
    assert.ok(besideRight(l, '__ghost', 'B'), `${t} at ${px}: beside`)
    assert.deepEqual(by(l, 'B'), items[0], `${t} at ${px}: B untouched`)
  }
})

test('a free span too narrow for the widget: docked beside its neighbour (which narrows), never over it', () => {
  // B 18 wide leaves 6 free columns, an L needs 10: B shares the row (the old code moved the new widget over B and B went down)
  const items = [W('B', 'L', 0, 0)]
  for (const px of [17.5, 18.5, 22, 23.9]) {
    const l = fromPanel(items, 'L', px, 10)
    check(l)
    assert.ok(besideRight(l, '__ghost', 'B'), `at ${px}`)
    assert.equal(by(l, 'B').y, 0)
    assert.equal(by(l, 'B').w + by(l, '__ghost').w, GRID_COLS)
  }
})

test('a widget moved by its middle so that its box overlaps the neighbour while the pointer is past it: side by side', () => {
  // the pointer picks the place, not the top-left corner (the old code put A over B when its corner was on B)
  for (const [bt, at] of [['S', 'S'], ['M', 'M'], ['S', 'M'], ['M', 'L']]) {
    const B = W('B', bt, 0, 0), A = W('A', at, 0, T[bt].size.h)
    const items = [B, A]
    const gx = A.w / 2, gy = A.y + A.h / 2
    for (const off of [-0.8, -0.3, 0, 0.4]) {
      const l = moved(items, 'A', gx, gy, B.w + off, -A.y)
      check(l, `${at} beside ${bt} ${off}`)
      assert.ok(besideRight(l, 'A', 'B'), `${at} beside ${bt} ${off}`)
      assert.equal(by(l, 'B').y, 0)
    }
  }
})

test('a widget picked up by its middle and moved a little over its own place stays where it is', () => {
  // the old code hit-tested the layout without it, closed up: the widget under it had risen into its place, and a
  // move of one row swapped them, of one column put them side by side
  const items = [W('A', 'F', 0, 0, 24, 10), W('C', 'F', 0, 10, 24, 10)]
  for (const [dx, dy] of [[0, 0.6], [0, -0.6], [0.7, 0], [-0.7, 1.2], [3, 2]]) assert.deepEqual(moved(items, 'A', 12, 5, dx, dy), items, `${dx},${dy}`)
  // alone in its row, it moves by whole cells where there is room
  const one = [W('A', 'S', 0, 0), W('C', 'F', 0, 10, 24, 10)]
  assert.deepEqual(by(moved(one, 'A', 4, 5, 3, 0), 'A'), { ...one[0], x: 3 })
})

test('swap and rows: on a widget, the nearest edge; a full row shares its width; no room at all, under it', () => {
  const pair = [W('B', 'M', 0, 0), W('A', 'M', 12, 0)]
  const swapped = moved(pair, 'A', 18, 9, -15, 0)
  check(swapped)
  assert.ok(besideRight(swapped, 'B', 'A'))
  assert.equal(by(swapped, 'A').x, 0)
  // a third one docked on the right edge of a full row of two: three columns of 8
  const row = fromPanel(pair, 'S', 23.5, 9)
  check(row)
  assert.deepEqual(row.filter((p) => p.y === 0).map((p) => [p.uid, p.x, p.w]).sort((a, b) => a[1] - b[1]), [['B', 0, 8], ['A', 8, 8], ['__ghost', 16, 8]])
  // two widgets of minimum 10 and a third of minimum 10 cannot share 24 columns: under the row, as wide as it
  const big = [W('B', 'L', 0, 0, 12), W('A', 'L', 12, 0, 12)]
  const under = fromPanel(big, 'L', 23.5, 15)
  check(under)
  assert.deepEqual([by(under, 'B').y, by(under, 'A').y, by(under, '__ghost').y, by(under, '__ghost').w], [0, 0, 30, 24])
  // on the bottom edge: a new row under it
  const below = fromPanel(pair, 'S', 6, 17)
  check(below)
  assert.equal(by(below, '__ghost').y, 18)
})

test('resizing into a neighbour stops at its minimum width: it is never pushed under', () => {
  const items = [W('B', 'M', 0, 0), W('A', 'M', 12, 0)]
  const l = resize(items, items[0], { ...items[0], w: 22 })
  check(l)
  assert.deepEqual([by(l, 'B').w, by(l, 'A').x, by(l, 'A').w, by(l, 'A').y], [18, 18, 6, 0])
  // a free gap before a neighbour that cannot shrink: up to it
  const gap = [W('B', 'S', 0, 0), W('A', 'S', 14, 0, 10)]
  const g = resize(gap, gap[0], { ...gap[0], w: 20 })
  assert.deepEqual([by(g, 'B').w, by(g, 'A').x, by(g, 'A').w], [19, 19, 5])
})

test('removing a widget widens its left neighbour into its place; a moved one leaves its place the same way', () => {
  const items = [W('B', 'S', 0, 0), W('A', 'S', 8, 0), W('C', 'F', 0, 10, 24, 10)]
  assert.deepEqual(by(remove(items, 'A'), 'B'), { ...items[0], w: 16 })
  const l = moved(items, 'A', 12, 5, 0, 14)   // A dropped on C's bottom edge
  check(l)
  assert.deepEqual([by(l, 'B').w, by(l, 'A').y], [16, 20])
})

test('fuzz: any drop, move or resize keeps the grid valid (no overlap, inside, minimum sizes, nothing can rise)', () => {
  let seed = 7
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648)
  const kinds = Object.keys(T)
  for (let run = 0; run < 60; run++) {
    let l = []
    for (let step = 0; step < 40; step++) {
      const r = rnd()
      if (r < 0.45 || l.length < 2) {
        const t = kinds[Math.floor(rnd() * kinds.length)]
        const px = rnd() * GRID_COLS, py = rnd() * 60
        l = drop(l, W(`w${run}-${step}`, t, 0, 0), px, py, { x: Math.floor(px), y: Math.floor(py) }).layout
      } else if (r < 0.8) {
        const p = l[Math.floor(rnd() * l.length)]
        const gx = p.x + rnd() * p.w, gy = p.y + rnd() * p.h
        l = moved(l, p.uid, gx, gy, (rnd() - 0.5) * 30, (rnd() - 0.5) * 40)
      } else if (r < 0.92) {
        const p = l[Math.floor(rnd() * l.length)]
        // as CustomPage asks it: the corner moved by whole cells, the size within the grid and above the minimum
        l = resize(l, p, clampTo({ ...p, w: p.w + Math.round((rnd() - 0.5) * 12), h: p.h + Math.round((rnd() - 0.5) * 10) }))
      } else l = remove(l, l[Math.floor(rnd() * l.length)].uid)
      check(l, `run ${run} step ${step}`)
    }
  }
})
