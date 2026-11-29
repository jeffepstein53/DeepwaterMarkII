// The conversation's texts (the Qt app's ChatView helpers): reasoning split, tool calls taken out, the model's Markdown
// rendered without HTML, images or links (a link is text, never opened from here), and the figures check.
import { parse } from '../../../shell/markdown'

/** "<think>…</think>answer" → [thinking, answer]; an unclosed block is reasoning still running. */
export function splitThinking(t: string): [string, string] {
  const a = t.indexOf('<think>')
  if (a < 0) return ['', t]
  const b = t.indexOf('</think>', a)
  const thinking = t.slice(a + 7, b < 0 ? undefined : b).trim()
  const answer = b < 0 ? '' : (t.slice(0, a) + t.slice(b + 8)).trim()
  return [thinking, answer]
}
/** The answer without its <tool_call> blocks (shown as tool lines instead). */
export function withoutCalls(t: string): string {
  for (;;) {
    const a = t.indexOf('<tool_call>')
    if (a < 0) break
    const b = t.indexOf('</tool_call>', a)
    t = t.slice(0, a) + (b < 0 ? '' : t.slice(b + 12))
  }
  return t.trim()
}
export function argsText(args: Record<string, unknown> | undefined): string {
  if (!args) return ''
  return Object.entries(args).map(([k, v]) => {
    let s = typeof v === 'string' ? `"${v}"` : JSON.stringify(v)
    if (s.length > 60) s = s.slice(0, 57) + '…'
    return `${k}=${s}`
  }).join(', ')
}

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
/** Markdown → HTML: no raw HTML (escaped), images become their alt text, links stay text, fenced code kept. */
export function markdownHtml(md: string): string {
  const parts = md.split(/^```[^\n]*\n?/m)
  let out = ''
  parts.forEach((p, i) => {
    if (i % 2 === 1) { out += `<pre><code>${esc(p.replace(/\n$/, ''))}</code></pre>`; return }
    const noImg = p.replace(/!\[([^\]]*)\]\([^)]*\)/g, (_m, alt) => `[${alt || 'image'}]`)
    out += parse('', noImg).html.replace(/<a [^>]*>(.*?)<\/a>/g, '<span class="lnk">$1</span>')
  })
  return out
}

// Mechanical check of an answer written from tool results: every figure of the answer (decimals, or 100 and more, dates,
// times and years aside) must appear in what the tools returned or in the user's question. Signs are ignored, French
// decimal commas are read, a figure rounded from the data counts.
export function figures(t: string, raw?: string[]): number[] {
  t = t.replace(/\b\d{4}-\d{2}-\d{2}\b|\b\d{1,2}:\d{2}\b|\b\d{1,2}\/\d{1,2}\/\d{2,4}\b/g, ' ')
  const out: number[] = []
  const re = /(?<![\w.])[-+−]?\d[\d,  ]*(?:\.\d+)?/g
  let m: RegExpExecArray | null
  while ((m = re.exec(t))) {
    const tok = m[0].trim().replace(/ /g, '').replace(/−/g, '-').replace(/\+/g, '')
    let clean = tok.replace(/ /g, '')
    if (/^-?\d{1,3}(,\d{3})+(\.\d+)?$/.test(clean)) clean = clean.replace(/,/g, '')   // 78,559 → thousands
    else clean = clean.replace(/,/g, '.')                                              // 0,29 → decimal comma
    const v = Number(clean)
    if (!Number.isFinite(v) || clean === '' || clean === '-') continue
    const decimals = clean.includes('.')
    const a = Math.abs(v)
    if (!decimals && (a < 100 || (a >= 1900 && a <= 2100))) continue   // counts, days, years: not checked
    out.push(v)
    raw?.push(tok)
  }
  return out
}
export function foundIn(v: number, rawTok: string, pool: number[]): boolean {
  const c = rawTok.replace(/[  ]/g, '')
  const dot = Math.max(c.lastIndexOf('.'), c.lastIndexOf(','))
  const dec = dot >= 0 && c.length - dot - 1 !== 3 ? c.length - dot - 1 : 0
  const a = Math.abs(v), scale = Math.pow(10, dec)
  for (const p of pool) {
    const b = Math.abs(p)
    if (Math.abs(a - b) <= 1e-9 * Math.max(1, b)) return true
    if (Math.abs(Math.round(b * scale) / scale - a) <= (0.5 / scale) * 1e-6 + 1e-12) return true   // rounded from the data
  }
  return false
}
