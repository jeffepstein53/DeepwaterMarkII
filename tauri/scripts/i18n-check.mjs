// Lists the interface texts without French: every t('<context>', '…') of ui/ (and the translators bound to one context:
// `const tn = (s) => t('news', s)`, `const tr = ctx('news')`) and every tr / trf("<context>", "…") of the Rust crates
// (and their one-context helpers: `fn tx(s: &str) -> String { tr("checks", s) }`), looked up in i18n/fr.json.
//
//   node scripts/i18n-check.mjs            the missing ones, by context, with a proposal when the Qt translations have
//                                          the same English under another context or with a small difference
//   node scripts/i18n-check.mjs --json     the same as JSON [{context, text, files, proposal, from}]
//
// Texts built at run time (a variable, a template with ${…}) cannot be checked and are not listed. The exit code is 1
// when something is missing (CI can run it). French for Tauri-only texts goes into i18n/fr-tauri.json, then
// `node scripts/i18n.mjs` rebuilds i18n/fr.json.
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = join(here, '..')
const FR = JSON.parse(readFileSync(join(root, 'i18n', 'fr.json'), 'utf8'))

function walk(dir, exts, out = []) {
  for (const f of readdirSync(dir)) {
    if (f === 'node_modules' || f === 'target' || f === 'gen' || f.startsWith('.')) continue
    const p = join(dir, f)
    const s = statSync(p)
    if (s.isDirectory()) walk(p, exts, out)
    else if (exts.some((e) => f.endsWith(e))) out.push(p)
  }
  return out
}

// ---- a string literal at `i` (after spaces): { value, end } or null when it is not a plain literal
function skipSpace(src, i) {
  for (;;) {
    while (i < src.length && /\s/.test(src[i])) i++
    if (src.startsWith('//', i)) { while (i < src.length && src[i] !== '\n') i++; continue }
    if (src.startsWith('/*', i)) { const e = src.indexOf('*/', i + 2); i = e < 0 ? src.length : e + 2; continue }
    return i
  }
}
const ESC = { n: '\n', t: '\t', r: '\r', '0': '\0', b: '\b', f: '\f', v: '\v' }
function jsString(src, i) {
  i = skipSpace(src, i)
  const q = src[i]
  if (q !== "'" && q !== '"' && q !== '`') return null
  let v = ''
  for (let j = i + 1; j < src.length; j++) {
    const c = src[j]
    if (c === '\\') {
      const n = src[j + 1]
      if (n === 'u') {
        if (src[j + 2] === '{') { const e = src.indexOf('}', j); v += String.fromCodePoint(parseInt(src.slice(j + 3, e), 16)); j = e; continue }
        v += String.fromCharCode(parseInt(src.slice(j + 2, j + 6), 16)); j += 5; continue
      }
      if (n === 'x') { v += String.fromCharCode(parseInt(src.slice(j + 2, j + 4), 16)); j += 3; continue }
      if (n === '\n') { j++; continue }
      v += ESC[n] ?? n; j++; continue
    }
    if (q === '`' && c === '$' && src[j + 1] === '{') return null   // built at run time
    if (c === q) {
      const after = skipSpace(src, j + 1)
      if (src[after] === '+') return null                            // 'a' + b: built at run time
      return { value: v, end: after }
    }
    if (c === '\n' && q !== '`') return null
    v += c
  }
  return null
}
function rustString(src, i) {
  i = skipSpace(src, i)
  let raw = 0
  if (src[i] === 'r' && (src[i + 1] === '"' || src[i + 1] === '#')) {
    let j = i + 1
    while (src[j] === '#') { raw++; j++ }
    if (src[j] !== '"') return null
    const close = '"' + '#'.repeat(raw)
    const e = src.indexOf(close, j + 1)
    if (e < 0) return null
    return { value: src.slice(j + 1, e), end: skipSpace(src, e + close.length) }
  }
  if (src[i] !== '"') return null
  let v = ''
  for (let j = i + 1; j < src.length; j++) {
    const c = src[j]
    if (c === '\\') {
      const n = src[j + 1]
      if (n === 'u') { const e = src.indexOf('}', j); v += String.fromCodePoint(parseInt(src.slice(j + 3, e), 16)); j = e; continue }
      if (n === 'x') { v += String.fromCharCode(parseInt(src.slice(j + 2, j + 4), 16)); j += 3; continue }
      if (n === '\n') { j++; while (/\s/.test(src[j + 1])) j++; continue }   // a line continued: its leading spaces dropped
      v += ESC[n] ?? n; j++; continue
    }
    if (c === '"') return { value: v, end: skipSpace(src, j + 1) }
    v += c
  }
  return null
}

const found = new Map()   // context \u0001 text → Set(file:line)
function add(ctx, text, file, src, at) {
  if (!text || !/[A-Za-z]/.test(text)) return
  const lineStart = src.lastIndexOf('\n', at) + 1
  const lead = src.slice(lineStart, at)
  if (lead.includes('//') || lead.includes('/*') || /^\s*\*/.test(lead)) return   // an example in a comment
  const line = src.slice(0, at).split('\n').length
  const k = ctx + '\u0001' + text
  if (!found.has(k)) found.set(k, new Set())
  found.get(k).add(`${relative(root, file)}:${line}`)
}
const ident = (c) => c !== undefined && /[\w$.]/.test(c)

// ---- TypeScript
// translators a module exports (`export const tr = (text, …) => … t('charts', text …)`): other modules import them
const BINDER = /export\s+(?:const|let)\s+([A-Za-z_$][\w$]*)\s*=\s*\(\s*([A-Za-z_$][\w$]*)[^)]*\)\s*(?::\s*\w+\s*)?=>[^\n]{0,240}?\bt\(\s*(['"])([\w-]+)\3\s*,\s*\2\b/g
const uiFiles = walk(join(root, 'ui'), ['.ts', '.tsx'])
const exported = new Map()   // module path without extension → Map(name → context)
for (const file of uiFiles) {
  const m = new Map()
  for (const b of readFileSync(file, 'utf8').matchAll(BINDER)) m.set(b[1], b[4])
  if (m.size) exported.set(file.replace(/\.tsx?$/, ''), m)
}
for (const file of uiFiles) {
  const src = readFileSync(file, 'utf8')
  const bound = new Map()   // name → context
  for (const im of src.matchAll(/import\s*\{([^}]*)\}\s*from\s*['"](\.[^'"]+)['"]/g)) {
    const mod = exported.get(join(dirname(file), im[2]).replace(/\.tsx?$/, ''))
    if (!mod) continue
    for (const part of im[1].split(',')) {
      const [name, alias] = part.trim().split(/\s+as\s+/)
      if (mod.has(name)) bound.set(alias ?? name, mod.get(name))
    }
  }
  for (const [n, c] of exported.get(file.replace(/\.tsx?$/, '')) ?? []) bound.set(n, c)
  for (const m of src.matchAll(/(?:const|let)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:\(\s*([A-Za-z_$][\w$]*)\s*(?::[^,)=]+)?(?:,[^)]*)?\)\s*(?::\s*\w+\s*)?=>\s*t\(\s*(['"])([\w-]+)\3\s*,\s*\2\b|ctx\(\s*(['"])([\w-]+)\5\s*\))/g))
    bound.set(m[1], m[4] ?? m[6])
  for (const m of src.matchAll(/function\s+([A-Za-z_$][\w$]*)\s*\(\s*([A-Za-z_$][\w$]*)[^)]*\)[^{]*\{\s*return\s+t\(\s*(['"])([\w-]+)\3\s*,\s*\2\b/g))
    bound.set(m[1], m[4])
  const names = ['t', 'tn', ...bound.keys()].map((n) => n.replace(/\$/g, '\\$'))
  const re = new RegExp(`(${names.join('|')})\\(`, 'g')
  for (const m of src.matchAll(re)) {
    if (ident(src[m.index - 1])) continue
    let i = m.index + m[0].length
    let ctx = bound.get(m[1])
    if (m[1] === 't' || m[1] === 'tn') {
      const c = jsString(src, i)
      if (!c || src[c.end] !== ',' || !/^[\w-]+$/.test(c.value)) continue
      ctx = c.value
      i = c.end + 1
    }
    const s = jsString(src, i)
    if (!s || (src[s.end] !== ',' && src[s.end] !== ')')) continue
    add(ctx, s.value, file, src, m.index)
  }
}

// ---- Rust
for (const file of walk(join(root, 'src-tauri'), ['.rs'])) {
  const src = readFileSync(file, 'utf8')
  const bound = new Map()
  for (const m of src.matchAll(/fn\s+([a-z_][\w]*)\s*\(\s*([a-z_][\w]*)\s*:\s*&str[^)]*\)\s*->\s*String\s*\{[^}]{0,160}?\btrf?\(\s*"([\w-]+)"\s*,\s*&?\2\b/g))
    bound.set(m[1], m[3])
  for (const m of src.matchAll(/let\s+([a-z_][\w]*)\s*=\s*\|\s*([a-z_][\w]*)\s*:\s*&str\s*\|[^;]{0,120}?\btrf?\(\s*"([\w-]+)"\s*,\s*&?\2\b/g))
    bound.set(m[1], m[3])
  const names = ['tr', 'trf', 'trn', ...bound.keys()]
  const re = new RegExp(`(${names.join('|')})\\(`, 'g')
  for (const m of src.matchAll(re)) {
    const before = src[m.index - 1]
    if (before !== undefined && /[\w$.]/.test(before)) continue
    if (src.slice(Math.max(0, m.index - 3), m.index) === 'fn ') continue
    let i = m.index + m[0].length
    let ctx = bound.get(m[1])
    if (m[1] === 'tr' || m[1] === 'trf' || m[1] === 'trn') {
      const c = rustString(src, i)
      if (!c || src[c.end] !== ',' || !/^[\w-]+$/.test(c.value)) continue
      ctx = c.value
      i = c.end + 1
    }
    const s = rustString(src, i)
    if (!s || (src[s.end] !== ',' && src[s.end] !== ')')) continue
    add(ctx, s.value, file, src, m.index)
  }
}

// ---- what fr.json lacks, with the Qt translation of the same text elsewhere
const norm = (s) => s.toLowerCase().replace(/[\s.…:;,!?'’"«»()\-–—]+/g, ' ').trim()
const byText = new Map(), byNorm = new Map()
for (const [c, m] of Object.entries(FR))
  for (const [en, fr] of Object.entries(m)) {
    if (!byText.has(en)) byText.set(en, { fr, from: c })
    const n = norm(en)
    if (n && !byNorm.has(n)) byNorm.set(n, { fr, from: c, en })
    // a file dialog's filter: "Statements (*.htm);;All files (*)" — its first filter alone
    if (en.includes(';;') && fr.includes(';;')) {
      const n1 = norm(en.split(';;')[0])
      if (n1 && !byNorm.has(n1)) byNorm.set(n1, { fr: fr.split(';;')[0], from: c, en })
    }
  }
const missing = []
for (const [k, files] of found) {
  const [ctx, text] = k.split('\u0001')
  if (FR[ctx]?.[text]) continue
  const same = byText.get(text)
  const near = same ? null : byNorm.get(norm(text))
  missing.push({ context: ctx, text, files: [...files].sort(), proposal: same?.fr ?? near?.fr ?? null,
    from: same ? `${same.from} (same text)` : near ? `${near.from}: "${near.en}"` : null })
}
missing.sort((a, b) => a.context.localeCompare(b.context) || a.text.localeCompare(b.text))

if (process.argv.includes('--json')) console.log(JSON.stringify(missing, null, 1))
else {
  let ctx = ''
  for (const m of missing) {
    if (m.context !== ctx) { ctx = m.context; console.log(`\n[${ctx}]`) }
    console.log(`  ${JSON.stringify(m.text)}   ${m.files[0]}${m.files.length > 1 ? ` (+${m.files.length - 1})` : ''}`)
    if (m.proposal) console.log(`      → ${JSON.stringify(m.proposal)}   from ${m.from}`)
  }
  console.log(`\n${found.size} texts checked, ${missing.length} without French (${missing.filter((m) => m.proposal).length} with a proposal).`)
}
process.exit(missing.length ? 1 : 0)
