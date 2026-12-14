// dw-account's notes (crates/dw-account/src/notes.rs): the Notes tab, one file per note in <data>/notes.
import { call } from '../core/ipc'

/** A pen colour: the theme's text colour ("ink"), its accent, or one of three fixed colours. */
export type Ink = 'ink' | 'accent' | 'red' | 'green' | 'blue'
/** A stroke: its colour, width and points [x0, y0, x1, y1…], in thousandths of the drawing's width (a drawing keeps its
 *  shape at any width). */
export interface Stroke { c: Ink; w: number; p: number[] }
export interface TextBlock { id: string; type: 'text'; text: string }
/** `h`: the height, in thousandths of the width. */
export interface DrawBlock { id: string; type: 'draw'; h: number; strokes: Stroke[] }
export type Block = TextBlock | DrawBlock
export interface NoteEntry { id: string; title: string; created: number; updated: number }
export interface Note extends NoteEntry { blocks: Block[] }

// the newest copy of each note changed in this session (it may not be on disk yet: saves wait half a second), so that a
// place opening a note shows the latest text, never the file's older one
const latest = new Map<string, Note>()
export const list = () => call<NoteEntry[]>('notes.list')
export const get = (id: string): Promise<Note | null> => (latest.has(id) ? Promise.resolve(latest.get(id)!) : call<Note | null>('notes.get', { id }))
export const save = (n: Note) => call<void>('notes.save', n)
export const remove = (id: string) => { latest.delete(id); return call<void>('notes.delete', { id }) }

/** The notes are shown in two places at once (the Notes tab and the side drawer): each tells the other what it changed,
 *  so that the other shows it and does not save an older copy over it. `from`: who sent it (its own are ignored). */
export type NotesChange = { kind: 'note'; note: Note; from: object } | { kind: 'list'; from: object }
const listeners = new Set<(c: NotesChange) => void>()
export function onNotesChange(f: (c: NotesChange) => void): () => void { listeners.add(f); return () => { listeners.delete(f) } }
export function notesChanged(c: NotesChange) {
  if (c.kind === 'note') latest.set(c.note.id, c.note)
  for (const f of listeners) f(c)
}
