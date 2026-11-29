// Finger input (the Qt app's ui::touch, src/ui/Touch.cpp, and the QScroller TouchGesture of its painted lists).
//
// Qt on iOS turns a finger into mouse events (press, move, release) for every widget, gives each scroll area a kinetic
// QScroller (no rubber band past the ends), holds back a press inside a finger-scrolled area until the finger lifts
// without moving (a tap), and lets a few painted lists scroll by finger themselves. A webview does none of that for a
// <canvas>: a finger drag on it produces no mousemove at all (WKWebView, Android WebView, WebView2), only a tap is turned
// into mouse events. This module gives the painted widgets the Qt behaviour, with Pointer Events (pointerType "touch"):
//
//   fingerMouse(el, { pan })   the finger is a mouse on `el` (globe rotation, crosshairs, timelines, 3D views): press,
//                              moves with the button down, release, click, double-tap = double-click (+ pinch = wheel
//                              notches with { pinch: true }). pan 'auto': inside a scrolled page the finger scrolls the
//                              page (native) and a tap is replayed as a click, as Qt's Taps filter; outside, it drags.
//                              pan 'x' / 'y': the webview keeps that pan for the page, the other direction is the mouse's.
//   fingerScroll(el, sc)       a painted list scrolled by finger (QScroller): kinetic, clamped at both ends (Qt's
//                              OvershootAlwaysOff), a tap still opens the row, a finger landing on a gliding list stops it
//                              and presses nothing. With DW_TOUCH_SIM=1 the mouse's left button drags it the same way.
//   fingerDragDrop(root)       HTML drag and drop by finger: a finger held on a [draggable] element picks it up and the
//                              page's dragstart / dragover / drop handlers run (the AI cubes' models on a phone).
//   useFinger / useFingerMouse / useFingerScroll / useFingerDragDrop   the same for a React ref.
//   touchEnabled()             the Qt ui::touch::enabled(): iOS / Android builds, or DW_TOUCH_SIM=1 (a Mac or PC trying the
//                              phone layout with --size 430x932: the left button drags every scroll area, as Qt's
//                              LeftMouseButtonGesture).
//   installTouch()             once, by the shell: drops the webview's own mouse events that follow a handled touch,
//                              DW_TOUCH_SIM's mouse drags of the DOM scroll areas, no rubber band nor tap highlight on a
//                              touch device.
//   touchPageShown()           the shell's page switch: the touch focus rule (a page that shows takes no focus, so no
//                              keyboard opens over it, until the user taps a field).
// The page code keeps its mouse handlers: the events replayed here are ordinary MouseEvents (React's onMouseDown & co.
// and native listeners both get them).
import { useEffect, useRef, type RefObject } from 'react'
import { hook } from './page'

const SLOP = 10              // px a finger may wander and still tap (Touch.cpp kSlop)
const DROP_MS = 800          // the webview's compatibility mouse events arrive within this after a touch ends
const DOUBLE_MS = 400        // two taps this close make a double-click
const FRICTION_MS = 325      // glide: the speed falls by e every 325 ms (the iOS deceleration)
const MAX_V = 4              // px/ms

let simValue: boolean | null = null
/** DW_TOUCH_SIM=1 (URL ?DW_TOUCH_SIM=1 or the environment): the mouse drags the finger-scrolled areas. */
export function touchSim(): boolean {
  if (simValue === null) simValue = hook('DW_TOUCH_SIM') === '1'
  return simValue
}
/** An iPhone, iPad or Android device (the Tauri mobile builds). */
export function mobileOs(): boolean {
  if (typeof navigator === 'undefined') return false
  const ua = navigator.userAgent
  return /iPhone|iPad|iPod|Android/i.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
}
/** The Qt app's ui::touch::enabled(): a phone or tablet, or DW_TOUCH_SIM=1. */
export function touchEnabled(): boolean { return mobileOs() || touchSim() }

// ------------------------------------------------------------------------------------------------ replayed mouse events
let replaying = 0
let dropUntil = 0                       // the webview's own mouse events on `dropIn` are dropped until then
let dropIn: Element | null = null
let simHeld: Element | null = null      // DW_TOUCH_SIM: a mouse press held back on this surface
let lastHover: Element | null = null    // where the last finger left the "mouse" (a later touch elsewhere leaves it)
// finger surfaces → is the finger theirs now (a list with something to scroll, a globe), or may it scroll the page?
const surfaces = new WeakMap<Element, () => boolean>()

interface Pt { clientX: number; clientY: number; screenX: number; screenY: number }
const pt = (e: PointerEvent | Pt): Pt => ({ clientX: e.clientX, clientY: e.clientY, screenX: e.screenX, screenY: e.screenY })
const NO_BUBBLE = new Set(['mouseenter', 'mouseleave'])

function send(target: Element, type: string, p: Pt, init: MouseEventInit = {}) {
  replaying++
  try {
    target.dispatchEvent(new MouseEvent(type, {
      bubbles: !NO_BUBBLE.has(type), cancelable: !NO_BUBBLE.has(type), composed: true, view: window,
      ...p, button: 0, buttons: 0, detail: type === 'dblclick' ? 2 : type === 'click' || type === 'mousedown' || type === 'mouseup' ? 1 : 0,
      ...init,
    }))
  } finally { replaying-- }
}
function enter(target: Element, p: Pt) {
  if (lastHover && lastHover !== target) leave(lastHover, p)
  if (lastHover !== target) { send(target, 'mouseover', p); send(target, 'mouseenter', p) }
  lastHover = target
}
function leave(target: Element, p: Pt) {
  send(target, 'mouseout', p); send(target, 'mouseleave', p)
  if (lastHover === target) lastHover = null
}
let lastTap = { t: 0, x: -1e9, y: -1e9 }
/** Is this release the second of two quick taps at the same place (a double-click)? Remembers it otherwise. */
function doubleTap(p: Pt, moved: boolean): boolean {
  const now = performance.now()
  const dbl = !moved && now - lastTap.t < DOUBLE_MS && Math.hypot(p.clientX - lastTap.x, p.clientY - lastTap.y) < 24
  lastTap = dbl || moved ? { t: 0, x: -1e9, y: -1e9 } : { t: now, x: p.clientX, y: p.clientY }
  return dbl
}
/** A tap: hover, press, release, click (and a double-click on the second of two quick taps), as a mouse would. */
function tap(target: Element, p: Pt) {
  const dbl = doubleTap(p, false)
  enter(target, p)
  send(target, 'mousemove', p)
  send(target, 'mousedown', p, { buttons: 1, detail: dbl ? 2 : 1 })
  send(target, 'mouseup', p, { detail: dbl ? 2 : 1 })
  send(target, 'click', p, { detail: dbl ? 2 : 1 })
  if (dbl) send(target, 'dblclick', p)
}
/** A finger that drags as the mouse: press where it landed, moves with the button down, release (+ click). */
class MouseDrag {
  target: Element | null = null
  last: Pt | null = null
  press(target: Element, at: Pt) {
    this.target = target; this.last = at
    enter(target, at)
    send(target, 'mousemove', at)
    send(target, 'mousedown', at, { buttons: 1 })
  }
  move(p: Pt) { if (this.target) { this.last = p; send(this.target, 'mousemove', p, { buttons: 1 }) } }
  /** cancelled: the webview took the gesture (or a second finger came): released without a click */
  release(p: Pt | null, cancelled: boolean, moved: boolean) {
    const t = this.target
    if (!t) return
    const at = p ?? this.last!
    this.target = null
    send(t, 'mouseup', at)
    if (cancelled) { leave(t, at); return }
    send(t, 'click', at)
    if (doubleTap(at, moved)) send(t, 'dblclick', at)
  }
}
function dropMouse(el: Element, ms: number) { dropIn = el; dropUntil = ms === Infinity ? Infinity : performance.now() + ms }

/** Is `el` inside an element the page scrolls (overflow auto/scroll with something to scroll)? */
function scrolledAncestor(el: Element | null, self = false): HTMLElement | null {
  for (let p: Element | null = (self ? el : el?.parentElement) ?? null; p && p !== document.documentElement && p !== document.body; p = p.parentElement) {
    const s = getComputedStyle(p)
    const y = (s.overflowY === 'auto' || s.overflowY === 'scroll') && p.scrollHeight > p.clientHeight + 1
    const x = (s.overflowX === 'auto' || s.overflowX === 'scroll') && p.scrollWidth > p.clientWidth + 1
    if (y || x) return p as HTMLElement
  }
  const d = document.scrollingElement
  if (d && (d.scrollHeight > d.clientHeight + 1 || d.scrollWidth > d.clientWidth + 1)) return d as HTMLElement
  return null
}

function prepare(el: HTMLElement, touchAction: string, own: () => boolean) {
  surfaces.set(el, own)
  const st = el.style as CSSStyleDeclaration & Record<string, string>
  const before = { ta: st.touchAction, us: st.userSelect, wus: st.webkitUserSelect, co: st.webkitTouchCallout, hl: st.webkitTapHighlightColor }
  st.touchAction = touchAction
  st.userSelect = 'none'; st.webkitUserSelect = 'none'
  st.webkitTouchCallout = 'none'; st.webkitTapHighlightColor = 'transparent'
  return () => {
    surfaces.delete(el)
    st.touchAction = before.ta; st.userSelect = before.us; st.webkitUserSelect = before.wus
    st.webkitTouchCallout = before.co; st.webkitTapHighlightColor = before.hl
  }
}
const targetIn = (el: Element, e: Event) => (e.target instanceof Element && el.contains(e.target) ? e.target : el)
const local = (el: Element, p: { clientX: number; clientY: number }): [number, number] => { const r = el.getBoundingClientRect(); return [p.clientX - r.left, p.clientY - r.top] }

// ------------------------------------------------------------------------------------------------ finger = mouse
export interface MouseOpts {
  /** 'auto' (default): inside a scrolled area the finger scrolls it (the webview's own scroll) and a tap is replayed as a
   *  click, as Qt's Taps filter; elsewhere the finger drags as a mouse. 'none': always the mouse's. 'x' / 'y': the
   *  webview pans the page that way (a vertical swipe scrolls a phone page over a crosshair chart); a drag across it,
   *  or a tap, is the mouse's. */
  pan?: 'auto' | 'none' | 'x' | 'y'
  /** two fingers: wheel notches at their middle (spread = wheel up = zoom in) */
  pinch?: boolean
  /** a finger landing here (element px) drags as the mouse even in a scrolled area (a timeline's crosshair) */
  mouseAt?: (x: number, y: number) => boolean
}

export function fingerMouse(el: HTMLElement, options: MouseOpts | (() => MouseOpts) = {}): () => void {
  const o = typeof options === 'function' ? options : () => options
  const pan0 = o().pan ?? 'auto'
  const restore = prepare(el, pan0 === 'x' ? 'pan-x' : pan0 === 'y' ? 'pan-y' : pan0 === 'auto' ? 'auto' : 'none', () => pan0 === 'none')
  const fingers = new Map<number, Pt>()
  const drag = new MouseDrag()
  // the current gesture: 'mouse' (the finger drags as the mouse), 'hold' (a tap, or a pan the webview may take),
  // 'pinch', 'off' (nothing more until every finger lifts)
  let mode: 'mouse' | 'hold' | 'pinch' | 'off' | null = null
  let first = 0, start: Pt = { clientX: 0, clientY: 0, screenX: 0, screenY: 0 }, target: Element = el, moved = false
  let pinchRef = 0
  const decide = (p: { clientX: number; clientY: number }): 'mouse' | 'hold' => {
    const op = o(), pan = op.pan ?? 'auto'
    if (op.mouseAt) { const [x, y] = local(el, p); if (op.mouseAt(x, y)) return 'mouse' }
    if (pan === 'none') return 'mouse'
    if (pan === 'auto') return scrolledAncestor(el) ? 'hold' : 'mouse'
    return 'hold'
  }
  const two = () => [...fingers.values()]
  const spread = () => { const [a, b] = two(); return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) }
  const down = (e: PointerEvent) => {
    if (e.pointerType !== 'touch') return
    fingers.set(e.pointerId, pt(e))
    dropMouse(el, Infinity)
    if (fingers.size === 1) {
      if (lastHover && !el.contains(lastHover)) leave(lastHover, pt(e))
      first = e.pointerId; start = pt(e); moved = false
      target = targetIn(el, e)
      try { el.setPointerCapture(e.pointerId) } catch { /* gone */ }
      mode = decide(e)
      if (mode === 'mouse') drag.press(target, start)
    } else if (fingers.size === 2 && o().pinch && mode !== 'off') {
      drag.release(null, true, true)          // the drag ends where it was, without a click
      mode = 'pinch'; pinchRef = spread()
    } else {
      drag.release(null, true, true)
      mode = 'off'
    }
  }
  const move = (e: PointerEvent) => {
    if (e.pointerType !== 'touch' || !fingers.has(e.pointerId)) return
    const p = pt(e)
    fingers.set(e.pointerId, p)
    if (mode === 'pinch') {
      if (fingers.size !== 2) return
      const d = spread()
      if (pinchRef > 0 && d > 0 && (d / pinchRef > 1.15 || pinchRef / d > 1.15)) {
        const [a, b] = two()
        const m: Pt = { clientX: (a.clientX + b.clientX) / 2, clientY: (a.clientY + b.clientY) / 2, screenX: (a.screenX + b.screenX) / 2, screenY: (a.screenY + b.screenY) / 2 }
        const hit = document.elementFromPoint(m.clientX, m.clientY)
        replaying++
        try { (hit && el.contains(hit) ? hit : el).dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, composed: true, view: window, ...m, deltaY: d > pinchRef ? -100 : 100, deltaMode: 0 })) }
        finally { replaying-- }
        pinchRef = d
      }
      return
    }
    if (e.pointerId !== first) return
    const dx = p.clientX - start.clientX, dy = p.clientY - start.clientY
    if (Math.hypot(dx, dy) > SLOP) moved = true
    if (mode === 'mouse') drag.move(p)
    else if (mode === 'hold' && moved) {
      const pan = o().pan ?? 'auto'
      // across the webview's pan: the mouse's from where the finger landed (along it, the webview cancels the pointer)
      if ((pan === 'y' && Math.abs(dx) > Math.abs(dy)) || (pan === 'x' && Math.abs(dy) > Math.abs(dx))) { mode = 'mouse'; drag.press(target, start); drag.move(p) }
      else mode = 'off'                           // a scroll of the page: nothing is pressed
    }
  }
  const up = (e: PointerEvent, cancelled: boolean) => {
    if (e.pointerType !== 'touch' || !fingers.has(e.pointerId)) return
    fingers.delete(e.pointerId)
    if (e.pointerId === first) {
      if (mode === 'mouse') drag.release(cancelled ? null : pt(e), cancelled, moved)
      else if (mode === 'hold' && !cancelled && !moved) tap(target, pt(e))
      if (mode !== 'pinch') mode = 'off'
    }
    if (!fingers.size) { mode = null; dropMouse(el, DROP_MS) }
  }
  const pu = (e: PointerEvent) => up(e, false), pc = (e: PointerEvent) => up(e, true)
  // a touch that drags as the mouse (or pinches): no scrolling or zooming by the webview, nor its own mouse events
  const ts = (e: TouchEvent) => {
    if (!e.cancelable) return
    const t0 = e.touches[0] ?? e.changedTouches[0]
    if (e.touches.length > 1 ? !!o().pinch || mode === 'mouse' : !!t0 && decide(t0) === 'mouse') e.preventDefault()
  }
  const tm = (e: TouchEvent) => {
    const pan = o().pan ?? 'auto'
    if (e.cancelable && (mode === 'pinch' || (mode === 'mouse' && pan !== 'x' && pan !== 'y'))) e.preventDefault()
  }
  el.addEventListener('pointerdown', down); el.addEventListener('pointermove', move)
  el.addEventListener('pointerup', pu); el.addEventListener('pointercancel', pc)
  el.addEventListener('touchstart', ts, { passive: false }); el.addEventListener('touchmove', tm, { passive: false })
  installTouch()
  return () => {
    el.removeEventListener('pointerdown', down); el.removeEventListener('pointermove', move)
    el.removeEventListener('pointerup', pu); el.removeEventListener('pointercancel', pc)
    el.removeEventListener('touchstart', ts); el.removeEventListener('touchmove', tm)
    if (lastHover && el.contains(lastHover)) lastHover = null
    restore()
  }
}

// ------------------------------------------------------------------------------------------------ finger scrolling
export interface Scroller {
  /** scroll offset in CSS px of the element (0 … max()) */
  get(): number
  set(v: number): void
  max(): number
  axis?: 'x' | 'y'
  /** false: the list follows the finger and stops with it (the calendar's range panel) */
  kinetic?: boolean
  /** px before a press becomes a drag (default 10) */
  slop?: number
  /** a finger landing here (element px) drags as the mouse instead of scrolling (a timeline's crosshair) */
  mouseAt?: (x: number, y: number) => boolean
}

/** Glide (QScroller's kinetic scroll after the finger lifts), stopped at the ends: no overshoot. */
class Glide {
  private raf = 0
  private v = 0
  private t = 0
  constructor(private sc: () => Scroller, private el: Element) {}
  get running() { return this.raf !== 0 }
  stop() { if (this.raf) cancelAnimationFrame(this.raf); this.raf = 0 }
  start(v: number) {
    this.stop()
    this.v = Math.max(-MAX_V, Math.min(MAX_V, v))
    if (Math.abs(this.v) < 0.1) return
    this.t = performance.now()
    this.raf = requestAnimationFrame(this.step)
  }
  private step = (now: number) => {
    const dt = Math.min(50, now - this.t); this.t = now
    const s = this.sc(), max = s.max()
    const n = Math.max(0, Math.min(max, s.get() + this.v * dt))
    s.set(n)
    this.v *= Math.exp(-dt / FRICTION_MS)
    this.raf = n > 0 && n < max && Math.abs(this.v) > 0.02 && this.el.isConnected ? requestAnimationFrame(this.step) : 0
  }
}

export function fingerScroll(el: HTMLElement, scroller: Scroller | (() => Scroller)): () => void {
  const sc = typeof scroller === 'function' ? scroller : () => scroller
  // the finger is the list's when it has something to scroll; a list shown whole in a scrolled page (a phone) leaves the
  // finger to the page, a tap still taps (touch-action stays auto: a touch the list takes is cancelled at touchstart)
  const own = () => sc().max() > 0 || !scrolledAncestor(el)
  const restore = prepare(el, 'auto', own)
  const glide = new Glide(sc, el)
  const drag = new MouseDrag()
  let id: number | null = null
  let kind = ''
  let start: Pt = { clientX: 0, clientY: 0, screenX: 0, screenY: 0 }
  let target: Element = el, base = 0, dragging = false, tapOk = false, asMouse = false, moved = false, mine = true
  let samples: { t: number; p: number }[] = []
  const along = (p: Pt) => ((sc().axis ?? 'y') === 'x' ? p.clientX : p.clientY)
  const mouseAt = (p: { clientX: number; clientY: number }) => { const f = sc().mouseAt; return !!f && f(...local(el, p)) }
  const down = (e: PointerEvent) => {
    const touch = e.pointerType === 'touch'
    if (!touch && !(e.pointerType === 'mouse' && touchSim())) return
    if (touch) dropMouse(el, Infinity)
    if (id !== null) return                  // a second finger: ignored
    if (!touch && (e.button !== 0 || !own())) return   // DW_TOUCH_SIM: a list with nothing to scroll leaves the mouse alone
    id = e.pointerId; kind = e.pointerType
    start = pt(e)
    target = targetIn(el, e)
    asMouse = touch && mouseAt(e)
    mine = asMouse || own()
    tapOk = !glide.running                 // a finger that stops a glide presses nothing
    glide.stop()
    dragging = false; moved = false
    base = sc().get()
    samples = [{ t: e.timeStamp, p: along(start) }]
    if (touch) { if (lastHover && !el.contains(lastHover)) leave(lastHover, start) }
    else simHeld = el                      // the mouse's own press waits for the release (installTouch drops it)
    try { el.setPointerCapture(e.pointerId) } catch { /* gone */ }
    if (asMouse) drag.press(target, start)
  }
  const move = (e: PointerEvent) => {
    if (e.pointerId !== id) return
    const p = pt(e)
    if (Math.hypot(p.clientX - start.clientX, p.clientY - start.clientY) > SLOP) moved = true
    if (asMouse) { drag.move(p); return }
    if (!mine) { if (moved) tapOk = false; return }   // the page scrolls (the webview cancels the pointer)
    const d = along(p) - along(start)
    if (!dragging && Math.abs(d) > (sc().slop ?? SLOP)) {
      dragging = true; tapOk = false
      if (kind === 'mouse') { send(el, 'mouseout', p); send(el, 'mouseleave', p) }   // nothing hovers under a drag
    }
    if (dragging) {
      const s = sc()
      s.set(Math.max(0, Math.min(s.max(), base - d)))
      samples.push({ t: e.timeStamp, p: along(p) })
      while (samples.length > 2 && e.timeStamp - samples[0].t > 100) samples.shift()
    }
  }
  const end = (e: PointerEvent, cancelled: boolean) => {
    if (e.pointerId !== id) return
    id = null
    const p = pt(e)
    if (kind === 'touch') dropMouse(el, DROP_MS)
    else { simHeld = null; dropMouse(el, 300) }   // the mouse's own release and click follow this event
    if (asMouse) drag.release(cancelled ? null : p, cancelled, moved)
    else if (dragging) {
      if (sc().kinetic !== false && !cancelled && samples.length > 1) {
        const a = samples[0], b = samples[samples.length - 1]
        if (e.timeStamp - b.t < 60) glide.start(-(b.p - a.p) / Math.max(1, b.t - a.t))
      }
    } else if (tapOk && !cancelled && (mine || !moved)) tap(target, p)
    dragging = false; asMouse = false
  }
  const pu = (e: PointerEvent) => end(e, false), pc = (e: PointerEvent) => end(e, true)
  const ts = (e: TouchEvent) => {
    const t0 = e.touches[0] ?? e.changedTouches[0]
    if (e.cancelable && (e.touches.length > 1 || (!!t0 && mouseAt(t0)) || own())) e.preventDefault()
  }
  const tm = (e: TouchEvent) => { if (e.cancelable && id !== null && mine) e.preventDefault() }
  el.addEventListener('pointerdown', down); el.addEventListener('pointermove', move)
  el.addEventListener('pointerup', pu); el.addEventListener('pointercancel', pc)
  el.addEventListener('touchstart', ts, { passive: false }); el.addEventListener('touchmove', tm, { passive: false })
  installTouch()
  return () => {
    glide.stop()
    if (simHeld === el) simHeld = null
    el.removeEventListener('pointerdown', down); el.removeEventListener('pointermove', move)
    el.removeEventListener('pointerup', pu); el.removeEventListener('pointercancel', pc)
    el.removeEventListener('touchstart', ts); el.removeEventListener('touchmove', tm)
    restore()
  }
}

/** fingerMouse on a ref's element while mounted (the latest `opts` is used; `pan` is read when it mounts). */
export function useFingerMouse(ref: RefObject<HTMLElement | null>, opts: MouseOpts = {}, deps: unknown[] = []) {
  useFinger(ref, null, opts, deps)
}
/** fingerScroll on a ref's element while mounted; the latest `scroller` is used. null: none. */
export function useFingerScroll(ref: RefObject<HTMLElement | null>, scroller: Scroller | null, deps: unknown[] = []) {
  useFinger(ref, scroller, null, deps)
}
/** A painted widget's finger handling: a list scrolled by finger when `scroller` is given, else the finger as a mouse
 *  (`mouse` options, pan 'auto' by default; null: nothing). The latest arguments are used; `pan` is read when the
 *  handling starts (and when a scroller comes or goes). `deps`: when the element itself may change (shown later). */
export function useFinger(ref: RefObject<HTMLElement | null>, scroller: Scroller | null | undefined, mouse: MouseOpts | null = {}, deps: unknown[] = []) {
  const s = useRef(scroller), m = useRef(mouse)
  s.current = scroller; m.current = mouse
  const list = !!scroller, on = list || mouse !== null
  const pan = mouse?.pan
  useEffect(() => {
    const el = ref.current
    if (!el || !on) return
    return list ? fingerScroll(el, () => s.current!) : fingerMouse(el, () => m.current ?? {})
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [list, on, pan, ...deps])
}

// ------------------------------------------------------------------------------------------------ finger drag and drop
const HOLD_MS = 350          // a finger held this long on a draggable element picks it up
/** The DataTransfer of a finger drag (a webview starts no HTML drag from a finger: Android WebView never, WKWebView and
 *  WebView2 only in their own ways). */
class FingerData {
  private d = new Map<string, string>()
  effectAllowed = 'all'
  dropEffect = 'none'
  image: { el: Element; x: number; y: number } | null = null
  files: File[] = []
  items: unknown[] = []
  get types() { return [...this.d.keys()] }
  setData(t: string, v: string) { this.d.set(t, v) }
  getData(t: string) { return this.d.get(t) ?? '' }
  clearData(t?: string) { if (t) this.d.delete(t); else this.d.clear() }
  setDragImage(el: Element, x: number, y: number) { this.image = { el, x, y } }
}
function dragEvent(type: string, dt: FingerData, p: Pt, related: Element | null = null): Event {
  const e = new Event(type, { bubbles: true, cancelable: type !== 'dragleave' && type !== 'dragend', composed: true })
  for (const [k, v] of Object.entries({ dataTransfer: dt, ...p, relatedTarget: related, button: 0, buttons: type === 'dragend' || type === 'drop' ? 0 : 1 }))
    Object.defineProperty(e, k, { value: v })
  return e
}

/** HTML drag and drop by finger inside `root` (the Qt QDrag a finger starts on iOS): a finger held 350 ms on a
 *  [draggable] element picks it up (a quicker move scrolls, a quick tap taps), its drag image follows the finger, the
 *  page's own dragstart / dragenter / dragover / dragleave / drop / dragend handlers run, and a scrolled area scrolls
 *  when the finger nears its top or bottom edge. */
export function fingerDragDrop(root: HTMLElement): () => void {
  let id: number | null = null
  let src: HTMLElement | null = null
  let start: Pt = { clientX: 0, clientY: 0, screenX: 0, screenY: 0 }, at = start
  let timer = 0, picked = false, raf = 0
  let dt: FingerData | null = null
  let over: Element | null = null, accepted = false
  let chip: HTMLElement | null = null, hot = { x: 14, y: 15 }
  let area: HTMLElement | null = null
  const restoreDraggable = () => { if (src && src.dataset.dwDraggable) { src.setAttribute('draggable', 'true'); delete src.dataset.dwDraggable } }
  const reset = () => {
    clearTimeout(timer); timer = 0
    if (raf) cancelAnimationFrame(raf); raf = 0
    chip?.remove(); chip = null
    restoreDraggable()
    id = null; src = null; picked = false; dt = null; over = null; accepted = false; area = null
  }
  const place = () => { if (chip) { chip.style.left = `${at.clientX - hot.x}px`; chip.style.top = `${at.clientY - hot.y}px` } }
  const overAt = () => {
    if (!dt || !src) return
    const t = document.elementFromPoint(at.clientX, at.clientY)
    if (t !== over) {
      if (over) over.dispatchEvent(dragEvent('dragleave', dt, at, t))
      if (t) t.dispatchEvent(dragEvent('dragenter', dt, at, over))
      over = t
    }
    accepted = !!t && !t.dispatchEvent(dragEvent('dragover', dt, at))   // a handler that takes it calls preventDefault
  }
  const edgeScroll = () => {
    raf = 0
    if (!picked || !area) return
    const r = area === document.scrollingElement ? { top: 0, bottom: window.innerHeight } : area.getBoundingClientRect()
    const edge = 48, y = at.clientY
    const v = y < r.top + edge ? -(r.top + edge - y) / 3 : y > r.bottom - edge ? (y - (r.bottom - edge)) / 3 : 0
    if (v) { area.scrollTop += v; overAt() }
    raf = requestAnimationFrame(edgeScroll)
  }
  const pickUp = () => {
    timer = 0
    if (!src || id === null) return
    picked = true
    dt = new FingerData()
    const ok = src.dispatchEvent(dragEvent('dragstart', dt, start))
    if (!ok || !dt.types.length) { reset(); return }
    // the drag image the page set (a canvas is copied now: pages remove theirs right after dragstart), or the element
    const img = dt.image
    let el: HTMLElement
    if (img && img.el instanceof HTMLCanvasElement) {
      const c = document.createElement('canvas')
      c.width = img.el.width; c.height = img.el.height
      c.style.width = img.el.style.width || `${img.el.width}px`; c.style.height = img.el.style.height || `${img.el.height}px`
      c.getContext('2d')?.drawImage(img.el, 0, 0)
      el = c; hot = { x: img.x, y: img.y }
    } else if (img && img.el instanceof HTMLElement) {
      el = img.el.cloneNode(true) as HTMLElement; hot = { x: img.x, y: img.y }
    } else {
      const r = src.getBoundingClientRect()
      el = src.cloneNode(true) as HTMLElement
      el.style.width = `${r.width}px`; el.style.height = `${r.height}px`; el.style.opacity = '0.85'
      hot = { x: start.clientX - r.left, y: start.clientY - r.top }
    }
    el.style.position = 'fixed'; el.style.pointerEvents = 'none'; el.style.zIndex = '10000'; el.style.margin = '0'
    chip = el
    document.body.appendChild(el)
    place()
    try { (navigator as Navigator & { vibrate?: (ms: number) => boolean }).vibrate?.(12) } catch { /* no haptics */ }
    area = scrolledAncestor(src)
    overAt()
    raf = requestAnimationFrame(edgeScroll)
  }
  const down = (e: PointerEvent) => {
    if (e.pointerType !== 'touch' || id !== null || !(e.target instanceof Element)) return
    const d = e.target.closest('[draggable="true"]')
    if (!(d instanceof HTMLElement) || !root.contains(d)) return
    id = e.pointerId; src = d; start = at = pt(e)
    // the webview's own long-press drag (iOS) or text selection does not start under ours
    d.dataset.dwDraggable = '1'; d.setAttribute('draggable', 'false')
    timer = window.setTimeout(pickUp, HOLD_MS)
  }
  const move = (e: PointerEvent) => {
    if (e.pointerId !== id) return
    at = pt(e)
    if (!picked) { if (Math.hypot(at.clientX - start.clientX, at.clientY - start.clientY) > SLOP) reset(); return }
    place()
    overAt()
  }
  const up = (e: PointerEvent, cancelled: boolean) => {
    if (e.pointerId !== id) return
    if (picked && dt && src) {
      at = pt(e)
      dropMouse(root, DROP_MS)
      if (!cancelled) overAt()
      if (!cancelled && accepted && over) over.dispatchEvent(dragEvent('drop', dt, at))
      else if (over) over.dispatchEvent(dragEvent('dragleave', dt, at, null))
      src.dispatchEvent(dragEvent('dragend', dt, at))
    }
    reset()
  }
  const pu = (e: PointerEvent) => up(e, false), pc = (e: PointerEvent) => up(e, true)
  const tm = (e: TouchEvent) => { if (picked && e.cancelable) e.preventDefault() }       // no scroll under a drag
  const cm = (e: Event) => { if (id !== null) e.preventDefault() }                      // Android: no menu on the long press
  root.addEventListener('pointerdown', down); root.addEventListener('pointermove', move)
  root.addEventListener('pointerup', pu); root.addEventListener('pointercancel', pc)
  root.addEventListener('touchmove', tm, { passive: false }); root.addEventListener('contextmenu', cm)
  installTouch()
  return () => {
    reset()
    root.removeEventListener('pointerdown', down); root.removeEventListener('pointermove', move)
    root.removeEventListener('pointerup', pu); root.removeEventListener('pointercancel', pc)
    root.removeEventListener('touchmove', tm); root.removeEventListener('contextmenu', cm)
  }
}
/** fingerDragDrop on a ref's element while mounted. */
export function useFingerDragDrop(ref: RefObject<HTMLElement | null>) {
  useEffect(() => { const el = ref.current; return el ? fingerDragDrop(el) : undefined }, [ref])
}

// ------------------------------------------------------------------------------------------------ installTouch
let installed = false
const isField = (t: EventTarget | null): t is HTMLElement => {
  if (!(t instanceof HTMLElement)) return false
  if (t.isContentEditable || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) return true
  return t instanceof HTMLInputElement && !['button', 'checkbox', 'radio', 'range', 'submit', 'reset', 'color', 'file', 'image'].includes(t.type)
}
/** Called once by the shell (and by the first finger surface). */
export function installTouch() {
  if (installed || typeof window === 'undefined') return
  installed = true
  // the webview's own mouse events after a touch a surface handled, and the mouse's press held back by DW_TOUCH_SIM
  const guard = (e: MouseEvent) => {
    if (replaying || !(e.target instanceof Node)) return
    const held = simHeld && simHeld.contains(e.target)
    const late = dropIn && dropIn.contains(e.target) && performance.now() < dropUntil
    if (!held && !late) return
    e.stopImmediatePropagation()
    if (e.cancelable && e.type !== 'mousemove') e.preventDefault()
  }
  for (const type of ['mousedown', 'mouseup', 'mousemove', 'click', 'dblclick', 'mouseover', 'mouseout', 'mouseenter', 'mouseleave'])
    window.addEventListener(type, guard as EventListener, true)
  // a mouse-made pinch (macOS trackpad) is never a touch: nothing to do. Touch devices: no rubber band past the ends of
  // a scroll area (Qt's OvershootAlwaysOff), no grey flash on a tapped canvas or button
  if (mobileOs()) {
    const s = document.createElement('style')
    s.textContent = '*{overscroll-behavior:none;-webkit-tap-highlight-color:transparent}'
    document.head.appendChild(s)
  }
  if (!touchEnabled()) return
  // focus rule: see touchPageShown
  const input = () => { lastInput = performance.now() }
  window.addEventListener('pointerdown', input, true)
  window.addEventListener('keydown', input, true)
  document.addEventListener('focusin', (e) => {
    if (isField(e.target) && performance.now() - shownAt < FOCUS_MS && lastInput < shownAt) e.target.blur()
  }, true)
  if (touchSim()) simScrollAreas()
}

let lastInput = -1e9, shownAt = -1e9
const FOCUS_MS = 2500        // a page made on its first visit (code loaded, data in) focuses its field within this
/** The shell shows a page (MainWindow::open, touch): a page's first text field could take the focus as it shows, and on
 *  a phone that opens the keyboard over the page; nothing is focused until the user taps a field. */
export function touchPageShown() {
  if (!touchEnabled()) return
  shownAt = performance.now()
  setTimeout(() => { const f = document.activeElement; if (isField(f) && lastInput < shownAt) f.blur() }, 0)
}

/** DW_TOUCH_SIM: the left button drags any DOM scroll area (Qt's LeftMouseButtonGesture on every scroll area), with the
 *  glide; the click that ends a drag is dropped. Fields, sliders, buttons' own drags and HTML drag sources keep it. */
function simScrollAreas() {
  let area: HTMLElement | null = null
  let id: number | null = null
  let x0 = 0, y0 = 0, top0 = 0, left0 = 0, dragging = false
  let samples: { t: number; x: number; y: number }[] = []
  let raf = 0
  const stopGlide = () => { if (raf) cancelAnimationFrame(raf); raf = 0 }
  window.addEventListener('pointerdown', (e) => {
    if (e.pointerType !== 'mouse' || e.button !== 0 || !(e.target instanceof Element)) return
    stopGlide()
    let p: Element | null = e.target
    for (; p; p = p.parentElement) {
      if (surfaces.get(p)?.()) return
      if (isField(p) || (p as HTMLElement).draggable || p.getAttribute('role') === 'slider') return
    }
    const a = scrolledAncestor(e.target, true)
    if (!a) return
    const r = a.getBoundingClientRect()
    if (e.clientX > r.left + a.clientWidth || e.clientY > r.top + a.clientHeight) return   // its scroll bar
    area = a; id = e.pointerId; x0 = e.clientX; y0 = e.clientY; top0 = a.scrollTop; left0 = a.scrollLeft; dragging = false
    samples = [{ t: e.timeStamp, x: e.clientX, y: e.clientY }]
  }, true)
  window.addEventListener('pointermove', (e) => {
    if (e.pointerId !== id || !area) return
    const dx = e.clientX - x0, dy = e.clientY - y0
    if (!dragging && Math.hypot(dx, dy) > SLOP) { dragging = true; document.getSelection()?.removeAllRanges(); document.documentElement.style.userSelect = 'none' }
    if (!dragging) return
    area.scrollTop = top0 - dy; area.scrollLeft = left0 - dx
    samples.push({ t: e.timeStamp, x: e.clientX, y: e.clientY })
    while (samples.length > 2 && e.timeStamp - samples[0].t > 100) samples.shift()
  }, true)
  const end = (e: PointerEvent) => {
    if (e.pointerId !== id || !area) return
    id = null
    const a = area
    if (dragging) {
      document.documentElement.style.userSelect = ''
      dropMouse(a, 300)                    // the click at the end of the drag
      const s = samples[0], l = samples[samples.length - 1], dt = Math.max(1, l.t - s.t)
      let vx = e.timeStamp - l.t < 60 ? -(l.x - s.x) / dt : 0, vy = e.timeStamp - l.t < 60 ? -(l.y - s.y) / dt : 0
      vx = Math.max(-MAX_V, Math.min(MAX_V, vx)); vy = Math.max(-MAX_V, Math.min(MAX_V, vy))
      let t = performance.now()
      const step = (now: number) => {
        const d = Math.min(50, now - t); t = now
        const top = a.scrollTop, left = a.scrollLeft
        a.scrollTop += vy * d; a.scrollLeft += vx * d
        const f = Math.exp(-d / FRICTION_MS); vx *= f; vy *= f
        raf = (Math.abs(vx) > 0.02 || Math.abs(vy) > 0.02) && (a.scrollTop !== top || a.scrollLeft !== left) ? requestAnimationFrame(step) : 0
      }
      if (Math.abs(vx) > 0.1 || Math.abs(vy) > 0.1) raf = requestAnimationFrame(step)
    }
    dragging = false; area = null
  }
  window.addEventListener('pointerup', end, true)
  window.addEventListener('pointercancel', end, true)
}
