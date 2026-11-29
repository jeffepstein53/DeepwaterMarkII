// Charts tab — quant-terminal's look (public/css/app.css, MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md)
// mapped onto Deepwater's theme: port of the Qt app's src/pages/charts/Style.cpp (build()).
//
// The CSS :root variables of quant-terminal become --c-<name> on the tab's root element (charts.css reads them), and
// v() gives them to canvases. LIGHT / DARK (the topbar's moon button, settings.theme): "dark" and "light" are two
// renderings of the CURRENT Deepwater theme. The one that matches the theme's own kind uses the palette as is; the
// other is derived from it by swapping ground and text and re-tuning accent / up / down / warn for contrast.
import { pal, mix, isDark, parse, css as rgbaCss, themeRevision } from '../../core/theme'

export interface Vars {
  bg: string; panel: string; panel2: string; border: string; text: string; muted: string; accent: string; accentSoft: string
  accentHi: string; onAccent: string; up: string; down: string; hover: string; grid: string; input: string; shadow: string
  gold: string; goldSoft: string; onGold: string; warn: string; scroll: string; backdrop: string; light: boolean
}

let light = false
let lightRev = 0
let builtFor = ''
let vars: Vars

const ch = (v: number) => (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4))
function lum(c: string) { const x = parse(c); return 0.2126 * ch(x.r) + 0.7152 * ch(x.g) + 0.0722 * ch(x.b) }
function contrast(a: string, b: string) { const la = lum(a), lb = lum(b); return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05) }
function hsl(c: string): [number, number, number] {
  const { r, g, b } = parse(c)
  const max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2, d = max - min
  if (d === 0) return [0, 0, l]
  const s = d / (1 - Math.abs(2 * l - 1))
  let h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4
  h /= 6; if (h < 0) h += 1
  return [h, s, l]
}
function fromHsl(h: number, s: number, l: number) {
  const k = (n: number) => (n + h * 12) % 12, a = s * Math.min(l, 1 - l)
  const f = (n: number) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)))
  return rgbaCss({ r: f(0), g: f(8), b: f(4), a: 1 })
}
/** Darken (light ground) or lighten (dark ground) until the colour reads on the ground. */
function tune(c: string, ground: string, min = 3.0) {
  const lightGround = lum(ground) > 0.4
  for (let i = 0; i < 40 && contrast(c, ground) < min; ++i) {
    const [h, s, l] = hsl(c)
    c = fromHsl(h, s, lightGround ? Math.max(0, l - 0.025) : Math.min(1, l + 0.025))
  }
  return c
}
const onFill = (fill: string, darkInk: string) => (lum(fill) > 0.42 ? darkInk : '#ffffff')

function build(): Vars {
  const p = pal()
  const native = light !== isDark()
  const v = {} as Vars
  v.light = light
  if (native) {
    v.bg = p.bg; v.text = p.text
    v.muted = mix(p.textDim, p.textMute, 0.45)
    v.panel = mix(p.bg, p.panelAlt, 0.75)
    v.panel2 = mix(p.panelAlt, p.border, 0.32)
    v.border = mix(p.divider, p.border, 0.45)
    v.accent = p.accent; v.up = p.up; v.down = p.down; v.warn = p.warn; v.grid = p.grid
  } else {
    const ground = isDark() ? mix(p.text, '#ffffff', 0.55) : mix(p.text, '#000000', 0.45)
    v.bg = ground
    v.text = p.bg
    v.muted = mix(v.bg, v.text, 0.56)
    v.panel = mix(v.bg, v.text, 0.025)
    v.panel2 = mix(v.bg, v.text, 0.07)
    v.border = mix(v.bg, v.text, 0.12)
    v.accent = tune(p.accent, v.bg, 3.2)
    v.up = tune(p.up, v.bg, 3.0)
    v.down = tune(p.down, v.bg, 3.0)
    v.warn = tune(p.warn, v.bg, 2.6)
    v.grid = mix(v.bg, v.text, 0.07)
  }
  v.hover = v.panel2
  v.input = v.bg
  v.accentSoft = mix(v.bg, v.accent, v.light ? 0.12 : 0.18)
  const darkInk = lum(v.bg) < lum(v.text) ? v.bg : v.text
  v.onAccent = onFill(v.accent, darkInk)
  v.accentHi = v.light ? mix(v.accent, '#000000', 0.08) : mix(v.accent, '#ffffff', 0.1)
  v.gold = v.warn
  v.goldSoft = mix(v.bg, v.gold, 0.16)
  v.onGold = onFill(v.gold, darkInk)
  v.scroll = mix(v.panel2, v.muted, 0.35)
  v.shadow = `rgba(0,0,0,${v.light ? 0.15 : 0.45})`
  v.backdrop = 'rgba(0,0,0,0.45)'
  return v
}
const key = () => `${themeRevision()}|${light}|${lightRev}`

export function v(): Vars {
  if (builtFor !== key()) { vars = build(); builtFor = key() }
  return vars
}
export const isLight = () => light
export function setLight(on: boolean) { if (on !== light) { light = on; lightRev++ } }
/** Changes with the Deepwater theme and the tab's light / dark: key for painted caches. */
export const revision = () => key()

/** The CSS variables of the tab (charts.css) on its root element. */
export function applyVars(root: HTMLElement) {
  const s = v()
  const kebab = (k: string) => k.replace(/[A-Z0-9]+/g, (m) => '-' + m.toLowerCase())
  for (const [k, val] of Object.entries(s)) if (typeof val === 'string') root.style.setProperty(`--c-${kebab(k)}`, val)
  root.style.colorScheme = s.light ? 'light' : 'dark'
}

/** Text colour of a status class (painted widgets). */
export function colorOf(c: string) {
  const s = v()
  return c === 'up' ? s.up : c === 'down' ? s.down : c === 'muted' ? s.muted : c === 'warn' ? s.warn : c === 'gold' ? s.gold : c === 'accent' ? s.accent : s.text
}
/** colour with alpha 0..1 */
export function withAlpha(c: string, a: number) { const x = parse(c); return rgbaCss({ ...x, a }) }
/** A CSS colour's alpha 0..1. */
export const alphaOf = (c: string) => parse(c).a
/** Relative luminance 0..1 of a CSS colour (fmt::textOn). */
export function lumOf(c: string) { const x = parse(c); return 0.299 * x.r + 0.587 * x.g + 0.114 * x.b }
/** A chart style colour as saved by the Qt app, #AARRGGBB (QColor::HexArgb, settings.chartStyle), as CSS; any other
 *  form passes through. */
export function argbCss(c: string) {
  const m = /^#([0-9a-f]{2})([0-9a-f]{6})$/i.exec(c.trim())
  return m ? rgbaCss({ ...parse(`#${m[2]}`), a: parseInt(m[1], 16) / 255 }) : c
}
/** A CSS colour as the Qt app saves it: #aarrggbb. */
export function toArgb(c: string) {
  const x = parse(c), h = (n: number) => Math.round(Math.max(0, Math.min(1, n)) * 255).toString(16).padStart(2, '0')
  return `#${h(x.a)}${h(x.r)}${h(x.g)}${h(x.b)}`
}
/** #rrggbb of a CSS colour (alpha left out). */
export function rgbHex(c: string) { const x = parse(c), h = (n: number) => Math.round(n * 255).toString(16).padStart(2, '0'); return `#${h(x.r)}${h(x.g)}${h(x.b)}` }

export const MONO = '"JetBrains Mono", ui-monospace, monospace'
export const SANS = 'Inter, system-ui, sans-serif'
