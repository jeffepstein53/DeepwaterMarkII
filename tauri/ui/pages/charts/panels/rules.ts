// The operand picker and rule rows shared by the strategy tester, the alerts and the screener's scan. Port of
// quant-terminal public/js/panels.js (MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md).
import { INDICATORS, BY_ID } from '../defs'
import { esc, tr, tx } from '../util'
import { lang } from '../../../core/i18n'
import type { IndicatorDef } from '../../../api/charts'

export const PRICE = ['close', 'open', 'high', 'low', 'volume', 'hl2', 'hlc3', 'ohlc4']
export const OPS = ['>', '<', '>=', '<=', 'crossesAbove', 'crossesBelow', 'crosses']
export const OP_LABEL: Record<string, string> = {
  '>': 'is above', '<': 'is below', '>=': 'is at or above', '<=': 'is at or below', crossesAbove: 'crosses above', crossesBelow: 'crosses below', crosses: 'crosses',
}
export type Operand = { kind: 'price'; field: string } | { kind: 'value'; v: number } | { kind: 'ind'; id: string; params: Record<string, any>; output: string } | { kind: 'line'; line: any; label?: string }
export interface UiRule { left: Operand; op: string; right: Operand }

/** A price field as shown (Qt rules::fieldLabel): open, high, low, close and volume in the interface language. */
export function fieldLabel(f: string): string { return ['open', 'high', 'low', 'close', 'volume'].includes(f) ? tr(f) : f }
/** An output as the lists show it: its label in French (the Qt RuleBuilder's outputLabel), its key in English. */
export function outputLabel(def: IndicatorDef, key: string): string {
  if (lang() !== 'fr') return key
  const o = def.outputs.find((x) => x.key === key) as any
  if (o?.label) return tx(o.label)
  return key === 'direction' ? tr('direction') : key
}
/** Outputs a rule may read: no drawn-only layers, no reads-ahead outputs (they look at later bars). */
export const outputsOf = (def: IndicatorDef) => [...def.outputs.map((o) => o.key).filter((k) => !(def.readsAhead || []).includes(k)), ...(def.id === 'supertrend' ? ['direction'] : [])]
const mainInput = (def: IndicatorDef) => (def.inputs || []).find((i) => i.type === 'int' || i.type === 'float')
const ruleDefs = () => INDICATORS.filter((d) => d.outputs.length && !d.drawnOnly && outputsOf(d).length)

export function operandHtml(o: Operand): string {
  const val = o.kind === 'line' ? 'l' : o.kind === 'value' ? 'v' : o.kind === 'price' ? `p:${o.field}` : `i:${o.id}`
  const opts = [
    o.kind === 'line' ? `<option value="l" selected>${esc(tr(o.label || 'Drawn line'))}</option>` : '',
    `<optgroup label="${esc(tr('Price'))}">${PRICE.map((f) => `<option value="p:${f}" ${val === `p:${f}` ? 'selected' : ''}>${f === 'close' ? esc(tr('Price (close)')) : esc(fieldLabel(f))}</option>`).join('')}</optgroup>`,
    `<option value="v" ${val === 'v' ? 'selected' : ''}>${esc(tr('Value'))}</option>`,
    `<optgroup label="${esc(tr('Indicators'))}">${ruleDefs().map((d) => `<option value="i:${esc(d.id)}" ${val === `i:${d.id}` ? 'selected' : ''}>${esc(tx(d.name))}</option>`).join('')}</optgroup>`,
  ].join('')
  let extra = ''
  if (o.kind === 'value') extra = `<input class="num" data-v type="number" step="any" value="${esc(o.v ?? 0)}">`
  if (o.kind === 'ind') {
    const def = BY_ID[o.id]
    const mi = def && mainInput(def)
    if (mi) extra += `<input class="num" data-p="${esc(mi.key)}" type="number" step="any" title="${esc(tx(mi.label || mi.key))}" value="${esc(o.params?.[mi.key] ?? mi.default)}">`
    const outs = def ? outputsOf(def) : []
    if (outs.length > 1) extra += `<select data-out>${outs.map((k) => `<option value="${esc(k)}" ${k === o.output ? 'selected' : ''}>${esc(outputLabel(def!, k))}</option>`).join('')}</select>`
  }
  const lineData = o.kind === 'line' ? ` data-line="${esc(JSON.stringify(o.line))}" data-label="${esc(o.label || 'Drawn line')}"` : ''
  return `<span class="operand"${lineData}><select data-kind>${opts}</select>${extra}</span>`
}

export function readOperand(span: HTMLElement): Operand {
  const k = span.querySelector<HTMLSelectElement>('[data-kind]')!.value
  if (k === 'l') return { kind: 'line', line: JSON.parse(span.dataset.line!), label: span.dataset.label }
  if (k === 'v') return { kind: 'value', v: Number(span.querySelector<HTMLInputElement>('[data-v]')?.value || 0) }
  if (k.startsWith('p:')) return { kind: 'price', field: k.slice(2) }
  const id = k.slice(2), def = BY_ID[id]
  const params: Record<string, any> = {}
  const p = span.querySelector<HTMLInputElement>('[data-p]')
  if (p) params[p.dataset.p!] = Number(p.value)
  return { kind: 'ind', id, params, output: span.querySelector<HTMLSelectElement>('[data-out]')?.value || outputsOf(def)[0] }
}

export const ruleHtml = (r: UiRule) =>
  `<div class="rule">${operandHtml(r.left)}<select data-op>${OPS.map((o) => `<option value="${esc(o)}" ${o === r.op ? 'selected' : ''}>${esc(tr(OP_LABEL[o]))}</option>`).join('')}</select>${operandHtml(r.right)}<button class="x" title="${esc(tr('Remove'))}">&times;</button></div>`

export function bindRules(container: HTMLElement, onChange = () => {}) {
  container.addEventListener('change', (e) => {
    const t = e.target as HTMLElement
    const span = t.closest<HTMLElement>('.operand')
    if (span && t.matches('[data-kind]')) {
      const k = (t as HTMLSelectElement).value
      const o: Operand = k === 'v' ? { kind: 'value', v: 0 } : k.startsWith('p:') ? { kind: 'price', field: k.slice(2) }
        : { kind: 'ind', id: k.slice(2), params: {}, output: outputsOf(BY_ID[k.slice(2)])[0] }
      span.outerHTML = operandHtml(o)
    }
    onChange()
  })
  container.addEventListener('click', (e) => {
    const t = e.target as HTMLElement
    if (t.matches('.rule .x')) { t.closest('.rule')!.remove(); onChange() }
  })
}

export const readRules = (container: HTMLElement): UiRule[] =>
  [...container.querySelectorAll<HTMLElement>('.rule')].map((r) => {
    const ops = r.querySelectorAll<HTMLElement>('.operand')
    return { left: readOperand(ops[0]), op: r.querySelector<HTMLSelectElement>('[data-op]')!.value, right: readOperand(ops[1]) }
  })

export function compileRules(groups: Record<string, UiRule[]>) {
  const indicators: Record<string, any> = {}
  const ref = (o: Operand): any => {
    if (o.kind === 'line') return { line: o.line }
    if (o.kind === 'value') return Number(o.v)
    if (o.kind === 'price') return o.field
    const key = `${o.id}_${Object.values(o.params || {}).join('_')}`.replace(/[^a-z0-9_]/gi, '_')
    indicators[key] = { id: o.id, params: o.params || {} }
    return `${key}.${o.output}`
  }
  const out: Record<string, any> = { indicators }
  for (const [name, rules] of Object.entries(groups)) out[name] = rules.map((r) => ({ left: ref(r.left), op: r.op, right: ref(r.right) }))
  return out
}

export function toOperand(x: any, indicators: Record<string, any>): Operand {
  if (x && typeof x === 'object' && x.line) return { kind: 'line', line: x.line, label: 'Drawn line' }
  if (typeof x === 'number') return { kind: 'value', v: x }
  if (PRICE.includes(x)) return { kind: 'price', field: x }
  const [k, out] = String(x).split('.')
  const s = indicators[k]
  const def = BY_ID[s?.id]
  if (!def) return { kind: 'value', v: 0 }
  return { kind: 'ind', id: s.id, params: { ...(s.params || {}) }, output: out || s.output || outputsOf(def)[0] }
}

export const defaultRule = (): UiRule => ({ left: { kind: 'price', field: 'close' }, op: 'crossesAbove', right: { kind: 'ind', id: 'ema', params: { length: 50 }, output: 'value' } })
