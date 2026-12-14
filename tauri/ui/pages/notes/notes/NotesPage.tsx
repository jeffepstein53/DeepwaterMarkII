// Notes › Notes: the user's notes, written in blocks as in Notion. Left: the notes (newest first), + NEW NOTE, ✕ deletes
// one (a second click confirms). Right: the note shown, a title and its blocks, one under the other:
//   - a text paragraph: Enter makes a new paragraph under it (the text after the caret goes with it), Shift+Enter a new
//     line; Backspace at the start joins it to the paragraph above (an empty one goes away); ↑ / ↓ at the start / end
//     go to the block above / below; "/" in an empty paragraph lists the kinds of block to turn it into.
//   - a drawing (DrawBlock): the mouse, a pen or a finger.
// Beside each block (on hover; always on a touch device) a + adds a block under it, and ⋮⋮ moves it by dragging, or
// with a click opens Move up / Move down / Delete. A click under the last block writes a new paragraph.
// Each note is saved half a second after a change (crates/dw-account/src/notes.rs: <data>/notes/<id>.json), and at once
// when another note is opened or the page is left. Narrow windows and phones show the list or the note, with ‹ back.
// The note shown is kept in `notes.selected`. The side drawer (shell/SideDrawer.tsx) shows the same page, narrow, opening
// on the last note (`drawer`); the two tell each other their changes (api/notes.ts, onNotesChange).
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as KEvent } from 'react'
import './notes.css'
import { t, lang } from '../../../core/i18n'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { usePageActive } from '../../../core/page'
import * as api from '../../../api/notes'
import type { Block, Note, NoteEntry } from '../../../api/notes'
import { DrawBlock, coarse } from './DrawBlock'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const SAVE_MS = 500
const NARROW = 760
const newId = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 8)
const textBlock = (text = ''): Block => ({ id: newId(), type: 'text', text })
const drawBlock = (): Block => ({ id: newId(), type: 'draw', h: 450, strokes: [] })
const when = (ms: number) => new Date(ms).toLocaleString(lang() === 'fr' ? 'fr-FR' : 'en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

type Kind = 'text' | 'draw'
const KINDS: { kind: Kind; label: () => string; hint: () => string; icon: string }[] = [
  { kind: 'text', label: () => nt('Text'), hint: () => nt('A paragraph of text'), icon: '¶' },
  { kind: 'draw', label: () => nt('Drawing'), hint: () => nt('Draw with the mouse, a pen or a finger'), icon: '✎' },
]

export default function NotesPage({ drawer = false }: { drawer?: boolean }) {
  const active = usePageActive()
  const me = useRef({}).current
  const [entries, setEntries] = useState<NoteEntry[] | null>(null)
  const [error, setError] = useState('')
  const [selected, setSelected] = useState(() => getSetting<string>('notes.selected', ''))
  useEffect(() => { if (selected) setSetting('notes.selected', selected) }, [selected])
  const focusTitle = useRef(false)   // a new note: its title takes the caret
  const [note, setNoteState] = useState<Note | null>(null)
  const noteRef = useRef<Note | null>(null)
  const [saveFailed, setSaveFailed] = useState(false)
  const [confirmDel, setConfirmDel] = useState('')
  const [width, setWidth] = useState(drawer ? 400 : 1000)
  const [showList, setShowList] = useState(!drawer)   // narrow: the list, else the note
  const root = useRef<HTMLDivElement>(null)

  // ---- saving: half a second after the last change, at once on leaving a note or the page ----
  const pending = useRef<Note | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const flush = () => {
    if (timer.current) { clearTimeout(timer.current); timer.current = null }
    const n = pending.current
    pending.current = null
    if (n) api.save(n).then(() => setSaveFailed(false), (e) => { console.error('[notes] save', e); setSaveFailed(true); pending.current ??= n })
  }
  const edit = (f: (n: Note) => Note) => {
    const cur = noteRef.current
    if (!cur) return
    const n = { ...f(cur), updated: Date.now() }
    noteRef.current = n
    setNoteState(n)
    pending.current = n
    if (timer.current) clearTimeout(timer.current)
    timer.current = setTimeout(flush, SAVE_MS)
    api.notesChanged({ kind: 'note', note: n, from: me })
    if (n.title !== cur.title) setEntries((l) => l?.map((e) => (e.id === n.id ? { ...e, title: n.title, updated: n.updated } : e)) ?? l)
  }
  useEffect(() => { if (!active) flush() }, [active])
  useEffect(() => {
    const out = () => flush()
    window.addEventListener('beforeunload', out)
    return () => { window.removeEventListener('beforeunload', out); flush() }
  }, [])

  // ---- the list and the note shown ----
  const load = () => api.list().then((l) => { setEntries(l); setError('') }, (e) => setError(String(e)))
  useEffect(() => { load() }, [])
  // the other place showing the notes changed one: shown here as it is now (its copy is the newer one, saved by it)
  useEffect(() => api.onNotesChange((c) => {
    if (c.from === me) return
    if (c.kind === 'list') { load(); return }
    const n = c.note
    setEntries((l) => l?.map((e) => (e.id === n.id ? { ...e, title: n.title, updated: n.updated } : e)) ?? l)
    if (noteRef.current?.id !== n.id) return
    if (pending.current?.id === n.id) { pending.current = null; if (timer.current) { clearTimeout(timer.current); timer.current = null } }
    noteRef.current = n
    setNoteState(n)
  }), [])
  useEffect(() => {
    if (!entries) return
    const id = entries.some((e) => e.id === selected) ? selected : entries[0]?.id ?? ''
    if (id !== selected) setSelected(id)
    if (noteRef.current?.id === id) return
    flush()
    if (!id) { noteRef.current = null; setNoteState(null); return }
    let live = true
    api.get(id).then((n) => {
      if (!live) return
      const v: Note | null = n ? { ...n, blocks: n.blocks?.length ? n.blocks : [textBlock()] } : null
      noteRef.current = v
      setNoteState(v)
    }, (e) => setError(String(e)))
    return () => { live = false }
  }, [entries, selected])

  const open = (id: string) => { flush(); setSelected(id); setShowList(false) }
  const create = () => {
    flush()
    const now = Date.now()
    const n: Note = { id: newId(), title: '', created: now, updated: now, blocks: [textBlock()] }
    noteRef.current = n
    setNoteState(n)
    setEntries((l) => [{ id: n.id, title: '', created: now, updated: now }, ...(l ?? [])])
    setSelected(n.id)
    setShowList(false)
    api.notesChanged({ kind: 'note', note: n, from: me })
    api.save(n).then(() => api.notesChanged({ kind: 'list', from: me }), (e) => { console.error('[notes] save', e); setSaveFailed(true) })
    focusTitle.current = true
  }
  const del = (id: string) => {
    if (confirmDel !== id) { setConfirmDel(id); return }
    setConfirmDel('')
    if (pending.current?.id === id) { pending.current = null; if (timer.current) clearTimeout(timer.current) }
    api.remove(id).then(() => {
      if (noteRef.current?.id === id) { noteRef.current = null; setNoteState(null) }
      setEntries((l) => l?.filter((e) => e.id !== id) ?? l)
      api.notesChanged({ kind: 'list', from: me })
    }, (e) => setError(String(e)))
  }
  useEffect(() => { if (!confirmDel) return; const h = setTimeout(() => setConfirmDel(''), 3000); return () => clearTimeout(h) }, [confirmDel])

  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const narrow = width < NARROW
  // the drawer opened: the caret at the end of the note's last paragraph, to write at once
  useEffect(() => {
    if (!drawer || !active || !note || showList) return
    const h = requestAnimationFrame(() => {
      const tas = root.current?.querySelectorAll<HTMLTextAreaElement>('.nt-block.text textarea')
      const ta = tas?.[tas.length - 1]
      if (!ta || root.current?.contains(document.activeElement)) return
      ta.focus({ preventScroll: true })
      ta.setSelectionRange(ta.value.length, ta.value.length)
    })
    return () => cancelAnimationFrame(h)
  }, [drawer, active, note?.id, showList])

  const list = (
    <div className="nt-side">
      <div className="nt-side-head">
        <span className="nt-side-title">{nt('NOTES')}</span>
        <button className="nt-new" onClick={create}>{nt('+ NEW NOTE')}</button>
      </div>
      <div className="nt-list">
        {entries?.map((e) => (
          <div key={e.id} className={`nt-item${note?.id === e.id && !narrow ? ' sel' : ''}`} onClick={() => open(e.id)}>
            <div className="nt-item-text">
              <span className={e.title ? 'nt-item-name' : 'nt-item-name empty'}>{e.title || nt('Untitled')}</span>
              <span className="nt-item-date">{when(e.created)}</span>
            </div>
            <button className={`nt-del${confirmDel === e.id ? ' confirm' : ''}`} title={nt('Delete the note')}
              onClick={(ev) => { ev.stopPropagation(); del(e.id) }}>{confirmDel === e.id ? nt('DELETE?') : '✕'}</button>
          </div>
        ))}
        {entries && !entries.length ? <div className="nt-list-empty">{nt('No note yet.')}</div> : null}
      </div>
    </div>
  )
  const main = note ? (
    <Editor key={note.id} note={note} edit={edit} saveFailed={saveFailed} focusTitle={focusTitle}
      back={narrow ? () => { flush(); setShowList(true) } : undefined} />
  ) : (
    <div className="nt-empty">
      {entries === null && !error ? null : (
        <>
          <div>{error ? nt('The notes could not be read: %1', error) : entries?.length ? nt('Choose a note on the left.') : nt('Write notes and draw diagrams, block by block.')}</div>
          {!error ? <button className="nt-new big" onClick={create}>{nt('+ NEW NOTE')}</button> : null}
        </>
      )}
    </div>
  )
  return (
    <div ref={root} className={`nt${narrow ? ' narrow' : ''}`}>
      {narrow ? (showList || !note ? list : main) : <>{list}{main}</>}
    </div>
  )
}

// ---- the note: its title and blocks ----

type Focus = { id: string; at: 'start' | 'end' | number } | null

function Editor({ note, edit, saveFailed, focusTitle, back }: {
  note: Note; edit: (f: (n: Note) => Note) => void; saveFailed: boolean; focusTitle: { current: boolean }; back?: () => void
}) {
  const fields = useRef(new Map<string, HTMLTextAreaElement>())
  const title = useRef<HTMLTextAreaElement>(null)
  const [focus, setFocus] = useState<Focus>(null)
  const [menu, setMenu] = useState<{ id: string; mode: 'add' | 'block' | 'slash'; sel: number } | null>(null)
  const [drag, setDrag] = useState<{ id: string; to: number; y: number } | null>(null)
  const blocksEl = useRef<HTMLDivElement>(null)
  const blocks = note.blocks

  useLayoutEffect(() => {
    if (focusTitle.current) { focusTitle.current = false; title.current?.focus() }
  }, [])
  useLayoutEffect(() => {
    if (!focus) return
    const el = fields.current.get(focus.id)
    if (!el) return
    el.focus({ preventScroll: false })
    const p = focus.at === 'start' ? 0 : focus.at === 'end' ? el.value.length : focus.at
    el.setSelectionRange(p, p)
    setFocus(null)
  }, [focus])

  const setBlocks = (f: (b: Block[]) => Block[]) => edit((n) => ({ ...n, blocks: f(n.blocks) }))
  const update = (id: string, b: Block) => setBlocks((l) => l.map((x) => (x.id === id ? b : x)))
  const insertAfter = (id: string | null, kind: Kind) => {
    const b = kind === 'text' ? textBlock() : drawBlock()
    setBlocks((l) => {
      const i = id ? l.findIndex((x) => x.id === id) : l.length - 1
      const out = [...l.slice(0, i + 1), b]
      // a drawing last: a paragraph under it, to go on writing
      if (kind === 'draw' && i + 1 >= l.length) out.push(textBlock())
      return [...out, ...l.slice(i + 1)]
    })
    if (kind === 'text') setFocus({ id: b.id, at: 'start' })
  }
  const turnInto = (id: string, kind: Kind) => {
    if (kind === 'text') { setBlocks((l) => l.map((x) => (x.id === id && x.type === 'text' ? { ...x, text: '' } : x))); setFocus({ id, at: 'start' }); return }
    const d = drawBlock()
    const after = textBlock()
    setBlocks((l) => {
      const i = l.findIndex((x) => x.id === id)
      const out = l.slice()
      out.splice(i, 1, d)
      if (i + 1 >= l.length) out.push(after)
      return out
    })
  }
  const remove = (id: string) => {
    const i = blocks.findIndex((x) => x.id === id)
    const prev = blocks[i - 1]
    setBlocks((l) => { const out = l.filter((x) => x.id !== id); return out.length ? out : [textBlock()] })
    if (prev?.type === 'text') setFocus({ id: prev.id, at: 'end' })
  }
  const moveTo = (id: string, to: number) => setBlocks((l) => {
    const i = l.findIndex((x) => x.id === id)
    if (i < 0) return l
    const out = l.slice()
    const [b] = out.splice(i, 1)
    out.splice(to > i ? to - 1 : to, 0, b)
    return out
  })
  const pick = (id: string, mode: 'add' | 'slash', kind: Kind) => {
    setMenu(null)
    if (mode === 'add') insertAfter(id, kind)
    else turnInto(id, kind)
  }

  const textKeys = (b: Extract<Block, { type: 'text' }>, i: number) => (e: KEvent<HTMLTextAreaElement>) => {
    const el = e.currentTarget
    if (menu?.mode === 'slash' && menu.id === b.id) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setMenu({ ...menu, sel: (menu.sel + (e.key === 'ArrowDown' ? 1 : KINDS.length - 1)) % KINDS.length }); return }
      if (e.key === 'Enter') { e.preventDefault(); pick(b.id, 'slash', KINDS[menu.sel].kind); return }
      if (e.key === 'Escape') { e.preventDefault(); setMenu(null); return }
    }
    if (e.nativeEvent.isComposing) return
    const s = el.selectionStart, end = el.selectionEnd, collapsed = s === end
    if (e.key === 'Enter' && !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey) {
      e.preventDefault()
      const nb = textBlock(b.text.slice(end))
      setBlocks((l) => l.flatMap((x) => (x.id === b.id ? [{ ...b, text: b.text.slice(0, s) }, nb] : [x])))
      setFocus({ id: nb.id, at: 'start' })
    } else if (e.key === 'Backspace' && collapsed && s === 0 && i > 0) {
      const prev = blocks[i - 1]
      if (prev.type === 'text') {
        e.preventDefault()
        setBlocks((l) => l.filter((x) => x.id !== b.id).map((x) => (x.id === prev.id ? { ...prev, text: prev.text + b.text } : x)))
        setFocus({ id: prev.id, at: prev.text.length })
      } else if (!b.text) { e.preventDefault(); remove(b.id) }
    } else if (e.key === 'ArrowUp' && collapsed && s === 0) {
      const prev = blocks.slice(0, i).reverse().find((x) => x.type === 'text')
      if (prev) { e.preventDefault(); setFocus({ id: prev.id, at: 'end' }) }
      else if (i === 0) { e.preventDefault(); title.current?.focus() }
    } else if (e.key === 'ArrowDown' && collapsed && s === el.value.length) {
      const next = blocks.slice(i + 1).find((x) => x.type === 'text')
      if (next) { e.preventDefault(); setFocus({ id: next.id, at: 'start' }) }
    }
  }
  const textChange = (b: Extract<Block, { type: 'text' }>, v: string) => {
    update(b.id, { ...b, text: v })
    if (v === '/') setMenu({ id: b.id, mode: 'slash', sel: 0 })
    else if (menu?.mode === 'slash' && menu.id === b.id) setMenu(null)
  }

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
      let k = rows.length, ly = rows.length ? rows[rows.length - 1].getBoundingClientRect().bottom - top : 0
      for (let j = 0; j < rows.length; j++) {
        const r = rows[j].getBoundingClientRect()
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
    const done = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', mv)
      el.removeEventListener('pointerup', done)
      el.removeEventListener('pointercancel', done)
      setDrag(null)
      if (moved && ev.type === 'pointerup' && to >= 0) moveTo(id, to)
      else if (!moved && ev.type === 'pointerup') setMenu((m) => (m?.id === id && m.mode === 'block' ? null : { id, mode: 'block', sel: 0 }))
    }
    el.addEventListener('pointermove', mv)
    el.addEventListener('pointerup', done)
    el.addEventListener('pointercancel', done)
  }

  // a click outside a menu closes it
  useEffect(() => {
    if (!menu) return
    const close = (e: PointerEvent) => { if (!(e.target as HTMLElement).closest?.('.nt-menu, .nt-gutter')) setMenu(null) }
    window.addEventListener('pointerdown', close, true)
    return () => window.removeEventListener('pointerdown', close, true)
  }, [menu])

  const titleKeys = (e: KEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return
    if (e.key === 'Enter' || (e.key === 'ArrowDown' && e.currentTarget.selectionStart === e.currentTarget.value.length)) {
      e.preventDefault()
      const first = blocks[0]
      if (first?.type === 'text') setFocus({ id: first.id, at: 'start' })
      else { const b = textBlock(); setBlocks((l) => [b, ...l]); setFocus({ id: b.id, at: 'start' }) }
    }
  }
  const clickBelow = () => {
    const last = blocks[blocks.length - 1]
    if (last?.type === 'text' && !last.text) setFocus({ id: last.id, at: 'start' })
    else insertAfter(last?.id ?? null, 'text')
  }

  const touch = coarse()
  return (
    <div className={`nt-main${touch ? ' touch' : ''}`}>
      <div className="nt-bar">
        {back ? <button className="nt-back" onClick={back}>{nt('‹ NOTES')}</button> : <span />}
        <span className={`nt-saved${saveFailed ? ' failed' : ''}`}>{saveFailed ? nt('Not saved: Deepwater will try again with your next change') : nt('Edited %1', when(note.updated))}</span>
      </div>
      <div className="nt-scroll">
        <div className="nt-page">
          <div className="nt-grow nt-title" data-v={note.title}>
            <textarea ref={title} rows={1} value={note.title} placeholder={nt('Untitled')} spellCheck={false}
              onChange={(e) => edit((n) => ({ ...n, title: e.target.value.replace(/\n/g, ' ') }))} onKeyDown={titleKeys} />
          </div>
          <div className="nt-blocks" ref={blocksEl}>
            {blocks.map((b, i) => (
              <div key={b.id} className={`nt-block ${b.type}${drag?.id === b.id ? ' dragging' : ''}${menu?.id === b.id ? ' menu-open' : ''}`}>
                <div className="nt-gutter">
                  <button className="nt-g" title={nt('Add a block below')} onClick={() => setMenu((m) => (m?.id === b.id && m.mode === 'add' ? null : { id: b.id, mode: 'add', sel: 0 }))}>+</button>
                  <button className="nt-g handle" title={nt('Drag to move, click for the menu')} onPointerDown={handleDown(b.id)}>⋮⋮</button>
                </div>
                <div className="nt-content">
                  {b.type === 'text' ? (
                    <div className="nt-grow nt-text" data-v={b.text}>
                      <textarea rows={1} value={b.text} spellCheck={false}
                        placeholder={blocks.length === 1 ? nt('Write, or type "/" for a drawing') : i === blocks.length - 1 ? nt('Type "/" for the kinds of block') : ''}
                        ref={(el) => { if (el) fields.current.set(b.id, el); else fields.current.delete(b.id) }}
                        onChange={(e) => textChange(b, e.target.value)} onKeyDown={textKeys(b, i)} />
                    </div>
                  ) : (
                    <DrawBlock block={b} onChange={(nb) => update(b.id, nb)} />
                  )}
                </div>
                {menu?.id === b.id ? (
                  menu.mode === 'block' ? (
                    <div className="nt-menu">
                      <button disabled={i === 0} onClick={() => { setMenu(null); moveTo(b.id, i - 1) }}>↑ {nt('Move up')}</button>
                      <button disabled={i === blocks.length - 1} onClick={() => { setMenu(null); moveTo(b.id, i + 2) }}>↓ {nt('Move down')}</button>
                      <button className="danger" onClick={() => { setMenu(null); remove(b.id) }}>✕ {nt('Delete')}</button>
                    </div>
                  ) : (
                    <div className="nt-menu kinds">
                      <div className="nt-menu-title">{menu.mode === 'slash' ? nt('TURN INTO') : nt('ADD A BLOCK')}</div>
                      {KINDS.map((k, j) => (
                        <button key={k.kind} className={j === menu.sel ? 'sel' : ''} onMouseEnter={() => setMenu({ ...menu, sel: j })}
                          onPointerDown={(e) => e.preventDefault()} onClick={() => pick(b.id, menu.mode as 'add' | 'slash', k.kind)}>
                          <span className="nt-kind-icon">{k.icon}</span>
                          <span><b>{k.label()}</b><small>{k.hint()}</small></span>
                        </button>
                      ))}
                    </div>
                  )
                ) : null}
              </div>
            ))}
            {drag ? <div className="nt-drop" style={{ top: drag.y - 1 }} /> : null}
          </div>
          <div className="nt-below" onClick={clickBelow} />
        </div>
      </div>
    </div>
  )
}
