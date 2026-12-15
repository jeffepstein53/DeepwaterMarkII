// The zones of a page the screen capture offers (shell/capture.ts, ZonePicker.tsx), and how a choice is kept and found
// again (setting `ui.capture.zones`: {page id: zones}).
//   - marked zones: `data-zone="<name>"` (kit/Zone), placed on the useful parts of a page (AI › ML's charts…), and the
//     panels a page painted on one canvas gives (kit/Zone paintedZones: Economy › Rates…); found again by their name;
//   - detected zones, so that every page has some: charts (canvas, SVG), tables, panels (kit/Panel, with their title),
//     and boxes with a border or a background of their own; found again by their path from the page (child positions)
//     and checked by their kind and title, else by their title alone;
//   - free rectangles, kept as fractions of the page's box (they follow its size).
// A zone is what is on screen of it: its box cut by the page and by the scrolling boxes around it.
import { get, set } from '../core/settings'
import { paintedZonesOf } from '../kit/Zone'

export type SavedZone =
  | { k: 'mark'; name: string }
  | { k: 'auto'; path: number[]; tag: string; label: string }
  | { k: 'rect'; x: number; y: number; w: number; h: number }

export interface Box { x: number; y: number; w: number; h: number }
/** A zone found in the page: `el` (none for a free rectangle), its box on screen (viewport CSS px, cut to what shows),
 *  its whole box, a label and how to keep it; `part`: a painted zone's box in its canvas (CSS px). */
export interface Zone { el: Element | null; box: Box; full: Box; label: string; saved: SavedZone; part?: Box }
/** The same zone (a painted one shares its canvas with others). */
export const sameZone = (a: Zone, b: Zone) => (a.saved.k === 'auto' ? a.el === b.el : JSON.stringify(a.saved) === JSON.stringify(b.saved))

const KEY = 'ui.capture.zones'
const MIN_W = 120, MIN_H = 60

/** The page the keyboard works on (the framed pane in the split view). */
export function focusedPage(): HTMLElement | null {
  return document.querySelector<HTMLElement>('.dw-pages > .dw-page.focus') ?? document.querySelector<HTMLElement>('.dw-pages > .dw-page:not([hidden])')
}
export const pageIdOf = (page: HTMLElement) => page.dataset.page ?? ''

// ---- boxes ----
function rectBox(r: DOMRect): Box { return { x: r.left, y: r.top, w: r.width, h: r.height } }
export function cut(a: Box, b: Box): Box | null {
  const x = Math.max(a.x, b.x), y = Math.max(a.y, b.y)
  const r = Math.min(a.x + a.w, b.x + b.w), btm = Math.min(a.y + a.h, b.y + b.h)
  return r - x >= 1 && btm - y >= 1 ? { x, y, w: r - x, h: btm - y } : null
}
function union(l: Box[]): Box | null {
  if (!l.length) return null
  const x = Math.min(...l.map((b) => b.x)), y = Math.min(...l.map((b) => b.y))
  return { x, y, w: Math.max(...l.map((b) => b.x + b.w)) - x, h: Math.max(...l.map((b) => b.y + b.h)) - y }
}
export const inside = (b: Box, x: number, y: number) => x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h
const area = (b: Box) => b.w * b.h

/** An element's box; a `display: contents` one (kit/Zone) has none of its own: its children's together. */
function elementBox(el: Element): Box | null {
  if (getComputedStyle(el).display === 'contents') {
    const l = [...el.children].map(elementBox).filter((b): b is Box => !!b && b.w > 0 && b.h > 0)
    return union(l)
  }
  const r = el.getBoundingClientRect()
  return r.width > 0 && r.height > 0 ? rectBox(r) : null
}
/** What shows of an element's box: cut by the page and every box around it that clips (scrolls or hides overflow). */
function shownBox(el: Element, full: Box, page: HTMLElement): Box | null {
  let b: Box | null = cut(full, rectBox(page.getBoundingClientRect()))
  for (let p = el.parentElement; p && b && p !== page; p = p.parentElement) {
    const s = getComputedStyle(p)
    if (s.overflowX !== 'visible' || s.overflowY !== 'visible') b = cut(b, rectBox(p.getBoundingClientRect()))
  }
  return b && cut(b, { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight })
}
/** The box of a zone out of sight: empty, where it is. */
const hidden = (full: Box): Box => ({ x: full.x, y: full.y, w: 0, h: 0 })
const hiddenEl = (el: Element) => !!el.closest('[hidden]') || getComputedStyle(el).visibility === 'hidden'

// ---- labels ----
const short = (s: string | null | undefined) => (s ?? '').replace(/\s+/g, ' ').trim().slice(0, 80)
/** A zone's label, and whether it is its own name (a title, not a line of its data that changes): only such a label
 *  helps find the zone again. */
function labelOf(el: Element): { text: string; own: boolean } {
  const own = el.getAttribute('data-zone-label') || el.getAttribute('aria-label') || el.getAttribute('title')
  if (own) return { text: short(own), own: true }
  if (el.classList.contains('dw-panel')) {
    const t = short(el.querySelector(':scope > .dw-panel-head .dw-panel-title')?.textContent)
    return { text: t, own: !!t }
  }
  if (el.tagName === 'CANVAS' || el.tagName === 'svg' || el.tagName === 'TABLE') {
    const t = short(el.querySelector(':scope > caption, :scope > title')?.textContent)
    return { text: t || captionBefore(el), own: !!t }
  }
  // a marked zone or a box: its first line of text
  const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const t = short(n.textContent)
    if (t.length >= 2) return { text: t.slice(0, 60), own: false }
  }
  return { text: '', own: false }
}

/** The short line of text just before an element (or before its box, two levels up): a chart's caption. */
function captionBefore(el: Element): string {
  let e: Element | null = el
  for (let up = 0; e && up < 3; up++, e = e.parentElement) {
    for (let p = e.previousElementSibling, n = 0; p && n < 2; p = p.previousElementSibling, n++) {
      const t = short(p.textContent)
      if (t.length >= 2 && t.length <= 70 && p.getBoundingClientRect().height < 40) return t
      if (t) break
    }
  }
  return ''
}

// ---- paths ----
function pathOf(el: Element, page: HTMLElement): number[] | null {
  const out: number[] = []
  for (let e: Element | null = el; e && e !== page; e = e.parentElement) {
    const p: Element | null = e.parentElement
    if (!p) return null
    out.unshift([...p.children].indexOf(e))
  }
  return out
}
function atPath(page: HTMLElement, path: number[]): Element | null {
  let e: Element | null = page
  for (const i of path) { e = e?.children[i] ?? null; if (!e) return null }
  return e
}

// ---- detection ----
/** A box with a look of its own (a border, a background): a panel of a page that does not use kit/Panel. */
function boxed(el: Element): boolean {
  const s = getComputedStyle(el)
  const border = ['Top', 'Right', 'Bottom', 'Left'].filter((side) => parseFloat((s as any)[`border${side}Width`]) >= 1 && (s as any)[`border${side}Style`] !== 'none' && !/rgba\(.*,\s*0\)$|transparent/.test((s as any)[`border${side}Color`])).length
  if (border >= 3) return true
  const bg = s.backgroundColor
  if (bg && bg !== 'transparent' && !/rgba\(.*,\s*0\)$/.test(bg)) {
    const pb = el.parentElement ? getComputedStyle(el.parentElement).backgroundColor : ''
    return bg !== pb
  }
  return false
}

/** Every zone of the page, outer ones first (so that a smaller one inside is found by the pointer before them).
 *  `offscreen`: those scrolled out of sight too (with an empty box: the capture scrolls them into view). */
export function findZones(page: HTMLElement, offscreen = false): Zone[] {
  const pageBox = rectBox(page.getBoundingClientRect())
  const big = area(pageBox) * 0.92
  const out: Zone[] = []
  const add = (el: Element, saved: SavedZone, minW = MIN_W, minH = MIN_H) => {
    if (hiddenEl(el)) return
    const full = elementBox(el)
    // a box as large as the page is the page itself; a chart that large is a zone (a page drawn on one canvas)
    const chart = el.tagName === 'CANVAS' || el.tagName === 'svg'
    if (!full || full.w < minW || full.h < minH || (!chart && area(full) >= big)) return
    const box = shownBox(el, full, page) ?? (offscreen ? hidden(full) : null)
    if (!box || (box.w < 24 && !offscreen) || (box.h < 16 && !offscreen)) return
    out.push({ el, box, full, label: labelOf(el).text, saved })
  }
  const marks = [...page.querySelectorAll('[data-zone]')]
  for (const el of marks) add(el, { k: 'mark', name: el.getAttribute('data-zone') ?? '' }, 40, 24)
  // the panels of painted pages
  for (const cv of page.querySelectorAll('canvas')) {
    const zs = paintedZonesOf(cv)
    if (!zs.length || hiddenEl(cv)) continue
    const cr = cv.getBoundingClientRect()
    for (const pz of zs) {
      const part = { x: pz.x, y: pz.y, w: pz.w, h: pz.h }
      const full = { x: cr.left + pz.x, y: cr.top + pz.y, w: pz.w, h: pz.h }
      const box = shownBox(cv, full, page) ?? (offscreen ? hidden(full) : null)
      if (box && ((box.w >= 24 && box.h >= 16) || offscreen)) out.push({ el: cv, box, full, label: pz.label, saved: { k: 'mark', name: pz.name }, part })
    }
  }
  const inMark = (el: Element) => marks.some((m) => m !== el && m.contains(el))
  const auto = (el: Element) => {
    if (inMark(el)) return
    const path = pathOf(el, page)
    const lb = labelOf(el)
    if (path) add(el, { k: 'auto', path, tag: el.tagName.toLowerCase(), label: lb.own ? lb.text : '' })
  }
  page.querySelectorAll('canvas, table, .dw-panel').forEach(auto)
  page.querySelectorAll('svg').forEach((el) => { if (!el.parentElement?.closest('svg')) auto(el) })
  // boxes with a look of their own: only large ones, and at most a few thousand looked at
  let n = 0
  for (const el of page.querySelectorAll('div, section, article, aside')) {
    if (++n > 6000) break
    if (el.classList.contains('dw-panel') || el.hasAttribute('data-zone')) continue
    const r = el.getBoundingClientRect()
    if (r.width < 200 || r.height < 100) continue
    if (boxed(el)) auto(el)
  }
  // the same box twice (a panel and its only canvas, a box around a table): the outer one, or the marked one
  const kept: Zone[] = []
  for (const z of out) {
    const same = kept.findIndex((k) => Math.abs(k.full.x - z.full.x) < 4 && Math.abs(k.full.y - z.full.y) < 4 && Math.abs(k.full.w - z.full.w) < 4 && Math.abs(k.full.h - z.full.h) < 4)
    if (same < 0) { kept.push(z); continue }
    const k = kept[same]
    const better = (z.saved.k === 'mark' && k.saved.k !== 'mark') || (z.saved.k === k.saved.k && !!z.el && !!k.el && z.el !== k.el && z.el.contains(k.el))
    if (better) kept[same] = { ...z, label: z.label || k.label }
  }
  return kept.sort((a, b) => area(b.full) - area(a.full))
}

/** The zones under a point, smallest first. */
export function zonesAt(zones: Zone[], x: number, y: number): Zone[] {
  return zones.filter((z) => inside(z.box, x, y)).sort((a, b) => area(a.box) - area(b.box))
}

/** A free rectangle (viewport CSS px) as a zone of the page. */
export function rectZone(page: HTMLElement, b: Box): Zone | null {
  const pb = rectBox(page.getBoundingClientRect())
  const c = cut(b, pb)
  if (!c || c.w < 8 || c.h < 8) return null
  const f = (v: number) => Math.round(v * 10000) / 10000
  return { el: null, box: c, full: c, label: '', saved: { k: 'rect', x: f((c.x - pb.x) / pb.w), y: f((c.y - pb.y) / pb.h), w: f(c.w / pb.w), h: f(c.h / pb.h) } }
}

// ---- kept per page ----
const all = (): Record<string, SavedZone[]> => { const v = get<Record<string, SavedZone[]>>(KEY, {}); return v && typeof v === 'object' ? v : {} }
export function savedZones(pageId: string): SavedZone[] {
  const l = all()[pageId]
  return Array.isArray(l) ? l.filter((z) => z && typeof z === 'object' && ['mark', 'auto', 'rect'].includes((z as SavedZone).k)) : []
}
export function saveZones(pageId: string, zones: SavedZone[]) {
  set(KEY, { ...all(), [pageId]: zones })
}

/** The kept zones found in the page as it is now, or null when one of them is not there any more (or not on screen). */
export function resolveZones(page: HTMLElement, saved: SavedZone[]): Zone[] | null {
  if (!saved.length) return null
  const out: Zone[] = []
  let found: Zone[] | null = null
  const detected = () => (found ??= findZones(page, true))
  for (const s of saved) {
    let z: Zone | null | undefined = null
    if (s.k === 'rect') {
      const pb = rectBox(page.getBoundingClientRect())
      z = rectZone(page, { x: pb.x + s.x * pb.w, y: pb.y + s.y * pb.h, w: s.w * pb.w, h: s.h * pb.h })
      if (z) z.saved = s
    } else if (s.k === 'mark') {
      z = detected().find((d) => d.saved.k === 'mark' && d.saved.name === s.name)
    } else {
      // where it was, if the element there is of the same kind (and title); else the zone of that kind and title
      const el = Array.isArray(s.path) ? atPath(page, s.path) : null
      if (el && el.tagName.toLowerCase() === s.tag && (!s.label || labelOf(el).text === s.label) && !hiddenEl(el)) {
        const full = elementBox(el)
        const box = full && (shownBox(el, full, page) ?? hidden(full))
        if (full && box) z = { el, box, full, label: labelOf(el).text, saved: s }
      }
      if (!z && s.label) z = detected().find((d) => d.saved.k === 'auto' && d.saved.tag === s.tag && d.saved.label === s.label)
      if (z) z = { ...z, saved: s }
    }
    if (!z) return null
    out.push(z)
  }
  return out
}

/** The element of a zone and what shows of it again (after a scroll). */
export function refresh(z: Zone, page: HTMLElement): Zone {
  if (!z.el) return z
  const r = z.part && z.el.getBoundingClientRect()
  const full = r && z.part ? { ...z.part, x: r.left + z.part.x, y: r.top + z.part.y } : elementBox(z.el)
  const box = full && shownBox(z.el, full, page)
  return full && box ? { ...z, full, box } : z
}
/** Whether all of a zone shows (not cut by a scrolling box or the window), to a pixel. */
export const wholeShown = (z: Zone) => !z.el || (z.box.w >= z.full.w - 1 && z.box.h >= z.full.h - 1)
