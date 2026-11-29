// Painting helpers shared by Economy › Macro and Economy › Rates (the Qt app's pages/economy/EcoKit): colours measured
// on the reference frames, derived from the theme tokens; fonts in px as the Qt code.
import { alpha, isDefault, map, mix, onAccent, pal } from '../../core/theme'
import { font } from '../../core/theme'

export const eco = {
  pageBg: () => map(mix('#060402', '#000000', 0.2)),
  boxBorder: () => mix(pal().bg, pal().border, 0.55),
  boxBorderHi: () => mix(pal().bg, pal().border, 0.95),
  hair: () => mix(pal().bg, pal().border, 0.45),
  amber: () => map('#f5c518'),
  amberFill: () => pal().accent,
  amberText: () => darker(mix(pal().accent, pal().accentText, 0.15), 1.08),
  amberPale: () => mix(pal().accent, pal().text, 0.45),
  amberDimFill: () => mix(pal().bg, pal().accent, 0.2),
  onAmber: () => onAccent(),
  txt: () => mix(pal().text, pal().textDim, 0.08),
  txtBody: () => mix(pal().text, pal().textDim, 0.75),
  txtSec: () => mix(pal().textDim, pal().textMute, 0.5),
  txtMute: () => mix(pal().textMute, pal().bg, 0.1),
  txtFaint: () => mix(pal().textMute, pal().bg, 0.45),
  cyan: () => map('#22d3e0'),
  red: () => map('#f05a50'),
  grey: () => map('#aab1ba'),
  /** -50+, -25, 0, +25, +50+ */
  outcome: (b: number) => map(['#912922', '#c84d48', '#aab1ba', '#00c2bd', '#00aa7c'][Math.max(0, Math.min(4, b))]),
  /** cyan good / red bad / grey neutral */
  semantic: (goodWhenUp: number, change: number | null | undefined) => {
    if (change == null || !Number.isFinite(change) || Math.abs(change) < 1e-12 || goodWhenUp === 0) return map('#8f8c86')
    return (change > 0) === (goodWhenUp > 0) ? map('#4edeea') : map('#f27b7e')
  },
}
export { alpha, isDefault, map, mix }

function darker(c: string, f: number): string {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(c)
  if (!m) return c
  const h = (x: string) => Math.round(parseInt(x, 16) / f).toString(16).padStart(2, '0')
  return `#${h(m[1])}${h(m[2])}${h(m[3])}`
}

/** CSS font shorthands (Qt theme::mono / sans / condensed / display). */
export const f = {
  mono: (px: number, w = 400) => font.mono(px, w),
  sans: (px: number, w = 400) => font.sans(px, w),
  cond: (px: number, w = 600) => font.condensed(px, w),
  display: (px: number, w = 700) => font.display(px, w),
}

/** "4%" / "3.2%" (trailing zeros dropped). */
export function pctTrim(v: number, maxDecimals = 1): string {
  let s = v.toFixed(maxDecimals)
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '')
  if (s === '-0') s = '0'
  return s + '%'
}
/** "<1%" or "92.5%". */
export function probText(p: number | null | undefined): string {
  if (p == null || !Number.isFinite(p)) return '—'
  const v = p * 100
  if (v > 0 && v < 1) return '<1%'
  return pctTrim(v, 1)
}
/** +1.7 / -0.8 */
export function signedBp(bp: number | null | undefined): string {
  if (bp == null || !Number.isFinite(bp)) return '—'
  const s = Math.abs(bp).toFixed(1)
  return (bp >= 0 || s === '0.0' ? '+' : '-') + s
}

/** Letter-spaced micro label on a canvas; returns its advance. */
export function micro(g: CanvasRenderingContext2D, x: number, yBase: number, text: string, color: string, px = 9, ls = 2.5): number {
  g.font = font.mono(px, 400)
  g.letterSpacing = `${ls}px`
  g.fillStyle = color
  g.fillText(text, x, yBase)
  const w = g.measureText(text).width
  g.letterSpacing = '0px'
  return w
}
