// The screen capture into a note (computers only): ⌘⇧S (keymap action `capture`) takes the zones kept for the page
// shown (the framed pane in the split view) and adds their picture at the end of the last note opened; with none kept
// yet, or one not there any more, the zone picker opens first. ⌘⇧A (`capture.zone`) opens the picker (ZonePicker.tsx),
// whose choice is kept for that page (shell/zones.ts, setting `ui.capture.zones`), across tabs and launches.
//   - The pixels are the webview's own (the `capture_snapshot` command, src-tauri/src/capture.rs): canvases, the WebGL
//     globe and fonts exactly as on screen. The side drawer, the Claude window and the picker are hidden meanwhile.
//     A zone partly scrolled out of its box is scrolled into view for its own snapshot, then the scroll is put back.
//   - Several zones make one picture: the zones only, in page order, side by side when they were side by side, a small
//     gap between them, what lies between them left out.
//   - The picture goes to the last note opened (`notes.selected`) as an image block, with an empty paragraph under it;
//     a note in Recently Deleted or locked, or none, and a new note is made. The side drawer slides in on that note, the
//     caret under the picture, and a message names the note. The Notes tab and the drawer hear of it (notesChanged).
// In a browser (the dev bridge) there is no snapshot command: a test can give one as window.__dwSnapshot (base64 PNG of
// the viewport, e.g. Playwright's page.screenshot).
import { createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { t } from '../core/i18n'
import { get as getSetting, set as setSetting } from '../core/settings'
import { inTauri } from '../core/ipc'
import { TABS, findPage, tabLabel, subLabel } from './nav'
import { showDrawerTool } from './SideDrawer'
import { ZonePicker } from './ZonePicker'
import { focusedPage, pageIdOf, savedZones, saveZones, resolveZones, refresh, wholeShown, type Zone, type Box } from './zones'
import * as notes from '../api/notes'
import type { Block, FileBlock, Note, TextBlock } from '../api/notes'
import './capture.css'

const ct = (s: string, ...a: unknown[]) => t('capture', s, ...a)
const GAP = 8   // CSS px between the zones of a picture
const me = {}   // this module, as the sender of its notesChanged

let busy = false
let picker: { root: Root; host: HTMLElement } | null = null

/** ⌘⇧S: the zones kept for the page shown, captured; the picker when there are none (or one is gone). */
export function captureKept() {
  if (busy || picker) return   // the picker open takes ⌘⇧S itself (its zones)
  const page = focusedPage()
  if (!page) return
  const id = pageIdOf(page)
  const kept = savedZones(id)
  const zones = resolveZones(page, kept)
  if (zones) { void capture(page, zones); return }
  openPicker(page, kept.length ? ct('A zone kept for this page is not there now: choose again.') : '')
}
/** ⌘⇧A: the picker, for the page shown. */
export function chooseZones() {
  if (busy || picker) return
  const page = focusedPage()
  if (page) openPicker(page, '')
}

function openPicker(page: HTMLElement, message: string) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  document.documentElement.classList.add('dw-capturing')
  const root = createRoot(host)
  const close = () => {
    if (picker?.host !== host) return
    picker = null
    root.unmount()
    host.remove()
    document.documentElement.classList.remove('dw-capturing')
  }
  const done = (zones: Zone[]) => {
    close()
    saveZones(pageIdOf(page), zones.map((z) => z.saved))
    void capture(page, zones)
  }
  picker = { root, host }
  root.render(createElement(ZonePicker, { page, message, onDone: done, onCancel: close }))
}

// ---- the picture ----
const frames = (n = 2) => new Promise<void>((res) => { const f = () => (--n <= 0 ? res() : requestAnimationFrame(f)); requestAnimationFrame(f) })

/** The webview as it shows now. */
async function snapshot(): Promise<ImageBitmap> {
  let bytes: Uint8Array
  if (inTauri) {
    const { invoke } = await import('@tauri-apps/api/core')
    bytes = new Uint8Array(await invoke<ArrayBuffer>('capture_snapshot'))
  } else {
    const f = (window as unknown as { __dwSnapshot?: () => Promise<string> }).__dwSnapshot
    if (!f) throw new Error(ct('the screen capture works in the app only'))
    bytes = notes.fromBase64(await f())
  }
  return createImageBitmap(new Blob([bytes as BlobPart], { type: 'image/png' }))
}

/** What shows of a zone, cut from a snapshot: a canvas at the snapshot's resolution. */
function crop(shot: ImageBitmap, b: Box): HTMLCanvasElement {
  const s = shot.width / window.innerWidth
  const x = Math.max(0, Math.round(b.x * s)), y = Math.max(0, Math.round(b.y * s))
  const w = Math.max(1, Math.min(shot.width - x, Math.round(b.w * s))), h = Math.max(1, Math.min(shot.height - y, Math.round(b.h * s)))
  const c = document.createElement('canvas')
  c.width = w; c.height = h
  c.getContext('2d')!.drawImage(shot, x, y, w, h, 0, 0, w, h)
  return c
}

/** The boxes that scroll around an element, inner first, up to the page (included). */
function scrollers(el: Element, page: HTMLElement): HTMLElement[] {
  const out: HTMLElement[] = []
  for (let p = el.parentElement; p; p = p.parentElement) {
    const s = getComputedStyle(p)
    if ((/(auto|scroll)/.test(s.overflowY) && p.scrollHeight > p.clientHeight) || (/(auto|scroll)/.test(s.overflowX) && p.scrollWidth > p.clientWidth)) out.push(p)
    if (p === page) break
  }
  return out
}
/** Scrolls the boxes around a zone so that as much of it shows as can; gives what puts them back. */
function bringIntoView(z: Zone, page: HTMLElement): () => void {
  const el = z.el!
  const anchor = getComputedStyle(el).display === 'contents' ? el.firstElementChild ?? el : el
  const list = scrollers(anchor, page)
  const was = list.map((p) => [p.scrollLeft, p.scrollTop] as const)
  let full = z.full
  for (const p of list) {
    const r = p.getBoundingClientRect()
    const top = r.top + p.clientTop, left = r.left + p.clientLeft
    const dy = full.h > p.clientHeight || full.y < top ? full.y - top : full.y + full.h > top + p.clientHeight ? full.y + full.h - (top + p.clientHeight) : 0
    const dx = full.w > p.clientWidth || full.x < left ? full.x - left : full.x + full.w > left + p.clientWidth ? full.x + full.w - (left + p.clientWidth) : 0
    const y0 = p.scrollTop, x0 = p.scrollLeft
    p.scrollTop += dy; p.scrollLeft += dx
    full = { ...full, x: full.x - (p.scrollLeft - x0), y: full.y - (p.scrollTop - y0) }
  }
  return () => list.forEach((p, i) => { p.scrollLeft = was[i][0]; p.scrollTop = was[i][1] })
}

/** Each zone's picture (in the order given): one snapshot for those that show whole, one more for each of the others;
 *  `scale`: the snapshot's pixels per CSS px. */
async function grab(page: HTMLElement, zones: Zone[]): Promise<{ pics: HTMLCanvasElement[]; scale: number }> {
  const out: HTMLCanvasElement[] = new Array(zones.length)
  let scale = 1
  const now = zones.map((z) => refresh(z, page))
  const later = now.map((z, i) => (wholeShown(z) ? -1 : i)).filter((i) => i >= 0)
  if (later.length < now.length) {
    const shot = await snapshot()
    scale = shot.width / window.innerWidth
    now.forEach((z, i) => { if (!later.includes(i)) out[i] = crop(shot, z.box) })
    shot.close()
  }
  for (const i of later) {
    const back = bringIntoView(now[i], page)
    try {
      await frames(2)
      const z = refresh(now[i], page)
      const shot = await snapshot()
      scale = shot.width / window.innerWidth
      out[i] = crop(shot, z.box)
      shot.close()
    } finally { back() }
  }
  return { pics: out, scale }
}

/** The zones' pictures as one: in page order, rows of the zones side by side, a small gap, the page's background. */
function montage(zones: Zone[], pics: HTMLCanvasElement[], scale: number): HTMLCanvasElement {
  if (pics.length === 1) return pics[0]
  const order = zones.map((_, i) => i).sort((a, b) => zones[a].full.y - zones[b].full.y || zones[a].full.x - zones[b].full.x)
  // a row: the zones whose heights overlap (by a third of the smaller), left to right
  const rows: number[][] = []
  for (const i of order) {
    const z = zones[i].full
    const row = rows[rows.length - 1]
    const fits = row && row.every((j) => {
      const o = zones[j].full
      const ov = Math.min(o.y + o.h, z.y + z.h) - Math.max(o.y, z.y)
      return ov > Math.min(o.h, z.h) / 3 && (o.x + o.w <= z.x + 2 || z.x + z.w <= o.x + 2)
    })
    if (fits) row.push(i); else rows.push([i])
  }
  for (const r of rows) r.sort((a, b) => zones[a].full.x - zones[b].full.x)
  const gap = Math.round(GAP * scale)
  const rowW = (r: number[]) => r.reduce((s, i) => s + pics[i].width, 0) + gap * (r.length - 1)
  const rowH = (r: number[]) => Math.max(...r.map((i) => pics[i].height))
  const W = Math.max(...rows.map(rowW)), H = rows.reduce((s, r) => s + rowH(r), 0) + gap * (rows.length - 1)
  const c = document.createElement('canvas')
  c.width = W; c.height = H
  const g = c.getContext('2d')!
  g.fillStyle = background()
  g.fillRect(0, 0, W, H)
  let y = 0
  for (const r of rows) {
    let x = 0
    for (const i of r) { g.drawImage(pics[i], x, y); x += pics[i].width + gap }
    y += rowH(r) + gap
  }
  return c
}
/** The page's background colour (the gaps of a picture). */
function background(): string {
  for (let el: Element | null = focusedPage(); el; el = el.parentElement) {
    const bg = getComputedStyle(el).backgroundColor
    if (bg && bg !== 'transparent' && !/rgba\(.*,\s*0\)$/.test(bg)) return bg
  }
  return getComputedStyle(document.documentElement).getPropertyValue('--bg').trim() || '#000'
}

const toBlob = (c: HTMLCanvasElement, type: string, q?: number) =>
  new Promise<Blob>((res, rej) => c.toBlob((b) => (b ? res(b) : rej(new Error('encoding failed'))), type, q))

// ---- the note ----
const newId = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 8)
const locked = (x: object) => !!(x as { locked?: unknown }).locked
const emptyText = (b: Block | undefined) => !!b && b.type === 'text' && !b.text && (!b.style || b.style === 'body') && !b.indent
/** "AI › ML" */
function pageName(id: string): string {
  const p = findPage(id)
  if (!p) return id
  const tb = TABS[p.main]
  return tb.subs.length > 1 ? `${tabLabel(tb)} › ${subLabel(tb, tb.subs[p.sub])}` : tabLabel(tb)
}
const stamp = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}.${String(d.getMinutes()).padStart(2, '0')}.${String(d.getSeconds()).padStart(2, '0')}`

/** The last note opened, if a picture can go there (not deleted, not locked). */
async function lastNote(): Promise<Note | null> {
  const id = getSetting<string>('notes.selected', '')
  if (!id) return null
  const e = (await notes.list()).find((x) => x.id === id)
  if (!e || e.deleted || locked(e)) return null
  const n = await notes.get(id)
  return n && !n.deleted && !locked(n) && Array.isArray(n.blocks) ? n : null
}

/** The picture added at the end of the last note (or of a new one): the note. */
async function addToNote(png: Blob, w: number, h: number, page: string): Promise<Note> {
  let bytes = new Uint8Array(await png.arrayBuffer())
  const now = new Date()
  const target = await lastNote()
  const id = target?.id ?? newId()
  const stored = await notes.putFile(id, notes.toBase64(bytes))
  bytes = new Uint8Array(0)
  const name = `${pageName(page).replace(/[\\/:*?"<>|›]+/g, '-').replace(/\s*-\s*/g, ' - ')} ${stamp(now)}.${stored.mime === 'image/jpeg' ? 'jpg' : 'png'}`
  const pic: FileBlock = { id: newId(), type: 'file', file: stored.file, name, mime: stored.mime, size: stored.size, r: Math.round((h * 1000) / w) }
  const under: TextBlock = { id: newId(), type: 'text', text: '' }
  let blocks: Block[]
  if (target) {
    blocks = [...target.blocks]
    // a last paragraph left empty stays the last one, under the picture
    if (emptyText(blocks[blocks.length - 1])) blocks.splice(blocks.length - 1, 0, pic)
    else blocks.push(pic, under)
  } else blocks = [pic, under]
  const t0 = now.getTime()
  const n: Note = target ? { ...target, blocks, updated: t0 } : { id, title: pageName(page), created: t0, updated: t0, blocks }
  await notes.save(n)
  notes.notesChanged({ kind: 'note', note: n, from: me })
  if (!target) notes.notesChanged({ kind: 'list', from: me })
  return n
}

/** The drawer on the note, the caret in the paragraph under the picture, the picture in view. */
function showNote(id: string) {
  setSetting('notes.selected', id)
  showDrawerTool('notes', true)
  const scroll = () => {
    const tool = document.querySelector('.dw-drawer-tool[data-tool="notes"]')
    if (!tool) return
    for (const el of tool.querySelectorAll<HTMLElement>('*')) {
      if (el.scrollHeight > el.clientHeight + 4 && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) el.scrollTop = el.scrollHeight
    }
  }
  for (const ms of [250, 700, 1400]) setTimeout(scroll, ms)
}

// ---- feedback ----
function toast(text: string, bad = false) {
  document.querySelectorAll('.dw-cap-toast').forEach((e) => e.remove())
  const el = document.createElement('div')
  el.className = `dw-cap-toast${bad ? ' bad' : ''}`
  el.setAttribute('role', 'status')
  el.textContent = text
  document.body.appendChild(el)
  setTimeout(() => el.remove(), 3000)
}
function flash(boxes: Box[]) {
  for (const b of boxes) {
    const el = document.createElement('div')
    el.className = 'dw-cap-flash'
    Object.assign(el.style, { left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` })
    document.body.appendChild(el)
    setTimeout(() => el.remove(), 450)
  }
}

/** The zones' picture into the last note. */
async function capture(page: HTMLElement, zones: Zone[]) {
  if (busy) return
  busy = true
  const id = pageIdOf(page)
  document.documentElement.classList.add('dw-capturing')
  try {
    await frames(2)
    const { pics, scale } = await grab(page, zones)
    document.documentElement.classList.remove('dw-capturing')
    flash(zones.map((z) => refresh(z, page).box))
    const canvas = montage(zones, pics, scale)
    let blob = await toBlob(canvas, 'image/png')
    if (blob.size > notes.FILE_MAX * 0.7) blob = await toBlob(canvas, 'image/jpeg', 0.92)   // base64 grows it by a third
    const n = await addToNote(blob, canvas.width / scale, canvas.height / scale, id)
    showNote(n.id)
    toast(ct('Capture added to %1', n.title.trim() || ct('Untitled')))
  } catch (e) {
    console.error('[capture]', e)
    toast(ct('The capture failed: %1', e instanceof Error ? e.message : String(e)), true)
  } finally {
    document.documentElement.classList.remove('dw-capturing')
    busy = false
  }
}
