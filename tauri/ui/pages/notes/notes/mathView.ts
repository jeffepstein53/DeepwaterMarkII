// Math Notes in the page (math.ts does the sums): every paragraph shown (RichText.tsx) is watched here; after a change
// anywhere, once per frame, each note's paragraphs are read top to bottom (the variables flow down through the note) and
// each paragraph is told the results to show beside its lines. A note is what one `.nt-blocks` holds: the Notes tab and
// the side drawer each have their own. Every field takes part, in reading order: paragraphs (code blocks too) top to
// bottom, a table's cells row by row (the page's order).
import { noteMath, type Shown } from './math'

export interface MathField {
  el: HTMLElement
  /** The paragraph's text as the page shows it. */
  text: () => string
  /** The results to show (none: []). */
  show: (r: Shown[]) => void
}

const fields = new Set<MathField>()
let queued = 0

export function watchMath(f: MathField): () => void {
  fields.add(f)
  scheduleMath()
  return () => { fields.delete(f); f.show([]); scheduleMath() }
}
/** Something changed (a paragraph's text, its size, a paragraph added or taken away): the results again, next frame. */
export function scheduleMath() {
  if (!queued) queued = requestAnimationFrame(runMath)
}
/** The results brought up to date now, when a change is waiting (Tab right after "=", before the frame). */
export function flushMath() {
  if (!queued) return
  cancelAnimationFrame(queued)
  runMath()
}

function runMath() {
  queued = 0
  const notes = new Map<Element | null, MathField[]>()
  for (const f of fields) {
    if (!f.el.isConnected) continue
    const k = f.el.closest('.nt-blocks')
    const l = notes.get(k)
    if (l) l.push(f)
    else notes.set(k, [f])
  }
  for (const list of notes.values()) {
    // in the page's order: the note's blocks, a table's rows, a row's cells
    list.sort((a, b) => (a.el.compareDocumentPosition(b.el) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1))
    const res = noteMath(list.map((f) => f.text()))
    list.forEach((f, i) => f.show(res[i]))
  }
}
