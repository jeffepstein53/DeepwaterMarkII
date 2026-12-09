// Visual language measured on the reference videos (dark, amber accents, cyan up / coral down), ported from the Qt app's
// src/ui/Theme.cpp. Pages use these tokens instead of literal colours:
//   - in CSS: var(--bg), var(--panel), var(--accent), var(--up), var(--down)… (set on :root by applyTheme)
//   - on a canvas: pal().accent, map('#e07a4f') for a colour designed for Deepwater (identity in the default theme,
//     the same role in Ember, Abyss, Glacier…), font.mono(12, 700)
// Themes: Deepwater (default) + Ember, Abyss, Jade, Oxide, Nova, Bloomberg (dark), Glacier, Dune, Sakura (light).
// settings key "ui.theme". Repaint canvases when useThemeRevision() changes.
import { useSyncExternalStore } from 'react'
import { get, set } from './settings'

export interface Palette {
  bg: string; panel: string; panelAlt: string; border: string; borderHi: string; bracket: string; accent: string
  accentDim: string; text: string; textDim: string; textMute: string; up: string; down: string; warn: string
  neutral: string; grid: string; accentText: string; posTape: string; divider: string; rowHover: string
  rowSelected: string; textFaint: string
}
const ROLE_NAMES = ['background', 'gridLine', 'oceanInner', 'oceanOuter', 'land', 'landBorder', 'graticule', 'halo', 'panel',
  'panelLine', 'hover', 'active', 'text', 'textDim', 'textSection', 'textFaint', 'accent', 'up', 'down', 'controlBorder',
  'controlBorderHover', 'tooltip', 'tooltipBorder', 'clusterFill', 'limbShade', 'energy', 'precious', 'industrial', 'agri',
  'softs', 'hub'] as const
export type Roles = Record<(typeof ROLE_NAMES)[number], string>
export interface ThemeInfo { id: string; name: string; description: string; dark: boolean; roles: Roles }

function th(id: string, name: string, description: string, dark: boolean, cols: string[]): ThemeInfo {
  const roles = {} as Roles
  ROLE_NAMES.forEach((n, i) => { roles[n] = cols[i] })
  return { id, name, description, dark, roles }
}

export const THEMES: ThemeInfo[] = [
  th("deepwater", "Deepwater", "Default theme: warm black, amber accents, cyan up and coral down.", true, ["#060402", "#2a2618", "#222630", "#08090c", "#46484e", "#5a5c62", "#3a3e48", "#c48a1a", "#090603", "#433d2c", "#111111", "#2b2405", "#f5f2eb", "#a9a7a0", "#605c55", "#4c4e4e", "#fcd700", "#4fd1da", "#e0666b", "#433d2c", "#8a7e45", "#15110a", "#8a7e45", "#0b0703", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("ember", "Ember", "Warm charcoal with gold accents.", true, ["#171310", "#2a231d", "#241c17", "#120e0c", "#332a23", "#4a3e33", "#3a3027", "#5a4530", "#1c1713", "#332a22", "#2a221c", "#3a2f26", "#ece3d6", "#9a8c7c", "#7d6f60", "#6f6356", "#e8c468", "#8dbfa8", "#e07a4f", "#3d3229", "#5a4c3f", "#241d18", "#4a3e33", "#16120f", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("abyss", "Abyss", "Deep-sea blue with aqua accents.", true, ["#0a1317", "#13222a", "#0f2430", "#061015", "#1a2e36", "#2a4651", "#173039", "#1f6a7c", "#0d191e", "#1b2e36", "#13252c", "#1b3540", "#d9ecef", "#7f9ba4", "#5f7f89", "#4d6871", "#6fe0d6", "#6fd3bf", "#ee8a6a", "#21404a", "#35626f", "#11232a", "#2a4651", "#08141a", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("jade", "Jade", "Dark green with jade accents.", true, ["#0d1411", "#17231d", "#13241e", "#07100c", "#21342b", "#33503f", "#1b2e25", "#2e6b4b", "#111a16", "#1f2e27", "#18261f", "#213a2e", "#e2ede6", "#8aa497", "#6a8778", "#557063", "#5cc98f", "#7fd6a4", "#e8866a", "#24392f", "#37584a", "#15241d", "#33503f", "#0a120e", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("oxide", "Oxide", "Rust browns with a red-orange accent.", true, ["#160f0d", "#291b17", "#26150f", "#110a08", "#3a231c", "#57342a", "#3a241d", "#7a3422", "#1b1210", "#36231d", "#2a1a16", "#3e231c", "#f0e2dc", "#a88a80", "#8a6c62", "#73574e", "#d9573a", "#8dbfa8", "#ef6a4c", "#432a23", "#64392e", "#26170f", "#57342a", "#130b09", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("nova", "Nova", "Night violet with lavender accents.", true, ["#110c19", "#1f172d", "#1c1430", "#0a0711", "#2b2140", "#46365f", "#251c37", "#6b42a8", "#161020", "#2a2039", "#221a32", "#2f2447", "#ece6f6", "#9d91b6", "#7e7298", "#675b80", "#b98cff", "#79d6b0", "#f07a8a", "#33284a", "#51406f", "#1d1529", "#46365f", "#0d0914", "rgba(0,0,0,0.471)", "#e07a4f", "#e8c468", "#c9a27a", "#a08cc8", "#8dbfa8", "#f2eadf"]),
  th("bloomberg", "Bloomberg", "Pure black, amber text and white accents, like a classic market terminal.", true, ["#000000", "#141414", "#07101c", "#000000", "#1b1b1b", "#5c3b0c", "#16161a", "#4a3006", "#080808", "#2b2b2b", "#161616", "#0e2a55", "#ffa028", "#c27d22", "#e8e8e8", "#7d5418", "#ffffff", "#3ddc6a", "#ff433d", "#333333", "#8a5a14", "#101010", "#5c3b0c", "#000000", "rgba(0,0,0,0.588)", "#ff6a1a", "#ffd400", "#9fb3c8", "#b48cff", "#35c2d6", "#ffffff"]),
  th("glacier", "Glacier", "Light: ice white with blue accents.", false, ["#eef3f6", "#dfe7ed", "#d9e6ef", "#bed0de", "#f9fbfc", "#b4c6d3", "#c6d5e0", "#9cc2de", "#f7fafc", "#d8e2ea", "#e7eff5", "#d9e8f3", "#1c2a35", "#5d7181", "#788c9a", "#98a9b5", "#2b7fc0", "#18916b", "#cf4f34", "#cdd9e2", "#a6bccb", "#ffffff", "#c2d1db", "#ffffff", "rgba(30,60,90,0.216)", "#d2602e", "#c4911a", "#9a6a42", "#7558b3", "#2f9677", "#34475a"]),
  th("dune", "Dune", "Light: sand with burnt-orange accents.", false, ["#f4ecdc", "#e8dcc6", "#e9dcc2", "#d6c29f", "#fcf6ea", "#cdb48c", "#dccaa8", "#e0a868", "#f9f3e7", "#e6d8bf", "#f1e6d1", "#ecdcbd", "#3a2a1a", "#7a6550", "#957d63", "#b29d84", "#c4661f", "#3d8b5e", "#b8402c", "#e0cfb2", "#c9ae84", "#fffaf1", "#dcc7a4", "#fffaf1", "rgba(110,70,30,0.216)", "#c9452b", "#b8860b", "#5b6f80", "#7a4fa8", "#2a8a74", "#3c3a4a"]),
  th("sakura", "Sakura", "Light: blush pink with rose accents.", false, ["#f9eef1", "#efdde3", "#f1dbe2", "#dfbfc9", "#fdf7f8", "#d3a8b6", "#e4c6cf", "#f0a3b8", "#fcf5f7", "#ecd6dd", "#f6e4e9", "#f1d4dc", "#3b2430", "#7a5a67", "#997583", "#b899a4", "#cf3f72", "#2e9466", "#c23b2e", "#e8cfd7", "#d1a7b5", "#fffafb", "#e0c2cc", "#fffafb", "rgba(120,50,80,0.216)", "#d1602a", "#c4911a", "#5f6b86", "#7a4fa8", "#2a8a74", "#4a3a4a"]),]

// The Deepwater palette, as designed (identity for map()).
const DEEPWATER: Palette = {
  bg: '#060402', panel: '#090603', panelAlt: '#14100a', border: '#433d2c', borderHi: '#8a7e45', bracket: '#807752',
  accent: '#fcd700', accentDim: '#332b03', text: '#f5f2eb', textDim: '#a9a7a0', textMute: '#605c55', up: '#4fd1da',
  down: '#e0666b', warn: '#fba800', neutral: '#8c96a8', grid: '#2a2618', accentText: '#ebd88a', posTape: '#5fbf7f',
  divider: '#1e1a0f', rowHover: '#111111', rowSelected: '#2b2405', textFaint: '#4c4e4e',
}

// ------------------------------------------------------------------------------------------------- colour maths
export interface RGBA { r: number; g: number; b: number; a: number }   // 0..1
const parseCache = new Map<string, RGBA>()
export function parse(c: string): RGBA {
  const hit = parseCache.get(c)
  if (hit) return hit
  let out: RGBA = { r: 0, g: 0, b: 0, a: 1 }
  const s = c.trim()
  if (s[0] === '#') {
    const h = s.slice(1)
    const x = h.length === 3 ? h.split('').map((ch) => ch + ch).join('') : h
    out = { r: parseInt(x.slice(0, 2), 16) / 255, g: parseInt(x.slice(2, 4), 16) / 255, b: parseInt(x.slice(4, 6), 16) / 255,
      a: x.length >= 8 ? parseInt(x.slice(6, 8), 16) / 255 : 1 }
  } else {
    const m = /rgba?\(([^)]+)\)/.exec(s)
    if (m) { const p = m[1].split(',').map((v) => parseFloat(v)); out = { r: p[0] / 255, g: p[1] / 255, b: p[2] / 255, a: p.length > 3 ? p[3] : 1 } }
  }
  parseCache.set(c, out)
  return out
}
const hex2 = (v: number) => Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16).padStart(2, '0')
export function css(c: RGBA): string {
  return c.a >= 0.999 ? `#${hex2(c.r)}${hex2(c.g)}${hex2(c.b)}` : `rgba(${Math.round(c.r * 255)},${Math.round(c.g * 255)},${Math.round(c.b * 255)},${+c.a.toFixed(3)})`
}
const luma = (c: RGBA) => 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
const clamp01 = (t: number) => Math.max(0, Math.min(1, t))
const smooth = (e0: number, e1: number, x: number) => { const t = clamp01((x - e0) / (e1 - e0)); return t * t * (3 - 2 * t) }
const lerp = (a: RGBA, b: RGBA, t: number): RGBA => { t = clamp01(t); return { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: 1 } }
function ramp(anchors: [number, RGBA][], y: number): RGBA {
  if (y <= anchors[0][0]) return anchors[0][1]
  for (let i = 1; i < anchors.length; i++)
    if (y <= anchors[i][0]) return lerp(anchors[i - 1][1], anchors[i][1], (y - anchors[i - 1][0]) / Math.max(1e-6, anchors[i][0] - anchors[i - 1][0]))
  return anchors[anchors.length - 1][1]
}
function hue(c: RGBA): number {   // degrees, -1 for greys (Qt's hueF)
  const max = Math.max(c.r, c.g, c.b), min = Math.min(c.r, c.g, c.b), d = max - min
  if (d === 0) return -1
  let h = max === c.r ? ((c.g - c.b) / d) % 6 : max === c.g ? (c.b - c.r) / d + 2 : (c.r - c.g) / d + 4
  h *= 60
  return h < 0 ? h + 360 : h
}
function toHsl(c: RGBA): [number, number, number] {
  const max = Math.max(c.r, c.g, c.b), min = Math.min(c.r, c.g, c.b), l = (max + min) / 2, d = max - min
  if (d === 0) return [-1, 0, l]
  const s = d / (1 - Math.abs(2 * l - 1))
  return [hue(c) / 360, s, l]
}
function fromHsl(h: number, s: number, l: number): RGBA {
  const k = (n: number) => (n + h * 12) % 12, a = s * Math.min(l, 1 - l)
  const f = (n: number) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)))
  return { r: f(0), g: f(8), b: f(4), a: 1 }
}

// ------------------------------------------------------------------------------------------------- current theme
let index = -1
let revision = 0
let palette: Palette = DEEPWATER
let mapCache = new Map<string, string>()
const subs = new Set<() => void>()

function idx(): number {
  if (index < 0) { const id = get<string>('ui.theme', 'deepwater'); index = Math.max(0, THEMES.findIndex((t) => t.id === id)) }
  return index
}

const Y = (h: string) => luma(parse(h))
let yc: Record<string, number> | null = null
function mapRgb(c: RGBA): RGBA {
  const th = THEMES[idx()]
  const R = Object.fromEntries(Object.entries(th.roles).map(([k, v]) => [k, parse(v)])) as Record<keyof Roles, RGBA>
  const y = luma(c)
  yc ??= { bg: Y('#060402'), panel: Y('#090603'), hover: Y('#111111'), grid: Y('#2a2618'), border: Y('#433d2c'), faint: Y('#4c4e4e'),
    section: Y('#605c55'), dim: Y('#a9a7a0'), text: Y('#f5f2eb'), active: Y('#2b2405'), accent: Y('#fcd700'), up: Y('#4fd1da'), down: Y('#e0666b') }
  const white = { r: 1, g: 1, b: 1, a: 1 }, black = { r: 0, g: 0, b: 0, a: 1 }
  const brightest = th.dark ? lerp(R.text, white, 0.4) : lerp(R.text, black, 0.3)
  const neutral = ramp([[0, R.background], [yc.bg, R.background], [yc.panel, R.panel], [yc.hover, R.hover], [yc.grid, R.gridLine],
    [yc.border, R.panelLine], [yc.faint, R.textFaint], [yc.section, R.textSection], [yc.dim, R.textDim], [yc.text, R.text], [1, brightest]], y)
  const chroma = Math.max(c.r, c.g, c.b) - Math.min(c.r, c.g, c.b)
  const wf = smooth(0.05, 0.18, chroma)
  if (wf <= 0) return neutral
  let h = hue(c); if (h < 0) h = 0
  let wD = 0, wA = 0, wU = 0, wS = 0
  if (h < 18 || h >= 335) wD = 1
  else if (h < 30) { wA = (h - 18) / 12; wD = 1 - wA }
  else if (h < 80) wA = 1
  else if (h < 100) { wU = (h - 80) / 20; wA = 1 - wU }
  else if (h < 200) wU = 1
  else if (h < 215) { wS = (h - 200) / 15; wU = 1 - wS }
  else if (h < 315) wS = 1
  else { wD = (h - 315) / 20; wS = 1 - wD }
  const brightAcc = lerp(R.accent, brightest, 0.45), brightUp = lerp(R.up, brightest, 0.45), brightDown = lerp(R.down, brightest, 0.45)
  const acc = ramp([[0, R.background], [yc.active, R.active], [yc.accent, R.accent], [1, brightAcc]], y)
  const up = ramp([[0, R.background], [yc.up, R.up], [1, brightUp]], y)
  const down = ramp([[0, R.background], [yc.down, R.down], [1, brightDown]], y)
  let series = c
  if (!th.dark) {
    let [hh, ss, ll] = toHsl(c)
    if (ll >= 0.35) ll = Math.max(0.32, Math.min(0.62 - (ll - 0.35) * 0.5, 0.55))
    else { ll = 1 - ll * 0.5; ss *= 0.6 }
    series = fromHsl(hh < 0 ? 0 : hh, ss, ll)
  }
  const fam = { r: acc.r * wA + up.r * wU + down.r * wD + series.r * wS, g: acc.g * wA + up.g * wU + down.g * wD + series.g * wS,
    b: acc.b * wA + up.b * wU + down.b * wD + series.b * wS, a: 1 }
  return lerp(neutral, fam, wf)
}

/** Colour designed for the Deepwater theme → the same role in the current theme (alpha kept). Cached, cheap. */
export function map(deepwaterColour: string): string {
  if (idx() === 0) return deepwaterColour
  const hit = mapCache.get(deepwaterColour)
  if (hit) return hit
  const c = parse(deepwaterColour)
  const m = mapRgb(c)
  const out = css({ ...m, a: c.a })
  mapCache.set(deepwaterColour, out)
  return out
}

function rebuild() {
  mapCache = new Map()
  revision++
  const p = {} as Palette
  for (const k of Object.keys(DEEPWATER) as (keyof Palette)[]) p[k] = map(DEEPWATER[k])
  palette = p
}

export function pal(): Palette { if (revision === 0) { idx(); rebuild() } return palette }
export function themes() { return THEMES }
export function current(): ThemeInfo { return THEMES[idx()] }
export function isDefault() { return idx() === 0 }
export function isDark() { return current().dark }
export function roles(): Roles { return current().roles }
export function themeRevision() { pal(); return revision }

export function setTheme(id: string) {
  const i = Math.max(0, THEMES.findIndex((t) => t.id === id))
  set('ui.theme', THEMES[i].id)
  index = i
  rebuild()
  applyTheme()
  subs.forEach((f) => f())
}

/** Re-renders when the theme changes (use as a dependency of canvas paints). */
export function useThemeRevision(): number {
  return useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => revision)
}

/** Text / icon drawn on a filled accent area. */
export function onAccent(): string {
  if (isDefault()) return '#0b0800'
  const a = parse(roles().accent)
  return luma(a) > 0.45 ? (isDark() ? roles().background : '#101010') : '#ffffff'
}

/** CSS variables on :root: --bg --panel --panel-alt --border --border-hi --bracket --accent --accent-dim --text --text-dim
 *  --text-mute --up --down --warn --neutral --grid --accent-text --pos-tape --divider --row-hover --row-selected
 *  --text-faint, plus --header-bg, --subheader-bg, --tooltip-bg, --menu-bg, --scroll and --on-accent. */
export function applyTheme() {
  const p = pal()
  const st = document.documentElement.style
  const kebab = (k: string) => k.replace(/[A-Z]/g, (m) => '-' + m.toLowerCase())
  for (const [k, v] of Object.entries(p)) st.setProperty(`--${kebab(k)}`, v)
  st.setProperty('--header-bg', map('#050301'))
  st.setProperty('--subheader-bg', map('#090603'))
  st.setProperty('--tooltip-bg', map('#15110a'))
  st.setProperty('--menu-bg', map('#120d06'))
  st.setProperty('--scroll', map('#3a3220'))
  st.setProperty('--info', map('#5f5a50'))
  st.setProperty('--on-accent', onAccent())
  st.colorScheme = isDark() ? 'dark' : 'light'
  document.body.style.background = p.bg
  // the launch splash's colours for the next start (index.html, read by public/splash.js before the first paint)
  try { localStorage.setItem(SPLASH_KEY, JSON.stringify(splashColors())) } catch { /* storage off: the default colours */ }
}

/** Where the launch splash's colours are kept (public/splash.js reads the same key). */
export const SPLASH_KEY = 'dw.splash'
/** The launch splash's colours (index.html's --sp-* variables) from the current theme: the page and the tile in the
 *  theme's background, the globe and its ocean in its accent (as the logo was drawn), the name in its accent text. */
export function splashColors(): Record<string, string> {
  const p = pal(), dark = isDark(), a = p.accent, bg = p.bg
  const shade = (t: number) => mix(bg, dark ? '#000000' : p.text, t)
  const light = (t: number) => mix(bg, dark ? p.text : '#ffffff', t)
  return {
    '--sp-page-hi': light(dark ? 0.06 : 0.5), '--sp-page': bg, '--sp-page-lo': shade(dark ? 0.6 : 0.05),
    '--sp-tile-top': light(dark ? 0.09 : 0.75), '--sp-tile-bottom': shade(dark ? 0.35 : 0.06),
    '--sp-hair': dark ? 'rgba(255,255,255,0.07)' : 'rgba(0,0,0,0.08)',
    '--sp-sphere-0': mix(bg, a, dark ? 0.32 : 0.1), '--sp-sphere-1': mix(bg, a, dark ? 0.14 : 0.2), '--sp-sphere-2': mix(bg, a, dark ? 0.05 : 0.3),
    '--sp-sea-0': a, '--sp-sea-1': mix(a, dark ? '#000000' : p.text, dark ? 0.45 : 0.3),
    '--sp-glow': a, '--sp-wave': mix(a, '#ffffff', dark ? 0.75 : 0.85),
    '--sp-grid': mix(a, p.text, dark ? 0.45 : 0.25), '--sp-rim': a, '--sp-word': dark ? p.accentText : mix(a, p.text, 0.35),
  }
}

// ------------------------------------------------------------------------------------------------- helpers
export function mix(a: string, b: string, t: number): string {
  const x = parse(a), y = parse(b); t = clamp01(t)
  return css({ r: x.r + (y.r - x.r) * t, g: x.g + (y.g - x.g) * t, b: x.b + (y.b - x.b) * t, a: x.a + (y.a - x.a) * t })
}
/** The colour with alpha a (0..255, like QColor::setAlpha). */
export function alpha(c: string, a: number): string { const x = parse(c); return css({ ...x, a: a / 255 }) }
/** up / down / textDim for 0. */
export function signColor(v: number): string { const p = pal(); return v > 0 ? p.up : v < 0 ? p.down : p.textDim }
/** Diverging scale for heat maps: -1 → down, 0 → panelAlt, +1 → up. */
export function diverging(t: number): string {
  t = Math.max(-1, Math.min(1, t)); const p = pal()
  return t >= 0 ? mix(p.panelAlt, p.up, t) : mix(p.panelAlt, p.down, -t)
}
/** Zone band fills for 0–100 scores (0 = 0–20 … 4 = 80–100), measured on Risk Sentiment. */
export function zoneBand(z: number): string {
  const b = ['#3e2015', '#2b190f', '#14130a', '#182215', '#12312c']
  return map(b[Math.max(0, Math.min(4, z))])
}
/** Currency colours used by every FX-major chart. */
export function currencyColor(ccy: string): string {
  const k = ccy.toUpperCase()
  const c: Record<string, string> = { USD: '#5db963', EUR: '#387af8', GBP: '#00c6da', JPY: '#f7f6f6', CHF: '#b864c6', CAD: '#f05154', AUD: '#fba800', NZD: '#fceb50' }
  return c[k] ? map(c[k]) : pal().neutral
}

// ------------------------------------------------------------------------------------------------- fonts
// Bundled (public/fonts): JetBrains Mono (numbers, labels, titles), Inter (prose), Chakra Petch (display: country/city
// names, uppercase), Rajdhani (condensed: headlines, event/bank names). Sizes in CSS pixels, as the Qt app's.
export const FONT = { mono: '"JetBrains Mono", ui-monospace, monospace', sans: 'Inter, system-ui, sans-serif',
  display: '"Chakra Petch", sans-serif', condensed: 'Rajdhani, sans-serif' }
/** Canvas font strings: ctx.font = font.mono(12, 700). Letter spacing: ctx.letterSpacing = '1.7px'. */
export const font = {
  mono: (px: number, weight = 400) => `${weight} ${px}px ${FONT.mono}`,
  sans: (px: number, weight = 400) => `${weight} ${px}px ${FONT.sans}`,
  display: (px: number, weight = 700) => `${weight} ${px}px ${FONT.display}`,
  condensed: (px: number, weight = 600) => `${weight} ${px}px ${FONT.condensed}`,
}
