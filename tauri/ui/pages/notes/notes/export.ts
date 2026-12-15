// Notes › Notes: a note exported, from the note's menu (NotesPage.tsx). Desktop only: a phone has no save dialog that
// writes several files, nor a print of the page.
//   - Markdown: the styles (# headings, lists, - [ ] checklists, > quotes, ``` monospaced), the marks (**bold**,
//     *italic*, ~~struck~~, <u>, <mark>), links, tables as GFM tables. A note with pictures is a folder `<title>/`
//     holding `<title>.md` and its pictures (attached images and PDFs as they are, drawings as SVG); a note without is
//     the .md alone. Written by the app's `write_picked` to the place the save dialog gave (src-tauri/src/lib.rs: the
//     page writes no other file).
//   - PDF and print: the note laid out clean (black on white, its tables, pictures and drawings) in a print-only layer
//     of the window. PDF: a save dialog, then the app prints that layer to the file, paginated, with no other dialog
//     (src-tauri/src/pdf.rs `print_pdf`); the layer stays while it prints. Print: the system's print dialog.
import { inTauri } from '../../../core/ipc'
import { hook } from '../../../core/page'
import { pal } from '../../../core/theme'
import * as api from '../../../api/notes'
import type { Block, Cell, DrawBlock, FileBlock, Note, Run, Stroke, TableBlock, TextBlock, TextStyle } from '../../../api/notes'
import './print.css'

/** A file next to the Markdown: its name in the folder, its bytes. */
export interface Asset { name: string; bytes: Uint8Array | string }

// ---- names ----

/** A title as a file name: no character a system refuses, no leading dot, 80 characters at most. */
export function fileBase(title: string): string {
  const s = title.replace(/[/\\:*?"<>|\u0000-\u001f]/g, '-').replace(/\s+/g, ' ').trim().replace(/^\.+/, '').slice(0, 80).trim()
  return s || 'Untitled'
}
const EXT: Record<string, string> = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp', 'application/pdf': 'pdf' }
/** Names given in order, each once in the folder ("x.png", "x-2.png" …). */
function namer() {
  const used = new Set<string>()
  return (want: string, ext: string) => {
    const stem = fileBase(want.replace(/\.[A-Za-z0-9]{1,5}$/, ''))
    let name = `${stem}.${ext}`
    for (let i = 2; used.has(name.toLowerCase()); i++) name = `${stem}-${i}.${ext}`
    used.add(name.toLowerCase())
    return name
  }
}
/** A link's destination: in <…> when it has spaces or parentheses. */
const dest = (u: string) => (/[\s()<>]/.test(u) ? `<${u.replace(/[<>]/g, encodeURIComponent)}>` : u)

// ---- inline text ----

const runsOf = (b: { text: string; runs?: Run[] }): Run[] => b.runs ?? [{ t: b.text }]
/** Markdown's special characters escaped (`|` too in a table's cell). */
const esc = (s: string, cell: boolean) => s.replace(cell ? /[\\`*_[\]<>~|]/g : /[\\`*_[\]<>~]/g, '\\$&')
type Mark = 'hl' | 'u' | 'b' | 'i' | 's'
const ORDER: Mark[] = ['hl', 'u', 'b', 'i', 's']
const TOK: Record<Mark, [string, string]> = { b: ['**', '**'], i: ['*', '*'], s: ['~~', '~~'], u: ['<u>', '</u>'], hl: ['<mark>', '</mark>'] }

/** Runs of one link (or none) with their marks: a mark opens where it starts and closes where it ends, never around
 *  spaces at its ends (Markdown would not take `** bold**`). */
function marked(runs: Run[], cell: boolean): string {
  const open: Mark[] = []
  let out = ''
  const closeTo = (keep: Set<Mark>) => {
    const ws = /\s*$/.exec(out)![0]
    out = out.slice(0, out.length - ws.length)
    while (open.length && !open.every((m) => keep.has(m))) out += TOK[open.pop()!][1]
    out += ws
  }
  for (const r of runs) {
    const want = new Set(ORDER.filter((m) => r[m]))
    closeTo(want)
    let t = esc(r.t, cell)
    const lead = /^\s*/.exec(t)![0]
    out += lead
    t = t.slice(lead.length)
    if (!t) continue
    for (const m of ORDER) if (want.has(m) && !open.includes(m)) { out += TOK[m][0]; open.push(m) }
    out += t
  }
  closeTo(new Set())
  return out
}
/** A paragraph's or a cell's runs as Markdown: web links as [text](url); a link to another note is its text only (it
 *  leads nowhere outside Deepwater). */
export function inline(runs: Run[], cell = false): string {
  let out = ''
  for (let i = 0; i < runs.length;) {
    const a = runs[i].a
    let j = i
    while (j < runs.length && runs[j].a === a) j++
    const text = marked(runs.slice(i, j), cell)
    out += a && !a.startsWith('note:') && text.trim() ? `[${text}](${dest(a)})` : text
    i = j
  }
  return out
}
/** A paragraph's start that Markdown would read as a heading, quote, list or rule: escaped. */
const lineStart = (s: string) => s.replace(/^([#>+=-])/, '\\$1').replace(/^(\d+)([.)])/, '$1\\$2')

// ---- blocks ----

const LIST: TextStyle[] = ['bullet', 'dash', 'number', 'check']
const styleOf = (b: TextBlock): TextStyle => b.style ?? 'body'

/** A drawing as SVG: its strokes as the note paints them (DrawBlock.tsx), on white, 1000 wide. */
export function drawingSvg(b: DrawBlock): string {
  const col = (c: Stroke['c']) => (c === 'ink' ? '#1d1d1f' : c === 'accent' ? pal().accent : c === 'red' ? '#f0524f' : c === 'green' ? '#38c172' : '#4b8dff')
  const r = (v: number) => Math.round(v * 10) / 10
  const shapes = b.strokes.map((s) => {
    const p = s.p, n = p.length / 2
    if (!n) return ''
    if (n === 1) return `<circle cx="${r(p[0])}" cy="${r(p[1])}" r="${r(Math.max(0.5, s.w / 2))}" fill="${col(s.c)}"/>`
    let d = `M${r(p[0])} ${r(p[1])}`
    // through the midpoints, as the canvas draws it
    for (let i = 1; i < n - 1; i++) d += `Q${r(p[2 * i])} ${r(p[2 * i + 1])} ${r((p[2 * i] + p[2 * i + 2]) / 2)} ${r((p[2 * i + 1] + p[2 * i + 3]) / 2)}`
    d += `L${r(p[2 * n - 2])} ${r(p[2 * n - 1])}`
    return `<path d="${d}" stroke="${col(s.c)}" stroke-width="${r(Math.max(1, s.w))}"/>`
  })
  const h = Math.max(1, Math.round(b.h))
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 ${h}" width="1000" height="${h}">` +
    `<rect width="1000" height="${h}" fill="#fff"/><g fill="none" stroke-linecap="round" stroke-linejoin="round">${shapes.join('')}</g></svg>`
}

function tableMd(b: TableBlock): string {
  const w = Math.max(1, ...b.rows.map((r) => r.length))
  const cell = (c: Cell | undefined) => (c ? inline(runsOf(c), true).replace(/\n/g, '<br>') : '')
  const line = (cells: (Cell | undefined)[]) => '| ' + Array.from({ length: w }, (_, i) => cell(cells[i])).join(' | ') + ' |'
  // GFM needs a header row: an empty one when the table has none
  const head = b.head && b.rows.length ? b.rows[0] : []
  const body = b.head ? b.rows.slice(1) : b.rows
  return [line(head), '| ' + Array(w).fill('---').join(' | ') + ' |', ...body.map(line)].join('\n')
}

type Piece = { kind: 'list' | 'quote' | 'code' | 'block'; text: string }

/** The note as Markdown, and the files it names (`files`: an attached file's place in the folder, by block id). */
export function toMarkdown(note: Note, files: Map<string, string>): string {
  const out: Piece[] = []
  if (note.title.trim()) out.push({ kind: 'block', text: '# ' + lineStart(esc(note.title.trim(), false)) })
  const numbers: number[] = []
  let drawings = 0
  for (const b of note.blocks as Block[]) {
    // a paragraph; a block of a kind this does not know, with a text, as one
    if (b.type === 'text' || (!['draw', 'table', 'file'].includes(b.type) && typeof (b as { text?: unknown }).text === 'string')) {
      const t = b as TextBlock
      const s = b.type === 'text' ? styleOf(t) : 'body'
      const ind = Math.max(0, Math.min(6, t.indent ?? 0))
      if (s !== 'number') numbers.length = LIST.includes(s) ? Math.min(numbers.length, ind) : 0
      const body = inline(runsOf(t))
      if (s === 'mono') {
        // the raw text, the paragraphs of one block of code together
        const last = out[out.length - 1]
        if (last?.kind === 'code') last.text += '\n' + t.text
        else out.push({ kind: 'code', text: t.text })
        continue
      }
      if (!t.text.trim() && !LIST.includes(s)) continue
      const nl = (pad: string) => (x: string) => x.replace(/\n/g, '\\\n' + pad)
      if (LIST.includes(s)) {
        const pad = '    '.repeat(ind)
        let mark = '- '
        if (s === 'number') {
          numbers.length = ind + 1
          numbers[ind] = (numbers[ind] ?? 0) + 1
          mark = `${numbers[ind]}. `
        } else if (s === 'check') mark = t.checked ? '- [x] ' : '- [ ] '
        out.push({ kind: 'list', text: pad + mark + nl(pad + '    ')(body.trimStart()) })
      } else if (s === 'quote') out.push({ kind: 'quote', text: '> ' + nl('> ')(body.trimStart()) })
      else {
        const h = s === 'title' ? '# ' : s === 'heading' ? '## ' : s === 'subheading' ? '### ' : ''
        out.push({ kind: 'block', text: h + (h ? body.trim().replace(/\n/g, ' ') : nl('')(lineStart(body.trimStart()))) })
      }
      continue
    }
    numbers.length = 0
    if (b.type === 'table') out.push({ kind: 'block', text: tableMd(b) })
    else if (b.type === 'draw') {
      drawings++
      const f = files.get(b.id)
      if (f) out.push({ kind: 'block', text: `![Drawing ${drawings}](${dest(f)})` })
    } else if (b.type === 'file') {
      const f = files.get(b.id)
      const name = esc(b.name || f || '', false)
      if (f) out.push({ kind: 'block', text: b.mime.startsWith('image/') ? `![${name}](${dest(f)})` : `[${name}](${dest(f)})` })
    }
  }
  let md = ''
  out.forEach((p, i) => {
    const prev = out[i - 1]
    // a fence longer than any run of backticks in the code
    const fence = '`'.repeat(Math.max(3, ...(p.text.match(/`+/g) ?? []).map((x) => x.length + 1)))
    const text = p.kind === 'code' ? fence + '\n' + p.text + '\n' + fence : p.text
    md += !prev ? text : prev.kind === p.kind && p.kind === 'list' ? '\n' + text : prev.kind === p.kind && p.kind === 'quote' ? '\n>\n' + text : '\n\n' + text
  })
  return md + '\n'
}

/** The note's Markdown and its files: the attached ones as they are stored, the drawings as SVG. */
export async function buildMarkdown(note: Note): Promise<{ md: string; assets: Asset[] }> {
  const name = namer()
  const files = new Map<string, string>()
  const assets: Asset[] = []
  let drawings = 0
  for (const b of note.blocks) {
    if (b.type === 'draw' && b.strokes.length) {
      const f = name(`drawing-${++drawings}`, 'svg')
      files.set(b.id, f)
      assets.push({ name: f, bytes: drawingSvg(b) })
    } else if (b.type === 'file') {
      const ext = EXT[b.mime]
      if (!ext) continue
      const f = name(b.name || (ext === 'pdf' ? 'document' : 'image'), ext)
      files.set(b.id, f)
      assets.push({ name: f, bytes: api.fromBase64(await api.fileData(note.id, b.file)) })
    }
  }
  return { md: toMarkdown(note, files), assets }
}

// ---- writing ----

const bytesOf = (c: Uint8Array | string) => (typeof c === 'string' ? new TextEncoder().encode(c) : c)
/** A file in the folder the save dialog named (lib.rs `write_picked` with `into`: it makes the folder). */
async function writeInto(folder: string, name: string, content: Uint8Array | string) {
  const { invoke } = await import('@tauri-apps/api/core')
  const raw = invoke as unknown as (cmd: string, args: Uint8Array, o: { headers: Record<string, string> }) => Promise<void>
  await raw('write_picked', bytesOf(content), { headers: { target: encodeURIComponent(folder), into: encodeURIComponent(name) } })
}
/** A browser's download (the dev bridge, tests). */
function download(name: string, content: Uint8Array | string, type: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([bytesOf(content) as BlobPart], { type }))
  a.download = name
  document.body.appendChild(a)
  a.click()
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove() }, 1000)
}

/** The note saved as Markdown where the user says (a save dialog): the .md alone, or a folder with its pictures. The
 *  place written, '' when the dialog was closed. `title`: the dialog's title. */
export async function exportMarkdown(note: Note, title: string): Promise<string> {
  const { md, assets } = await buildMarkdown(note)
  const base = fileBase(note.title)
  if (!inTauri) {
    download(base + '.md', md, 'text/markdown')
    for (const a of assets) download(a.name, a.bytes, 'application/octet-stream')
    return base + '.md'
  }
  const { save } = await import('@tauri-apps/plugin-dialog')
  let defaultPath = assets.length ? base : base + '.md'
  try { const { downloadDir, join } = await import('@tauri-apps/api/path'); defaultPath = await join(await downloadDir(), defaultPath) } catch { /* no downloads folder */ }
  const to = await save({ title, defaultPath, ...(assets.length ? {} : { filters: [{ name: 'Markdown', extensions: ['md'] }] }) })
  if (!to) return ''
  if (!assets.length) {
    const { writePickedFile } = await import('../../../core/ipc')
    await writePickedFile(to, md)
    return to
  }
  const stem = fileBase((to.split(/[/\\]/).pop() ?? base).replace(/\.md$/i, ''))
  for (const a of assets) await writeInto(to, a.name, a.bytes)
  await writeInto(to, stem + '.md', md)
  return to
}

// ---- print (and PDF through the print dialog) ----

const h = (s: string) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!)
function runsHtml(runs: Run[]): string {
  return runs.map((r) => {
    let x = h(r.t).replace(/\n/g, '<br>')
    if (r.s) x = `<s>${x}</s>`
    if (r.u) x = `<u>${x}</u>`
    if (r.i) x = `<i>${x}</i>`
    if (r.b) x = `<b>${x}</b>`
    if (r.hl) x = `<mark class="hl-${r.hl}">${x}</mark>`
    if (r.a && !r.a.startsWith('note:')) x = `<a href="${h(r.a)}">${x}</a>`
    return x
  }).join('')
}
/** The note as the HTML of the print layer: its own markup, every text escaped. */
export async function printHtml(note: Note): Promise<string> {
  const parts: string[] = []
  if (note.title.trim()) parts.push(`<h1 class="ntp-title">${h(note.title)}</h1>`)
  const numbers: number[] = []
  for (const b of note.blocks) {
    if (b.type === 'text') {
      const s = styleOf(b), ind = Math.max(0, Math.min(6, b.indent ?? 0))
      if (s !== 'number') numbers.length = LIST.includes(s) ? Math.min(numbers.length, ind) : 0
      const body = runsHtml(runsOf(b)) || '&nbsp;'
      const pad = ind ? ` style="margin-left:${ind * 1.6}em"` : ''
      if (LIST.includes(s)) {
        let mark = s === 'dash' ? '–' : '•'
        if (s === 'number') { numbers.length = ind + 1; numbers[ind] = (numbers[ind] ?? 0) + 1; mark = `${numbers[ind]}.` }
        if (s === 'check') mark = b.checked ? '☑' : '☐'
        parts.push(`<div class="ntp-li${s === 'check' && b.checked ? ' done' : ''}"${pad}><span class="ntp-mark">${mark}</span><span>${body}</span></div>`)
      } else {
        const tag = s === 'title' ? 'h1' : s === 'heading' ? 'h2' : s === 'subheading' ? 'h3' : s === 'mono' ? 'pre' : s === 'quote' ? 'blockquote' : 'p'
        parts.push(`<${tag}${pad}>${body}</${tag}>`)
      }
      continue
    }
    numbers.length = 0
    if (b.type === 'table') {
      const rows = b.rows.map((r, i) => {
        const tag = b.head && i === 0 ? 'th' : 'td'
        return `<tr>${r.map((c) => `<${tag}>${runsHtml(runsOf(c)) || '&nbsp;'}</${tag}>`).join('')}</tr>`
      })
      parts.push(`<table>${rows.join('')}</table>`)
    } else if (b.type === 'draw') {
      if (b.strokes.length) parts.push(`<div class="ntp-draw">${drawingSvg(b)}</div>`)
    } else if (b.type === 'file') parts.push(await fileHtml(note.id, b))
  }
  return parts.join('\n')
}
async function fileHtml(note: string, b: FileBlock): Promise<string> {
  if (!b.mime.startsWith('image/')) return `<p class="ntp-file">📎 ${h(b.name)}</p>`
  try {
    const url = await api.fileUrl(note, b.file, b.mime)
    return `<img class="ntp-img" src="${h(url)}" alt="${h(b.name)}" style="width:${Math.max(8, Math.min(100, (b.w ?? 1000) / 10))}%">`
  } catch { return `<p class="ntp-file">📎 ${h(b.name)}</p>` }
}

/** The note printed: the print layer, then the system's print dialog (Save as PDF there). */
/** The note's print layer in place (only it is printed): `done` takes it away. */
async function printLayer(note: Note): Promise<() => void> {
  document.getElementById('nt-print')?.remove()
  const layer = document.createElement('div')
  layer.id = 'nt-print'
  layer.innerHTML = await printHtml(note)
  document.body.appendChild(layer)
  const title = document.title
  document.title = fileBase(note.title)
  document.documentElement.classList.add('nt-printing')
  let over = false
  const done = () => {
    if (over) return
    over = true
    document.documentElement.classList.remove('nt-printing')
    document.title = title
    layer.remove()
    window.removeEventListener('afterprint', done)
  }
  await Promise.all([...layer.querySelectorAll('img')].map((im) => im.decode().catch(() => {})))
  return done
}

/** The note printed: the print layer, then the system's print dialog. */
export async function printNote(note: Note): Promise<void> {
  const done = await printLayer(note)
  window.addEventListener('afterprint', done, { once: true })
  window.print()
  // some webviews send no afterprint: the layer goes in any case
  setTimeout(done, 60_000)
}

/** The note saved as a PDF where the user says (a save dialog): the place written, '' when the dialog was closed. In a
 *  browser (no app to write it), the print dialog instead. `title`: the dialog's title. */
export async function exportPdf(note: Note, title: string): Promise<string> {
  if (!inTauri) { await printNote(note); return '' }
  const { save } = await import('@tauri-apps/plugin-dialog')
  let defaultPath = fileBase(note.title) + '.pdf'
  try { const { downloadDir, join } = await import('@tauri-apps/api/path'); defaultPath = await join(await downloadDir(), defaultPath) } catch { /* no downloads folder */ }
  // test hook DW_TEST_PDF_TO: that file instead of the dialog (a debug build's print_pdf takes it, pdf.rs)
  const to = hook('DW_TEST_PDF_TO') || await save({ title, defaultPath, filters: [{ name: 'PDF', extensions: ['pdf'] }] })
  if (!to) return ''
  const done = await printLayer(note)
  try {
    // two frames: the layer laid out before the print job takes the page
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))
    const { invoke } = await import('@tauri-apps/api/core')
    await invoke('print_pdf', { target: to })
  } finally { done() }
  return to
}
