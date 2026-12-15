// dw-account's notes (crates/dw-account/src/notes.rs): the Notes tab, one file per note in <data>/notes.
import { call } from '../core/ipc'

/** A pen colour: the theme's text colour ("ink"), its accent, or one of three fixed colours. */
export type Ink = 'ink' | 'accent' | 'red' | 'green' | 'blue'
/** A stroke: its colour, width and points [x0, y0, x1, y1…], in thousandths of the drawing's width (a drawing keeps its
 *  shape at any width). */
export interface Stroke { c: Ink; w: number; p: number[] }
/** A highlight colour of text: yellow, green, blue, pink, purple. */
export type Hl = 'y' | 'g' | 'b' | 'p' | 'v'
/** A piece of a paragraph with one formatting: bold, italic, underlined, struck, highlighted, a link (`a`: its URL). */
export interface Run { t: string; b?: true; i?: true; u?: true; s?: true; hl?: Hl; a?: string }
/** A paragraph's style, as in Apple Notes: body text, three heading sizes, monospaced, a quote, three kinds of list and
 *  a checklist item. */
export type TextStyle = 'body' | 'title' | 'heading' | 'subheading' | 'mono' | 'quote' | 'bullet' | 'dash' | 'number' | 'check'
/** A paragraph. `text`: its plain text, always there; `runs`: the same text cut where its formatting changes, only when
 *  some of it is formatted (their texts put end to end are `text`). `style` (body when missing), `indent` (0 to 6),
 *  `checked` (a checklist item), `folded` (a heading whose section is hidden). Notes written before had `text` only. */
export interface TextBlock { id: string; type: 'text'; text: string; runs?: Run[]; style?: TextStyle; indent?: number; checked?: boolean; folded?: boolean }
/** `h`: the height, in thousandths of the width. */
export interface DrawBlock { id: string; type: 'draw'; h: number; strokes: Stroke[] }
/** A cell of a table: formatted text, as a paragraph's (`runs` only when some of it is formatted). */
export interface Cell { text: string; runs?: Run[] }
/** A table: its rows of cells (every row as long), `head`: the first row is a header. */
export interface TableBlock { id: string; type: 'table'; rows: Cell[][]; head?: boolean }
/** An attached image or PDF: `file` is the stored file's name (notes.rs), `name` the one it came with; an image's `w`
 *  (its width, in thousandths of the note's width) and `r` (its height for a width of 1000). */
export interface FileBlock { id: string; type: 'file'; file: string; name: string; mime: string; size: number; w?: number; r?: number }
export type Block = TextBlock | DrawBlock | TableBlock | FileBlock
/** A note's metadata, changed by `meta` only (a save keeps what is on disk): pinned, its folder ("" the top), when it
 *  was deleted (0: not in Recently Deleted); `locked`: locked with the notes' password (`setLocked` changes it; its
 *  list entry then has no text, and `get` gives no blocks while the notes are locked). */
export interface NoteMeta { pinned?: boolean; folder?: string; deleted?: number; locked?: boolean }
/** A note in the list: `text`, its paragraphs' plain text, one per line (search, preview, #tags). */
export interface NoteEntry extends NoteMeta { id: string; title: string; created: number; updated: number; text: string }
/** `closed`: a locked note given without its blocks (the notes are locked): shown as a lock screen, never edited. */
export interface Note extends NoteMeta { id: string; title: string; created: number; updated: number; blocks: Block[]; closed?: boolean }
export interface Folder { id: string; name: string; parent: string }
/** Days a deleted note stays in Recently Deleted. */
export const TRASH_DAYS = 30

// the newest copy of each note changed in this session (it may not be on disk yet: saves wait half a second), so that a
// place opening a note shows the latest text, never the file's older one
const latest = new Map<string, Note>()
export const list = () => call<NoteEntry[]>('notes.list')
export const get = (id: string): Promise<Note | null> => (latest.has(id) ? Promise.resolve(latest.get(id)!) : call<Note | null>('notes.get', { id }))
export const save = (n: Note) => call<void>('notes.save', n)
/** Pin, move, delete (to Recently Deleted) or restore a note. */
export const meta = (id: string, m: { pinned?: boolean; folder?: string; deleted?: boolean }) => call<void>('notes.meta', { id, ...m })
/** A note taken away for good. */
export const remove = (id: string) => { latest.delete(id); return call<void>('notes.delete', { id }) }
export const emptyTrash = () => call<number>('notes.trash.empty')
export const folders = () => call<Folder[]>('notes.folders')
export const saveFolders = (l: Folder[]) => call<void>('notes.folders.save', { folders: l })
/** The folder and those in it taken away, their notes sent to Recently Deleted (how many). */
export const deleteFolder = (id: string) => call<number>('notes.folders.delete', { id })

/** An attached file may not be larger (25 MB). */
export const FILE_MAX = 25 << 20
/** A file attached to the note (base64): an image (PNG, JPEG, GIF, WebP) or a PDF, recognised by its content. */
export const putFile = (note: string, data: string) => call<{ file: string; mime: string; size: number }>('notes.file.put', { note, data })
/** A file dropped on the note (desktop: the window gives its path), attached as putFile does. */
export const putPath = (note: string, path: string) => call<{ file: string; mime: string; size: number }>('notes.file.put_path', { note, path })
/** Where an attached file is on disk (to open it in the system's viewer). */
export const filePath = (note: string, file: string) => call<string>('notes.file.path', { note, file })
const datas = new Map<string, Promise<string>>()
/** An attached file's content (base64), kept for the session. */
export function fileData(note: string, file: string): Promise<string> {
  const k = note + '/' + file
  let d = datas.get(k)
  if (!d) {
    d = call<string>('notes.file.get', { note, file })
    d.catch(() => datas.delete(k))
    datas.set(k, d)
  }
  return d
}
/** An attached file as a data: URL (the window's CSP takes data: images, not blob: ones). */
export const fileUrl = (note: string, file: string, mime: string) => fileData(note, file).then((b) => `data:${mime};base64,${b}`)
/** base64 as bytes. */
export function fromBase64(b64: string): Uint8Array {
  const bin = atob(b64)
  const out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out
}
/** Bytes as base64, in pieces (a large file would overflow String.fromCharCode's arguments). */
export function toBase64(bytes: Uint8Array): string {
  let bin = ''
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  return btoa(bin)
}

/** The notes are shown in two places at once (the Notes tab and the side drawer): each tells the other what it changed,
 *  so that the other shows it and does not save an older copy over it. `from`: who sent it (its own are ignored). */
export type NotesChange = { kind: 'note'; note: Note; from: object } | { kind: 'list'; from: object }
const listeners = new Set<(c: NotesChange) => void>()
export function onNotesChange(f: (c: NotesChange) => void): () => void { listeners.add(f); return () => { listeners.delete(f) } }
// ---- locked notes (crates/dw-account/src/notes/lock.rs): the keys stay in Rust; the event `notes.lock` {unlocked}
// says when the locked notes open or lock again (Lock now, 15 minutes without use) ----
/** The notes' password: `set` (some note was locked once), `unlocked` (the locked notes are open), its hint. */
export interface LockStatus { set: boolean; unlocked: boolean; hint: string }
export const lockStatus = () => call<LockStatus>('notes.lock.status')
/** The password chosen the first time a note is locked (the notes are then unlocked). */
export const lockSetup = (password: string, hint: string) => call<LockStatus>('notes.lock.setup', { password, hint })
/** Every locked note opened for the session: false for a wrong password. */
export const unlock = (password: string) => call<boolean>('notes.lock.unlock', { password })
export const lockNow = () => call<void>('notes.lock.lock')
/** A new password: false when the old one is wrong. Every locked note is encrypted again. */
export const changePassword = (old: string, password: string, hint: string) => call<boolean>('notes.lock.change', { old, password, hint })
/** The user is at work in a locked note: the 15 minutes start again. */
export const lockTouch = () => call<void>('notes.lock.touch')
/** A note locked, or its lock removed (the notes must be unlocked). */
export const setLocked = (id: string, locked: boolean) => call<void>('notes.lock.note', { id, locked })
/** What this session kept of these notes (their latest copy, their files' content) forgotten: locked notes that lock
 *  again must be read from Rust, which gives nothing of them while locked. */
export function forget(ids: Iterable<string>) {
  for (const id of ids) {
    latest.delete(id)
    for (const k of [...datas.keys()]) if (k.startsWith(id + '/')) datas.delete(k)
  }
}

export function notesChanged(c: NotesChange) {
  if (c.kind === 'note') latest.set(c.note.id, c.note)
  for (const f of listeners) f(c)
}
