// The dev audits (the Qt app's app/LayoutAudit and app/PerfAudit), started by the flags (src-tauri/src/lib.rs):
//
// `--layout-audit dir [--audit-sizes 1024x600,1280x720] [--audit-pages a/b,c/d] [--audit-load ms]`: every page (or the
// listed ones) alone in the window at each size; <dir>/report.txt says what a layout gets wrong at that size:
//   MIN     the page needs more than the size (its content is wider or taller than the page area): cut off
//   CUT     an element partly outside its clipping parents, not inside a scroll area (cut off, unreachable)
//   TEXT    an element whose text is wider (or taller) than its box (clipped or squeezed text); a text with a tooltip
//           is elided on purpose and not listed
//   HSCROLL a scroll area of the page that scrolls sideways at this size
// Kept on purpose: new pages broke the window's minimum size before. It can't see text a canvas paints: look at the
// pages too (tools/shot.mjs takes the captures the Qt audit saved beside its report).
//
// `--perf-audit dir [--audit-pages …] [--perf-load ms] [--perf-idle ms]`: every page in turn; <dir>/perf.tsv (the Qt
// columns) + report.txt:
//   build ms   from the navigation to the page's commit in the DOM; paint ms: to the first frame after it
//   stalls     the interface thread's worst stall (a 5 ms timer's lateness) and the time lost in stalls over 50 ms,
//              while the page loads (--perf-load) and while it just sits there (--perf-idle)
//   cpu %      the app process (Rust: services, network, parsing); the webview's own process is not counted (its
//              cost shows as stalls)
//   rss MB     the app process's memory after the idle window
// Pages stay alive (as in normal use); at the end, every page created and a light one shown, "hidden cpu %" is what
// all the hidden pages still cost together.
//
// The scan also runs in a browser (`window.__dwAudit.scan()`), so a Playwright run can take captures beside it.
import { call } from '../core/ipc'
import { hook } from '../core/page'
import { allPageIds, findPage } from './nav'
import { shellHooks } from './hooks'

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
const frame = () => new Promise<number>((r) => requestAnimationFrame((t) => r(t)))

function nameOf(el: Element): string {
  let s = el.tagName.toLowerCase()
  const cls = typeof el.className === 'string' ? el.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).join('.') : ''
  if (cls) s += '.' + cls
  const text = (el.textContent ?? '').replace(/\s+/g, ' ').trim()
  if (text && el.children.length <= 2) s += ` "${text.slice(0, 40)}"`
  // where it sits: the two nearest ancestors with a class
  let n = 0
  for (let a = el.parentElement; a && n < 2 && !a.classList.contains('dw-page'); a = a.parentElement) {
    const c = typeof a.className === 'string' ? a.className.trim().split(/\s+/)[0] : ''
    if (c) { s += ` in ${c}`; n++ }
  }
  return s
}

const scrolls = (v: string) => v === 'auto' || v === 'scroll'
const isControl = (el: Element) => /^(BUTTON|INPUT|SELECT|TEXTAREA|CANVAS|IMG|SVG|VIDEO|IFRAME)$/i.test(el.tagName)
function ownText(el: Element): boolean {
  for (const n of el.childNodes) if (n.nodeType === Node.TEXT_NODE && (n.textContent ?? '').trim()) return true
  return false
}
/** A tooltip explains an elided text (kit Tip wraps its child in a display: contents span; a title attribute). */
function hasTip(el: Element): boolean {
  for (let a: Element | null = el; a && !a.classList.contains('dw-page'); a = a.parentElement) {
    if (a.getAttribute('title') || a.hasAttribute('data-tip')) return true
    if (a instanceof HTMLElement && a.tagName === 'SPAN' && a.style.display === 'contents') return true
  }
  return false
}

/** What the shown page gets wrong at the window's present size: one line per finding, prefixed by `tag`. */
export function scan(tag: string, page?: HTMLElement | null): string[] {
  const out: string[] = []
  const root = page ?? document.querySelector<HTMLElement>('.dw-page:not([hidden])')
  if (!root) return [`${tag} NOPAGE`]
  const pr = root.getBoundingClientRect()
  if (root.scrollWidth > root.clientWidth + 1 || root.scrollHeight > root.clientHeight + 1) {
    out.push(`${tag} MIN page needs ${root.scrollWidth}x${root.scrollHeight}, has ${root.clientWidth}x${root.clientHeight}`)
    // what holds it wide: the deepest elements past the page's right (or bottom) edge
    const scrolled = (e: Element) => {
      for (let a = e.parentElement; a && a !== root; a = a.parentElement) { const s = getComputedStyle(a); if (scrolls(s.overflowX) || scrolls(s.overflowY)) return true }
      return false
    }
    const past = [...root.querySelectorAll('*')].filter((e) => {
      const r = e.getBoundingClientRect()
      return r.width > 0 && (r.right > pr.right + 1 || r.bottom > pr.bottom + 1) && !scrolled(e) &&
        ![...e.children].some((c) => { const q = c.getBoundingClientRect(); return q.right > pr.right + 1 || q.bottom > pr.bottom + 1 })
    })
    for (const e of past.slice(0, 6)) {
      const r = e.getBoundingClientRect()
      out.push(`${tag}   WIDE ${nameOf(e)} at ${Math.round(r.left - pr.left)},${Math.round(r.top - pr.top)} size ${Math.round(r.width)}x${Math.round(r.height)}`)
    }
  }
  const vw = innerWidth, vh = innerHeight
  for (const el of root.querySelectorAll('*')) {
    const r = el.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0) continue
    const cs = getComputedStyle(el)
    if (cs.visibility === 'hidden' || cs.display === 'contents') continue
    let l = Math.max(r.left, 0), t = Math.max(r.top, 0), rr = Math.min(r.right, vw), b = Math.min(r.bottom, vh)
    let inScroll = false
    for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
      const s = getComputedStyle(a)
      if (scrolls(s.overflowX) || scrolls(s.overflowY)) inScroll = true
      if (s.overflowX !== 'visible' || s.overflowY !== 'visible') {
        const ar = a.getBoundingClientRect()
        if (s.overflowX !== 'visible') { l = Math.max(l, ar.left); rr = Math.min(rr, ar.right) }
        if (s.overflowY !== 'visible') { t = Math.max(t, ar.top); b = Math.min(b, ar.bottom) }
      }
    }
    if (rr <= l || b <= t) continue   // hidden behind a scroll position or a stack
    const leaf = el.children.length === 0 || isControl(el)
    if (!inScroll && leaf && (rr - l < r.width - 1 || b - t < r.height - 1))
      out.push(`${tag} CUT ${nameOf(el)} shows ${Math.round(rr - l)}x${Math.round(b - t)} of ${Math.round(r.width)}x${Math.round(r.height)}`)
    if (el instanceof HTMLElement && cs.display !== 'inline' && (ownText(el) || el.tagName === 'BUTTON') && !hasTip(el)) {
      const clipsX = cs.overflowX !== 'visible' || cs.textOverflow === 'ellipsis'
      if (clipsX && !scrolls(cs.overflowX) && el.scrollWidth > el.clientWidth + 1)
        out.push(`${tag} TEXT ${nameOf(el)} needs ${el.scrollWidth} px wide, has ${el.clientWidth}`)
      else if (cs.overflowY !== 'visible' && !scrolls(cs.overflowY) && el.scrollHeight > el.clientHeight + 1)
        out.push(`${tag} TEXT ${nameOf(el)} needs ${el.scrollHeight} px high, has ${el.clientHeight}`)
    }
    if (el instanceof HTMLElement && scrolls(cs.overflowX) && el.scrollWidth > el.clientWidth + 1) {
      let outer = false
      for (let a = el.parentElement; a && a !== root; a = a.parentElement) if (scrolls(getComputedStyle(a).overflowX)) outer = true
      if (!outer) out.push(`${tag} HSCROLL ${nameOf(el)} scrolls ${el.scrollWidth - el.clientWidth} px sideways`)
    }
  }
  return out
}

/** Opens a page and waits for its commit in the DOM; returns the ms it took, or -1 when it never showed. */
async function open(id: string, timeoutMs = 15000): Promise<number> {
  const t0 = performance.now()
  shellHooks.navigate(id)
  for (;;) {
    await frame()
    if (document.querySelector(`.dw-page[data-page="${CSS.escape(id)}"]:not([hidden])`)?.firstElementChild) return performance.now() - t0
    if (performance.now() - t0 > timeoutMs) return -1
  }
}

async function resize(w: number, h: number) {
  const { getCurrentWindow, LogicalSize } = await import('@tauri-apps/api/window')
  await getCurrentWindow().setSize(new LogicalSize(w, h))
}

/** The interface thread's responsiveness: a 5 ms timer; how late it fires is how long the thread was busy. */
class StallMeter {
  worst = 0; lost = 0; over50 = 0
  private last = 0; private h = 0; private on = false
  start() {
    this.worst = this.lost = this.over50 = 0
    this.on = true
    this.last = performance.now()
    const tick = () => {
      if (!this.on) return
      const now = performance.now(), late = now - this.last - 5
      this.last = now
      if (late > this.worst) this.worst = late
      if (late > 50) { this.over50++; this.lost += late }
      this.h = window.setTimeout(tick, 5)
    }
    this.h = window.setTimeout(tick, 5)
  }
  stop() { this.on = false; clearTimeout(this.h) }
}

type Proc = { cpuSec: number | null; rssMb: number | null }
const proc = () => call<Proc>('app.audit.process').catch((): Proc => ({ cpuSec: null, rssMb: null }))
const pct = (a: Proc, b: Proc, ms: number) => (a.cpuSec == null || b.cpuSec == null ? 'n/a' : (((b.cpuSec - a.cpuSec) / (ms / 1000)) * 100).toFixed(1))
const mb = (p: Proc) => (p.rssMb == null ? 'n/a' : p.rssMb.toFixed(0))

function pages(): string[] {
  const only = (hook('DW_AUDIT_PAGES') ?? '').split(',').map((s) => s.trim()).filter(Boolean)
  return only.length ? only : allPageIds()
}

async function layoutAudit() {
  const sizes = (hook('DW_AUDIT_SIZES') ?? '1024x600,1280x720,1440x900,1728x1052').split(',')
    .map((s) => s.split('x').map(Number)).filter((a) => a.length === 2 && a[0] > 0 && a[1] > 0) as [number, number][]
  const load = Number(hook('DW_AUDIT_LOAD') ?? 5000)
  const out: string[] = []
  let total = 0
  for (const id of pages()) {
    if (!findPage(id)) { out.push(`${id} UNKNOWN`); continue }
    await resize(...(sizes[0] ?? [1600, 1042]))
    await open(id)
    await sleep(load)   // data, first layouts
    for (const [w, h] of sizes) {
      await resize(w, h)
      await sleep(600)
      const tag = `${id} @${w}x${h}`
      const lines: string[] = []
      if (innerWidth > w + 1 || innerHeight > h + 1) lines.push(`${tag} MIN window stays ${innerWidth}x${innerHeight}`)
      lines.push(...scan(tag))
      total += lines.filter((l) => !/^\S+ @\S+ {3}WIDE/.test(l)).length
      out.push(...lines)
    }
    await call('app.audit.write', { audit: 'layout', name: 'report.txt', text: out.join('\n') + '\n' })
  }
  out.push(`total ${total}`)
  await call('app.audit.write', { audit: 'layout', name: 'report.txt', text: out.join('\n') + '\n' })
}

async function perfAudit() {
  const load = Number(hook('DW_PERF_LOAD') ?? 6000), idle = Number(hook('DW_PERF_IDLE') ?? 8000)
  const ids = pages()
  const rows = ['page\tbuild_ms\tpaint_ms\tload_worst_stall_ms\tload_stalls_over50\tload_lost_ms\tload_cpu_pct\tidle_cpu_pct\tidle_worst_stall_ms\trss_mb']
  const meter = new StallMeter()
  const rss0 = await proc()
  await sleep(1500)
  for (const id of ids) {
    if (!findPage(id)) { rows.push(`${id}\tunknown`); continue }
    meter.start()
    const c0 = await proc()
    const t0 = performance.now()
    const build = await open(id)
    await frame()
    const paint = build < 0 ? -1 : performance.now() - t0
    await sleep(load)
    const c1 = await proc()
    const loadMs = performance.now() - t0
    const lw = meter.worst, lo = meter.over50, ll = meter.lost
    meter.start()
    const i0 = performance.now()
    await sleep(idle)
    const c2 = await proc()
    const iw = meter.worst
    meter.stop()
    rows.push([id, Math.round(build), Math.round(paint), Math.round(lw), lo, Math.round(ll), pct(c0, c1, loadMs), pct(c1, c2, performance.now() - i0), Math.round(iw), mb(c2)].join('\t'))
    await call('app.audit.write', { audit: 'perf', name: 'perf.tsv', text: rows.join('\n') + '\n' })
  }
  // every page created and kept, the lightest one shown: what the hidden pages cost together
  const light = ids.includes('sources/sources-graph') ? 'sources/sources-graph' : ids[0]
  await open(light)
  await sleep(3000)
  meter.start()
  const h0 = await proc(), t0 = performance.now()
  await sleep(Math.max(idle, 15000))
  const h1 = await proc()
  meter.stop()
  const report = [
    `rss at start of audit: ${mb(rss0)} MB (the app process; the webview's process is not counted)`,
    `all pages created, ${light} shown: hidden cpu ${pct(h0, h1, performance.now() - t0)} %, worst stall ${Math.round(meter.worst)} ms, rss ${mb(h1)} MB`,
  ]
  await call('app.audit.write', { audit: 'perf', name: 'report.txt', text: report.join('\n') + '\n' })
}

/** Runs the audit the flags asked for, then the app quits. */
export async function runAudits() {
  try {
    if (hook('DW_LAYOUT_AUDIT')) await layoutAudit()
    if (hook('DW_PERF_AUDIT')) await perfAudit()
  } catch (e) { console.error('[audit]', e) }
  await call('app.audit.done').catch(() => {})
}

;(window as any).__dwAudit = { scan }
