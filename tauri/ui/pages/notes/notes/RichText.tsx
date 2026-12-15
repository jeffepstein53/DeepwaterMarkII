// One editable paragraph of a note (rich.ts says how its text is kept). React never renders its content: the page's
// copy is the browser's while the user types; it is written again only when the runs change from elsewhere (a format,
// a split, an undo, the other place showing the note) or when the browser wrote them its own way.
//
// `onBefore` sees each native beforeinput first (Enter, a paste, a format from the iOS menu…): true when the editor did
// it on the runs itself. Typing is read back after the fact (`onRuns`), with the input's kind and text. During an IME
// or dead-key composition (é with ⌥E, Japanese…) the page is never rewritten.
//
// Math Notes (math.ts, mathView.ts): the result of a line ending with "=" is shown greyed after it, in a layer beside
// the editable text (never in it, so it is not in the runs, the caret or a composition); Tab at the end of that line, or
// a click on the result, writes it in.
import { memo, useLayoutEffect, useRef, type KeyboardEvent as KEvent, type ClipboardEvent as CEvent } from 'react'
import { t } from '../../../core/i18n'
import type { Run } from '../../../api/notes'
import { getSel, parse, render, sameRuns, setSel, length, marksAt, plain, rangeOf, replace } from './rich'
import type { Shown } from './math'
import { flushMath, scheduleMath, watchMath } from './mathView'
import './math.css'

export interface RichHandle { el: HTMLDivElement; sel: () => [number, number] | null; select: (a: number, b?: number) => void }

interface Props {
  id: string
  runs: Run[]
  placeholder: string
  editable?: boolean
  register: (id: string, h: RichHandle | null) => void
  onRuns: (id: string, runs: Run[], sel: [number, number] | null, kind: string, data: string | null) => void
  onBefore: (id: string, e: InputEvent) => boolean
  onKeyDown: (id: string, e: KEvent<HTMLDivElement>) => void
  onPaste: (id: string, e: CEvent<HTMLDivElement>) => void
  onClick?: (id: string, e: React.MouseEvent<HTMLDivElement>) => void
}

const canon = (() => {
  const t = document.createElement('template')
  return (html: string) => { t.innerHTML = html; return t.innerHTML }
})()

export const RichText = memo(function RichText(p: Props) {
  const el = useRef<HTMLDivElement>(null)
  const shown = useRef<Run[] | null>(null)   // the runs the page shows
  const composing = useRef(false)
  const props = useRef(p)
  props.current = p
  const layer = useRef<HTMLDivElement>(null)   // the Math Notes results
  const results = useRef<Shown[]>([])

  useLayoutEffect(() => {
    const d = el.current!
    scheduleMath()   // the paragraph may have changed, or its place in the note
    if (shown.current === p.runs) return
    if (shown.current && sameRuns(shown.current, p.runs)) { shown.current = p.runs; return }
    const sel = document.activeElement === d ? getSel(d) : null
    d.innerHTML = render(p.runs)
    shown.current = p.runs
    if (sel) { const n = length(p.runs); setSel(d, Math.min(sel[0], n), Math.min(sel[1], n)) }
  })

  // a layout effect: registered before the editor puts the caret in it, in the same commit
  useLayoutEffect(() => {
    const d = el.current!
    const h: RichHandle = { el: d, sel: () => getSel(d), select: (a, b) => setSel(d, a, b) }
    props.current.register(p.id, h)
    // read back what the browser did; rewritten the one way unless a composition is under way
    const read = (kind: string, data: string | null, composingNow: boolean) => {
      const runs = parse(d)
      shown.current = runs
      if (!composingNow) {
        const html = canon(render(runs))
        if (d.innerHTML !== html) {
          const s = document.activeElement === d ? getSel(d) : null
          d.innerHTML = html
          if (s) setSel(d, s[0], s[1])
        }
      }
      props.current.onRuns(p.id, runs, getSel(d), kind, data)
      scheduleMath()
    }
    const input = (e: Event) => { const ie = e as InputEvent; read(ie.inputType ?? '', ie.data ?? null, composing.current || !!ie.isComposing) }
    const before = (e: Event) => { if (props.current.onBefore(p.id, e as InputEvent)) e.preventDefault() }
    const cs = () => { composing.current = true }
    const ce = () => { composing.current = false; read('insertCompositionText', null, false) }
    const drop = (e: DragEvent) => { e.preventDefault() }
    d.addEventListener('input', input)
    d.addEventListener('beforeinput', before)
    d.addEventListener('compositionstart', cs)
    d.addEventListener('compositionend', ce)
    d.addEventListener('drop', drop)
    return () => {
      props.current.register(p.id, null)
      d.removeEventListener('input', input)
      d.removeEventListener('beforeinput', before)
      d.removeEventListener('compositionstart', cs)
      d.removeEventListener('compositionend', ce)
      d.removeEventListener('drop', drop)
    }
  }, [p.id])

  // ---- Math Notes ----
  /** The result written into the text after its "=", the caret after it. */
  const accept = (x: Shown) => {
    const d = el.current!
    if (props.current.editable === false) return
    const runs = shown.current ?? props.current.runs
    const text = plain(runs)
    // a result of an older text (a change not yet read): nothing
    if (!(x.end === text.length || text[x.end] === '\n') || !text.slice(0, x.end).trimEnd().endsWith('=')) return
    const next = replace(runs, x.end, x.end, [{ t: x.insert, ...marksAt(runs, x.end) }])
    const at = x.end + x.insert.length
    d.innerHTML = render(next)
    shown.current = next
    d.focus({ preventScroll: true })
    setSel(d, at)
    props.current.onRuns(p.id, next, [at, at], 'insertReplacementText', x.insert)
    scheduleMath()
  }
  /** The results drawn after their lines: measured first, then written (one layout). */
  const show = (r: Shown[]) => {
    const d = el.current, host = layer.current
    if (!d || !host || (!r.length && !results.current.length)) return
    results.current = r
    const base = host.getBoundingClientRect(), right = d.getBoundingClientRect().right
    const spots = r.map((x) => {
      if (x.end < 1) return null
      const rg = rangeOf(d, x.end - 1, x.end)
      const rects = rg.getClientRects()
      const box = rects[rects.length - 1]
      if (!box || !box.height) return null   // a folded section
      const n = rg.startContainer
      const cs = getComputedStyle(n.nodeType === Node.ELEMENT_NODE ? (n as Element) : n.parentElement ?? d)
      return { x, box, cs: { fontFamily: cs.fontFamily, fontSize: cs.fontSize, fontWeight: cs.fontWeight, fontStyle: cs.fontStyle } }
    })
    host.textContent = ''
    const can = props.current.editable !== false
    const tip = can ? t('notes', 'Tab or a click writes the result in') : ''
    for (const s of spots) {
      if (!s) continue
      const g = document.createElement('span')
      g.className = 'nt-math-res' + (can ? '' : ' ro')
      g.textContent = s.x.insert
      g.title = tip
      Object.assign(g.style, s.cs, {
        left: `${s.box.right - base.left}px`, top: `${s.box.top - base.top}px`, height: `${s.box.height}px`, lineHeight: `${s.box.height}px`,
        maxWidth: `${Math.max(40, right - s.box.right)}px`,
      })
      const x = s.x
      g.addEventListener('pointerdown', (e) => {
        if (e.button !== 0 || !can) return
        e.preventDefault()
        e.stopPropagation()
        accept(x)
      })
      host.appendChild(g)
    }
  }
  const showRef = useRef(show)
  showRef.current = show
  useLayoutEffect(() => {
    const d = el.current!
    const stop = watchMath({ el: d, text: () => plain(shown.current ?? props.current.runs), show: (r) => showRef.current(r) })
    // wider, narrower, another style: the lines wrap elsewhere
    const ro = new ResizeObserver(() => scheduleMath())
    ro.observe(d)
    return () => { ro.disconnect(); stop() }
  }, [])
  /** Tab at the end of a line showing a result: the result written in. */
  const tabAccepts = (e: KEvent<HTMLDivElement>): boolean => {
    if (e.key !== 'Tab' || e.shiftKey || e.metaKey || e.ctrlKey || e.altKey || e.nativeEvent.isComposing || props.current.editable === false) return false
    flushMath()
    const s = getSel(el.current!)
    if (!s || s[0] !== s[1]) return false
    const text = plain(shown.current ?? props.current.runs)
    const x = results.current.find((r) => s[0] <= r.end && s[0] > 0 && !text.slice(s[0], r.end).trim() && !text.slice(s[0], r.end).includes('\n'))
    if (!x) return false
    e.preventDefault()
    e.stopPropagation()
    accept(x)
    return true
  }

  return (
    <>
      <div ref={el} className="nt-rt" data-fid={p.id} contentEditable={p.editable !== false} suppressContentEditableWarning spellCheck={false} role="textbox" aria-multiline
        data-ph={p.placeholder} onKeyDown={(e) => { if (!tabAccepts(e)) p.onKeyDown(p.id, e) }} onPaste={(e) => p.onPaste(p.id, e)}
        onClick={p.onClick ? (e) => p.onClick!(p.id, e) : undefined} />
      <div ref={layer} className="nt-math" aria-hidden />
    </>
  )
})
