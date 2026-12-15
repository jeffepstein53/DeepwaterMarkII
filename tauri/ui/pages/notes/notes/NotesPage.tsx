// Notes › Notes, as in Apple Notes: the folders, the list of notes, the note shown (Editor.tsx).
//   - Folders (wide windows: a column of their own; narrower: in place of the list, ‹ goes to them): All notes, the
//     user's folders and sub-folders (⋯ or a right click: New folder inside, Rename, Delete — its notes go to Recently
//     Deleted), Recently Deleted (when it holds notes), then the #tags of all notes: a click shows the notes with that
//     tag, more clicks add tags (notes with all of them).
//   - The list: the search (every word, in titles and text, accents ignored; Recently Deleted searches itself), the
//     Pinned notes, then the others grouped by date (Today, Yesterday, Previous 7 days, Previous 30 days, months, years)
//     or by title (↕: sort by date edited, created, or title; `notes.sort`). Each note shows its title, its date and its
//     first line (the words found, when searching). ⋯ or a right click: Pin, Move to…, Delete (to Recently Deleted, 30
//     days); in Recently Deleted: Restore, Delete now. A note dragged with the mouse onto a folder moves there (onto
//     All notes: to the top; onto Recently Deleted: deleted).
//   - The note: Editor.tsx; a note in Recently Deleted is shown read-only, with RESTORE and DELETE NOW.
// Pin, folder and deletion are the note's metadata, changed with api.meta (a save keeps them as they are on disk:
// crates/dw-account/src/notes.rs). Each note is saved half a second after a change, and at once when another note is
// opened or the page is left. Kept: the note shown (`notes.selected`), the folder or tags shown (`notes.view`). The side
// drawer (shell/SideDrawer.tsx) shows the same page, narrow, opening on the last note (`drawer`); the two tell each
// other their changes (api/notes.ts, onNotesChange).
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import './notes.css'
import { t, tn } from '../../../core/i18n'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { hook, usePageActive } from '../../../core/page'
import { on } from '../../../core/ipc'
import { mobileOs } from '../../../core/touch'
import * as api from '../../../api/notes'
import type { Block, Folder, Note, NoteEntry } from '../../../api/notes'
import { Editor, textBlock, newId } from './Editor'
import { setSel } from './rich'
import { entryTags, groupOf, matches, preview, shortDate, snippet, words } from './listing'
import { LockDialog, LockView, type LockAsk } from './LockView'
import { exportMarkdown, exportPdf, printNote } from './export'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const SAVE_MS = 500
const NARROW = 760
const WIDE = 1100
const DAY = 86_400_000

type View = { k: 'all' } | { k: 'folder'; id: string } | { k: 'trash' } | { k: 'tags'; tags: string[] }
type Pane = 'folders' | 'list' | 'note'
type Sort = 'edited' | 'created' | 'title'
type Menu = { kind: 'note' | 'move' | 'folder' | 'sort' | 'lock'; id: string; x: number; y: number } | null

const plainOf = (blocks: Block[]) => blocks.filter((b) => b.type === 'text').map((b) => (b as { text: string }).text).join('\n')
const sameView = (a: View, b: View) => JSON.stringify(a) === JSON.stringify(b)
const viewOk = (v: unknown): View => {
  const x = v as View
  return x && (x.k === 'all' || x.k === 'trash' || (x.k === 'folder' && typeof x.id === 'string') || (x.k === 'tags' && Array.isArray(x.tags) && x.tags.length > 0)) ? x : { k: 'all' }
}
/** The folders as a tree, flattened: each with its depth, by name under its parent. */
function tree(folders: Folder[]): { f: Folder; depth: number }[] {
  const out: { f: Folder; depth: number }[] = []
  const walk = (parent: string, depth: number) => {
    for (const f of folders.filter((x) => x.parent === parent).sort((a, b) => a.name.localeCompare(b.name))) {
      out.push({ f, depth })
      if (depth < 20) walk(f.id, depth + 1)
    }
  }
  walk('', 0)
  return out
}
/** The folder and every folder in it. */
function subtree(folders: Folder[], id: string): string[] {
  const out = [id]
  for (let i = 0; i < out.length; i++) out.push(...folders.filter((f) => f.parent === out[i]).map((f) => f.id))
  return out
}

export default function NotesPage({ drawer = false }: { drawer?: boolean }) {
  const active = usePageActive()
  const me = useRef({}).current
  const [entries, setEntries] = useState<NoteEntry[] | null>(null)
  const [folders, setFolders] = useState<Folder[]>([])
  const [error, setError] = useState('')
  const [selected, setSelected] = useState(() => getSetting<string>('notes.selected', ''))
  useEffect(() => { if (selected) setSetting('notes.selected', selected) }, [selected])
  const [view, setViewState] = useState<View>(() => viewOk(getSetting('notes.view', { k: 'all' })))
  const [query, setQuery] = useState('')
  const [sort, setSortState] = useState<Sort>(() => getSetting<Sort>('notes.sort', 'edited'))
  const focusTitle = useRef(false)   // a new note: its title takes the caret
  const [note, setNoteState] = useState<Note | null>(null)
  const noteRef = useRef<Note | null>(null)
  const [saveFailed, setSaveFailed] = useState(false)
  const [width, setWidth] = useState(drawer ? 400 : 1300)
  const [pane, setPane] = useState<Pane>(drawer ? 'note' : 'list')
  const [menu, setMenu] = useState<Menu>(null)
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null)
  const [confirm, setConfirm] = useState('')   // the action waiting for a second click
  const [drag, setDrag] = useState<{ id: string; x: number; y: number; over: string | null } | null>(null)
  const dragged = useRef(false)
  const root = useRef<HTMLDivElement>(null)

  // ---- saving: half a second after the last change, at once on leaving a note or the page ----
  const pending = useRef<Note | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const flush = (): Promise<void> => {
    if (timer.current) { clearTimeout(timer.current); timer.current = null }
    const n = pending.current
    pending.current = null
    if (!n) return Promise.resolve()
    return api.save(n).then(() => setSaveFailed(false), (e) => { console.error('[notes] save', e); setSaveFailed(true); pending.current ??= n })
  }
  // a locked note's text never reaches the list (search, preview, tags)
  const showInList = (n: Note) => setEntries((l) => l?.map((e) => (e.id === n.id ? { ...e, title: n.title, updated: n.updated, text: n.locked ? '' : plainOf(n.blocks) } : e)) ?? l)
  const edit = (f: (n: Note) => Note, quiet = false) => {
    const cur = noteRef.current
    if (!cur) return
    // quiet: not the user's change (a linked note's new title), the date edited stays
    const n = quiet ? f(cur) : { ...f(cur), updated: Date.now() }
    noteRef.current = n
    setNoteState(n)
    pending.current = n
    if (timer.current) clearTimeout(timer.current)
    timer.current = setTimeout(flush, SAVE_MS)
    api.notesChanged({ kind: 'note', note: n, from: me })
    showInList(n)
  }
  useEffect(() => { if (!active) flush() }, [active])
  useEffect(() => {
    const out = () => flush()
    window.addEventListener('beforeunload', out)
    return () => { window.removeEventListener('beforeunload', out); flush() }
  }, [])

  // ---- the notes, the folders ----
  const load = () => Promise.all([api.list(), api.folders()]).then(([l, f]) => { setEntries(l); setFolders(f); setError('') }, (e) => setError(String(e)))
  useEffect(() => { load() }, [])
  const listChanged = () => api.notesChanged({ kind: 'list', from: me })
  const entriesRef = useRef(entries)
  entriesRef.current = entries

  // ---- locked notes (LockView.tsx; the keys and the session are Rust's: notes/lock.rs) ----
  const [lock, setLockState] = useState<api.LockStatus>({ set: false, unlocked: false, hint: '' })
  const lockRef = useRef(lock)
  const setLock = (l: api.LockStatus) => { lockRef.current = l; setLockState(l) }
  const [ask, setAsk] = useState<{ mode: LockAsk; then?: () => void } | null>(null)
  const [notice, setNotice] = useState('')
  useEffect(() => { if (!notice) return; const h = setTimeout(() => setNotice(''), 6000); return () => clearTimeout(h) }, [notice])
  const readLock = () => api.lockStatus().then(setLock, (e) => console.error('[notes] lock', e))
  /** The note shown read again (unlocked: its blocks now come). */
  const reopen = (id: string) => api.get(id).then((n) => {
    if (!n || noteRef.current?.id !== id) return
    const v: Note = { ...n, blocks: n.blocks?.length ? n.blocks : [textBlock()] }
    noteRef.current = v
    setNoteState(v)
  }, (e) => setError(String(e)))
  useEffect(() => { readLock() }, [])
  useEffect(() => on<{ unlocked: boolean }>('notes.lock', ({ unlocked }) => {
    setLock({ ...lockRef.current, set: true, unlocked })
    const cur = noteRef.current
    if (unlocked) { if (cur?.closed) reopen(cur.id); return }
    // locked again: nothing of the locked notes stays in this page
    const ids = (entriesRef.current ?? []).filter((e) => e.locked).map((e) => e.id)
    api.forget(cur?.locked ? [...ids, cur.id] : ids)
    if (cur?.locked) {
      if (pending.current?.id === cur.id) { pending.current = null; if (timer.current) { clearTimeout(timer.current); timer.current = null } }
      const c: Note = { ...cur, blocks: [], closed: true }
      noteRef.current = c
      setNoteState(c)
    }
  }), [])
  // at work in an unlocked locked note: Rust's 15 minutes start again (at most twice a minute)
  const touched = useRef(0)
  const touch = () => {
    if (!noteRef.current?.locked || !lockRef.current.unlocked || Date.now() - touched.current < 30_000) return
    touched.current = Date.now()
    api.lockTouch().catch(() => {})
  }
  /** `f` once the notes are unlocked: the password asked first (chosen first when `setup` and none is set yet). */
  const withKey = (f: () => void, setup = false) => {
    const l = lockRef.current
    if (!l.set) { if (setup) setAsk({ mode: 'setup', then: f }); return }
    if (!l.unlocked) { setAsk({ mode: 'unlock', then: f }); return }
    f()
  }
  const lockNote = (id: string, locked: boolean) => withKey(async () => {
    try { await flush(); await api.setLocked(id, locked) } catch (e) { setNotice(String(e)); return }
    const cur = noteRef.current
    if (cur?.id === id) {
      const n: Note = { ...cur, locked: locked || undefined }
      noteRef.current = n
      setNoteState(n)
      api.notesChanged({ kind: 'note', note: n, from: me })
    }
    if (locked) setEntries((l) => l?.map((e) => (e.id === id ? { ...e, locked: true, text: '' } : e)) ?? l)
    else load()
    listChanged()
  }, locked)
  const lockNow = async () => {
    setMenu(null)
    await flush()
    api.lockNow().catch((e) => setNotice(String(e)))
  }
  // ---- export and print (export.ts): desktop only ----
  const desktop = !mobileOs()
  const exportAs = (id: string, kind: 'md' | 'pdf' | 'print') => {
    setMenu(null)
    const go = async () => {
      // the note shown as it is now, else as saved
      const n = noteRef.current?.id === id && !noteRef.current.closed ? noteRef.current : await api.get(id)
      if (!n || n.closed) return
      if (kind === 'md') { const to = await exportMarkdown(n, nt('Export as Markdown')); if (to) setNotice(nt('Exported to %1', to)) }
      else if (kind === 'pdf') { const to = await exportPdf(n, nt('Export as PDF')); if (to) { setNotice(nt('Exported to %1', to)); console.info('[notes] pdf', to) } }
      else await printNote(n)
    }
    const run = () => { go().catch((e) => { console.error('[notes] export', e); setNotice(nt('The note could not be exported: %1', String(e))) }) }
    if (entriesRef.current?.find((e) => e.id === id)?.locked) withKey(run)
    else run()
  }
  // test hook DW_TEST_PDF_NOTE=<id>: that note exported as PDF once the list is read (with DW_TEST_PDF_TO)
  const pdfTested = useRef(false)
  useEffect(() => {
    const id = drawer ? null : hook('DW_TEST_PDF_NOTE')
    if (!id || !entries || pdfTested.current) return
    pdfTested.current = true
    setTimeout(() => exportAs(id, 'pdf'), 1500)
  }, [entries])
  // the other place showing the notes changed one: shown here as it is now (its copy is the newer one, saved by it)
  useEffect(() => api.onNotesChange((c) => {
    if (c.from === me) return
    if (c.kind === 'list') { load(); return }
    const n = c.note
    showInList(n)
    if (noteRef.current?.id !== n.id) return
    if (pending.current?.id === n.id) { pending.current = null; if (timer.current) { clearTimeout(timer.current); timer.current = null } }
    noteRef.current = n
    setNoteState(n)
  }), [])
  // a folder shown that is gone: All notes
  useEffect(() => { if (entries && view.k === 'folder' && !folders.some((f) => f.id === view.id)) setView({ k: 'all' }) }, [folders, entries])

  // ---- what the list shows ----
  const live = useMemo(() => entries?.filter((e) => !e.deleted) ?? [], [entries])
  const trash = useMemo(() => entries?.filter((e) => e.deleted) ?? [], [entries])
  const ws = words(query)
  const shownFor = (v: View, q: string[]): NoteEntry[] => {
    const base = v.k === 'trash' ? trash : live
    let l = q.length ? base.filter((e) => matches(e, q))
      : v.k === 'folder' ? base.filter((e) => (e.folder ?? '') === v.id)
      : v.k === 'tags' ? base.filter((e) => v.tags.every((tg) => entryTags(e).includes(tg)))
      : base
    const key = (e: NoteEntry) => (v.k === 'trash' ? e.deleted ?? 0 : sort === 'created' ? e.created : e.updated)
    l = [...l].sort(sort === 'title' && v.k !== 'trash' ? (a, b) => (a.title || '￿').localeCompare(b.title || '￿') || b.updated - a.updated : (a, b) => key(b) - key(a))
    return l
  }
  const shown = shownFor(view, ws)
  const sections = useMemo(() => {
    const out: { key: string; label: string; items: NoteEntry[] }[] = []
    const pinned = view.k !== 'trash' && !ws.length ? shown.filter((e) => e.pinned) : []
    if (pinned.length) out.push({ key: 'pinned', label: nt('Pinned'), items: pinned })
    const rest = shown.filter((e) => !pinned.includes(e))
    if (ws.length || sort === 'title' || view.k === 'trash') { if (rest.length) out.push({ key: 'all', label: pinned.length ? nt('Notes') : '', items: rest }); return out }
    for (const e of rest) {
      const g = groupOf(sort === 'created' ? e.created : e.updated)
      const last = out[out.length - 1]
      if (last?.key === g.key) last.items.push(e)
      else out.push({ ...g, items: [e] })
    }
    return out
  }, [shown.map((e) => e.id + e.updated + (e.pinned ? 'p' : '') + (e.locked ? 'l' : '')).join(), sort, view, ws.join(' ')])
  const allTags = useMemo(() => {
    const m = new Map<string, number>()
    for (const e of live) for (const tg of entryTags(e)) m.set(tg, (m.get(tg) ?? 0) + 1)
    return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0]))
  }, [live])
  const counts = useMemo(() => { const m = new Map<string, number>(); for (const e of live) m.set(e.folder ?? '', (m.get(e.folder ?? '') ?? 0) + 1); return m }, [live])
  const folderTree = useMemo(() => tree(folders), [folders])
  const folderName = (id: string) => folders.find((f) => f.id === id)?.name ?? ''

  // ---- the note shown ----
  const shownRef = useRef(shown)
  shownRef.current = shown
  useEffect(() => {
    if (!entries) return
    const id = selected && entries.some((e) => e.id === selected) ? selected : shownRef.current[0]?.id ?? ''
    if (id !== selected) setSelected(id)
    if (noteRef.current?.id === id) return
    flush()
    if (!id) { noteRef.current = null; setNoteState(null); return }
    let alive = true
    api.get(id).then((n) => {
      if (!alive) return
      const v: Note | null = n ? { ...n, blocks: n.blocks?.length ? n.blocks : [textBlock()] } : null
      noteRef.current = v
      setNoteState(v)
    }, (e) => setError(String(e)))
    return () => { alive = false }
  }, [entries, selected])

  const setView = (v: View) => {
    setViewState(v)
    setSetting('notes.view', v)
    setQuery('')
    setConfirm('')
    const first = shownFor(v, [])[0]?.id ?? ''
    if (first !== selected) { flush(); setSelected(first) }
    setPane('list')
  }
  const setSort = (s: Sort) => { setSortState(s); setSetting('notes.sort', s); setMenu(null) }
  const open = (id: string) => { flush(); setSelected(id); setPane('note') }
  const create = () => {
    flush()
    const now = Date.now()
    const v = view.k === 'trash' ? ({ k: 'all' } as View) : view
    if (v !== view) { setViewState(v); setSetting('notes.view', v) }
    setQuery('')
    const folder = v.k === 'folder' ? v.id : ''
    // in the notes of some tags: a new one has them
    const first = v.k === 'tags' ? textBlock(v.tags.map((tg) => '#' + tg).join(' ') + ' ') : textBlock()
    const n: Note = { id: newId(), title: '', created: now, updated: now, blocks: [first], ...(folder ? { folder } : {}) }
    noteRef.current = n
    setNoteState(n)
    setEntries((l) => [{ id: n.id, title: '', created: now, updated: now, text: plainOf(n.blocks), folder }, ...(l ?? [])])
    setSelected(n.id)
    setPane('note')
    api.notesChanged({ kind: 'note', note: n, from: me })
    api.save(n).then(listChanged, (e) => { console.error('[notes] save', e); setSaveFailed(true) })
    focusTitle.current = true
  }

  // ---- pin, move, delete, restore ----
  const failed = (e: unknown) => { setError(String(e)); load() }
  const setMeta = (id: string, m: { pinned?: boolean; folder?: string; deleted?: boolean }, local: Partial<NoteEntry>) => {
    setEntries((l) => l?.map((e) => (e.id === id ? { ...e, ...local } : e)) ?? l)
    api.meta(id, m).then(listChanged, failed)
  }
  /** The note leaving the list shown: the next one (else the one before) is shown in its place. */
  const leaving = (id: string) => {
    if (selected !== id) return
    const i = shown.findIndex((e) => e.id === id)
    const next = shown[i + 1] ?? shown[i - 1]
    flush()
    setSelected(next?.id ?? '')
  }
  const pin = (e: NoteEntry) => setMeta(e.id, { pinned: !e.pinned }, { pinned: !e.pinned })
  const moveTo = (id: string, folder: string) => {
    const e = entries?.find((x) => x.id === id)
    if (!e || (e.folder ?? '') === folder) return
    if (e.deleted) { setMeta(id, { deleted: false, folder }, { deleted: 0, folder }); return }
    if (view.k === 'folder') leaving(id)
    setMeta(id, { folder }, { folder })
  }
  const toTrash = (id: string) => {
    if (pending.current?.id === id) flush()
    leaving(id)
    setMeta(id, { deleted: true }, { deleted: Date.now() })
  }
  const restore = (id: string) => {
    const e = entries?.find((x) => x.id === id)
    if (view.k === 'trash') leaving(id)
    const folder = e?.folder && folders.some((f) => f.id === e.folder) ? e.folder : ''
    setMeta(id, { deleted: false }, { deleted: 0, folder })
  }
  const deleteNow = (id: string) => {
    if (confirm !== 'del:' + id) { setConfirm('del:' + id); return }
    setConfirm('')
    setMenu(null)
    if (pending.current?.id === id) { pending.current = null; if (timer.current) clearTimeout(timer.current) }
    leaving(id)
    api.remove(id).then(() => {
      if (noteRef.current?.id === id) { noteRef.current = null; setNoteState(null) }
      setEntries((l) => l?.filter((e) => e.id !== id) ?? l)
      listChanged()
    }, failed)
  }
  const emptyTrash = () => {
    if (confirm !== 'empty') { setConfirm('empty'); return }
    setConfirm('')
    if (noteRef.current?.deleted) { noteRef.current = null; setNoteState(null); setSelected('') }
    api.emptyTrash().then(() => { setEntries((l) => l?.filter((e) => !e.deleted) ?? l); listChanged() }, failed)
  }
  useEffect(() => { if (!confirm) return; const h = setTimeout(() => setConfirm(''), 3000); return () => clearTimeout(h) }, [confirm])

  // ---- folders ----
  const saveFolders = (l: Folder[]) => { setFolders(l); return api.saveFolders(l).then(listChanged, failed) }
  const newFolder = (parent: string) => {
    setMenu(null)
    const f: Folder = { id: newId(), name: nt('New folder'), parent }
    saveFolders([...folders, f])
    setRenaming({ id: f.id, name: f.name })
  }
  const rename = () => {
    if (!renaming) return
    const name = renaming.name.trim()
    setRenaming(null)
    if (name && name.length <= 100 && name !== folderName(renaming.id)) saveFolders(folders.map((f) => (f.id === renaming.id ? { ...f, name } : f)))
  }
  const deleteFolder = (id: string) => {
    if (confirm !== 'folder:' + id) { setConfirm('folder:' + id); return }
    setConfirm('')
    setMenu(null)
    const gone = subtree(folders, id)
    if (view.k === 'folder' && gone.includes(view.id)) setView({ k: 'all' })
    if (noteRef.current && gone.includes(entries?.find((e) => e.id === noteRef.current!.id)?.folder ?? '')) flush()
    api.deleteFolder(id).then(() => { load(); listChanged() }, failed)
  }

  // ---- menus ----
  const openMenu = (kind: NonNullable<Menu>['kind'], id: string, x: number, y: number) => { setConfirm(''); setMenu({ kind, id, x, y }) }
  const menuAt = (kind: NonNullable<Menu>['kind'], id: string) => (ev: React.MouseEvent) => {
    ev.stopPropagation()
    ev.preventDefault()
    const r = (ev.currentTarget as HTMLElement).getBoundingClientRect()
    if (menu?.kind === kind && menu.id === id) { setMenu(null); return }
    openMenu(kind, id, ev.type === 'contextmenu' ? ev.clientX : r.right - 4, ev.type === 'contextmenu' ? ev.clientY : r.bottom + 2)
  }
  useEffect(() => {
    if (!menu) return
    const close = (e: PointerEvent) => { if (!(e.target as HTMLElement).closest?.('.nt-pop')) setMenu(null) }
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setMenu(null) }
    window.addEventListener('pointerdown', close, true)
    window.addEventListener('keydown', esc)
    return () => { window.removeEventListener('pointerdown', close, true); window.removeEventListener('keydown', esc) }
  }, [menu])
  const popEl = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = popEl.current
    if (!el || !menu) return
    // inside the window, whole
    const w = el.offsetWidth, h = el.offsetHeight
    el.style.left = `${Math.max(6, Math.min(menu.x - (menu.kind === 'sort' || menu.kind === 'lock' ? w : 0), window.innerWidth - w - 6))}px`
    el.style.top = `${Math.max(6, Math.min(menu.y, window.innerHeight - h - 6))}px`
  }, [menu])

  // ---- a note dragged onto a folder (mouse) ----
  const itemDown = (id: string) => (e: React.PointerEvent<HTMLDivElement>) => {
    dragged.current = false
    if (e.pointerType !== 'mouse' || e.button !== 0 || (e.target as HTMLElement).closest('button')) return
    const x0 = e.clientX, y0 = e.clientY
    let on = false
    const over = (x: number, y: number) => (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>('[data-drop]')?.dataset.drop ?? null
    const mv = (ev: PointerEvent) => {
      if (!on && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return
      on = true
      dragged.current = true
      setDrag({ id, x: ev.clientX, y: ev.clientY, over: over(ev.clientX, ev.clientY) })
    }
    const up = (ev: PointerEvent) => {
      window.removeEventListener('pointermove', mv)
      window.removeEventListener('pointerup', up)
      window.removeEventListener('pointercancel', up)
      setDrag(null)
      if (!on || ev.type !== 'pointerup') return
      const to = over(ev.clientX, ev.clientY)
      if (to === '#trash') { if (!entries?.find((x) => x.id === id)?.deleted) toTrash(id) }
      else if (to !== null) moveTo(id, to)
    }
    window.addEventListener('pointermove', mv)
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', up)
  }

  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const narrow = width < NARROW
  const wide = width >= WIDE
  // the drawer opened: the caret at the end of the note's last paragraph, to write at once
  useEffect(() => {
    if (!drawer || !active || !note || pane !== 'note') return
    const h = requestAnimationFrame(() => {
      const els = root.current?.querySelectorAll<HTMLDivElement>('.nt-block.text:not(.hidden) .nt-rt')
      const el = els?.[els.length - 1]
      if (!el || root.current?.contains(document.activeElement) || el.contentEditable !== 'true') return
      el.focus({ preventScroll: true })
      setSel(el, el.textContent?.length ?? 0)
    })
    return () => cancelAnimationFrame(h)
  }, [drawer, active, note?.id, pane])

  // ---- the folders' column ----
  const tagView = view.k === 'tags' ? view.tags : []
  const toggleTag = (tg: string) => {
    const next = tagView.includes(tg) ? tagView.filter((x) => x !== tg) : [...tagView, tg]
    setView(next.length ? { k: 'tags', tags: next } : { k: 'all' })
  }
  const row = (key: string, v: View | null, icon: string, label: string, count: number, drop: string | null, depth = 0, f?: Folder) => {
    const sel = v && sameView(v, view)
    return (
      <div key={key} className={`nt-frow${sel ? ' sel' : ''}${drag && drop !== null && drag.over === drop ? ' over' : ''}`} data-drop={drop ?? undefined}
        style={depth ? { paddingLeft: 12 + depth * 16 } : undefined} onClick={() => v && setView(v)}
        onContextMenu={f ? menuAt('folder', f.id) : undefined}>
        <span className="nt-ficon">{icon}</span>
        {f && renaming?.id === f.id ? (
          <input className="nt-rename" autoFocus value={renaming.name} maxLength={100} onClick={(e) => e.stopPropagation()}
            onFocus={(e) => e.currentTarget.select()} onChange={(e) => setRenaming({ id: f.id, name: e.target.value })} onBlur={rename}
            onKeyDown={(e) => { if (e.key === 'Enter') rename(); else if (e.key === 'Escape') setRenaming(null) }} />
        ) : <span className="nt-fname">{label}</span>}
        <span className="nt-fcount">{count || ''}</span>
        {f ? <button className="nt-more" title={nt('Folder menu')} onClick={menuAt('folder', f.id)}>⋯</button> : null}
      </div>
    )
  }
  const foldersCol = (
    <div className="nt-folders">
      <div className="nt-side-head">
        <span className="nt-side-title">{nt('FOLDERS')}</span>
        <button className="nt-new" onClick={() => newFolder('')} title={nt('New folder')}>{nt('+ FOLDER')}</button>
      </div>
      <div className="nt-flist">
        {row('all', { k: 'all' }, '▤', nt('All notes'), live.length, '')}
        {folderTree.map(({ f, depth }) => row(f.id, { k: 'folder', id: f.id }, '▸', f.name, counts.get(f.id) ?? 0, f.id, depth, f))}
        {trash.length || view.k === 'trash' ? row('trash', { k: 'trash' }, '🗑', nt('Recently Deleted'), trash.length, '#trash') : null}
        {allTags.length ? (
          <>
            <div className="nt-ftitle">{nt('TAGS')}</div>
            <div className="nt-tags">
              {allTags.map(([tg, n]) => (
                <button key={tg} className={`nt-tag${tagView.includes(tg) ? ' on' : ''}`} title={tn('notes', '%n note(s)', n)} onClick={() => toggleTag(tg)}>#{tg}</button>
              ))}
            </div>
          </>
        ) : null}
      </div>
    </div>
  )

  // ---- the list's column ----
  const viewName = view.k === 'all' ? nt('All notes') : view.k === 'trash' ? nt('Recently Deleted') : view.k === 'folder' ? folderName(view.id) : view.tags.map((x) => '#' + x).join(' ')
  const showFolder = view.k !== 'folder' || ws.length > 0
  const item = (e: NoteEntry) => {
    const snip = ws.length ? snippet(e.text, ws) : null
    const sub = snip ? snip.map((p, i) => (p.hit ? <mark key={i}>{p.t}</mark> : <span key={i}>{p.t}</span>)) : preview(e)
    const left = e.deleted ? Math.max(0, Math.ceil((e.deleted + api.TRASH_DAYS * DAY - Date.now()) / DAY)) : 0
    return (
      <div key={e.id} className={`nt-item${note?.id === e.id && !narrow ? ' sel' : ''}${drag?.id === e.id ? ' dragging' : ''}`} data-note={e.id}
        onPointerDown={itemDown(e.id)} onClick={() => { if (!dragged.current) open(e.id) }} onContextMenu={menuAt('note', e.id)}>
        <div className="nt-item-text">
          <span className={e.title ? 'nt-item-name' : 'nt-item-name empty'}>{e.locked ? <span className="ntl-lock" title={nt('Locked')}>🔒</span> : null}{e.title || nt('Untitled')}</span>
          <span className="nt-item-sub">
            <b>{e.deleted ? tn('notes', '%n day(s) left', left) : shortDate(sort === 'created' && !e.deleted ? e.created : e.updated)}</b>
            <span className="nt-item-prev">{e.locked ? <i className="ntl-locked">{nt('Locked')}</i> : sub || nt('No more text')}</span>
          </span>
          {showFolder && e.folder && folderName(e.folder) ? <span className="nt-item-folder">▸ {folderName(e.folder)}</span> : null}
        </div>
        <button className="nt-more" title={nt('Note menu')} onClick={menuAt('note', e.id)}>⋯</button>
      </div>
    )
  }
  const emptyList = ws.length ? nt('No note has these words.') : view.k === 'trash' ? nt('Nothing was deleted.') : view.k === 'folder' ? nt('No note in this folder.') : view.k === 'tags' ? nt('No note has all these tags.') : nt('No note yet.')
  const listCol = (
    <div className="nt-side">
      <div className="nt-side-head">
        {!wide ? <button className="nt-back" onClick={() => setPane('folders')} title={nt('Folders')}>‹</button> : null}
        <span className="nt-side-title nt-view-name" title={viewName}>{viewName}</span>
        {lock.set ? <button className="nt-icon" title={lock.unlocked ? nt('Locked notes: open') : nt('Locked notes: locked')} onClick={menuAt('lock', '')}>{lock.unlocked ? '🔓' : '🔒'}</button> : null}
        {view.k !== 'trash' ? <button className="nt-icon" title={nt('Sort')} onClick={menuAt('sort', '')}>↕</button> : null}
        {view.k === 'trash'
          ? (trash.length ? <button className={`nt-new danger${confirm === 'empty' ? ' confirm' : ''}`} onClick={emptyTrash}>{confirm === 'empty' ? nt('EMPTY?') : nt('EMPTY')}</button> : null)
          : <button className="nt-new" onClick={create}>{nt('+ NEW NOTE')}</button>}
      </div>
      <div className="nt-search">
        <input value={query} placeholder={view.k === 'trash' ? nt('Search Recently Deleted') : nt('Search all notes')} spellCheck={false}
          onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => { if (e.key === 'Escape') setQuery('') }} />
        {query ? <button className="nt-clear" title={nt('Clear the search')} onClick={() => setQuery('')}>✕</button> : null}
      </div>
      {view.k === 'trash' ? <div className="nt-hint">{nt('Notes here are deleted for good after %1 days.', api.TRASH_DAYS)}</div> : null}
      <div className="nt-list">
        {sections.map((s) => (
          <div key={s.key} className="nt-group">
            {s.label ? <div className="nt-group-title">{s.label}</div> : null}
            {s.items.map(item)}
          </div>
        ))}
        {entries && !shown.length ? <div className="nt-list-empty">{emptyList}</div> : null}
      </div>
    </div>
  )

  // ---- the note ----
  const inTrash = !!(note && entries?.find((e) => e.id === note.id)?.deleted)
  // a locked note while the notes are locked: its lock screen (never the editor, which could save it empty)
  const closed = !!note && (!!note.closed || (!!note.locked && !lock.unlocked))
  const lockBar = note?.locked && !closed ? (
    <div className="nt-banner ntl-banner">
      <span>🔓 {nt('Locked note, open for now: the locked notes lock again after 15 minutes without use.')}</span>
      <button onClick={lockNow}>{nt('LOCK NOW')}</button>
    </div>
  ) : null
  const noticeBar = notice ? <div className="nt-banner"><span>{notice}</span><button onClick={() => setNotice('')}>{nt('OK')}</button></div> : null
  const main = note && closed ? (
    <LockView key={note.id} title={note.title} hint={lock.hint} back={narrow ? () => setPane('list') : undefined}
      onUnlocked={() => { setLock({ ...lockRef.current, unlocked: true }); reopen(note.id) }} />
  ) : note ? (
    <Editor key={note.id} note={note} edit={edit} current={() => noteRef.current} saveFailed={saveFailed} focusTitle={focusTitle}
      readOnly={inTrash} onTag={(tg) => setView({ k: 'tags', tags: [tg] })} notes={entries} openNote={open} onMenu={menuAt('note', note.id)}
      banner={inTrash ? (
        <div className="nt-banner">
          <span>{nt('This note is in Recently Deleted.')}</span>
          <button onClick={() => restore(note.id)}>{nt('RESTORE')}</button>
          <button className={`danger${confirm === 'del:' + note.id ? ' confirm' : ''}`} onClick={() => deleteNow(note.id)}>{confirm === 'del:' + note.id ? nt('DELETE?') : nt('DELETE NOW')}</button>
        </div>
      ) : (noticeBar || lockBar) ? <>{noticeBar}{lockBar}</> : null}
      back={narrow ? () => { flush(); setPane('list') } : undefined} />
  ) : (
    <div className="nt-empty">
      {entries === null && !error ? null : (
        <>
          <div>{error ? nt('The notes could not be read: %1', error) : live.length ? nt('Choose a note in the list.') : nt('Write notes and draw diagrams, block by block.')}</div>
          {!error ? <button className="nt-new big" onClick={create}>{nt('+ NEW NOTE')}</button> : null}
        </>
      )}
    </div>
  )

  // ---- the menu ----
  const menuEntry = menu?.kind === 'note' || menu?.kind === 'move' ? entries?.find((e) => e.id === menu.id) : undefined
  const pop = menu ? (
    <div ref={popEl} className="nt-pop" style={{ left: menu.x, top: menu.y }}>
      {menu.kind === 'sort' ? (
        <>
          <div className="nt-menu-title">{nt('SORT BY')}</div>
          {([['edited', nt('Date edited')], ['created', nt('Date created')], ['title', nt('Title')]] as [Sort, string][]).map(([k, l]) => (
            <button key={k} className={sort === k ? 'on' : ''} onClick={() => setSort(k)}>{sort === k ? '✓' : ''}<span>{l}</span></button>
          ))}
        </>
      ) : menu.kind === 'folder' ? (
        <>
          <button onClick={() => newFolder(menu.id)}>＋<span>{nt('New folder inside')}</span></button>
          <button onClick={() => { setMenu(null); setRenaming({ id: menu.id, name: folderName(menu.id) }) }}>✎<span>{nt('Rename')}</span></button>
          <button className={`danger${confirm === 'folder:' + menu.id ? ' confirm' : ''}`} onClick={() => deleteFolder(menu.id)}>✕<span>
            {confirm === 'folder:' + menu.id
              ? tn('notes', 'Delete? %n note(s) to Recently Deleted', live.filter((e) => subtree(folders, menu.id).includes(e.folder ?? '')).length)
              : nt('Delete the folder')}
          </span></button>
        </>
      ) : menu.kind === 'move' && menuEntry ? (
        <>
          <div className="nt-menu-title">{nt('MOVE TO')}</div>
          <button className={!menuEntry.folder ? 'on' : ''} onClick={() => { setMenu(null); moveTo(menu.id, '') }}>▤<span>{nt('Notes (no folder)')}</span></button>
          {folderTree.map(({ f, depth }) => (
            <button key={f.id} className={menuEntry.folder === f.id ? 'on' : ''} style={{ paddingLeft: 8 + depth * 14 }} onClick={() => { setMenu(null); moveTo(menu.id, f.id) }}>▸<span>{f.name}</span></button>
          ))}
        </>
      ) : menu.kind === 'lock' ? (
        <>
          <div className="nt-menu-title">{nt('LOCKED NOTES')}</div>
          {lock.unlocked
            ? <button onClick={lockNow}>🔒<span>{nt('Lock now')}</span></button>
            : <button onClick={() => { setMenu(null); setAsk({ mode: 'unlock' }) }}>🔓<span>{nt('Unlock…')}</span></button>}
          <button onClick={() => { setMenu(null); setAsk({ mode: 'change' }) }}>✎<span>{nt('Change the password…')}</span></button>
        </>
      ) : menuEntry ? (
        menuEntry.deleted ? (
          <>
            <button onClick={() => { setMenu(null); restore(menu.id) }}>↺<span>{nt('Restore')}</span></button>
            <button className={`danger${confirm === 'del:' + menu.id ? ' confirm' : ''}`} onClick={() => deleteNow(menu.id)}>✕<span>{confirm === 'del:' + menu.id ? nt('Delete for good?') : nt('Delete now')}</span></button>
          </>
        ) : (
          <>
            <button onClick={() => { setMenu(null); pin(menuEntry) }}>⚲<span>{menuEntry.pinned ? nt('Unpin') : nt('Pin')}</span></button>
            <button onClick={() => setMenu({ ...menu, kind: 'move' })}>▸<span>{nt('Move to…')}</span></button>
            <button onClick={() => { setMenu(null); lockNote(menu.id, !menuEntry.locked) }}>{menuEntry.locked ? '🔓' : '🔒'}<span>{menuEntry.locked ? nt('Remove lock') : nt('Lock note')}</span></button>
            {desktop ? (
              <>
                <button onClick={() => exportAs(menu.id, 'md')}>⤓<span>{nt('Export as Markdown…')}</span></button>
                <button onClick={() => exportAs(menu.id, 'pdf')}>⤓<span>{nt('Export as PDF…')}</span></button>
                <button onClick={() => exportAs(menu.id, 'print')}>⎙<span>{nt('Print…')}</span></button>
              </>
            ) : null}
            <button className="danger" onClick={() => { setMenu(null); toTrash(menu.id) }}>✕<span>{nt('Delete')}</span></button>
          </>
        )
      ) : null}
    </div>
  ) : null

  const dragged_ = drag ? entries?.find((e) => e.id === drag.id) : undefined
  return (
    <div ref={root} className={`nt${narrow ? ' narrow' : ''}${wide ? ' wide' : ''}${drag ? ' dragging' : ''}`} onPointerDownCapture={touch} onKeyDownCapture={touch}>
      {wide ? <>{foldersCol}{listCol}{main}</>
        : !narrow ? <>{pane === 'folders' ? foldersCol : listCol}{main}</>
        : pane === 'folders' ? foldersCol : pane === 'list' || !note ? listCol : main}
      {pop}
      {ask ? <LockDialog mode={ask.mode} hint={lock.hint} onCancel={() => setAsk(null)}
        onDone={() => { const f = ask.then; setAsk(null); setLock({ ...lockRef.current, set: true, unlocked: true }); readLock(); f?.() }} /> : null}
      {drag && dragged_ ? <div className="nt-ghost" style={{ left: drag.x + 12, top: drag.y + 8 }}>{dragged_.title || nt('Untitled')}</div> : null}
    </div>
  )
}
