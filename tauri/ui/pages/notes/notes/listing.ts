// The list of notes (NotesPage.tsx): #tags, the search, the preview line, the groups by date, as in Apple Notes.
import { t, lang } from '../../../core/i18n'
import type { NoteEntry } from '../../../api/notes'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
const loc = () => (lang() === 'fr' ? 'fr-FR' : 'en-GB')

// ---- #tags ----

/** A tag: "#" then a letter, then letters, digits, "_" or "-", after the start of a line, a space or a punctuation
 *  mark ("a#b" and "#1" are not tags). No lookbehind: macOS 13's first Safari versions do not have it. */
export const TAG_RE = /(^|[\s([{"'«“,;:!?.])#(\p{L}[\p{L}\p{N}_-]*)/gu
const clean = (tag: string) => tag.replace(/[-_]+$/, '')
/** The tags of a text, lower case, each once, in order. */
export function tagsOf(text: string): string[] {
  const out: string[] = []
  for (const m of text.matchAll(TAG_RE)) {
    const tg = clean(m[2]).toLowerCase()
    if (tg && !out.includes(tg)) out.push(tg)
  }
  return out
}
/** Where the tags are in a text: [start, end) of each "#tag". */
export function tagRanges(text: string): [number, number][] {
  const out: [number, number][] = []
  for (const m of text.matchAll(TAG_RE)) {
    const s = m.index! + m[1].length
    out.push([s, s + 1 + clean(m[2]).length])
  }
  return out
}
const tagCache = new WeakMap<NoteEntry, string[]>()
export function entryTags(e: NoteEntry): string[] {
  let v = tagCache.get(e)
  if (!v) { v = tagsOf(e.title + '\n' + e.text); tagCache.set(e, v) }
  return v
}

// ---- search ----

/** A character folded for the search: lower case, without its accent (é → e), one for one. */
const foldChar = (c: string) => Array.from(c.normalize('NFD'))[0]?.toLowerCase().charAt(0) ?? c
export const fold = (s: string) => Array.from(s).map(foldChar).join('')
export const words = (q: string) => fold(q).split(/\s+/).filter(Boolean)
/** Whether the note has every word of the search (in its title or text). */
export function matches(e: NoteEntry, ws: string[]): boolean {
  if (!ws.length) return true
  const hay = fold(e.title + '\n' + e.text)
  return ws.every((w) => hay.includes(w))
}
/** A piece of text around the first word found, cut into [text, found] parts to show. */
export function snippet(text: string, ws: string[], len = 110): { t: string; hit: boolean }[] | null {
  const cs = Array.from(text.replace(/\n+/g, ' · '))
  const f = cs.map(foldChar)
  const fs = f.join('')
  let at = -1
  for (const w of ws) { const i = fs.indexOf(w); if (i >= 0 && (at < 0 || i < at)) at = i }
  if (at < 0) return null
  // fs and cs are one character for one, as long as nothing outside the BMP came before: close enough for a preview
  let s = Math.max(0, at - 30)
  while (s > 0 && s < at && cs[s - 1] !== ' ') s++
  const piece = cs.slice(s, s + len)
  const out: { t: string; hit: boolean }[] = []
  const fp = piece.map(foldChar).join('')
  let i = 0
  while (i < piece.length) {
    let next = -1, nl = 0
    for (const w of ws) { const k = fp.indexOf(w, i); if (k >= 0 && (next < 0 || k < next)) { next = k; nl = w.length } }
    if (next < 0) { out.push({ t: piece.slice(i).join(''), hit: false }); break }
    if (next > i) out.push({ t: piece.slice(i, next).join(''), hit: false })
    out.push({ t: piece.slice(next, next + nl).join(''), hit: true })
    i = next + nl
  }
  return (s > 0 ? [{ t: '…', hit: false }] : []).concat(out)
}

/** The line under the title: the note's first line of text. */
export function preview(e: NoteEntry): string {
  for (const l of e.text.split('\n')) { const v = l.trim(); if (v && v !== e.title.trim()) return v.slice(0, 160) }
  return ''
}

// ---- dates ----

const dayStart = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
const DAY = 86_400_000
/** A note's date in the list: the time today, "Yesterday", the weekday in the past week, else the date. */
export function shortDate(ms: number, now = Date.now()): string {
  const d = new Date(ms), today = dayStart(new Date(now))
  if (ms >= today) return d.toLocaleTimeString(loc(), { hour: '2-digit', minute: '2-digit' })
  if (ms >= today - DAY) return nt('Yesterday')
  if (ms >= today - 6 * DAY) return d.toLocaleDateString(loc(), { weekday: 'long' })
  return d.toLocaleDateString(loc(), { day: 'numeric', month: 'numeric', year: 'numeric' })
}
/** The group a date falls in: Today, Yesterday, Previous 7 days, Previous 30 days, a month this year, a year before. */
export function groupOf(ms: number, now = Date.now()): { key: string; label: string } {
  const today = dayStart(new Date(now)), d = new Date(ms), y = new Date(now).getFullYear()
  if (ms >= today) return { key: 'today', label: nt('Today') }
  if (ms >= today - DAY) return { key: 'yesterday', label: nt('Yesterday') }
  if (ms >= today - 7 * DAY) return { key: '7', label: nt('Previous 7 days') }
  if (ms >= today - 30 * DAY) return { key: '30', label: nt('Previous 30 days') }
  if (d.getFullYear() === y) {
    const m = d.toLocaleDateString(loc(), { month: 'long' })
    return { key: 'm' + d.getMonth(), label: m.charAt(0).toUpperCase() + m.slice(1) }
  }
  return { key: 'y' + d.getFullYear(), label: String(d.getFullYear()) }
}
