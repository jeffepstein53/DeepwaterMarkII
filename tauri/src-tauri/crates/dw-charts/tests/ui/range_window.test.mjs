// Port of tests/charts/core/range_window_tests.cpp: the chart navigator's rules (tauri/ui/pages/charts/navigator.ts,
// the Qt core/RangeWindow): spans, hit testing, the zoom map, gestures, plus a fuzz of random gestures checking the
// invariants (window inside the data, width kept by pans, min width kept by resizes). From tauri/:
//   node --import ./src-tauri/crates/dw-charts/tests/ui/register.mjs --test src-tauri/crates/dw-charts/tests/ui/
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { rangeWindow as nav } from '../../../../../ui/pages/charts/navigator.ts'

const { windowPx, barsFor, clampPan, windowOf, viewOf, hitPart, Gesture } = nav
const near = (a, b, eps, what = '') => assert.ok(Math.abs(a - b) <= eps, `${what} ${a} vs ${b}`)
const nearSpan = (x, y) => Math.abs(x.a - y.a) < 1e-6 && Math.abs(x.b - y.b) < 1e-6
const width = (s) => s.b - s.a
// The Navigator class's own conversions (private there): a chart's logical range is bar indices, spans are bar EDGES.
const fromLogical = (from, to) => ({ a: from - 0.5, b: to + 0.5 })
const domain = (last, rightPad) => (last >= 0 ? { a: -0.5, b: last + 0.5 + rightPad } : { a: 0, b: 0 })
const toPx = (u, full, px) => ((u - full.a) / width(full)) * px
const mapFor = (full, px = 1450, minBars = 5) => ({ px, full, minBars, minPx: nav.MIN_PX, linearPx: nav.LINEAR_PX })
const stopPx = (m) => Math.min(windowPx(m, m.minBars), m.px)
const right = (w) => w.x + w.w

test('navigator: logical range <-> edges and domain (the constants of the Qt widget)', () => {
  assert.equal(nav.MIN_PX, 30)
  assert.equal(nav.LINEAR_PX, 120)
  assert.equal(nav.MIN_BARS, 5)
  const s = fromLogical(10, 19)
  assert.deepEqual(s, { a: 9.5, b: 19.5 })
  assert.equal(width(s), 10) // ten bars
  const d = domain(2999, 9)
  assert.deepEqual(d, { a: -0.5, b: 3008.5 })
  assert.equal(width(domain(-1, 9)), 0)
  // ChartPane's fresh view {n-160, n+8} with n = 3000 ends exactly on the domain's right edge
  assert.equal(fromLogical(3000 - 160, 3000 + 8).b, d.b)
})

test('navigator: clampPan', () => {
  const d = { a: -0.5, b: 99.5 }
  assert.deepEqual(clampPan({ a: -10, b: 10 }, d), { a: -0.5, b: 19.5 })
  assert.deepEqual(clampPan({ a: 95, b: 115 }, d), { a: 79.5, b: 99.5 })
  assert.deepEqual(clampPan({ a: 20, b: 40 }, d), { a: 20, b: 40 })
  assert.deepEqual(clampPan({ a: -50, b: 200 }, d), d)
})

test('navigator: hit testing with an 8 px grip', () => {
  assert.equal(hitPart(400, 600, 395), 'left')
  assert.equal(hitPart(400, 600, 407), 'left')
  assert.equal(hitPart(400, 600, 391), 'outside')
  assert.equal(hitPart(400, 600, 500), 'inside')
  assert.equal(hitPart(400, 600, 593), 'right')
  assert.equal(hitPart(400, 600, 608), 'right')
  assert.equal(hitPart(400, 600, 609), 'outside')
  assert.equal(hitPart(400, 600, 100), 'outside')
  // narrow window (12 px): handles shrink inside, the middle stays grabbable
  assert.equal(hitPart(400, 412, 406), 'inside')
  assert.equal(hitPart(400, 412, 398), 'left')
  assert.equal(hitPart(400, 412, 414), 'right')
})

test('navigator map: 30 px is the deepest zoom, the full width is everything, continuous and invertible between', () => {
  const m = mapFor(3009)
  near(windowPx(m, 5), 30, 1e-9)
  near(barsFor(m, 30), 5, 1e-9)
  near(barsFor(m, 10), 5, 1e-9) // below 30 px: still the deepest zoom
  near(windowPx(m, 2), 30, 1e-9) // a view narrower than that (never from the chart): the stop
  near(windowPx(m, 3009), 1450, 1e-9)
  const lin = (120 * 3009) / 1450 // from here up: the plain map
  near(windowPx(m, lin), 120, 1e-6)
  near(windowPx(m, lin * (1 - 1e-9)), 120, 1e-3) // no jump where the two parts meet
  near(windowPx(m, 1000), (1000 / 3009) * 1450, 1e-9)
  let prev = 0
  for (let b = 5; b <= 3009; b *= 1.07) {
    const w = windowPx(m, b)
    assert.ok(w > prev) // a wider view, a wider window
    prev = w
    near(barsFor(m, w), b, 1e-6 * b, `bars of ${w}`)
  }
})

test('navigator map: a short history is the plain map, the deepest zoom reached before 30 px', () => {
  const m = mapFor(60) // 60 bars in 1450 px: 5 bars are already 121 px
  near(windowPx(m, 5), (5 / 60) * 1450, 1e-9)
  near(stopPx(m), (5 / 60) * 1450, 1e-9)
  near(barsFor(m, 30), 5, 1e-9)
})

test('navigator window: the plain map’s place when wide, placed by the view’s position when narrow, always inside', () => {
  const full = domain(2999, 9)
  const m = mapFor(width(full))
  const wide = { a: 1000, b: 2000 } // 1000 bars: the plain map, exact
  const w1 = windowOf(wide, full, m)
  near(w1.x, toPx(wide.a, full, m.px), 1e-9)
  near(right(w1), toPx(wide.b, full, m.px), 1e-9)
  assert.ok(nearSpan(viewOf(w1.x, w1.w, full, m), wide))
  const first = { a: full.a, b: full.a + 5 } // the first 5 bars: 30 px at the left end
  near(windowOf(first, full, m).x, 0, 1e-9)
  near(windowOf(first, full, m).w, 30, 1e-9)
  near(right(windowOf({ a: full.b - 5, b: full.b }, full, m)), m.px, 1e-9)
  const mid = { a: 1500, b: 1505 }
  const w3 = windowOf(mid, full, m)
  near(w3.w, 30, 1e-9)
  assert.ok(nearSpan(viewOf(w3.x, w3.w, full, m), mid))
  assert.equal(windowOf(full, full, m).x, 0)
  near(windowOf(full, full, m).w, m.px, 1e-9)
})

// the gesture as the widget runs it: press on the handle's pixel, drag until the window is `toWindowPx` wide
function dragHandle(full, m, view, part, toWindowPx) {
  const w = windowOf(view, full, m)
  const g = new Gesture(part, view, full, m, part === 'right' ? right(w) : w.x)
  return g.move(part === 'right' ? w.x + toWindowPx : right(w) - toWindowPx)
}

test('navigator gesture: a handle pulled to 30 px reaches the deepest zoom (5 bars) in one drag, whatever the view before', () => {
  const full = domain(2999, 9)
  const m = mapFor(width(full))
  for (const bars of [3000, 1000, 300, 100, 40, 7]) {
    const view = { a: full.b - 9 - bars, b: full.b - 9 } // the latest bars (a fresh chart's view)
    for (const part of ['right', 'left']) {
      const st = dragHandle(full, m, view, part, 30)
      near(width(st), 5, 1e-6, `${bars} ${part}`)
      near(windowOf(st, full, m).w, 30, 1e-6)
      near(width(dragHandle(full, m, view, part, 5)), 5, 1e-6) // further: stopped at 30 px
    }
    // back out with the left handle to the widget's side: the whole history
    const inn = dragHandle(full, m, view, 'left', 30)
    const wi = windowOf(inn, full, m)
    const out = new Gesture('left', inn, full, m, wi.x).move(-500)
    near(windowOf(out, full, m).x, 0, 1e-6) // the left edge at the widget's side: from the first bar
    near(out.a, full.a, 1e-6)
    assert.ok(width(out) > width(inn))
  }
})

test('navigator gesture: the other edge does not move on screen, the grabbed one follows the pointer, no jump at press', () => {
  const full = domain(2999, 9)
  const m = mapFor(width(full))
  const view = { a: 2500, b: 2560 }
  const w0 = windowOf(view, full, m)
  const g = new Gesture('right', view, full, m, right(w0) + 3) // pressed 3 px right of the edge
  const same = g.move(right(w0) + 3)
  near(same.a, view.a, 1e-6)
  near(same.b, view.b, 1e-6)
  for (const x of [right(w0) - 10, right(w0) + 50, right(w0) + 200, right(w0) + 600]) {
    const w = windowOf(g.move(x + 3), full, m)
    if (x > m.px) continue
    near(w.x, w0.x, 1e-6) // left edge: same pixel
    near(right(w), x, 1e-6) // right edge: under the pointer
  }
})

test('navigator gesture: pan keeps the width and stays inside the data; outside press centres the window there', () => {
  const full = domain(2999, 9)
  const m = mapFor(width(full))
  const view = { a: 1500, b: 1510 }
  const g = new Gesture('inside', view, full, m, 700)
  const far = g.move(-20000) // far to the left
  near(width(far), 10, 1e-9)
  near(far.a, full.a, 1e-9)
  const w0 = windowOf(view, full, m)
  near(windowOf(g.move(740), full, m).x, w0.x + 40, 1e-6) // 40 px right: the window follows the pointer
  const cx = 0.25 * m.px
  const o = new Gesture('outside', view, full, m, cx)
  const wo = windowOf(o.view, full, m)
  near(wo.x + wo.w / 2, cx, 1e-6)
  near(width(o.view), 10, 1e-9)
  assert.equal(o.part, 'inside')
})

// the Qt test's QRandomGenerator(20261120): any seeded generator (only invariants are checked)
function rng(seed) {
  let s = seed >>> 0
  return () => {
    s = (s + 0x6d2b79f5) >>> 0
    let t = s
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

test('navigator gesture: fuzz — view inside the data, window inside the widget and >= the stop, anchored edge fixed', () => {
  const r = rng(20261120)
  const bounded = (n) => Math.floor(r() * n)
  for (let round = 0; round < 300; ++round) {
    const n = 20 + bounded(6000)
    const full = domain(n - 1, bounded(12))
    const m = mapFor(width(full), 400 + bounded(1600))
    const w = Math.max(5, Math.exp(r() * Math.log(width(full))))
    const a = full.a + r() * Math.max(0, width(full) - w)
    const view = { a, b: a + w }
    const w0 = windowOf(view, full, m)
    assert.ok(w0.x >= -1e-6 && right(w0) <= m.px + 1e-6)
    const part = bounded(2) ? 'left' : 'right'
    const g = new Gesture(part, view, full, m, part === 'right' ? right(w0) : w0.x)
    for (let k = 0; k < 20; ++k) {
      const x = -200 + r() * (m.px + 400)
      const st = g.move(x)
      assert.ok(st.a >= full.a - 1e-6 && st.b <= full.b + 1e-6)
      assert.ok(width(st) >= Math.min(5, width(full)) - 1e-6)
      const win = windowOf(st, full, m)
      assert.ok(win.x >= -1e-6 && right(win) <= m.px + 1e-6)
      assert.ok(win.w >= Math.min(stopPx(m), m.px) - 1e-6)
      if (win.w < m.px - 1e-6) near(part === 'right' ? win.x : right(win), part === 'right' ? w0.x : right(w0), 1e-6 * m.px, `round ${round}`) // the whole history: nothing to anchor
    }
  }
})
