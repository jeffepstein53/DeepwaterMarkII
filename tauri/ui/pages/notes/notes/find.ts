// Find in the note (⌘F, Editor.tsx): every place a text is found in the note's paragraphs and table cells, capitals
// and accents ignored ("ete" finds "Été"), the note's order.
import type { Block } from '../../../api/notes'

/** A field of the note: a paragraph (its block id) or a table's cell ("<block id>~<row>~<column>"), and its text. */
export interface Field { fid: string; block: number; text: string }
export const cellFid = (id: string, r: number, c: number) => `${id}~${r}~${c}`
export function cellOf(fid: string): { id: string; r: number; c: number } | null {
  const p = fid.split('~')
  return p.length === 3 ? { id: p[0], r: Number(p[1]), c: Number(p[2]) } : null
}
export function fieldsOf(blocks: Block[]): Field[] {
  const out: Field[] = []
  blocks.forEach((b, i) => {
    if (b.type === 'text') out.push({ fid: b.id, block: i, text: b.text })
    else if (b.type === 'table') b.rows.forEach((row, r) => row.forEach((cell, c) => out.push({ fid: cellFid(b.id, r, c), block: i, text: cell.text })))
  })
  return out
}

/** The text folded one UTF-16 unit for one: lower case, without accents (offsets stay the text's). */
export function foldUnits(s: string): string {
  let out = ''
  for (let i = 0; i < s.length; i++) {
    const ch = s[i]
    const code = ch.charCodeAt(0)
    if (code >= 0xd800 && code <= 0xdfff) { out += ch; continue }
    const base = ch.normalize('NFD')[0] ?? ch
    const low = base.toLowerCase()
    out += low.length === 1 ? low : base
  }
  return out
}
export interface Hit { fid: string; block: number; a: number; b: number }
export function findAll(fields: Field[], q: string): Hit[] {
  const fq = foldUnits(q)
  if (!fq) return []
  const out: Hit[] = []
  for (const f of fields) {
    const ft = foldUnits(f.text)
    for (let i = ft.indexOf(fq); i >= 0; i = ft.indexOf(fq, i + fq.length)) out.push({ fid: f.fid, block: f.block, a: i, b: i + fq.length })
  }
  return out
}
