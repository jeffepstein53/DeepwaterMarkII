// Notes › Notes: the note shown, its title and its blocks, one under the other (NotesPage.tsx holds the list and saves).
//
// A paragraph (RichText.tsx, text kept as in rich.ts) has a style, as in Apple Notes: body, Title, Heading,
// Subheading, Monospaced, Quote, a bulleted, dashed or numbered list item, a checklist item; and an indent (Tab /
// Shift+Tab). Its text can be bold (⌘B), italic (⌘I), underlined (⌘U), struck (⌘⇧X), highlighted in five colours, or a
// link (⌘K). Selected text shows a bar with all of these; "Aa" in the note's bar sets the paragraph's style (on a phone,
// the only way without a keyboard). The Apple Notes keys set the style: ⌘⇧T Title, ⌘⇧H Heading, ⌘⇧J Subheading, ⌘⇧B
// Body, ⌘⇧M Monospaced, ⌘⇧L checklist (⌘⇧U ticks it), ⌘⇧7 / 8 / 9 bulleted, dashed, numbered list; and so does Markdown
// typed at the start of a paragraph ("# ", "## ", "### ", "* ", "- ", "1. ", "[] ", "> ", "```").
//   - Enter makes a new paragraph under it, with the text after the caret (a list goes on, a heading is followed by
//     body text; an empty list item ends the list); Shift+Enter a new line in the paragraph (Enter too in Monospaced,
//     where Enter on an empty last line leaves it). Backspace at the start turns a styled paragraph into body text,
//     then takes away its indent, then joins it to the one above.
//   - A heading folds (the chevron beside it): what follows it is hidden down to the next heading as large or larger.
//   - Ticking a checklist item moves it under the items not ticked (`notes.checkSort`, on by default; ⋮⋮ turns it off).
//   - A paste keeps the headings, lists, quotes, bold, italic, underline, strikethrough and links of what was copied; a
//     link pasted on selected text makes it a link.
//   - ⌘Z / ⌘⇧Z undo and redo the changes to the blocks (typing is taken back a burst at a time); a drawing keeps its
//     own (DrawBlock.tsx).
// Beside each block (on hover; always on a touch device) a + adds a block under it, and ⋮⋮ moves it by dragging (a
// folded heading with its section), or with a click opens Move up / Move down / Turn into / Delete. A deleted block can
// be put back for 8 s (UNDO, at the bottom). "/" in an empty paragraph lists the kinds of block, filtered as you type.
//
// Besides paragraphs and drawings a note holds:
//   - Tables (TableView.tsx): each cell is formatted text, a field of its own ("<block id>~<row>~<column>", find.ts);
//     Tab and Shift+Tab go from cell to cell (Tab in the last one adds a row), Enter makes a new line in the cell, the
//     arrows leave the table at its top and bottom.
//   - Images and PDFs (FileView.tsx), attached with "/" or + (Image or PDF), pasted, or dropped on the note (the window
//     gives a dropped file's path on the desktop: notes.file.put_path). A file dropped or pasted in a paragraph cuts it
//     where the caret is.
//   - Links to other notes: ">>" lists the notes (filtered by what follows), Enter or a click writes a link with the
//     note's title, which follows the note when it is renamed; a click on it opens the note. A link to a note that
//     no longer exists is struck through.
// ⌘F finds in the note (paragraphs and cells; capitals and accents ignored): Enter / ⌘G the next, Shift+Enter / ⌘⇧G the
// one before, a section folded over one is unfolded; ⇄ opens Replace (one at a time, or all). Esc closes it.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as KEvent, type ClipboardEvent as CEvent } from 'react'
import { t, lang } from '../../../core/i18n'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { inTauri, openWebLink } from '../../../core/ipc'
import * as api from '../../../api/notes'
import type { Block, Cell, FileBlock, Hl, Note, NoteEntry, Run, TableBlock, TextBlock, TextStyle } from '../../../api/notes'
import { DrawBlock, coarse } from './DrawBlock'
import { RichText, type RichHandle } from './RichText'
import { TableView, type TableOp } from './TableView'
import { FileView } from './FileView'
import { cellFid, cellOf, fieldsOf, findAll, foldUnits, type Hit } from './find'
import {
  HLS, MAX_INDENT, cleanUrl, isList, length, levelOf, linkAt, marksAt, marksOf, noteOfLink, piecesOfHtml, piecesOfText, plain,
  rangeHas, rangeOf, rectOf, replace, runsOf, setMark, shortcut, slice, styleOf, toggleMark, withRuns, type Marks, type Piece, type Rich,
} from './rich'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
const MOD = isMac ? '⌘' : 'Ctrl+'
const SHIFT = isMac ? '⇧' : 'Shift+'
export const newId = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 8)
export const textBlock = (text = '', style?: TextStyle, indent?: number): TextBlock => {
  const b: TextBlock = { id: newId(), type: 'text', text }
  if (style && style !== 'body') b.style = style
  if (indent) b.indent = indent
  if (style === 'check') b.checked = false
  return b
}
const drawBlock = (): Block => ({ id: newId(), type: 'draw', h: 450, strokes: [] })
const emptyCell = (): Cell => ({ text: '' })
const tableBlock = (rows = 3, cols = 3): TableBlock => ({ id: newId(), type: 'table', rows: Array.from({ length: rows }, () => Array.from({ length: cols }, emptyCell)) })
export const when = (ms: number) => new Date(ms).toLocaleString(lang() === 'fr' ? 'fr-FR' : 'en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
/** What can be attached: the kinds notes.rs keeps. */
const FILE_TYPES = /^(image\/(png|jpeg|gif|webp)|application\/pdf)$/
const FILE_EXT = /\.(png|jpe?g|gif|webp|pdf)$/i
// who tells the notes' places that a note was made here (api.notesChanged)
const SENDER = {}
// the editor the user last worked in: the one ⌘F opens in when nothing has the focus
let lastEditor: object | null = null

type Kind = TextStyle | 'draw' | 'table' | 'file'
/** The kinds that are blocks of their own, not a paragraph's style ("Turn into" does not list them). */
const BLOCK_KINDS = new Set<Kind>(['draw', 'table', 'file'])
interface KindDef { kind: Kind; label: () => string; hint: () => string; icon: string; md?: string; words: string }
const KINDS: KindDef[] = [
  { kind: 'body', label: () => nt('Text'), hint: () => nt('A paragraph of text'), icon: '¶', words: 'text paragraph body' },
  { kind: 'title', label: () => nt('Title'), hint: () => nt('The largest heading'), icon: 'H1', md: '#', words: 'title h1' },
  { kind: 'heading', label: () => nt('Heading'), hint: () => nt('A section heading'), icon: 'H2', md: '##', words: 'heading h2' },
  { kind: 'subheading', label: () => nt('Subheading'), hint: () => nt('A smaller heading'), icon: 'H3', md: '###', words: 'subheading h3' },
  { kind: 'bullet', label: () => nt('Bulleted list'), hint: () => nt('A list with bullets'), icon: '•', md: '*', words: 'bulleted list bullet ul' },
  { kind: 'dash', label: () => nt('Dashed list'), hint: () => nt('A list with dashes'), icon: '–', md: '-', words: 'dashed list dash' },
  { kind: 'number', label: () => nt('Numbered list'), hint: () => nt('A list with numbers'), icon: '1.', md: '1.', words: 'numbered list number ol' },
  { kind: 'check', label: () => nt('Checklist'), hint: () => nt('Items to tick off'), icon: '☑', md: '[]', words: 'checklist todo to-do check task' },
  { kind: 'quote', label: () => nt('Quote'), hint: () => nt('A quotation, set off by a bar'), icon: '❝', md: '>', words: 'quote blockquote citation' },
  { kind: 'mono', label: () => nt('Monospaced'), hint: () => nt('Code, figures in columns'), icon: '</>', md: '```', words: 'monospaced mono code' },
  { kind: 'draw', label: () => nt('Drawing'), hint: () => nt('Draw with the mouse, a pen or a finger'), icon: '✎', words: 'drawing draw sketch' },
  { kind: 'table', label: () => nt('Table'), hint: () => nt('Rows and columns of text'), icon: '▦', words: 'table grid rows columns' },
  { kind: 'file', label: () => nt('Image or PDF'), hint: () => nt('A picture or a PDF from your files'), icon: '▣', words: 'image picture photo pdf file attachment' },
]
/** The kinds whose name (in the language shown or in English) has what was typed after "/": those starting with it
 *  first. */
function kindsFor(q: string, withBlocks: boolean): KindDef[] {
  const s = q.trim().toLowerCase()
  const score = (k: KindDef) => {
    if (!s) return 0
    const names = [k.label().toLowerCase(), ...k.words.split(' ')]
    return names.some((n) => n.startsWith(s)) ? 0 : names.some((n) => n.split(/\s+/).some((w) => w.startsWith(s))) ? 1 : names.some((n) => n.includes(s)) ? 2 : -1
  }
  return KINDS.map((k) => ({ k, sc: score(k) })).filter((x) => x.sc >= 0 && (withBlocks || !BLOCK_KINDS.has(x.k.kind))).sort((a, b) => a.sc - b.sc).map((x) => x.k)
}
const HL_NAMES: Record<Hl, () => string> = { y: () => nt('Yellow'), g: () => nt('Green'), b: () => nt('Blue'), p: () => nt('Pink'), v: () => nt('Purple') }

type Focus = { id: string; at: 'start' | 'end' | number; to?: number } | null
type Menu = { id: string; mode: 'add' | 'block' | 'slash' | 'turn'; sel: number; q?: string } | null
/** The bar over selected text, the link under the caret, or the link being written. */
type Bar = { kind: 'fmt' | 'link' | 'edit'; id: string; a: number; b: number; href?: string; x: number; y: number; below: boolean } | null
/** ">>" typed in a field (`fid`) at `at`: the notes whose title has `q`, the one `sel` chosen. */
type Picker = { fid: string; at: number; q: string; sel: number; x: number; y: number } | null
/** Where attached files go: next to a block (`anchor` null: at the end), in place of an empty paragraph, or into a
 *  paragraph cut at `at`. */
type Place = { anchor: string | null; before?: boolean } | { replace: string } | { split: string; at: number }
/** Find in the note: what is looked for, what replaces it, the found place shown. */
type Find = { q: string; rep: string; i: number; replace: boolean }
/** An attached file being added: its name and how it is stored. */
type Source = { name: string; put: (note: string) => Promise<{ file: string; mime: string; size: number }> }

const isText = (b: Block | undefined): b is TextBlock => b?.type === 'text'
const indentOf = (b: Block) => (isText(b) ? b.indent ?? 0 : 0)
function sectionEnd(l: Block[], i: number): number {
  const lv = levelOf(l[i])
  let j = i + 1
  while (j < l.length && !(levelOf(l[j]) && levelOf(l[j]) <= lv)) j++
  return j
}
/** Which blocks show (not in a folded section) and the numbers of the numbered list items. */
function layout(l: Block[]) {
  const vis: boolean[] = [], nums: number[] = []
  let fold: number | null = null
  const ctr = new Map<number, number>()
  l.forEach((b, i) => {
    const lv = levelOf(b)
    if (fold !== null && lv && lv <= fold) fold = null
    vis[i] = fold === null
    if (vis[i] && lv && isText(b) && b.folded) fold = lv
    const ind = indentOf(b)
    if (isText(b) && styleOf(b) === 'number') {
      const n = (ctr.get(ind) ?? 0) + 1
      ctr.set(ind, n)
      nums[i] = n
      for (const k of [...ctr.keys()]) if (k > ind) ctr.delete(k)
    } else for (const k of [...ctr.keys()]) if (k >= ind) ctr.delete(k)
  })
  return { vis, nums }
}
/** Ticked items under the others, in the checklist around block i (an item moves with the items indented under it). */
function sortChecks(l: Block[], i: number): Block[] {
  const isC = (k: number) => isText(l[k]) && styleOf(l[k]) === 'check'
  let a = i, z = i + 1
  while (a > 0 && isC(a - 1)) a--
  while (z < l.length && isC(z)) z++
  const min = Math.min(...l.slice(a, z).map(indentOf))
  if (indentOf(l[i]) !== min) return l
  const units: Block[][] = []
  for (let k = a; k < z; k++) { if (indentOf(l[k]) === min || !units.length) units.push([l[k]]); else units[units.length - 1].push(l[k]) }
  const done = (u: Block[]) => !!(u[0] as TextBlock).checked
  return [...l.slice(0, a), ...units.filter((u) => !done(u)).flat(), ...units.filter(done).flat(), ...l.slice(z)]
}
function checkGroup(l: Block[], i: number): [number, number] {
  const isC = (k: number) => isText(l[k]) && styleOf(l[k]) === 'check'
  let a = i, z = i + 1
  while (a > 0 && isC(a - 1)) a--
  while (z < l.length && isC(z)) z++
  return [a, z]
}
const pieceBlock = (p: Piece, runs: Run[]): TextBlock => {
  const b = textBlock('', p.style, p.indent)
  if (p.style === 'check') b.checked = !!p.checked
  return withRuns(b, runs)
}

export function Editor({ note, edit, current, saveFailed, focusTitle, back, readOnly = false, banner, onTag, notes, openNote, onMenu }: {
  /** `quiet`: a change that is not the user's (a linked note's new title): the date edited stays. */
  note: Note; edit: (f: (n: Note) => Note, quiet?: boolean) => void; current: () => Note | null; saveFailed: boolean
  focusTitle: { current: boolean }; back?: () => void
  /** Shown, not written in (a note in Recently Deleted); `banner` above it says why. */
  readOnly?: boolean; banner?: React.ReactNode
  /** ⌘-click (Ctrl-click) on a #tag: the notes with it. */
  onTag?: (tag: string) => void
  /** All the notes (">>" lists them; a link's title follows its note's), and how to open one. */
  notes?: NoteEntry[] | null; openNote?: (id: string) => void
  /** ⋯ in the bar: the note's menu (lock, export, print), as in the list. */
  onMenu?: (e: React.MouseEvent) => void
}) {
  const fields = useRef(new Map<string, RichHandle>())
  const title = useRef<HTMLTextAreaElement>(null)
  const mainEl = useRef<HTMLDivElement>(null)
  const scrollEl = useRef<HTMLDivElement>(null)
  const [focus, setFocus] = useState<Focus>(null)
  const [menu, setMenu] = useState<Menu>(null)
  const [bar, setBar] = useState<Bar>(null)
  const [aa, setAa] = useState(false)
  const [linkText, setLinkText] = useState('')
  const [drag, setDrag] = useState<{ id: string; to: number; y: number } | null>(null)
  // the block just deleted, for a few seconds: UNDO puts it back where it was
  const [removed, setRemoved] = useState<{ block: Block; at: number; until: number } | null>(null)
  const [checkSort, setCheckSortState] = useState(() => getSetting<boolean>('notes.checkSort', true))
  const blocksEl = useRef<HTMLDivElement>(null)
  const blocks = note.blocks
  const { vis, nums } = useMemo(() => layout(blocks), [blocks])
  const B = () => current()?.blocks ?? blocks
  const lastText = useRef('')   // the paragraph last written in: what "Aa" changes
  const lastField = useRef('')  // the paragraph or cell last written in: what the format buttons of "Aa" change
  // ⌘B with nothing selected: what the next typed text gets
  const pending = useRef<{ id: string; at: number; marks: Marks } | null>(null)
  const [picker, setPicker] = useState<Picker>(null)
  const [fnd, setFnd] = useState<Find | null>(null)
  const findInput = useRef<HTMLInputElement>(null)
  const [notice, setNotice] = useState('')
  const [dropY, setDropY] = useState<number | null>(null)
  const fileInput = useRef<HTMLInputElement>(null)
  const filePlace = useRef<Place>({ anchor: null })
  const self = useRef({}).current

  // ---- undo / redo of the blocks ----
  const hist = useRef({ past: [] as Block[][], future: [] as Block[][], at: 0, kind: '' })
  const setBlocks = (f: (b: Block[]) => Block[], kind = 'op') => {
    const before = B()
    edit((n) => ({ ...n, blocks: f(n.blocks) }))
    const after = B()
    if (after === before) return
    const h = hist.current, now = Date.now()
    if (!(kind !== 'op' && h.kind === kind && now - h.at < 1200)) { h.past.push(before); if (h.past.length > 200) h.past.shift() }
    h.at = now
    h.kind = kind
    h.future = []
  }
  const travel = (from: 'past' | 'future') => {
    const h = hist.current
    const snap = h[from].pop()
    if (!snap) return
    const now = B()
    h[from === 'past' ? 'future' : 'past'].push(now)
    h.kind = ''
    // a drawing keeps its own history: as it is now
    const draws = new Map(now.filter((b) => b.type === 'draw').map((b) => [b.id, b]))
    const next = snap.map((b) => (b.type === 'draw' && draws.has(b.id) ? draws.get(b.id)! : b))
    edit((n) => ({ ...n, blocks: next }))
    // the caret where the change was
    const i = next.findIndex((b, k) => b !== now[k])
    const at = i < 0 ? next.length - 1 : i
    const nb = next[at] ?? next[next.length - 1]
    if (isText(nb)) {
      const old = now.find((b) => b.id === nb.id)
      let p = 0
      if (isText(old)) { while (p < nb.text.length && p < old.text.length && nb.text[p] === old.text[p]) p++; if (nb.text.length > old.text.length) p += nb.text.length - old.text.length }
      else p = nb.text.length
      setFocus({ id: nb.id, at: Math.min(p, nb.text.length) })
    }
  }

  useLayoutEffect(() => {
    if (focusTitle.current) { focusTitle.current = false; title.current?.focus() }
  }, [])
  useLayoutEffect(() => {
    if (!focus) return
    const h = fields.current.get(focus.id)
    if (!h) return
    h.el.focus({ preventScroll: false })
    const n = h.el.textContent?.length ?? 0
    const p = focus.at === 'start' ? 0 : focus.at === 'end' ? n : Math.min(focus.at, n)
    h.select(p, focus.to !== undefined ? Math.min(focus.to, n) : p)
    setFocus(null)
  }, [focus])

  const find = (id: string) => { const l = B(); const i = l.findIndex((x) => x.id === id); return { l, i, b: l[i] } }
  const update = (id: string, b: Block, kind = 'op') => setBlocks((l) => l.map((x) => (x.id === id ? b : x)), kind)
  // ---- a field: a paragraph (its block id) or a table's cell (find.ts cellFid) ----
  const richOf = (fid: string, l = B()): Rich | null => {
    const c = cellOf(fid)
    if (c) { const t = l.find((x) => x.id === c.id); return t?.type === 'table' ? t.rows[c.r]?.[c.c] ?? null : null }
    const b = l.find((x) => x.id === fid)
    return isText(b) ? b : null
  }
  /** The field's runs written in a list of blocks (unchanged when the field is not in it). */
  const withField = (l: Block[], fid: string, runs: Run[]): Block[] => {
    const c = cellOf(fid)
    return l.map((x) => {
      if (c && x.id === c.id && x.type === 'table') return { ...x, rows: x.rows.map((row, r) => (r !== c.r ? row : row.map((cell, k) => (k !== c.c ? cell : withRuns(cell, runs))))) }
      if (!c && x.id === fid && isText(x)) return withRuns(x, runs)
      return x
    })
  }
  const setRich = (fid: string, runs: Run[], kind = 'op') => setBlocks((l) => withField(l, fid, runs), kind)
  const make = (kind: Kind): Block => (kind === 'draw' ? drawBlock() : kind === 'table' ? tableBlock() : textBlock('', kind === 'file' ? 'body' : kind))
  const insertAfter = (id: string | null, kind: Kind) => {
    if (kind === 'file') { pickFiles({ anchor: id }); return }
    const b = make(kind)
    setBlocks((l) => {
      let i = id ? l.findIndex((x) => x.id === id) : l.length - 1
      if (i >= 0 && isText(l[i]) && (l[i] as TextBlock).folded) i = sectionEnd(l, i) - 1
      const out = [...l.slice(0, i + 1), b]
      // a drawing or a table last: a paragraph under it, to go on writing
      if (b.type !== 'text' && i + 1 >= l.length) out.push(textBlock())
      return [...out, ...l.slice(i + 1)]
    })
    if (b.type === 'text') setFocus({ id: b.id, at: 'start' })
    if (b.type === 'table') setFocus({ id: cellFid(b.id, 0, 0), at: 'start' })
  }
  /** The paragraph in another style (its text kept; `clear`: emptied, after "/"). */
  const restyle = (id: string, style: TextStyle, clear = false) => {
    const { b } = find(id)
    if (!isText(b)) return
    const nb: TextBlock = clear ? withRuns(b, []) : { ...b }
    if (style === 'body') delete nb.style
    else nb.style = style
    if (style === 'check') nb.checked = !!b.checked && styleOf(b) === 'check'
    else delete nb.checked
    if (!levelOf(nb)) delete nb.folded
    update(id, nb)
    const s = fields.current.get(id)?.sel()
    setFocus({ id, at: clear ? 0 : s?.[0] ?? 'end', to: clear ? undefined : s?.[1] })
  }
  const turnInto = (id: string, kind: Kind) => {
    if (!BLOCK_KINDS.has(kind)) { restyle(id, kind as TextStyle, true); return }
    if (kind === 'file') {
      // "/image": the paragraph emptied, the files in its place
      const { b } = find(id)
      if (isText(b)) update(id, withRuns(b, []))
      pickFiles({ replace: id })
      return
    }
    const d = make(kind)
    setBlocks((l) => {
      const i = l.findIndex((x) => x.id === id)
      const out = l.slice()
      out.splice(i, 1, d)
      if (i + 1 >= l.length) out.push(textBlock())
      return out
    })
    if (d.type === 'table') setFocus({ id: cellFid(d.id, 0, 0), at: 'start' })
  }
  const remove = (id: string) => {
    const { l, i } = find(id)
    if (i < 0) return
    const prev = l[i - 1], next = l[i + 1]
    const gone = l[i]
    setBlocks((x) => { const out = x.filter((y) => y.id !== id); return out.length ? out : [textBlock()] })
    if (isText(prev)) setFocus({ id: prev.id, at: 'end' })
    else if (isText(next)) setFocus({ id: next.id, at: 'start' })
    // an empty paragraph, drawing or table is not worth an UNDO
    const worth = gone.type === 'draw' ? gone.strokes.length > 0 : gone.type === 'text' ? gone.text.trim() !== ''
      : gone.type === 'table' ? gone.rows.some((r) => r.some((c) => c.text.trim())) : true
    if (worth) setRemoved({ block: gone, at: i, until: Date.now() + 8000 })
  }

  // ---- tables ----
  const tableOp = (id: string, op: TableOp, r: number, c: number) => {
    if (op === 'delete') { remove(id); return }
    const { b } = find(id)
    if (b?.type !== 'table') return
    let rows = b.rows.map((x) => x.slice())
    const cols = rows[0]?.length ?? 0
    const swap = <T,>(l: T[], i: number, j: number) => { const v = l[i]; l[i] = l[j]; l[j] = v }
    const blank = () => Array.from({ length: cols }, emptyCell)
    let fr = r, fc = c, head = !!b.head
    if (op === 'row-above') rows.splice(r, 0, blank())
    else if (op === 'row-below') { rows.splice(r + 1, 0, blank()); fr = r + 1 }
    else if (op === 'row-up' && r > 0) { swap(rows, r, r - 1); fr = r - 1 }
    else if (op === 'row-down' && r < rows.length - 1) { swap(rows, r, r + 1); fr = r + 1 }
    else if (op === 'row-del' && rows.length > 1) { rows.splice(r, 1); fr = Math.min(r, rows.length - 1) }
    else if (op === 'col-left') rows = rows.map((x) => [...x.slice(0, c), emptyCell(), ...x.slice(c)])
    else if (op === 'col-right') { rows = rows.map((x) => [...x.slice(0, c + 1), emptyCell(), ...x.slice(c + 1)]); fc = c + 1 }
    else if (op === 'col-move-left' && c > 0) { rows.forEach((x) => swap(x, c, c - 1)); fc = c - 1 }
    else if (op === 'col-move-right' && c < cols - 1) { rows.forEach((x) => swap(x, c, c + 1)); fc = c + 1 }
    else if (op === 'col-del' && cols > 1) { rows = rows.map((x) => x.filter((_, k) => k !== c)); fc = Math.min(c, cols - 2) }
    else if (op === 'head') head = !head
    const nb: TableBlock = { ...b, rows }
    if (head) nb.head = true
    else delete nb.head
    update(id, nb)
    setFocus({ id: cellFid(id, fr, fc), at: 'end' })
  }

  // ---- attached files ----
  const say = (s: string) => setNotice(s)
  useEffect(() => {
    if (!notice) return
    const h = setTimeout(() => setNotice(''), 5000)
    return () => clearTimeout(h)
  }, [notice])
  const pickFiles = (p: Place) => { filePlace.current = p; fileInput.current?.click() }
  const fromFile = (f: File): Source => ({
    name: f.name || (f.type === 'application/pdf' ? 'document.pdf' : 'image.' + (f.type.split('/')[1] || 'png')),
    put: async (nid) => {
      if (f.size > api.FILE_MAX) throw new Error(nt('%1 is larger than 25 MB', f.name))
      return api.putFile(nid, api.toBase64(new Uint8Array(await f.arrayBuffer())))
    },
  })
  const fromPath = (path: string): Source => ({ name: path.split(/[\\/]/).pop() || path, put: (nid) => api.putPath(nid, path) })
  /** The files stored, then put in the note where `place` says, in one change (one undo). */
  const addFiles = async (sources: Source[], place: Place) => {
    if (readOnly || !sources.length) return
    const nid = note.id
    const made: FileBlock[] = []
    const errors: string[] = []
    if (sources.length > 1 || sources.some((s) => /\.pdf$/i.test(s.name))) say(nt('Adding %1…', sources.length === 1 ? sources[0].name : String(sources.length)))
    const page = blocksEl.current?.clientWidth || 700
    for (const s of sources) {
      try {
        const st = await s.put(nid)
        const fb: FileBlock = { id: newId(), type: 'file', file: st.file, name: s.name, mime: st.mime, size: st.size }
        if (st.mime.startsWith('image/')) {
          const dim = await new Promise<{ w: number; h: number }>((res) => {
            api.fileUrl(nid, st.file, st.mime).then((u) => {
              const im = new Image()
              im.onload = () => res({ w: im.naturalWidth, h: im.naturalHeight })
              im.onerror = () => res({ w: 0, h: 0 })
              im.src = u
            }, () => res({ w: 0, h: 0 }))
          })
          if (dim.w && dim.h) {
            fb.r = Math.round((dim.h / dim.w) * 1000)
            // a small picture at its own size, not stretched across the page
            const w = Math.round((dim.w / page) * 1000)
            if (w < 1000) fb.w = Math.max(100, w)
          }
        }
        made.push(fb)
      } catch (e) {
        errors.push(`${s.name}: ${e instanceof Error ? e.message : String(e)}`)
      }
    }
    // another note opened meanwhile: the files stay unused (notes.rs takes them away a day later)
    if (current()?.id !== nid) return
    say(errors.length ? nt('Not attached: %1', errors.join('; ')) : '')
    if (!made.length) return
    let after: string | null = null
    setBlocks((l) => {
      let out = l.slice()
      let at: number
      if ('replace' in place) {
        at = out.findIndex((x) => x.id === place.replace)
        if (at < 0) at = out.length
        else if (isText(out[at]) && !(out[at] as TextBlock).text) out.splice(at, 1)
        else at += 1
      } else if ('split' in place) {
        at = out.findIndex((x) => x.id === place.split)
        const b = out[at]
        if (at < 0 || !isText(b)) at = out.length
        else {
          const runs = runsOf(b)
          const head = withRuns(b, slice(runs, 0, place.at)), tail = slice(runs, place.at)
          const parts: Block[] = []
          if (head.text) parts.push(head)
          if (tail.length) parts.push(withRuns(textBlock('', styleOf(b) === 'check' ? 'body' : styleOf(b), b.indent), tail))
          out.splice(at, 1, ...parts)
          if (head.text) at += 1
        }
      } else {
        at = place.anchor ? out.findIndex((x) => x.id === place.anchor) : -1
        if (at < 0) at = out.length
        else if (!place.before) at = isText(out[at]) && (out[at] as TextBlock).folded ? sectionEnd(out, at) : at + 1
      }
      out = [...out.slice(0, at), ...made, ...out.slice(at)]
      const nextB = out[at + made.length]
      if (!nextB) { const p = textBlock(); out.push(p); after = p.id }
      else if (isText(nextB)) after = nextB.id
      return out
    })
    if (after) setFocus({ id: after, at: 'start' })
  }
  /** The block a point of the window is over: the files dropped there go before or after it. */
  const placeAt = (y: number): { place: Place; line: number } => {
    const rows = [...(blocksEl.current?.querySelectorAll<HTMLElement>(':scope > .nt-block') ?? [])]
    const top = blocksEl.current?.getBoundingClientRect().top ?? 0
    let last: HTMLElement | null = null
    for (const row of rows) {
      const r = row.getBoundingClientRect()
      if (!r.height) continue
      if (y < r.top + r.height / 2) return { place: { anchor: row.dataset.id ?? null, before: true }, line: r.top - top }
      last = row
    }
    return { place: { anchor: last?.dataset.id ?? null }, line: last ? last.getBoundingClientRect().bottom - top : 0 }
  }
  const okName = (n: string) => FILE_EXT.test(n)
  // dropped files: in a browser, the page's drop event; in the app, the window's (it gives their paths)
  const onDragOver = (e: React.DragEvent) => {
    if (readOnly || !e.dataTransfer.types.includes('Files')) return
    e.preventDefault()
    setDropY(placeAt(e.clientY).line)
  }
  const onDrop = (e: React.DragEvent) => {
    setDropY(null)
    if (readOnly || !e.dataTransfer.files.length) return
    e.preventDefault()
    const files = [...e.dataTransfer.files]
    const ok = files.filter((f) => FILE_TYPES.test(f.type))
    if (ok.length < files.length) say(nt('Only images (PNG, JPEG, GIF, WebP) and PDFs can be attached'))
    addFiles(ok.map(fromFile), placeAt(e.clientY).place)
  }
  const dropLive = useRef({ addFiles, placeAt, say })
  dropLive.current = { addFiles, placeAt, say }
  useEffect(() => {
    if (!inTauri || readOnly) return
    let un: (() => void) | null = null, gone = false
    const inside = (x: number, y: number) => {
      const el = mainEl.current
      if (!el || !el.offsetParent) return false
      const r = el.getBoundingClientRect()
      return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
    }
    import('@tauri-apps/api/webview').then(({ getCurrentWebview }) => getCurrentWebview().onDragDropEvent((ev) => {
      const p = ev.payload
      if (p.type === 'leave') { setDropY(null); return }
      const dpr = window.devicePixelRatio || 1
      const x = p.position.x / dpr, y = p.position.y / dpr
      if (!inside(x, y)) { setDropY(null); return }
      if (p.type !== 'drop') { setDropY(dropLive.current.placeAt(y).line); return }
      setDropY(null)
      const ok = p.paths.filter(okName)
      if (ok.length < p.paths.length) dropLive.current.say(nt('Only images (PNG, JPEG, GIF, WebP) and PDFs can be attached'))
      dropLive.current.addFiles(ok.map(fromPath), dropLive.current.placeAt(y).place)
    })).then((f) => { if (gone) f(); else un = f }, (e) => console.warn('[notes] drop', e))
    return () => { gone = true; un?.() }
  }, [readOnly])
  const restore = () => {
    if (!removed) return
    const { block, at } = removed
    setRemoved(null)
    setBlocks((l) => {
      const blank = l.length === 1 && isText(l[0]) && !l[0].text
      const base = blank ? [] : l.filter((x) => x.id !== block.id)
      return [...base.slice(0, at), block, ...base.slice(at)]
    })
    if (isText(block)) setFocus({ id: block.id, at: 'end' })
  }
  useEffect(() => {
    if (!removed) return
    const h = setTimeout(() => setRemoved(null), Math.max(0, removed.until - Date.now()))
    return () => clearTimeout(h)
  }, [removed])
  // the note changes under it (another note opened): nothing to put back
  useEffect(() => { setRemoved(null) }, [note.id])

  /** The block (a folded heading: with its section) moved before index `to`. */
  const moveTo = (id: string, to: number) => setBlocks((l) => {
    const i = l.findIndex((x) => x.id === id)
    if (i < 0) return l
    const j = isText(l[i]) && (l[i] as TextBlock).folded ? sectionEnd(l, i) : i + 1
    if (to >= i && to <= j) return l
    const seg = l.slice(i, j)
    const rest = [...l.slice(0, i), ...l.slice(j)]
    const k = to > i ? to - (j - i) : to
    return [...rest.slice(0, k), ...seg, ...rest.slice(k)]
  })
  const moveBy = (id: string, dir: -1 | 1) => {
    const { l, i } = find(id)
    const { vis: v } = layout(l)
    if (dir < 0) { let p = i - 1; while (p >= 0 && !v[p]) p--; if (p >= 0) moveTo(id, p); return }
    const j = isText(l[i]) && (l[i] as TextBlock).folded ? sectionEnd(l, i) : i + 1
    let n = j
    while (n < l.length && !v[n]) n++
    if (n >= l.length) return
    moveTo(id, isText(l[n]) && (l[n] as TextBlock).folded ? sectionEnd(l, n) : n + 1)
  }
  const pick = (id: string, mode: 'add' | 'slash' | 'turn', kind: Kind) => {
    setMenu(null)
    if (mode === 'add') insertAfter(id, kind)
    else if (mode === 'slash') turnInto(id, kind)
    else if (!BLOCK_KINDS.has(kind)) restyle(id, kind as TextStyle)
  }

  // ---- checklists and folds ----
  const toggleCheck = (id: string) => {
    setBlocks((l) => {
      const i = l.findIndex((x) => x.id === id)
      const b = l[i]
      if (!isText(b) || styleOf(b) !== 'check') return l
      const out = l.map((x) => (x.id === id ? { ...b, checked: !b.checked } : x))
      return checkSort ? sortChecks(out, i) : out
    })
  }
  const checkAll = (id: string, mode: 'untick' | 'drop') => setBlocks((l) => {
    const [a, z] = checkGroup(l, l.findIndex((x) => x.id === id))
    const group = l.slice(a, z)
    const next = mode === 'untick' ? group.map((b) => (isText(b) && b.checked ? { ...b, checked: false } : b)) : group.filter((b) => !(isText(b) && b.checked))
    const out = [...l.slice(0, a), ...next, ...l.slice(z)]
    return out.length ? out : [textBlock()]
  })
  const setCheckSort = (v: boolean) => { setCheckSortState(v); setSetting('notes.checkSort', v) }
  const toggleFold = (id: string) => {
    const { b } = find(id)
    if (!isText(b) || !levelOf(b)) return
    update(id, { ...b, folded: !b.folded || undefined })
  }
  const indent = (id: string, by: number) => {
    const { b } = find(id)
    if (!isText(b)) return
    const v = Math.max(0, Math.min(MAX_INDENT, (b.indent ?? 0) + by))
    if (v === (b.indent ?? 0)) return
    const s = fields.current.get(id)?.sel()
    const nb = { ...b }
    if (v) nb.indent = v
    else delete nb.indent
    update(id, nb)
    if (s) setFocus({ id, at: s[0], to: s[1] })
  }

  // ---- formatting ----
  const selOf = (id: string): [number, number] => {
    const b = richOf(id)
    return fields.current.get(id)?.sel() ?? (b ? [b.text.length, b.text.length] : [0, 0])
  }
  const format = (id: string, k: 'b' | 'i' | 'u' | 's') => {
    const b = richOf(id)
    if (!b) return
    const [a, z] = selOf(id)
    const runs = runsOf(b)
    if (a === z) {
      const base = pending.current?.id === id && pending.current.at === a ? pending.current.marks : marksAt(runs, a)
      const m = { ...base }
      if (m[k]) delete m[k]
      else m[k] = true
      pending.current = { id, at: a, marks: m }
      return
    }
    setRich(id, toggleMark(runs, a, z, k))
    setFocus({ id, at: a, to: z })
  }
  const highlight = (id: string, a: number, z: number, c: Hl | null) => {
    const b = richOf(id)
    if (!b || a === z) return
    const runs = runsOf(b)
    setRich(id, setMark(runs, a, z, 'hl', c && !rangeHas(runs, a, z, 'hl', c) ? c : undefined))
    setFocus({ id, at: a, to: z })
  }
  const setLink = (id: string, a: number, z: number, href: string | null) => {
    const b = richOf(id)
    if (!b) return
    let runs = runsOf(b)
    if (a === z && href) { runs = replace(runs, a, z, [{ t: href.replace(/^mailto:/, ''), a: href }]); z = a + href.replace(/^mailto:/, '').length }
    else runs = setMark(runs, a, z, 'a', href ?? undefined)
    setRich(id, runs)
    setFocus({ id, at: z })
  }
  // a link: to a web page, or (note:<id>) to another note
  const titleOf = (id: string) => notes?.find((e) => e.id === id)
  const follow = (href: string) => {
    const n = noteOfLink(href)
    if (!n) { openWebLink(href); return }
    if (!notes) return
    if (!titleOf(n)) { say(nt('This note no longer exists')); return }
    openNote?.(n)
  }
  const startLink = (id: string) => {
    const b = richOf(id)
    if (!b) return
    let [a, z] = selOf(id)
    const lk = linkAt(runsOf(b), a)
    if (lk && a === z) { a = lk.a; z = lk.b }
    const h = fields.current.get(id)
    if (!h || !mainEl.current) return
    const r = rectOf(h.el, a, z), m = mainEl.current.getBoundingClientRect()
    setLinkText(lk?.href ?? '')
    setBar({ kind: 'edit', id, a, b: z, href: lk?.href, x: r.left + r.width / 2 - m.left, y: r.bottom - m.top + 6, below: true })
  }
  const applyLink = () => {
    if (bar?.kind !== 'edit') return
    const v = linkText.trim()
    const u = v ? cleanUrl(v) : null
    if (v && !u) return
    setBar(null)
    setLink(bar.id, bar.a, bar.b, u)
  }

  // ---- what the paragraphs tell ----
  /** ">>" just typed: the notes to link to; what follows it filters them. */
  const watchPicker = (id: string, runs: Run[], sel: [number, number] | null, kind: string, data: string | null) => {
    const text = plain(runs)
    const caret = sel && sel[0] === sel[1] ? sel[0] : -1
    if (picker?.fid === id) {
      const ok = caret >= picker.at + 2 && text.slice(picker.at, picker.at + 2) === '>>'
      const q = ok ? text.slice(picker.at + 2, caret) : null
      if (q === null || q.includes('\n') || q.length > 60) setPicker(null)
      else if (q !== picker.q) setPicker({ ...picker, q, sel: 0 })
      return
    }
    if (kind !== 'insertText' || data !== '>' || caret < 2 || text.slice(caret - 2, caret) !== '>>' || !notes || readOnly) return
    const h = fields.current.get(id), m = mainEl.current?.getBoundingClientRect()
    if (!h || !m) return
    const r = rectOf(h.el, caret - 2, caret)
    setPicker({ fid: id, at: caret - 2, q: '', sel: 0, x: r.left - m.left, y: r.bottom - m.top + 4 })
  }
  const pickable = useMemo(() => {
    if (!picker || !notes) return []
    const q = foldUnits(picker.q.trim())
    const l = notes.filter((e) => e.id !== note.id && !e.deleted && (!q || foldUnits(e.title || nt('Untitled')).includes(q)))
    const starts = (e: NoteEntry) => (q && foldUnits(e.title).startsWith(q) ? 0 : 1)
    return l.sort((a, b) => starts(a) - starts(b) || b.updated - a.updated).slice(0, 8)
  }, [picker?.q, notes, !!picker])
  // a note made from ">>": offered when no note has that title
  const canCreate = !!picker && !!picker.q.trim() && !notes?.some((e) => !e.deleted && foldUnits(e.title) === foldUnits(picker.q.trim()))
  const pickerCount = pickable.length + (canCreate ? 1 : 0)
  const pickNote = async (id: string | null) => {
    const p = picker
    if (!p) return
    setPicker(null)
    let target = id, title = id ? titleOf(id)?.title || nt('Untitled') : p.q.trim()
    if (!target) {
      const now = Date.now()
      const n: Note = { id: newId(), title, created: now, updated: now, blocks: [textBlock()], ...(note.folder ? { folder: note.folder } : {}) }
      try { await api.save(n) } catch (e) { say(String(e)); return }
      api.notesChanged({ kind: 'list', from: SENDER })
      target = n.id
    }
    const b = richOf(p.fid)
    if (!b) return
    const end = Math.max(p.at + 2, fields.current.get(p.fid)?.sel()?.[0] ?? p.at + 2 + p.q.length)
    setRich(p.fid, replace(runsOf(b), p.at, end, [{ t: title, a: 'note:' + target }, { t: ' ' }]))
    setFocus({ id: p.fid, at: p.at + title.length + 1 })
  }
  // a linked note renamed: the link's text follows (a quiet change: the note's date stays)
  useEffect(() => {
    if (!notes || readOnly) return
    const titles = new Map(notes.map((e) => [e.id, e.title]))
    const fix = (runs: Run[]): Run[] | null => {
      let changed = false
      const out = runs.map((r) => {
        const n = noteOfLink(r.a)
        const t = n ? titles.get(n) : undefined
        if (!t || t === r.t) return r
        changed = true
        return { ...r, t }
      })
      return changed ? out : null
    }
    const fixAll = (l: Block[]): Block[] => {
      let changed = false
      const out = l.map((b) => {
        if (isText(b) && b.runs) { const r = fix(b.runs); if (r) { changed = true; return withRuns(b, r) } }
        if (b.type === 'table') {
          let tc = false
          const rows = b.rows.map((row) => row.map((c) => { if (!c.runs) return c; const r = fix(c.runs); if (!r) return c; tc = true; return withRuns(c, r) }))
          if (tc) { changed = true; return { ...b, rows } }
        }
        return b
      })
      return changed ? out : l
    }
    if (fixAll(B()) !== B()) edit((n) => ({ ...n, blocks: fixAll(n.blocks) }), true)
  }, [notes, note.id])
  // links to notes that no longer exist: struck through
  const deadCss = useMemo(() => {
    if (!notes) return ''
    const ids = new Set(notes.map((e) => e.id))
    const dead = new Set<string>()
    const look = (runs?: Run[]) => runs?.forEach((r) => { const n = noteOfLink(r.a); if (n && !ids.has(n)) dead.add(n) })
    for (const b of blocks) {
      if (isText(b)) look(b.runs)
      else if (b.type === 'table') b.rows.forEach((row) => row.forEach((c) => look(c.runs)))
    }
    return [...dead].map((n) => `.nt-main .lk[data-href="note:${n}"]`).join(',') + (dead.size ? '{color:var(--text-mute);text-decoration-line:line-through}' : '')
  }, [notes, blocks])

  const onRuns = (id: string, runs: Run[], sel: [number, number] | null, kind: string, data: string | null) => {
    if (cellOf(id)) {
      setRich(id, runs, 'type:' + id)
      watchPicker(id, runs, sel, kind, data)
      return
    }
    const { b } = find(id)
    if (!isText(b)) return
    watchPicker(id, runs, sel, kind, data)
    let nb = withRuns(b, runs)
    // Markdown at the start of a body paragraph: its style
    if (kind === 'insertText' && (data === ' ' || data === '`') && styleOf(b) === 'body' && sel && sel[0] === sel[1]) {
      const sc = shortcut(nb.text)
      if (sc && sel[0] === sc.len) {
        nb = withRuns(nb, slice(runsOf(nb), sc.len))
        if (sc.style !== 'body') nb.style = sc.style
        if (sc.style === 'check') nb.checked = !!sc.checked
        update(id, nb)
        setFocus({ id, at: 0 })
        return
      }
    }
    update(id, nb, 'type:' + id)
    // "/" in an empty paragraph: the kinds of block, filtered by what follows it
    if (kind === 'insertText' && data === '/' && nb.text === '/' && !b.text) setMenu({ id, mode: 'slash', sel: 0, q: '' })
    else if (menu?.mode === 'slash' && menu.id === id) {
      const q = nb.text.startsWith('/') && !nb.text.includes('\n') ? nb.text.slice(1) : null
      if (q === null || q.length > 24 || !kindsFor(q, true).length) setMenu(null)
      else setMenu({ ...menu, q, sel: 0 })
    }
  }
  /** Text typed where the browser would give it the wrong marks: after ⌘B with nothing selected, at a link's end. */
  const typeText = (id: string, text: string): boolean => {
    const b = richOf(id)
    if (!b) return false
    const [a, z] = selOf(id)
    const runs = runsOf(b)
    const p = pending.current?.id === id && pending.current.at === a ? pending.current.marks : null
    const lk = linkAt(runs, a)
    if (!p && !(lk && a === lk.b && a === z)) return false
    const marks = p ?? marksAt(runs, a)
    const nr = replace(runs, a, z, [{ t: text, ...marks }])
    setRich(id, nr, 'type:' + id)
    watchPicker(id, nr, [a + text.length, a + text.length], 'insertText', text)
    if (p) pending.current = { id, at: a + text.length, marks: p }
    setFocus({ id, at: a + text.length })
    return true
  }
  const enter = (id: string, soft: boolean) => {
    const { l, i, b } = find(id)
    if (!isText(b)) return
    const runs = runsOf(b)
    const [a, z] = selOf(id)
    const s = styleOf(b)
    const len = b.text.length
    if (s === 'mono' && !soft) {
      // Enter on the empty last line of a code block leaves it
      if (a === z && a === len && (b.text.endsWith('\n') || !len)) {
        if (!len) { restyle(id, 'body'); return }
        const nb = textBlock('', 'body', b.indent)
        setBlocks((x) => x.flatMap((y) => (y.id === id ? [withRuns(b, slice(runs, 0, len - 1)), nb] : [y])))
        setFocus({ id: nb.id, at: 'start' })
        return
      }
      soft = true
    }
    if (soft) {
      update(id, withRuns(b, replace(runs, a, z, [{ t: '\n' }])))
      setFocus({ id, at: a + 1 })
      return
    }
    // an empty list item or quote: out of the list (out of one level first)
    if (!len && (isList(s) || s === 'quote')) {
      if (b.indent) indent(id, -1)
      else restyle(id, 'body')
      return
    }
    const nextStyle: TextStyle = levelOf(b) ? 'body' : s
    if (a === 0 && z === 0 && len) {
      // at the very start: an empty paragraph above, this one keeps its text and style
      const nb = textBlock('', levelOf(b) ? 'body' : s, b.indent)
      setBlocks((x) => x.flatMap((y) => (y.id === id ? [nb, y] : [y])))
      setFocus({ id, at: 0 })
      return
    }
    const nb = withRuns(textBlock('', nextStyle, b.indent), slice(runs, z))
    const cur = withRuns(b, slice(runs, 0, a))
    const at = b.folded ? sectionEnd(l, i) : i + 1
    setBlocks((x) => { const out = x.map((y) => (y.id === id ? cur : y)); out.splice(at, 0, nb); return out })
    setFocus({ id: nb.id, at: 'start' })
  }
  /** Backspace at the very start of a paragraph. */
  const backAtStart = (id: string): boolean => {
    const { l, i, b } = find(id)
    if (!isText(b)) return false
    if (styleOf(b) !== 'body') { restyle(id, 'body'); setFocus({ id, at: 0 }); return true }
    if (b.indent) { indent(id, -1); return true }
    if (i === 0) { if (!b.text && l.length > 1) { remove(id); return true } return false }
    const { vis: v } = layout(l)
    let p = i - 1
    while (p > 0 && !v[p]) p--
    const prev = l[p]
    if (isText(prev)) {
      const n = prev.text.length
      setBlocks((x) => x.filter((y) => y.id !== id).map((y) => (y.id === prev.id ? withRuns(prev, [...runsOf(prev), ...runsOf(b)]) : y)))
      setFocus({ id: prev.id, at: n })
      return true
    }
    if (!b.text) { remove(id); return true }
    return true
  }
  /** A new line in a table's cell (Enter there does not leave it). */
  const cellBreak = (fid: string) => {
    const b = richOf(fid)
    if (!b) return
    const [a, z] = selOf(fid)
    setRich(fid, replace(runsOf(b), a, z, [{ t: '\n' }]))
    setFocus({ id: fid, at: a + 1 })
  }
  const onBefore = (id: string, e: InputEvent): boolean => {
    const k = e.inputType
    const cell = !!cellOf(id)
    if (k === 'insertParagraph' || k === 'insertLineBreak') {
      if ((menu?.mode === 'slash' && menu.id === id) || (picker?.fid === id && pickerCount > 0)) return true
      if (cell) cellBreak(id)
      else enter(id, k === 'insertLineBreak')
      return true
    }
    if (k === 'insertFromDrop' || k === 'deleteByDrag') return true
    if (k === 'historyUndo') { travel('past'); return true }
    if (k === 'historyRedo') { travel('future'); return true }
    if (k === 'formatBold') { format(id, 'b'); return true }
    if (k === 'formatItalic') { format(id, 'i'); return true }
    if (k === 'formatUnderline') { format(id, 'u'); return true }
    if (k === 'formatStrikeThrough') { format(id, 's'); return true }
    if (k.startsWith('format')) return true
    if (k === 'deleteContentBackward') {
      const s = fields.current.get(id)?.sel()
      if (s && s[0] === 0 && s[1] === 0) return cell || backAtStart(id) || true
      return false
    }
    if (k === 'insertText' && !e.isComposing && e.data) return typeText(id, e.data)
    return false
  }
  const onPaste = (id: string, e: CEvent<HTMLDivElement>) => {
    e.preventDefault()
    if (readOnly) return
    const cell = cellOf(id)
    const rb = richOf(id)
    if (!rb) return
    const [a, z] = selOf(id)
    // pictures or PDFs copied: attached where the caret is (after the table, from a cell)
    const files = [...e.clipboardData.files].filter((f) => FILE_TYPES.test(f.type))
    if (files.length) { addFiles(files.map(fromFile), cell ? { anchor: cell.id } : { split: id, at: a }); return }
    const html = e.clipboardData.getData('text/html'), text = e.clipboardData.getData('text/plain')
    const runs = runsOf(rb)
    const url = !html.includes('<img') && /^(https?:\/\/|mailto:)\S+$/i.test(text.trim()) ? cleanUrl(text) : null
    if (url) {
      if (a !== z) { setLink(id, a, z, url); return }
      setRich(id, replace(runs, a, z, [{ t: text.trim(), a: url }]))
      setFocus({ id, at: a + text.trim().length })
      return
    }
    let pieces = html ? piecesOfHtml(html) : []
    if (!pieces.length) pieces = text ? piecesOfText(text) : []
    if (!pieces.length) return
    if (cell) {
      // a cell takes the text, its paragraphs as lines
      const ins: Run[] = []
      pieces.forEach((p, k) => { if (k) ins.push({ t: '\n' }); ins.push(...p.runs) })
      setRich(id, replace(runs, a, z, ins))
      setFocus({ id, at: a + length(ins) })
      return
    }
    const { b } = find(id)
    if (!isText(b)) return
    const s = styleOf(b)
    // plain lines pasted in a list: more items of the list
    if (!html && s !== 'body') pieces = pieces.map((p) => ({ ...p, style: s === 'mono' || levelOf(b) ? 'body' : s, indent: b.indent ?? 0 }))
    if (s === 'mono') {
      // a code block takes the lines as they are
      const t = text.replace(/\r\n?/g, '\n')
      update(id, withRuns(b, replace(runs, a, z, [{ t }])))
      setFocus({ id, at: a + t.length })
      return
    }
    let pre = slice(runs, 0, a)
    const post = slice(runs, z)
    // a heading or a list pasted after text: on a line of its own
    if (pieces.length > 1 && pieces[0].style !== 'body' && a > 0) pieces = [{ style: s, indent: b.indent ?? 0, runs: pre }, ...pieces], pre = []
    const first = pieces[0]
    // an empty body paragraph takes the style of what is pasted into it
    const adopt = !b.text && s === 'body' && first.style !== 'body'
    const head: TextBlock = adopt ? { ...pieceBlock(first, []), id: b.id } : b
    if (pieces.length === 1) {
      update(id, withRuns(head, [...pre, ...first.runs, ...post]))
      setFocus({ id, at: a + length(first.runs) })
      return
    }
    const last = pieces[pieces.length - 1]
    const mids = pieces.slice(1, -1).map((p) => pieceBlock(p, p.runs))
    const tail = pieceBlock(last, [...last.runs, ...post])
    setBlocks((l) => l.flatMap((y) => (y.id === id ? [withRuns(head, [...pre, ...first.runs]), ...mids, tail] : [y])))
    setFocus({ id: tail.id, at: length(last.runs) })
  }
  const onClickText = (id: string, e: React.MouseEvent<HTMLDivElement>) => {
    const el = e.target as HTMLElement
    const lk = el.closest?.('.lk') as HTMLElement | null
    // a link to a note opens it at a click, as in Apple Notes; a web link with ⌘ (the click puts the caret in it)
    const href = lk?.dataset.href ?? ''
    if (lk && (e.metaKey || e.ctrlKey || readOnly || noteOfLink(href))) { e.preventDefault(); follow(href) }
    const tg = el.closest?.('.tg') as HTMLElement | null
    if (tg && !lk && (e.metaKey || e.ctrlKey) && onTag) { e.preventDefault(); onTag((tg.textContent ?? '').slice(1).toLowerCase()) }
    void id
  }

  // ---- keys ----
  /** The field the arrows go to from block i: the next paragraph, or a table's first (last) row. */
  const navigate = (i: number, dir: -1 | 1): string | undefined => {
    const l = B()
    const { vis: v } = layout(l)
    for (let k = i + dir; k >= 0 && k < l.length; k += dir) {
      const b = l[k]
      if (!v[k]) continue
      if (isText(b)) return b.id
      if (b.type === 'table') return cellFid(b.id, dir > 0 ? 0 : b.rows.length - 1, 0)
    }
    return undefined
  }
  /** Keys in a table's cell: Tab / Shift+Tab from cell to cell, the arrows out of the table at its top and bottom. */
  const cellKeys = (fid: string, e: KEvent<HTMLDivElement>, done: () => void) => {
    const c = cellOf(fid)!
    const { i, b } = find(c.id)
    if (b?.type !== 'table') return
    const rows = b.rows.length, cols = b.rows[0]?.length ?? 0
    const mod = isMac ? e.metaKey : e.ctrlKey
    if (e.key === 'Tab' && !mod && !e.altKey) {
      done()
      if (e.shiftKey) {
        if (c.c > 0) setFocus({ id: cellFid(c.id, c.r, c.c - 1), at: 'end' })
        else if (c.r > 0) setFocus({ id: cellFid(c.id, c.r - 1, cols - 1), at: 'end' })
        return
      }
      if (c.c < cols - 1) setFocus({ id: cellFid(c.id, c.r, c.c + 1), at: 'end' })
      else if (c.r < rows - 1) setFocus({ id: cellFid(c.id, c.r + 1, 0), at: 'end' })
      else { tableOp(c.id, 'row-below', c.r, c.c); setFocus({ id: cellFid(c.id, c.r + 1, 0), at: 'start' }) }
      return
    }
    if (e.key === 'Enter' && e.shiftKey && !mod) { done(); cellBreak(fid); return }
    const s = fields.current.get(fid)?.sel()
    if (!s || s[0] !== s[1] || e.shiftKey) return
    const len = richOf(fid)?.text.length ?? 0
    if (e.key === 'ArrowUp' && s[0] === 0) {
      done()
      if (c.r > 0) { setFocus({ id: cellFid(c.id, c.r - 1, c.c), at: 'end' }); return }
      const p = navigate(i, -1)
      if (p) setFocus({ id: p, at: 'end' })
      else title.current?.focus()
    } else if (e.key === 'ArrowDown' && s[0] === len) {
      done()
      if (c.r < rows - 1) { setFocus({ id: cellFid(c.id, c.r + 1, c.c), at: 'start' }); return }
      const n = navigate(i, 1)
      if (n) setFocus({ id: n, at: 'start' })
      else insertAfter(c.id, 'body')
    }
  }
  const onKeyDown = (id: string, e: KEvent<HTMLDivElement>) => {
    if (picker?.fid === id && pickerCount) {
      const n = pickerCount
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setPicker({ ...picker, sel: (picker.sel + (e.key === 'ArrowDown' ? 1 : n - 1)) % n }); return }
      if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); pickNote(pickable[picker.sel]?.id ?? null); return }
    }
    if (picker?.fid === id && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setPicker(null); return }
    if (cellOf(id)) {
      if (e.nativeEvent.isComposing) return
      const mod = isMac ? e.metaKey : e.ctrlKey
      const key = e.key.toLowerCase()
      const done = () => { e.preventDefault(); e.stopPropagation() }
      if (mod && !e.altKey) {
        if (!e.shiftKey && (key === 'b' || key === 'i' || key === 'u')) { done(); format(id, key); return }
        if (!e.shiftKey && key === 'k') { done(); startLink(id); return }
        if (key === 'z') { done(); travel(e.shiftKey ? 'future' : 'past'); return }
        if (!e.shiftKey && key === 'y' && !isMac) { done(); travel('future'); return }
        if (e.shiftKey && key === 'x') { done(); format(id, 's'); return }
      }
      if (e.key === 'Escape' && bar) { done(); setBar(null); return }
      cellKeys(id, e, done)
      return
    }
    const { i, b } = find(id)
    if (!isText(b)) return
    if (menu?.mode === 'slash' && menu.id === id) {
      const ks = kindsFor(menu.q ?? '', true)
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setMenu({ ...menu, sel: (menu.sel + (e.key === 'ArrowDown' ? 1 : ks.length - 1)) % ks.length }); return }
      if (e.key === 'Enter') { e.preventDefault(); if (ks[menu.sel]) pick(id, 'slash', ks[menu.sel].kind); return }
      if (e.key === 'Escape') { e.preventDefault(); setMenu(null); return }
    }
    if (e.nativeEvent.isComposing) return
    const mod = isMac ? e.metaKey : e.ctrlKey
    const key = e.key.toLowerCase()
    const done = () => { e.preventDefault(); e.stopPropagation() }
    if (mod && !e.altKey) {
      if (!e.shiftKey) {
        if (key === 'b' || key === 'i' || key === 'u') { done(); format(id, key); return }
        if (key === 'k') { done(); startLink(id); return }
        if (key === 'z') { done(); travel('past'); return }
        if (key === 'y' && !isMac) { done(); travel('future'); return }
      } else {
        const style: Record<string, TextStyle> = { t: 'title', h: 'heading', j: 'subheading', b: 'body', m: 'mono', l: 'check' }
        const byCode: Record<string, TextStyle> = { Digit7: 'bullet', Digit8: 'dash', Digit9: 'number' }
        if (key === 'z') { done(); travel('future'); return }
        if (key === 'x') { done(); format(id, 's'); return }
        if (key === 'u') { done(); if (styleOf(b) === 'check') toggleCheck(id); return }
        const st = style[key] ?? byCode[e.code]
        if (st) { done(); restyle(id, key === 'l' && styleOf(b) === 'check' ? 'body' : st); return }
      }
    }
    if (e.key === 'Tab' && !mod && !e.altKey) { done(); indent(id, e.shiftKey ? -1 : 1); return }
    if (e.key === 'Enter' && e.shiftKey && !mod && !e.altKey) { done(); enter(id, true); return }
    const s = fields.current.get(id)?.sel()
    if (!s) return
    const collapsed = s[0] === s[1]
    if (e.key === 'Backspace' && collapsed && s[0] === 0 && !e.altKey && !mod) { if (backAtStart(id)) done(); return }
    if (e.key === 'ArrowUp' && collapsed && s[0] === 0 && !e.shiftKey) {
      const p = navigate(i, -1)
      done()
      if (p) setFocus({ id: p, at: 'end' })
      else title.current?.focus()
    } else if (e.key === 'ArrowDown' && collapsed && s[0] === b.text.length && !e.shiftKey) {
      const n = navigate(i, 1)
      if (n) { done(); setFocus({ id: n, at: 'start' }) }
    } else if (e.key === 'Escape' && bar) { done(); setBar(null) }
  }

  // stable functions for the paragraphs (memo): they call the newest of these
  const live = useRef({ onRuns, onBefore, onKeyDown, onPaste, onClickText, tableOp })
  live.current = { onRuns, onBefore, onKeyDown, onPaste, onClickText, tableOp }
  const register = useCallback((id: string, h: RichHandle | null) => { if (h) fields.current.set(id, h); else fields.current.delete(id) }, [])
  const cbRuns = useCallback((...a: Parameters<typeof onRuns>) => live.current.onRuns(...a), [])
  const cbBefore = useCallback((...a: Parameters<typeof onBefore>) => live.current.onBefore(...a), [])
  const cbKey = useCallback((...a: Parameters<typeof onKeyDown>) => live.current.onKeyDown(...a), [])
  const cbPaste = useCallback((...a: Parameters<typeof onPaste>) => live.current.onPaste(...a), [])
  const cbClick = useCallback((...a: Parameters<typeof onClickText>) => live.current.onClickText(...a), [])
  const cbOp = useCallback((...a: Parameters<typeof tableOp>) => live.current.tableOp(...a), [])

  // ---- the selection: the format bar, the link under the caret ----
  const touch = coarse()
  const track = useRef(() => {})
  track.current = () => {
    const s = window.getSelection()
    const n = s?.anchorNode
    const el = (n && (n.nodeType === Node.ELEMENT_NODE ? (n as Element) : n.parentElement))?.closest?.('.nt-rt') as HTMLElement | null
    if (!el || !mainEl.current?.contains(el)) { setBar((v) => (v?.kind === 'edit' ? v : null)); return }
    const id = el.dataset.fid
    const h = id ? fields.current.get(id) : undefined
    const sel = h?.sel()
    if (!id || !h || !sel) { setBar((v) => (v?.kind === 'edit' ? v : null)); return }
    if (!cellOf(id)) lastText.current = id
    lastField.current = id
    lastEditor = self
    if (pending.current && (pending.current.id !== id || pending.current.at !== sel[0] || sel[0] !== sel[1])) pending.current = null
    const m = mainEl.current.getBoundingClientRect()
    if (sel[0] !== sel[1]) {
      const r = rectOf(h.el, sel[0], sel[1])
      setBar({ kind: 'fmt', id, a: sel[0], b: sel[1], x: r.left + r.width / 2 - m.left, y: touch ? r.bottom - m.top + 8 : r.top - m.top - 8, below: touch })
      return
    }
    const rb = richOf(id)
    const lk = rb ? linkAt(runsOf(rb), sel[0]) : null
    if (lk && sel[0] > lk.a && sel[0] <= lk.b) {
      const r = rectOf(h.el, lk.a, lk.b)
      setBar({ kind: 'link', id, a: lk.a, b: lk.b, href: lk.href, x: r.left + r.width / 2 - m.left, y: r.bottom - m.top + 6, below: true })
    } else setBar((v) => (v?.kind === 'edit' ? v : null))
  }
  // the bar inside the note's width, whole
  const barEl = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = barEl.current, m = mainEl.current
    if (!el || !m || !bar) return
    const w = el.offsetWidth, mw = m.clientWidth
    el.style.left = `${Math.max(w / 2 + 6, Math.min(bar.x, mw - w / 2 - 6))}px`
  }, [bar])
  useEffect(() => {
    const on = () => track.current()
    document.addEventListener('selectionchange', on)
    const sc = scrollEl.current
    sc?.addEventListener('scroll', on, { passive: true })
    return () => { document.removeEventListener('selectionchange', on); sc?.removeEventListener('scroll', on) }
  }, [])

  // ⋮⋮: a drag moves the block (the line shows where), a click opens its menu
  const handleDown = (id: string) => (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return
    e.preventDefault()
    const el = e.currentTarget
    el.setPointerCapture(e.pointerId)
    const x0 = e.clientX, y0 = e.clientY
    let moved = false, to = -1
    const target = (y: number) => {
      const rows = [...(blocksEl.current?.querySelectorAll<HTMLElement>(':scope > .nt-block') ?? [])]
      const top = blocksEl.current!.getBoundingClientRect().top
      let k = rows.length, ly = 0
      for (let j = rows.length - 1; j >= 0; j--) { const r = rows[j].getBoundingClientRect(); if (r.height) { ly = r.bottom - top; break } }
      for (let j = 0; j < rows.length; j++) {
        const r = rows[j].getBoundingClientRect()
        if (!r.height) continue   // folded away
        if (y < r.top + r.height / 2) { k = j; ly = r.top - top; break }
      }
      return { k, ly }
    }
    const mv = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return
      moved = true
      const { k, ly } = target(ev.clientY)
      to = k
      setDrag({ id, to: k, y: ly })
    }
    const fin = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', fin)
      el.removeEventListener('pointercancel', fin)
      setDrag(null)
      if (moved && ev.type === 'pointerup' && to >= 0) moveTo(id, to)
      else if (!moved && ev.type === 'pointerup') setMenu((m) => (m?.id === id && m.mode === 'block' ? null : { id, mode: 'block', sel: 0 }))
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', fin)
    el.addEventListener('pointercancel', fin)
  }

  // ---- find in the note (⌘F) ----
  const hits = useMemo<Hit[]>(() => (fnd?.q ? findAll(fieldsOf(blocks), fnd.q) : []), [blocks, fnd?.q])
  const curHit = hits.length && fnd ? Math.min(fnd.i, hits.length - 1) : -1
  const [scrollHit, setScrollHit] = useState(0)   // bumped to bring the hit shown into view
  const openFind = (withReplace = false) => {
    const s = window.getSelection()?.toString() ?? ''
    const q = s && !s.includes('\n') && s.length < 80 ? s : null
    setFnd((f) => ({ q: q ?? f?.q ?? '', rep: f?.rep ?? '', i: 0, replace: withReplace || !!f?.replace }))
    setScrollHit((n) => n + 1)
    requestAnimationFrame(() => { findInput.current?.focus(); findInput.current?.select() })
  }
  const closeFind = () => {
    const h = hits[curHit]
    setFnd(null)
    if (h) setFocus({ id: h.fid, at: h.a, to: h.b })
  }
  const goHit = (k: number) => {
    if (!fnd || !hits.length) return
    setFnd({ ...fnd, i: ((k % hits.length) + hits.length) % hits.length })
    setScrollHit((n) => n + 1)
  }
  // a hit in a folded section: the headings folded over it open
  useEffect(() => {
    const h = hits[curHit]
    if (!h || vis[h.block]) return
    edit((n) => {
      const l = n.blocks.slice()
      for (let k = h.block - 1; k >= 0; k--) {
        const b = l[k]
        if (isText(b) && b.folded && levelOf(b) && sectionEnd(l, k) > h.block) l[k] = { ...b, folded: undefined }
      }
      return { ...n, blocks: l }
    })
  }, [curHit, hits])
  // the hits shown with the CSS Custom Highlight API (Safari 17.2+); without it, the one shown is selected
  const highlights = (globalThis as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights
  const HighlightCtor = (globalThis as { Highlight?: new (...r: Range[]) => unknown }).Highlight
  useLayoutEffect(() => {
    if (!highlights || !HighlightCtor) return
    if (!fnd || !hits.length) { highlights.delete('nt-find'); highlights.delete('nt-find-cur'); return }
    const all: Range[] = []
    let cur: Range | null = null
    hits.forEach((h, k) => {
      const f = fields.current.get(h.fid)
      if (!f) return
      const r = rangeOf(f.el, h.a, h.b)
      all.push(r)
      if (k === curHit) cur = r
    })
    highlights.set('nt-find', new HighlightCtor(...all))
    if (cur) highlights.set('nt-find-cur', new HighlightCtor(cur))
    else highlights.delete('nt-find-cur')
  }, [hits, curHit, !!fnd, vis])
  useEffect(() => () => { highlights?.delete('nt-find'); highlights?.delete('nt-find-cur') }, [])
  useLayoutEffect(() => {
    const h = hits[curHit]
    const f = h && fields.current.get(h.fid)
    const sc = scrollEl.current
    if (!f || !sc) return
    const r = rangeOf(f.el, h.a, h.b).getBoundingClientRect(), box = sc.getBoundingClientRect()
    if (r.top < box.top + 30 || r.bottom > box.bottom - 30) sc.scrollTop += r.top - box.top - box.height / 3
    if (!highlights) { const s = window.getSelection(); s?.removeAllRanges(); s?.addRange(rangeOf(f.el, h.a, h.b)) }
  }, [scrollHit, vis])
  /** The text replacing [a, b) takes the marks of the text it replaces. */
  const repRuns = (runs: Run[], a: number, b: number, rep: string) => replace(runs, a, b, rep ? [{ t: rep, ...marksOf(slice(runs, a, a + 1)[0] ?? {}) }] : [])
  const replaceOne = () => {
    const h = hits[curHit]
    if (!fnd || !h || readOnly) return
    const b = richOf(h.fid)
    if (!b) return
    setRich(h.fid, repRuns(runsOf(b), h.a, h.b, fnd.rep))
    // the next hit takes this one's place, unless what replaced it is found too
    if (foldUnits(fnd.rep).includes(foldUnits(fnd.q))) setFnd({ ...fnd, i: curHit + 1 })
    setScrollHit((n) => n + 1)
  }
  const replaceAll = () => {
    if (!fnd || !hits.length || readOnly) return
    const n = hits.length
    setBlocks((l) => {
      const byField = new Map<string, Hit[]>()
      for (const h of findAll(fieldsOf(l), fnd.q)) byField.set(h.fid, [...(byField.get(h.fid) ?? []), h])
      let out = l
      for (const [fid, hs] of byField) {
        const b = richOf(fid, out)
        if (!b) continue
        let runs = runsOf(b)
        for (const h of [...hs].reverse()) runs = repRuns(runs, h.a, h.b, fnd.rep)
        out = withField(out, fid, runs)
      }
      return out
    })
    say(n === 1 ? nt('1 replaced') : nt('%1 replaced', String(n)))
  }
  /** ⌘F, ⌘⌥F (with Replace), ⌘G / ⌘⇧G: true when the key was one of them. */
  const findKeys = (e: KeyboardEvent | KEvent): boolean => {
    const mod = isMac ? e.metaKey : e.ctrlKey
    if (!mod) return false
    const k = e.code === 'KeyF' ? 'f' : e.code === 'KeyG' ? 'g' : ''
    if (k === 'f' && !e.shiftKey) { openFind(e.altKey); return true }
    if (k === 'g' && !e.altKey && fnd) { goHit(curHit + (e.shiftKey ? -1 : 1)); return true }
    return false
  }
  const findLive = useRef(findKeys)
  findLive.current = findKeys
  useEffect(() => {
    lastEditor = self
    // nothing has the focus (the note just opened): ⌘F still finds in it
    const k = (e: KeyboardEvent) => {
      const a = document.activeElement
      if ((a && a !== document.body) || lastEditor !== self || !mainEl.current?.offsetParent) return
      if (findLive.current(e)) e.preventDefault()
    }
    window.addEventListener('keydown', k)
    return () => { window.removeEventListener('keydown', k); if (lastEditor === self) lastEditor = null }
  }, [])

  // a click outside a menu closes it
  useEffect(() => {
    if (!menu && !aa && !picker) return
    const close = (e: PointerEvent) => {
      const t = e.target as HTMLElement
      if (!t.closest?.('.nt-menu, .nt-gutter')) setMenu(null)
      if (!t.closest?.('.nt-aa, .nt-aa-btn')) setAa(false)
      if (!t.closest?.('.nt-picker')) setPicker(null)
    }
    window.addEventListener('pointerdown', close, true)
    return () => window.removeEventListener('pointerdown', close, true)
  }, [menu, aa, !!picker])

  const titleKeys = (e: KEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return
    if (e.key === 'Enter' || (e.key === 'ArrowDown' && e.currentTarget.selectionStart === e.currentTarget.value.length)) {
      e.preventDefault()
      const first = blocks.find((x, k) => vis[k])
      if (isText(first) && styleOf(first) === 'body') setFocus({ id: first.id, at: 'start' })
      else { const b = textBlock(); setBlocks((l) => [b, ...l]); setFocus({ id: b.id, at: 'start' }) }
    }
  }
  const clickBelow = () => {
    if (readOnly) return
    const last = blocks[blocks.length - 1]
    const lastShown = [...blocks].reverse().find((x, k) => vis[blocks.length - 1 - k])
    if (isText(last) && !last.text && vis[blocks.length - 1] && styleOf(last) === 'body') setFocus({ id: last.id, at: 'start' })
    else insertAfter(lastShown?.id ?? null, 'body')
  }

  // "Aa", ☑ and the format bar act on the paragraph last written in, the first one otherwise
  const target = () => {
    const l = B()
    const b = l.find((x) => x.id === lastText.current && isText(x)) ?? l.find(isText)
    return b?.id
  }
  const keep = (e: React.PointerEvent) => e.preventDefault()   // the caret stays in the paragraph
  const aaTarget = aa ? blocks.find((x) => x.id === target()) : undefined
  const aaStyle = aaTarget ? styleOf(aaTarget) : 'body'

  const placeholderOf = (b: TextBlock, i: number): string => {
    const s = styleOf(b)
    if (s === 'title') return nt('Title')
    if (s === 'heading') return nt('Heading')
    if (s === 'subheading') return nt('Subheading')
    if (s === 'check') return nt('To-do')
    if (isList(s)) return nt('List')
    if (s === 'quote') return nt('Quote')
    if (s === 'mono') return nt('Code')
    return blocks.length === 1 ? nt('Write, or type "/" for headings, lists, a drawing…') : i === blocks.length - 1 ? nt('Type "/" for the kinds of block') : ''
  }

  const fmtButtons = (id: string, a: number, z: number) => {
    const b = richOf(id, blocks)
    const runs = b ? runsOf(b) : []
    const on = (k: 'b' | 'i' | 'u' | 's') => rangeHas(runs, a, z, k)
    return (
      <>
        <button className={`nt-f b${on('b') ? ' on' : ''}`} onPointerDown={keep} onClick={() => format(id, 'b')} title={nt('Bold (%1)', MOD + 'B')}>B</button>
        <button className={`nt-f i${on('i') ? ' on' : ''}`} onPointerDown={keep} onClick={() => format(id, 'i')} title={nt('Italic (%1)', MOD + 'I')}>I</button>
        <button className={`nt-f u${on('u') ? ' on' : ''}`} onPointerDown={keep} onClick={() => format(id, 'u')} title={nt('Underline (%1)', MOD + 'U')}>U</button>
        <button className={`nt-f s${on('s') ? ' on' : ''}`} onPointerDown={keep} onClick={() => format(id, 's')} title={nt('Strikethrough (%1)', MOD + SHIFT + 'X')}>S</button>
      </>
    )
  }

  return (
    <div ref={mainEl} className={`nt-main${touch ? ' touch' : ''}${readOnly ? ' ro' : ''}`}
      onKeyDown={(e) => { if (findKeys(e)) { e.preventDefault(); e.stopPropagation() } }} onFocus={() => { lastEditor = self }}
      onDragOver={onDragOver} onDragLeave={(e) => { if (!mainEl.current?.contains(e.relatedTarget as Node)) setDropY(null) }} onDrop={onDrop}>
      {deadCss ? <style>{deadCss}</style> : null}
      <input ref={fileInput} type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp,application/pdf,.pdf"
        onChange={(e) => { const l = [...(e.target.files ?? [])]; e.target.value = ''; addFiles(l.map(fromFile), filePlace.current) }} />
      <div className="nt-bar">
        {back ? <button className="nt-back" onClick={back}>{nt('‹ NOTES')}</button> : null}
        <div className="nt-tools" style={readOnly ? { visibility: 'hidden' } : undefined}>
          <button className={`nt-aa-btn${aa ? ' on' : ''}`} onPointerDown={keep} onClick={() => setAa(!aa)} title={nt('Paragraph style and formatting')}>Aa</button>
          <button className="nt-aa-btn" onPointerDown={keep} title={nt('Checklist (%1)', MOD + SHIFT + 'L')}
            onClick={() => { const id = target(); if (!id) return; const b = find(id).b; restyle(id, styleOf(b) === 'check' ? 'body' : 'check') }}>☑</button>
          <button className="nt-aa-btn" onPointerDown={keep} title={nt('Table')} onClick={() => insertAfter(target() ?? null, 'table')}>▦</button>
          <button className="nt-aa-btn" onPointerDown={keep} title={nt('Attach an image or a PDF')}
            onClick={() => { const id = lastText.current, s = id ? fields.current.get(id)?.sel() : null; pickFiles(id && s ? { split: id, at: s[0] } : { anchor: target() ?? null }) }}>▣</button>
        </div>
        <span className="nt-bar-end">
          <span className={`nt-saved${saveFailed ? ' failed' : ''}`}>{saveFailed ? nt('Not saved: Deepwater will try again with your next change') : nt('Edited %1', when(note.updated))}</span>
          <button className={`nt-aa-btn${fnd ? ' on' : ''}`} onPointerDown={keep} onClick={() => (fnd ? closeFind() : openFind())} title={nt('Find in the note (%1)', MOD + 'F')}>⌕</button>
          {onMenu ? <button className="nt-icon" title={nt('Note menu')} onClick={onMenu}>⋯</button> : null}
        </span>
        {aa ? (
          <div className="nt-aa" onPointerDown={keep}>
            <div className="nt-aa-styles">
              {(['title', 'heading', 'subheading', 'body', 'mono'] as TextStyle[]).map((s) => (
                <button key={s} className={`st-${s}${aaStyle === s ? ' on' : ''}`} onClick={() => { const id = target(); if (id) restyle(id, s) }}>
                  {KINDS.find((k) => k.kind === s)!.label()}
                </button>
              ))}
            </div>
            <div className="nt-aa-row">{(() => { const id = (richOf(lastField.current, blocks) ? lastField.current : '') || target(); if (!id) return null; const s = fields.current.get(id)?.sel() ?? [0, 0]; return fmtButtons(id, s[0], s[1]) })()}</div>
            <div className="nt-aa-row">
              {(['bullet', 'dash', 'number', 'quote'] as TextStyle[]).map((s) => {
                const k = KINDS.find((x) => x.kind === s)!
                return <button key={s} className={`nt-f${aaStyle === s ? ' on' : ''}`} title={k.label()} onClick={() => { const id = target(); if (id) restyle(id, aaStyle === s ? 'body' : s) }}>{k.icon}</button>
              })}
              <span className="nt-sep" />
              <button className="nt-f" title={nt('Less indent (%1)', SHIFT + 'Tab')} onClick={() => { const id = target(); if (id) indent(id, -1) }}>⇤</button>
              <button className="nt-f" title={nt('More indent (%1)', 'Tab')} onClick={() => { const id = target(); if (id) indent(id, 1) }}>⇥</button>
            </div>
          </div>
        ) : null}
      </div>
      {fnd ? (
        <div className="nt-find">
          <div className="nt-find-row">
            <input ref={findInput} value={fnd.q} placeholder={nt('Find in the note')} spellCheck={false}
              onChange={(e) => { setFnd({ ...fnd, q: e.target.value, i: 0 }); setScrollHit((n) => n + 1) }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') { e.preventDefault(); goHit(curHit + (e.shiftKey ? -1 : 1)) }
                else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeFind() }
              }} />
            <span className="nt-find-count">{fnd.q ? (hits.length ? `${curHit + 1} / ${hits.length}` : nt('Not found')) : ''}</span>
            <button className="nt-f" disabled={!hits.length} onClick={() => goHit(curHit - 1)} title={nt('Previous (%1)', SHIFT + 'Enter')}>‹</button>
            <button className="nt-f" disabled={!hits.length} onClick={() => goHit(curHit + 1)} title={nt('Next (%1)', 'Enter')}>›</button>
            {!readOnly ? <button className={`nt-f${fnd.replace ? ' on' : ''}`} onClick={() => setFnd({ ...fnd, replace: !fnd.replace })} title={nt('Replace')}>⇄</button> : null}
            <button className="nt-f" onClick={closeFind} title={nt('Close (Esc)')}>✕</button>
          </div>
          {fnd.replace && !readOnly ? (
            <div className="nt-find-row">
              <input value={fnd.rep} placeholder={nt('Replace with')} spellCheck={false} onChange={(e) => setFnd({ ...fnd, rep: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') { e.preventDefault(); replaceOne() }
                  else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeFind() }
                }} />
              <button className="nt-f txt" disabled={!hits.length} onClick={replaceOne}>{nt('REPLACE')}</button>
              <button className="nt-f txt" disabled={!hits.length} onClick={replaceAll}>{nt('ALL')}</button>
            </div>
          ) : null}
        </div>
      ) : null}
      {banner}
      <div className="nt-scroll" ref={scrollEl}>
        <div className="nt-page">
          <div className="nt-grow nt-title" data-v={note.title}>
            <textarea ref={title} rows={1} value={note.title} placeholder={nt('Untitled')} spellCheck={false} readOnly={readOnly}
              onChange={(e) => edit((n) => ({ ...n, title: e.target.value.replace(/\n/g, ' ') }))} onKeyDown={titleKeys} />
          </div>
          <div className="nt-blocks" ref={blocksEl}>
            {blocks.map((b, i) => {
              const s = styleOf(b), lv = levelOf(b), ind = indentOf(b)
              const cls = `nt-block ${b.type} s-${s}${lv ? ' head' : ''}${isText(b) && b.checked ? ' done' : ''}${isText(b) && b.folded ? ' folded' : ''}${!vis[i] ? ' hidden' : ''}${drag?.id === b.id ? ' dragging' : ''}${menu?.id === b.id ? ' menu-open' : ''}`
              return (
                <div key={b.id} data-id={b.id} className={cls} style={ind ? { paddingLeft: ind * 26 } : undefined}>
                  <div className="nt-gutter">
                    <button className="nt-g" title={nt('Add a block below')} onClick={() => setMenu((m) => (m?.id === b.id && m.mode === 'add' ? null : { id: b.id, mode: 'add', sel: 0 }))}>+</button>
                    <button className="nt-g handle" title={nt('Drag to move, click for the menu')} onPointerDown={handleDown(b.id)}>⋮⋮</button>
                  </div>
                  <div className="nt-content">
                    {isText(b) ? (
                      <div className="nt-line">
                        {lv ? <button className="nt-fold" onPointerDown={keep} onClick={() => toggleFold(b.id)} title={b.folded ? nt('Show the section') : nt('Fold the section')}>›</button> : null}
                        {s === 'bullet' ? <span className="nt-mark">•</span>
                          : s === 'dash' ? <span className="nt-mark">–</span>
                          : s === 'number' ? <span className="nt-mark num">{nums[i]}.</span>
                          : s === 'check' ? <button className="nt-check" onPointerDown={keep} onClick={() => toggleCheck(b.id)} title={b.checked ? nt('Untick') : nt('Tick')} aria-checked={!!b.checked} role="checkbox" disabled={readOnly}>{b.checked ? '✓' : ''}</button>
                          : null}
                        <RichText id={b.id} runs={runsOf(b)} placeholder={placeholderOf(b, i)} register={register} editable={!readOnly}
                          onRuns={cbRuns} onBefore={cbBefore} onKeyDown={cbKey} onPaste={cbPaste} onClick={cbClick} />
                      </div>
                    ) : b.type === 'draw' ? (
                      <DrawBlock block={b} onChange={(nb) => update(b.id, nb)} onRemove={() => remove(b.id)} />
                    ) : b.type === 'table' ? (
                      <TableView block={b} readOnly={readOnly} register={register} onRuns={cbRuns} onBefore={cbBefore} onKeyDown={cbKey}
                        onPaste={cbPaste} onClick={cbClick} onOp={cbOp} />
                    ) : (
                      <FileView note={note.id} block={b} readOnly={readOnly} locked={!!note.locked} onChange={(nb) => update(b.id, nb)} onRemove={() => remove(b.id)} />
                    )}
                  </div>
                  {menu?.id === b.id ? (
                    menu.mode === 'block' ? (
                      <div className="nt-menu at-handle">
                        <button disabled={!blocks.slice(0, i).some((_, k) => vis[k])} onClick={() => { setMenu(null); moveBy(b.id, -1) }}>↑ {nt('Move up')}</button>
                        <button disabled={!blocks.slice(i + 1).some((_, k) => vis[i + 1 + k])} onClick={() => { setMenu(null); moveBy(b.id, 1) }}>↓ {nt('Move down')}</button>
                        {isText(b) ? <button onClick={() => setMenu({ id: b.id, mode: 'turn', sel: Math.max(0, KINDS.findIndex((k) => k.kind === s)) })}>⇄ {nt('Turn into')}</button> : null}
                        {s === 'check' ? (
                          <>
                            <button onClick={() => { setMenu(null); checkAll(b.id, 'untick') }}>○ {nt('Untick all')}</button>
                            <button onClick={() => { setMenu(null); checkAll(b.id, 'drop') }}>✕ {nt('Delete the ticked items')}</button>
                            <button onClick={() => { setMenu(null); setCheckSort(!checkSort) }}>{checkSort ? '☑' : '☐'} {nt('Ticked items go to the bottom')}</button>
                          </>
                        ) : null}
                        <button className="danger" onClick={() => { setMenu(null); remove(b.id) }}>✕ {nt('Delete')}</button>
                      </div>
                    ) : (
                      <div className={`nt-menu kinds${menu.mode === 'turn' ? ' at-handle' : ''}`}>
                        <div className="nt-menu-title">{menu.mode === 'add' ? nt('ADD A BLOCK') : nt('TURN INTO')}</div>
                        {kindsFor(menu.q ?? '', menu.mode !== 'turn').map((k, j) => (
                          <button key={k.kind} className={j === menu.sel ? 'sel' : ''} onMouseEnter={() => setMenu({ ...menu, sel: j })}
                            onPointerDown={(e) => e.preventDefault()} onClick={() => pick(b.id, menu.mode as 'add' | 'slash' | 'turn', k.kind)}>
                            <span className="nt-kind-icon">{k.icon}</span>
                            <span className="nt-kind-text"><b>{k.label()}</b><small>{k.hint()}</small></span>
                            {k.md ? <kbd>{k.md}</kbd> : null}
                          </button>
                        ))}
                      </div>
                    )
                  ) : null}
                </div>
              )
            })}
            {drag ? <div className="nt-drop" style={{ top: drag.y - 1 }} /> : null}
            {dropY !== null ? <div className="nt-drop" style={{ top: dropY - 1 }} /> : null}
          </div>
          <div className="nt-below" onClick={clickBelow} />
        </div>
      </div>
      {bar ? (
        <div ref={barEl} className={`nt-fmt${bar.below ? ' below' : ''}`} style={{ left: bar.x, top: bar.y }} onPointerDown={bar.kind === 'edit' ? undefined : keep}>
          {bar.kind === 'fmt' ? (
            <>
              {fmtButtons(bar.id, bar.a, bar.b)}
              <span className="nt-sep" />
              {HLS.map((c) => (
                <button key={c} className="nt-f hl" title={nt('Highlight: %1', HL_NAMES[c]())} onClick={() => highlight(bar.id, bar.a, bar.b, c)}><i className={`hl-${c}`} /></button>
              ))}
              <button className="nt-f" title={nt('No highlight')} onClick={() => highlight(bar.id, bar.a, bar.b, null)}>⌀</button>
              <span className="nt-sep" />
              <button className="nt-f" title={nt('Link (%1)', MOD + 'K')} onClick={() => startLink(bar.id)}>🔗</button>
            </>
          ) : bar.kind === 'link' ? (
            <>
              <span className="nt-link-url" title={bar.href}>
                {noteOfLink(bar.href) ? '→ ' + (titleOf(noteOfLink(bar.href)!)?.title || (notes && !titleOf(noteOfLink(bar.href)!) ? nt('Deleted note') : nt('Untitled')))
                  : bar.href?.replace(/^(https?:\/\/|mailto:)/, '')}
              </span>
              <button className="nt-f txt" onClick={() => follow(bar.href ?? '')}>{nt('OPEN')} {noteOfLink(bar.href) ? '→' : '↗'}</button>
              <button className="nt-f txt" onClick={() => startLink(bar.id)}>{nt('EDIT')}</button>
              <button className="nt-f txt" onClick={() => { setBar(null); setLink(bar.id, bar.a, bar.b, null) }}>{nt('REMOVE')}</button>
            </>
          ) : (
            <form className="nt-link-edit" onSubmit={(e) => { e.preventDefault(); applyLink() }}>
              <input autoFocus value={linkText} placeholder="https://…" spellCheck={false} onChange={(e) => setLinkText(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); const id = bar.id, z = bar.b; setBar(null); setFocus({ id, at: z }) } }} />
              <button type="submit" className="nt-f txt" disabled={!!linkText.trim() && !cleanUrl(linkText)}>{linkText.trim() ? nt('OK') : bar.href ? nt('REMOVE') : nt('OK')}</button>
            </form>
          )}
        </div>
      ) : null}
      {picker ? (
        <div className="nt-menu nt-picker" style={{ left: picker.x, top: picker.y }} onPointerDown={(e) => e.preventDefault()}>
          <div className="nt-menu-title">{nt('LINK TO A NOTE')}</div>
          {pickable.map((e, j) => (
            <button key={e.id} className={j === picker.sel ? 'sel' : ''} onMouseEnter={() => setPicker({ ...picker, sel: j })} onClick={() => pickNote(e.id)}>
              <span className="nt-kind-text"><b>{e.title || nt('Untitled')}</b><small>{when(e.updated)}</small></span>
            </button>
          ))}
          {canCreate ? (
            <button className={picker.sel === pickable.length ? 'sel' : ''} onMouseEnter={() => setPicker({ ...picker, sel: pickable.length })} onClick={() => pickNote(null)}>
              <span className="nt-kind-text"><b>+ {nt('New note “%1”', picker.q.trim())}</b></span>
            </button>
          ) : null}
          {!pickerCount ? <div className="nt-picker-empty">{nt('Type the title of a note')}</div> : null}
        </div>
      ) : null}
      {removed ? (
        <div className="nt-toast" role="status">
          <span>{removed.block.type === 'draw' ? nt('Drawing deleted') : removed.block.type === 'table' ? nt('Table deleted')
            : removed.block.type === 'file' ? (removed.block.mime === 'application/pdf' ? nt('PDF deleted') : nt('Picture deleted')) : nt('Block deleted')}</span>
          <button onClick={restore}>{nt('UNDO')}</button>
        </div>
      ) : notice ? (
        <div className="nt-toast" role="status"><span>{notice}</span><button onClick={() => setNotice('')}>{nt('OK')}</button></div>
      ) : null}
    </div>
  )
}
