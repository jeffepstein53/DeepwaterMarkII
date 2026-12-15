// Math Notes, as in Apple Notes: a line of a note that ends with "=" shows its result after the "=" (RichText.tsx draws
// it, greyed, beside the text; Tab or a click writes it in). A line "name = expression" defines a variable for the lines
// under it, in the whole note: "rate = 4.5%", then "1200 * rate =".
//
// No eval: a small recursive-descent parser. Arithmetic (+ − × ÷ * / ^), parentheses, a postfix % (and the calculator's
// "200 + 10%" = 220), ° (degrees), !, √, the functions of FNS, π / pi, e, tau. "2x", "3(1 + 2)", "2pi": implied
// multiplication. A $, €, £ or ¥ is read past, and given back with the result when the line uses only that one.
//
// Numbers are read and written the app's one way, whatever the language (core/i18n.ts): "1,234.5", a comma followed by
// exactly three digits grouping thousands, else separating a function's arguments ("max(1, 2)"). Results are rounded
// to 12 significant digits (0.1 + 0.2 = 0.3).

/** A value: `pct` when it is a percentage typed as such (10%), for the calculator's a + b%. */
interface Val { v: number; pct?: boolean }
type Tok =
  | { k: 'num'; v: number }
  | { k: 'id'; s: string }
  | { k: 'op'; s: string }

class Fail extends Error {}
const fail = (): never => { throw new Fail() }

const CURRENCY = /[$€£¥]/
const SPACE = /[ \t\u00a0\u202f\u2009]/
const ID_START = /[\p{L}_]/u
const ID_PART = /[\p{L}\p{N}_]/u
const OPS: Record<string, string> = {
  '+': '+', '-': '-', '−': '-', '–': '-', '*': '*', '×': '*', '·': '*', '/': '/', '÷': '/', '^': '^', '%': '%',
  '(': '(', ')': ')', '°': '°', '!': '!', '√': '√',
}

/** The tokens of an expression, and the currency it uses (its symbol, before or after the number), null for none or
 *  several. */
function lex(src: string): { toks: Tok[]; cur: { s: string; pre: boolean } | null } {
  const toks: Tok[] = []
  let cur: { s: string; pre: boolean } | null = null
  let curs = 0
  let i = 0
  // a number: thousands groups, then the decimals
  const grouped = /^\d{1,3}(?:,\d{3})+(?!\d)(?:\.\d+)?/
  const simple = /^(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?/
  while (i < src.length) {
    const c = src[i]
    if (SPACE.test(c)) { i++; continue }
    if (CURRENCY.test(c)) {
      // before a number ("$12") or after one ("12 €")
      let j = i + 1
      while (j < src.length && SPACE.test(src[j])) j++
      const pre = /[\d.(]/.test(src[j] ?? '')
      if (!cur) cur = { s: c, pre }
      else if (cur.s !== c) curs++
      i++
      continue
    }
    if (/[\d.]/.test(c)) {
      const rest = src.slice(i)
      const m = grouped.exec(rest) ?? simple.exec(rest)
      if (!m) fail()
      const txt = m![0]
      const v = Number(txt.replace(/,/g, ''))   // "1,234.5": the commas group thousands
      if (!Number.isFinite(v)) fail()
      toks.push({ k: 'num', v })
      i += txt.length
      continue
    }
    if (ID_START.test(c) || c === 'π') {
      let j = i + 1
      while (j < src.length && ID_PART.test(src[j])) j++
      toks.push({ k: 'id', s: src.slice(i, j) })
      i = j
      continue
    }
    if (c === ',') { toks.push({ k: 'op', s: ',' }); i++; continue }
    const op = OPS[c]
    if (!op) fail()
    toks.push({ k: 'op', s: op })
    i++
  }
  return { toks, cur: cur && !curs ? cur : null }
}

const RAD = Math.PI / 180
const CONSTS: Record<string, number> = { pi: Math.PI, 'π': Math.PI, e: Math.E, tau: 2 * Math.PI }
function fact(n: number): number {
  if (!Number.isInteger(n) || n < 0 || n > 170) fail()
  let r = 1
  for (let k = 2; k <= n; k++) r *= k
  return r
}
const one = (f: (x: number) => number) => (a: number[]) => (a.length === 1 ? f(a[0]) : fail())
/** The functions, by their lower-case name. */
const FNS: Record<string, (a: number[]) => number> = {
  sqrt: one(Math.sqrt), cbrt: one(Math.cbrt), exp: one(Math.exp), ln: one(Math.log), log2: one(Math.log2),
  log: (a) => (a.length === 1 ? Math.log10(a[0]) : a.length === 2 ? Math.log(a[0]) / Math.log(a[1]) : fail()),
  sin: one(Math.sin), cos: one(Math.cos), tan: one(Math.tan), asin: one(Math.asin), acos: one(Math.acos), atan: one(Math.atan),
  abs: one(Math.abs), floor: one(Math.floor), ceil: one(Math.ceil),
  round: (a) => {
    if (a.length === 1) return Math.round(a[0])
    if (a.length !== 2 || !Number.isInteger(a[1]) || Math.abs(a[1]) > 15) return fail()
    const k = 10 ** a[1]
    return Math.round(a[0] * k) / k
  },
  min: (a) => (a.length ? Math.min(...a) : fail()), max: (a) => (a.length ? Math.max(...a) : fail()),
  avg: (a) => (a.length ? a.reduce((s, x) => s + x, 0) / a.length : fail()),
}
FNS.mean = FNS.avg
FNS.moy = FNS.avg
FNS.racine = FNS.sqrt
export const isFunction = (name: string) => Object.prototype.hasOwnProperty.call(FNS, name.toLowerCase())

/** The value of tokens, with the variables of `scope`. `ops`: how many operations, functions or variables it took (a
 *  bare number is not worth a result). */
function parse(toks: Tok[], scope: ReadonlyMap<string, number>): { v: Val; ops: number } {
  let i = 0
  let ops = 0
  const peek = () => toks[i]
  const isOp = (s: string) => { const t = toks[i]; return !!t && t.k === 'op' && t.s === s }
  const eat = (s: string) => { if (!isOp(s)) fail(); i++ }

  const expr = (): Val => {
    let l = term()
    while (isOp('+') || isOp('-')) {
      const op = (toks[i++] as { s: string }).s
      const r = term()
      ops++
      // 200 + 10% = 220, as a calculator; 10% + 5% = 15%
      if (r.pct && !l.pct) l = { v: op === '+' ? l.v * (1 + r.v) : l.v * (1 - r.v) }
      else l = { v: op === '+' ? l.v + r.v : l.v - r.v, pct: l.pct && r.pct }
    }
    return l
  }
  // ×, ÷, and a value right after another ("2x", "3(4)", "2 pi"): multiplied
  const term = (): Val => {
    let l = unary()
    for (;;) {
      if (isOp('*') || isOp('/')) {
        const op = (toks[i++] as { s: string }).s
        const r = unary()
        ops++
        l = { v: op === '*' ? l.v * r.v : l.v / r.v }
        continue
      }
      const t = peek()
      if (t && (t.k === 'id' || (t.k === 'op' && (t.s === '(' || t.s === '√')))) {
        const r = power()
        ops++
        l = { v: l.v * r.v }
        continue
      }
      return l
    }
  }
  const unary = (): Val => {
    if (isOp('-')) { i++; const r = unary(); return { v: -r.v, pct: r.pct } }
    if (isOp('+')) { i++; return unary() }
    return power()
  }
  // right to left: 2^3^2 = 2^9; -2^2 = -4; 2^-1 = 0.5
  const power = (): Val => {
    const b = postfix()
    if (isOp('^')) { i++; const x = unary(); ops++; return { v: b.v ** x.v } }
    return b
  }
  const postfix = (): Val => {
    let v = primary()
    for (;;) {
      if (isOp('%')) { i++; ops++; v = { v: v.v / 100, pct: true } }
      else if (isOp('°')) { i++; ops++; v = { v: v.v * RAD } }
      else if (isOp('!')) { i++; ops++; v = { v: fact(v.v) } }
      else return v
    }
  }
  const primary = (): Val => {
    const t = toks[i++]
    if (!t) return fail()
    if (t.k === 'num') return { v: t.v }
    if (t.k === 'op') {
      if (t.s === '(') { const v = expr(); eat(')'); return { v: v.v, pct: v.pct } }
      if (t.s === '√') { ops++; return { v: Math.sqrt(postfix().v) } }
      return fail()
    }
    // a variable of the note first (it may be called "e"), then a function, then a constant
    if (scope.has(t.s)) { ops++; return { v: scope.get(t.s)! } }
    const fn = FNS[t.s.toLowerCase()]
    if (fn && isOp('(')) {
      i++
      const args: number[] = []
      if (!isOp(')')) {
        args.push(expr().v)
        while (isOp(',')) { i++; args.push(expr().v) }
      }
      eat(')')
      ops++
      return { v: fn(args) }
    }
    const k = CONSTS[t.s.toLowerCase()] ?? CONSTS[t.s]
    if (k !== undefined) { ops++; return { v: k } }
    return fail()
  }

  const v = expr()
  if (i < toks.length) fail()
  return { v, ops }
}

/** The value of an expression with the variables of `scope`, null when it is not one. */
export function evaluate(src: string, scope: ReadonlyMap<string, number> = new Map()): number | null {
  try {
    const { toks } = lex(src)
    if (!toks.length) return null
    const v = parse(toks, scope).v.v
    return Number.isFinite(v) ? v : null
  } catch (e) {
    if (e instanceof Fail || e instanceof RangeError) return null
    throw e
  }
}

/** A number written the app's way (1,234.5): 12 significant digits, thousands grouped, an exponent when very large or
 *  very small. */
export function formatNum(v: number): string {
  if (Object.is(v, -0)) v = 0
  const a = Math.abs(v)
  if (a && (a >= 1e15 || a < 1e-9)) {
    const [m, x] = v.toExponential(9).split('e')
    const s = m.replace(/\.?0+$/, '') + 'e' + Number(x)
    return s
  }
  return new Intl.NumberFormat('en-US', { maximumSignificantDigits: 12 }).format(v)
}

export const isName = (s: string) => /^[\p{L}_][\p{L}\p{N}_]*$/u.test(s) && !isFunction(s)

/** What one line does: defines a variable (`name`, `value`), and/or shows a result (`show`: the text to show after it,
 *  `insert`: the same with a space before it when the line does not end with one). */
export interface LineMath { name?: string; value?: number; show?: string; insert?: string }
export function lineMath(line: string, scope: ReadonlyMap<string, number>): LineMath | null {
  if (!line.includes('=') || line.length > 400) return null
  const parts = line.split('=')
  const lhs = parts[0].trim()
  const trailing = parts.length >= 2 && parts[parts.length - 1].trim() === ''
  const out: LineMath = {}
  let expr: string | null = null
  // "name = expression", maybe followed by "=" (shown) or by its accepted result ("= 42": not read again)
  if (parts.length >= 2 && isName(lhs) && parts[1].trim()) {
    const v = evaluate(parts[1], scope)
    if (v === null) return null
    out.name = lhs
    out.value = v
    if (parts.length === 3 && trailing) expr = parts[1]
  } else if (parts.length === 2 && trailing && lhs) expr = parts[0]
  if (expr !== null) {
    try {
      const { toks, cur } = lex(expr)
      if (!toks.length) return out.name ? out : null
      const { v, ops } = parse(toks, scope)
      // a bare number ("3 =", "-3 =") is not worth a result
      if (ops && Number.isFinite(v.v)) {
        let s = v.pct && !out.name ? formatNum(v.v * 100) + '%' : formatNum(v.v)
        if (cur) s = cur.pre ? (s.startsWith('-') ? '-' + cur.s + s.slice(1) : cur.s + s) : s + ' ' + cur.s
        out.show = s
        out.insert = /\s$/.test(line) ? s : ' ' + s
      }
    } catch (e) {
      if (!(e instanceof Fail || e instanceof RangeError)) throw e
    }
  }
  return out.name !== undefined || out.show !== undefined ? out : null
}

/** A result to show in a paragraph: after character `end` (the end of its line). */
export interface Shown { line: number; end: number; show: string; insert: string }
/** The whole note, field after field in reading order (paragraphs, code blocks, table cells; `null`: one that takes no
 *  part): the results to show in each, the variables flowing down from line to line. */
export function noteMath(paras: (string | null)[]): Shown[][] {
  const scope = new Map<string, number>()
  return paras.map((text) => {
    const out: Shown[] = []
    if (!text || !text.includes('=')) return out
    let at = 0
    text.split('\n').forEach((line, n) => {
      const end = at + line.length
      at = end + 1
      if (!line.includes('=')) return
      const m = lineMath(line, scope)
      if (!m) return
      if (m.name !== undefined) scope.set(m.name, m.value!)
      if (m.show !== undefined) out.push({ line: n, end, show: m.show, insert: m.insert! })
    })
    return out
  })
}
