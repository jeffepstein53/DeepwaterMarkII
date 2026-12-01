// A small Markdown reader for the documentation's chapters (public/help/<lang>/<id>.md): headings, paragraphs, lists,
// tables, **bold**, *italic*, `code` and [links](url). Everything from the files is escaped: the chapters hold no HTML,
// and placeholders such as <country> stay text. Headings ## and ### get ids h-<n> (the chapter's table of contents).
export interface Heading { title: string; level: number; id: string }
export interface Chapter { id: string; title: string; html: string; headings: Heading[]; text: string }

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

function inline(src: string): string {
  // code spans first (their content is literal)
  const parts = src.split(/(`[^`]*`)/)
  return parts.map((p) => {
    if (p.startsWith('`') && p.endsWith('`') && p.length >= 2) return `<code>${esc(p.slice(1, -1))}</code>`
    let s = esc(p)
    // links: the web (http, https, mailto) and the other chapters (help:<id>[#section]); any other scheme (javascript:,
    // file:, data:…) or a relative path stays plain text
    s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_m, text, url) => /^(https?:\/\/|mailto:|help:)/i.test(url) ? `<a href="${url}" data-href="${url}">${text}</a>` : text)
    s = s.replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>')
    s = s.replace(/(^|[^*\w])\*([^*\s][^*]*)\*(?!\w)/g, '$1<i>$2</i>')
    s = s.replace(/(^|[^_\w])_([^_\s][^_]*)_(?!\w)/g, '$1<i>$2</i>')
    return s
  }).join('')
}

export function parse(id: string, md: string): Chapter {
  const lines = md.replace(/\r/g, '').split('\n')
  let title = ''
  const out: string[] = []
  const headings: Heading[] = []
  let para: string[] = []
  let list: { ordered: boolean; items: string[] } | null = null
  const flushPara = () => { if (para.length) { out.push(`<p>${inline(para.join(' '))}</p>`); para = [] } }
  const flushList = () => { if (list) { const tag = list.ordered ? 'ol' : 'ul'; out.push(`<${tag}>${list.items.map((x) => `<li>${inline(x)}</li>`).join('')}</${tag}>`); list = null } }
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i]
    const h = /^(#{1,6})\s+(.*)$/.exec(l)
    if (h) {
      flushPara(); flushList()
      const level = h[1].length, text = h[2].trim()
      if (level === 1) { if (!title) title = text; out.push(`<h1>${inline(text)}</h1>`); continue }
      const hid = `h-${headings.length}`
      if (level === 2 || level === 3) headings.push({ title: text.replace(/\*\*/g, ''), level, id: hid })
      out.push(`<h${level} id="${hid}">${inline(text)}</h${level}>`)
      continue
    }
    if (/^\s*\|/.test(l) && i + 1 < lines.length && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1])) {
      flushPara(); flushList()
      const cells = (s: string) => s.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((x) => x.trim())
      const head = cells(l)
      i++
      const rows: string[][] = []
      while (i + 1 < lines.length && /^\s*\|/.test(lines[i + 1])) rows.push(cells(lines[++i]))
      out.push(`<table><thead><tr>${head.map((x) => `<th>${inline(x)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((x) => `<td>${inline(x)}</td>`).join('')}</tr>`).join('')}</tbody></table>`)
      continue
    }
    const li = /^\s*([-*]|\d+\.)\s+(.*)$/.exec(l)
    if (li) {
      flushPara()
      const ordered = /\d/.test(li[1])
      if (!list || list.ordered !== ordered) { flushList(); list = { ordered, items: [] } }
      list.items.push(li[2])
      continue
    }
    if (!l.trim()) { flushPara(); flushList(); continue }
    if (list && /^\s{2,}\S/.test(l)) { (list as { items: string[] }).items[(list as { items: string[] }).items.length - 1] += ' ' + l.trim(); continue }
    flushList()
    para.push(l.trim())
  }
  flushPara(); flushList()
  const text = md.replace(/[#*`|>_[\]()-]/g, ' ')
  return { id, title: title || id, html: out.join('\n'), headings, text }
}

/** Case and accent folding ("echeance" finds "Échéance"). */
export const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase()
