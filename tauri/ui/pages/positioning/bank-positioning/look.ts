// Colour helpers of the bank pages (the Qt app's pages/news/bank-research/Look.h): categorical colours that keep their
// hue in every theme, ink on a filled colour, the class icons.
import { isDefault, isDark, parse, css, map } from '../../../core/theme'
import type { AssetClass } from '../../../api/banks'
import { locale } from '../../../core/i18n'

function toHsl(hex: string): [number, number, number, number] {
  const c = parse(hex)
  const max = Math.max(c.r, c.g, c.b), min = Math.min(c.r, c.g, c.b), l = (max + min) / 2, d = max - min
  if (d === 0) return [0, 0, l, c.a]
  const s = d / (1 - Math.abs(2 * l - 1))
  let h = max === c.r ? ((c.g - c.b) / d) % 6 : max === c.g ? (c.b - c.r) / d + 2 : (c.r - c.g) / d + 4
  h /= 6; if (h < 0) h += 1
  return [h, s, l, c.a]
}
function fromHsl(h: number, s: number, l: number, a: number): string {
  const k = (n: number) => (n + h * 12) % 12, q = s * Math.min(l, 1 - l)
  const f = (n: number) => l - q * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)))
  return css({ r: f(0), g: f(8), b: f(4), a })
}
/** Categorical colours (quarter series, the RANGE yellow): other themes keep the hue and only fit the lightness. */
export function seriesColour(dw: string, text = false): string {
  if (isDefault()) return dw
  let [h, s, l, a] = toHsl(dw)
  if (isDark()) l = text ? Math.max(l, 0.7) : Math.min(0.62, Math.max(0.5, l))
  else { l = text ? 0.36 : 0.46; s = Math.min(1, s * 1.1) }
  return fromHsl(h, s, l, a)
}
export function inkOn(fill: string, deepwaterInk: string): string {
  if (isDefault()) return deepwaterInk
  const c = parse(fill)
  return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b > 0.55 ? 'rgb(18,16,12)' : 'rgb(250,250,248)'
}
export const QUARTER_COLORS = ['#fcd400', '#20d8f0', '#b4a0f8', '#24c870', '#fc9c24', '#f48cc4']
export const QUARTER_TEXT = ['#eada9a', '#82c4ca', '#b7add1', '#75b087', '#d1a781', '#cda2b2']
export const quarterColor = (i: number) => seriesColour(QUARTER_COLORS[Math.max(0, Math.min(5, i))])
export const quarterTextColor = (i: number) => seriesColour(QUARTER_TEXT[Math.max(0, Math.min(5, i))], true)

export function drawClassIcon(g: CanvasRenderingContext2D, c: AssetClass, cx: number, cy: number, col: string) {
  g.save(); g.strokeStyle = col; g.fillStyle = col; g.lineWidth = 1.3; g.lineCap = 'round'; g.lineJoin = 'round'
  const circ = (x: number, y: number, rx: number, ry = rx) => { g.beginPath(); g.ellipse(x, y, rx, ry, 0, 0, 7); g.stroke() }
  switch (c) {
    case 'FX': circ(cx - 1.6, cy + 1.4, 4.2); circ(cx + 1.8, cy - 1.6, 4.2); break
    case 'AsiaEmFx': circ(cx, cy, 5.5); circ(cx, cy, 2.4, 5.5); g.beginPath(); g.moveTo(cx - 5.5, cy); g.lineTo(cx + 5.5, cy); g.stroke(); break
    case 'Commodities':
      g.beginPath(); g.moveTo(cx - 1.5, cy - 5); g.bezierCurveTo(cx - 6, cy + 1, cx - 4, cy + 5, cx - 1.5, cy + 5); g.bezierCurveTo(cx + 1, cy + 5, cx + 3, cy + 1, cx - 1.5, cy - 5); g.stroke()
      circ(cx + 3.4, cy + 2.2, 1.8, 2.3); break
    case 'Indices':
      g.beginPath(); g.moveTo(cx - 5.5, cy - 5); g.lineTo(cx - 5.5, cy + 5); g.lineTo(cx + 5.5, cy + 5)
      g.moveTo(cx - 3.5, cy + 2); g.lineTo(cx - 1, cy - 1); g.lineTo(cx + 1.2, cy + 1); g.lineTo(cx + 4.5, cy - 3); g.stroke(); break
    case 'Rates': g.font = `700 12px "JetBrains Mono"`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText('%', cx, cy + 1); break
    case 'Crypto': g.font = `700 12px Inter`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText('₿', cx, cy + 1); break
  }
  g.restore()
}
export const mapc = map
/** "12 NOV" style dates of the forecast tables in the interface language. */
export function revLabel(iso: string | null, pattern: 'd MMM' | 'MMM dd'): string {
  if (!iso) return '—'
  const d = new Date(iso + 'T12:00:00Z')
  const mon = new Intl.DateTimeFormat(locale(), { month: 'short', timeZone: 'UTC' }).format(d).replace('.', '').toUpperCase()
  const day = d.getUTCDate()
  return pattern === 'd MMM' ? `${day} ${mon}` : `${mon} ${String(day).padStart(2, '0')}`
}
