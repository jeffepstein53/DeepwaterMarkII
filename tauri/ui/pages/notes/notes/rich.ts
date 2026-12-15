// The formatted text of a paragraph (api/notes.ts: Run, TextBlock): the operations on it, its HTML in the editable
// paragraph (RichText.tsx) and back, the caret as a character offset, and what a paste brings (blocks from HTML).
//
// The page's paragraph is the copy the browser edits: typing goes in natively, then the paragraph is read back into
// runs (parse) and, when the browser wrote it differently (a <b>, a <font>, a stray <br>), written again the one way
// (render) with the caret put back. Formatting, splitting, joining and pasting are done on the runs, never with
// document.execCommand.
//
// A run is rendered as a <span> whose classes give its marks (m-b, m-i, m-u, m-s, hl-<colour>, lk with data-href), a
// plain run as bare text. A line break inside a paragraph is a "\n" in the text (white-space: pre-wrap); a paragraph
// ending in one gets a <br data-end> after it, else the browser would not show the empty last line.
import type { Block, Hl, Run, TextStyle } from '../../../api/notes'
import { tagRanges } from './listing'

export type Marks = Omit<Run, 't'>
export type MarkKey = keyof Marks
const KEYS: MarkKey[] = ['b', 'i', 'u', 's', 'hl', 'a']
export const HLS: Hl[] = ['y', 'g', 'b', 'p', 'v']

export const marksOf = (r: Marks): Marks => {
  const m: Marks = {}
  for (const k of KEYS) if (r[k] !== undefined) (m as Record<string, unknown>)[k] = r[k]
  return m
}
export const sameMarks = (x: Marks, y: Marks) => KEYS.every((k) => x[k] === y[k])
const hasMarks = (r: Marks) => KEYS.some((k) => r[k] !== undefined)

/** Runs merged where their marks are the same, empty ones dropped. */
export function norm(runs: Run[]): Run[] {
  const out: Run[] = []
  for (const r of runs) {
    if (!r.t) continue
    const last = out[out.length - 1]
    if (last && sameMarks(last, r)) out[out.length - 1] = { ...last, t: last.t + r.t }
    else out.push({ t: r.t, ...marksOf(r) })
  }
  return out
}
export const plain = (runs: Run[]) => runs.map((r) => r.t).join('')
/** Formatted text: a paragraph's, a table cell's. */
export interface Rich { text: string; runs?: Run[] }
export const runsOf = (b: Rich): Run[] => b.runs ?? (b.text ? [{ t: b.text }] : [])
/** The paragraph (or cell) with these runs: `text` follows, `runs` kept only when some text is formatted. */
export function withRuns<T extends Rich>(b: T, runs: Run[]): T {
  const r = norm(runs)
  const out: T = { ...b, text: plain(r) }
  if (r.some(hasMarks)) out.runs = r
  else delete out.runs
  return out
}
export const sameRuns = (a: Run[], b: Run[]) => a.length === b.length && a.every((r, i) => r.t === b[i].t && sameMarks(r, b[i]))

/** The runs between two character offsets. */
export function slice(runs: Run[], a: number, b = Infinity): Run[] {
  const out: Run[] = []
  let at = 0
  for (const r of runs) {
    const s = Math.max(a, at), e = Math.min(b, at + r.t.length)
    if (e > s) out.push({ ...r, t: r.t.slice(s - at, e - at) })
    at += r.t.length
  }
  return out
}
export const length = (runs: Run[]) => runs.reduce((n, r) => n + r.t.length, 0)
/** The runs with [a, b) replaced by `ins`. */
export const replace = (runs: Run[], a: number, b: number, ins: Run[]) => norm([...slice(runs, 0, a), ...ins, ...slice(runs, b)])

/** The marks text typed at `at` takes: those of the character before it (the first one's at the start); never a link. */
export function marksAt(runs: Run[], at: number): Marks {
  let pos = 0
  for (const r of runs) {
    if (at <= pos + r.t.length && (at > pos || pos === 0)) { const m = marksOf(r); delete m.a; return m }
    pos += r.t.length
  }
  return {}
}
/** Whether every character of [a, b) has the mark (with that value, when given). */
export function rangeHas(runs: Run[], a: number, b: number, k: MarkKey, v?: unknown): boolean {
  const part = slice(runs, a, b)
  return part.length > 0 && part.every((r) => (v === undefined ? r[k] !== undefined : r[k] === v))
}
/** [a, b) with the mark set to v (undefined takes it away). */
export function setMark(runs: Run[], a: number, b: number, k: MarkKey, v: unknown): Run[] {
  const mid = slice(runs, a, b).map((r) => {
    const n = { ...r } as Record<string, unknown>
    if (v === undefined) delete n[k]
    else n[k] = v
    return n as unknown as Run
  })
  return replace(runs, a, b, mid)
}
/** Bold, italic…: on [a, b) unless all of it has it already, then off. */
export const toggleMark = (runs: Run[], a: number, b: number, k: 'b' | 'i' | 'u' | 's') =>
  setMark(runs, a, b, k, rangeHas(runs, a, b, k) ? undefined : true)
/** The link around offset `at`: its range and URL. */
export function linkAt(runs: Run[], at: number): { a: number; b: number; href: string } | null {
  let pos = 0
  for (let i = 0; i < runs.length; i++) {
    const r = runs[i], end = pos + r.t.length
    if (r.a && at >= pos && at <= end) return { a: pos, b: end, href: r.a }
    pos = end
  }
  return null
}
/** A link typed or pasted: "https://", "http://" or "mailto:" kept, a bare "example.com" made https; null when unusable. */
export function cleanUrl(s: string): string | null {
  const v = s.trim()
  if (!v || /\s/.test(v)) return null
  if (/^note:[A-Za-z0-9_-]{1,64}$/.test(v)) return v   // a link to another note (>>)
  if (/^(https?:\/\/|mailto:)/i.test(v)) return v
  if (/^[a-z][a-z0-9+.-]*:/i.test(v)) return null   // javascript:, file:… never
  return /^[^/]+\.[a-z]{2,}(\/|$|\?|#)/i.test(v) ? 'https://' + v : null
}

// ---- HTML: the paragraph in the page ----

const escText = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/ /g, '&nbsp;')
const escAttr = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/ /g, '&nbsp;')
export function classesOf(r: Marks): string {
  const c: string[] = []
  if (r.b) c.push('m-b')
  if (r.i) c.push('m-i')
  if (r.u) c.push('m-u')
  if (r.s) c.push('m-s')
  if (r.hl) c.push('hl-' + r.hl)
  if (r.a) c.push('lk')
  return c.join(' ')
}
/** The paragraph's HTML. A #tag is wrapped in <span class="tg"> (shown in colour, not a mark: read back as text). */
export function render(runs: Run[]): string {
  let h = ''
  const tags = tagRanges(plain(runs))
  let at = 0
  for (const r of runs) {
    const c = classesOf(r)
    // the run's text, its tags wrapped
    let inner = ''
    const end = at + r.t.length
    let p = at
    for (const [ts, te] of tags) {
      if (te <= p || ts >= end) continue
      const s = Math.max(ts, p), e = Math.min(te, end)
      if (s > p) inner += escText(r.t.slice(p - at, s - at))
      inner += `<span class="tg">${escText(r.t.slice(s - at, e - at))}</span>`
      p = e
    }
    if (p < end) inner += escText(r.t.slice(p - at))
    at = end
    h += c ? `<span class="${c}"${r.a ? ` data-href="${escAttr(r.a)}"` : ''}>${inner}</span>` : inner
  }
  if (runs.length && runs[runs.length - 1].t.endsWith('\n')) h += '<br data-end="">'
  return h
}

/** The text nodes and <br> of the paragraph in order, with the characters each stands for (a <br> at the very end, or
 *  ours after a final "\n", stands for none). */
function leaves(root: Node): { node: Node; len: number }[] {
  const out: { node: Node; len: number }[] = []
  const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT)
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    if (n.nodeType === Node.TEXT_NODE) out.push({ node: n, len: (n as Text).data.length })
    else if ((n as Element).tagName === 'BR') out.push({ node: n, len: (n as Element).hasAttribute('data-end') ? 0 : 1 })
  }
  const last = out[out.length - 1]
  if (last && last.node.nodeType !== Node.TEXT_NODE) last.len = 0
  return out
}

const BLOCK_TAGS = new Set(['DIV', 'P', 'LI', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'BLOCKQUOTE', 'PRE', 'TR', 'UL', 'OL', 'TABLE', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER'])
/** The marks an element adds: from its tag, our classes, or the style the browser wrote. */
function marksOfEl(el: HTMLElement, m: Marks): Marks {
  const n = { ...m }
  const tag = el.tagName
  if (tag === 'B' || tag === 'STRONG') n.b = true
  if (tag === 'I' || tag === 'EM') n.i = true
  if (tag === 'U' || tag === 'INS') n.u = true
  if (tag === 'S' || tag === 'STRIKE' || tag === 'DEL') n.s = true
  if (tag === 'MARK') n.hl = 'y'
  if (tag === 'A') { const u = cleanUrl(el.getAttribute('href') ?? ''); if (u) n.a = u }
  const cl = el.classList
  if (cl.contains('m-b')) n.b = true
  if (cl.contains('m-i')) n.i = true
  if (cl.contains('m-u')) n.u = true
  if (cl.contains('m-s')) n.s = true
  for (const h of HLS) if (cl.contains('hl-' + h)) n.hl = h
  if (cl.contains('lk')) { const u = cleanUrl(el.getAttribute('data-href') ?? ''); if (u) n.a = u }
  const st = el.style
  if (st) {
    const fw = st.fontWeight
    if (fw === 'bold' || fw === 'bolder' || Number(fw) >= 600) n.b = true
    else if (fw === 'normal' || (fw && Number(fw) < 600)) delete n.b
    if (st.fontStyle === 'italic') n.i = true
    const td = st.textDecorationLine || st.textDecoration || ''
    if (td.includes('underline')) n.u = true
    if (td.includes('line-through')) n.s = true
  }
  return n
}

/** The paragraph in the page read back into runs. */
export function parse(root: HTMLElement): Run[] {
  const out: Run[] = []
  const lastBr = (() => { const l = leaves(root); const z = l[l.length - 1]; return z && z.len === 0 && z.node.nodeType !== Node.TEXT_NODE ? z.node : null })()
  const walk = (n: Node, m: Marks) => {
    for (let c = n.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === Node.TEXT_NODE) out.push({ t: (c as Text).data.replace(/ /g, ' '), ...m })
      else if (c.nodeType === Node.ELEMENT_NODE) {
        const el = c as HTMLElement
        if (el.tagName === 'BR') { if (el !== lastBr && !el.hasAttribute('data-end')) out.push({ t: '\n', ...m }); continue }
        // a block the browser made inside the paragraph: a new line before it
        if (BLOCK_TAGS.has(el.tagName) && out.length && !plain(out).endsWith('\n')) out.push({ t: '\n' })
        walk(el, marksOfEl(el, m))
      }
    }
  }
  walk(root, {})
  return norm(out)
}

// ---- the caret, as a character offset ----

function toOffset(root: Node, c: Node, o: number): number {
  const pt = document.createRange()
  pt.setStart(c, o)
  let acc = 0
  for (const { node, len } of leaves(root)) {
    if (node === c) return acc + Math.min(o, len)
    const p = node.parentNode!
    const idx = Array.prototype.indexOf.call(p.childNodes, node)
    if (pt.comparePoint(p, idx + 1) <= 0) acc += len
    else break
  }
  return acc
}
function toPoint(root: Node, pos: number): [Node, number] {
  let acc = 0
  for (const { node, len } of leaves(root)) {
    if (node.nodeType === Node.TEXT_NODE) { if (pos <= acc + len) return [node, pos - acc] }
    else if (len && pos === acc) { const p = node.parentNode!; return [p, Array.prototype.indexOf.call(p.childNodes, node)] }
    acc += len
  }
  const last = root.lastChild
  if (last && last.nodeType === Node.ELEMENT_NODE && (last as Element).tagName === 'BR') return [root, root.childNodes.length - 1]
  return [root, root.childNodes.length]
}
/** The selection in the paragraph as [start, end] offsets; null when it is not in it. */
export function getSel(root: HTMLElement): [number, number] | null {
  const s = window.getSelection()
  if (!s || !s.rangeCount) return null
  const r = s.getRangeAt(0)
  if (!root.contains(r.startContainer) || !root.contains(r.endContainer)) return null
  const a = toOffset(root, r.startContainer, r.startOffset)
  const b = r.collapsed ? a : toOffset(root, r.endContainer, r.endOffset)
  return [Math.min(a, b), Math.max(a, b)]
}
export function setSel(root: HTMLElement, a: number, b = a) {
  const s = window.getSelection()
  if (!s) return
  const r = document.createRange()
  const [n1, o1] = toPoint(root, a)
  r.setStart(n1, o1)
  if (b !== a) { const [n2, o2] = toPoint(root, b); r.setEnd(n2, o2) }
  else r.collapse(true)
  s.removeAllRanges()
  s.addRange(r)
}
/** The DOM range of [a, b) in the paragraph. */
export function rangeOf(root: HTMLElement, a: number, b: number): Range {
  const r = document.createRange()
  const [n1, o1] = toPoint(root, a)
  r.setStart(n1, o1)
  const [n2, o2] = toPoint(root, b)
  r.setEnd(n2, o2)
  return r
}
/** The screen box of [a, b) (of the caret when a = b), for a menu beside it. */
export function rectOf(root: HTMLElement, a: number, b: number): DOMRect {
  const r = document.createRange()
  const [n1, o1] = toPoint(root, a)
  r.setStart(n1, o1)
  const [n2, o2] = toPoint(root, b)
  r.setEnd(n2, o2)
  const rect = r.getBoundingClientRect()
  return rect.width || rect.height ? rect : root.getBoundingClientRect()
}

// ---- styles ----

export const newId = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 8)
/** The note a link goes to ("note:<id>"), or null for a web link. */
export const noteOfLink = (href: string | undefined) => (href?.startsWith('note:') ? href.slice(5) : null)

export const LIST_STYLES: TextStyle[] = ['bullet', 'dash', 'number', 'check']
export const isList = (s: TextStyle) => LIST_STYLES.includes(s)
export const styleOf = (b: Block): TextStyle => (b.type === 'text' ? b.style ?? 'body' : 'body')
/** A heading's level (1 the largest), 0 for any other block: a folded heading hides what follows it down to the next
 *  heading of its level or a larger one. */
export const levelOf = (b: Block) => {
  const s = styleOf(b)
  return b.type !== 'text' ? 0 : s === 'title' ? 1 : s === 'heading' ? 2 : s === 'subheading' ? 3 : 0
}
export const MAX_INDENT = 6

/** What typed at the start of a body paragraph turns it into (Markdown, as Apple Notes and Notion understand it). */
export function shortcut(text: string): { style: TextStyle; len: number; checked?: boolean } | null {
  const m = /^(#{1,3} |[-*•] |\d+[.)] |\[ ?\] |\[x\] |> |```)/i.exec(text)
  if (!m) return null
  const p = m[1], len = p.length
  if (p.startsWith('#')) return { style: len === 2 ? 'title' : len === 3 ? 'heading' : 'subheading', len }
  if (p === '- ') return { style: 'dash', len }
  if (p === '* ' || p === '• ') return { style: 'bullet', len }
  if (/^\d/.test(p)) return { style: 'number', len }
  if (p.startsWith('[')) return { style: 'check', len, checked: /x/i.test(p) }
  if (p === '> ') return { style: 'quote', len }
  return { style: 'mono', len }
}

// ---- a paste ----

export interface Piece { style: TextStyle; indent: number; checked?: boolean; runs: Run[] }
/** Pasted HTML (a web page, a document, another note) as paragraphs: its headings, lists, quotes and code kept as
 *  styles, bold, italic, underline, strikethrough and links kept in the text, everything else dropped. */
export function piecesOfHtml(html: string): Piece[] {
  const doc = new DOMParser().parseFromString(html, 'text/html')
  const out: Piece[] = []
  let cur: Piece | null = null
  const start = (style: TextStyle, indent: number, checked?: boolean) => { cur = { style, indent, checked, runs: [] }; out.push(cur) }
  const SKIP = new Set(['SCRIPT', 'STYLE', 'HEAD', 'TITLE', 'META', 'LINK', 'NOSCRIPT', 'TEMPLATE', 'SVG', 'IMG', 'BUTTON', 'SELECT', 'TEXTAREA'])
  const walk = (n: Node, m: Marks, ctx: { style: TextStyle; indent: number; pre: boolean; list: 'ul' | 'ol' | null; depth: number }) => {
    for (let c = n.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === Node.TEXT_NODE) {
        let t = (c as Text).data.replace(/ /g, ' ')
        if (!ctx.pre) t = t.replace(/\s+/g, ' ')
        if (!t || (!ctx.pre && t === ' ' && (!cur || !plain((cur as Piece).runs) || plain((cur as Piece).runs).endsWith(' ')))) continue
        if (!cur) start(ctx.style, ctx.indent)
        ;(cur as unknown as Piece).runs.push({ t, ...m })
        continue
      }
      if (c.nodeType !== Node.ELEMENT_NODE) continue
      const el = c as HTMLElement
      const tag = el.tagName
      if (SKIP.has(tag)) continue
      if (tag === 'BR') { if (!cur) start(ctx.style, ctx.indent); (cur as unknown as Piece).runs.push({ t: '\n', ...m }); continue }
      if (tag === 'INPUT') { if (cur && (el as HTMLInputElement).type === 'checkbox') { (cur as Piece).style = 'check'; (cur as Piece).checked = (el as HTMLInputElement).checked } continue }
      if (tag === 'UL' || tag === 'OL') { walk(el, m, { ...ctx, list: tag === 'UL' ? 'ul' : 'ol', depth: ctx.list ? ctx.depth + 1 : 0 }); cur = null; continue }
      if (BLOCK_TAGS.has(tag)) {
        const style: TextStyle = tag === 'H1' ? 'title' : tag === 'H2' ? 'heading' : /^H[3-6]$/.test(tag) ? 'subheading'
          : tag === 'BLOCKQUOTE' ? 'quote' : tag === 'PRE' ? 'mono' : tag === 'LI' ? (ctx.list === 'ol' ? 'number' : 'bullet') : ctx.style
        const indent = tag === 'LI' ? Math.min(MAX_INDENT, ctx.depth) : ctx.indent
        start(style, indent)
        walk(el, marksOfEl(el, m), { ...ctx, style, indent, pre: ctx.pre || tag === 'PRE' })
        cur = null
        continue
      }
      walk(el, marksOfEl(el, m), ctx)
    }
  }
  walk(doc.body, {}, { style: 'body', indent: 0, pre: false, list: null, depth: 0 })
  return out
    .map((p) => {
      let r = norm(p.runs)
      // trimmed: the spaces and line breaks at either end of a paragraph
      const t = plain(r), lead = t.length - t.replace(/^[\s]+/, '').length, trail = t.replace(/[\s]+$/, '').length
      r = slice(r, lead, Math.max(lead, trail))
      return { ...p, runs: norm(r) }
    })
    .filter((p) => p.runs.length || p.style === 'check')
}
/** Pasted plain text as paragraphs, one per line. */
export const piecesOfText = (text: string): Piece[] =>
  text.replace(/\r\n?/g, '\n').split('\n').map((l) => ({ style: 'body' as TextStyle, indent: 0, runs: l ? [{ t: l }] : [] }))
