// Markets Watch: tones (the Qt app's WatchStyle), labels and row icons (WatchIcons), instrument catalogue access.
import { useEffect, useState } from 'react'
import { t } from '../../../core/i18n'
import { instruments, type Instrument } from '../../../core/quotes'
import { isDefault, isDark, roles } from '../../../core/theme'
import { M, mono, sans, cond, rrect, ellipse, poly, textIn, AL, R, lighter, darker, alpha, mix, type G } from '../kit/qp'
import { drawFlag, drawSvg } from '../kit/images'

export const wt = (s: string, ...a: unknown[]) => t('watch', s, ...a)

// ------------------------------------------------------------------------------------------------ catalogue
let catalogue: Instrument[] = []
const bySym = new Map<string, Instrument>()
export function find(s: string): Instrument | undefined {
  if (!s) return undefined
  const u = s.toUpperCase()
  return bySym.get(u) ?? catalogue.find((i) => i.yahoo.toUpperCase() === u)
}
export function allInstruments(): Instrument[] { return catalogue }
/** The catalogue (127 markets), loaded once. */
export function useCatalogue(): Instrument[] {
  const [l, set] = useState<Instrument[]>(catalogue)
  useEffect(() => {
    if (catalogue.length) return
    instruments().then((x) => { catalogue = x; x.forEach((i) => bySym.set(i.symbol.toUpperCase(), i)); set(x) }).catch(console.error)
  }, [])
  return l
}
export const MAJORS = ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD']
/** market::display */
export function display(s: string): string { const i = find(s); return i ? (i.category === 'Forex' ? `${i.base}/${i.quote}` : i.symbol) : s }

// ------------------------------------------------------------------------------------------------ colours
export const col = {
  page: () => M('#060402'),
  panel: () => M('#0c0601'), zebra: () => M('#140f05'), hover: () => M('#171106'), panelBorder: () => M('#433d22'), bracket: () => M('#877c50'),
  gold: () => M('#fdda11'), goldDark: () => M('#c19e00'), goldText: () => M('#e6d35f'), subtle: () => M('#1e1a14'), text: () => M('#f1f1ed'),
  symbol: () => M('#edeae3'), muted: () => M('#87847e'), label: () => M('#5a564e'), dim: () => M('#46413a'), up: () => M('#2dd5ee'), down: () => M('#e8625a'),
  sign: (v: number) => (v > 0 ? col.up() : v < 0 ? col.down() : col.muted()),
  sheetStrip: () => M('#0f0a02'), card: () => M('#080603'), cardBorder: () => M('#211d12'), cardRule: () => M('#272618'), cardTitle: () => M('#c8c4bc'),
  tileGrey: () => M('#272523'), tileRed: () => M('#471b18'), tileRedText: () => M('#f05040'), tileCyan: () => M('#0f3c42'), tileCyanText: () => M('#3fd8ea'),
  tileText: () => M('#c8c4bc'), tileLabel: () => M('#5a5551'),
  seriesBlue: () => M('#5a86d0'), seriesGold: () => (isDefault() ? '#f0c860' : roles().precious), seriesTeal: () => M('#57c8c7'),
  barPos: () => M('#168c98'), barNeg: () => M('#a2544d'), barNow: () => M('#ff827e'), candleUp: () => M('#00c4df'), candleDown: () => M('#ff6972'),
}
/** Text on a filled accent (active pill / segment). */
export const onAccentText = () => (isDefault() ? '#0b0800' : (getComputedStyle(document.documentElement).getPropertyValue('--on-accent').trim() || '#0b0800'))

// ------------------------------------------------------------------------------------------------ labels
const COUNTRY: Record<string, string> = {
  SPX: 'us', NDX: 'us', NASDAQ: 'us', DOW: 'us', RUT: 'us', VIX: 'us', DXY: 'us', TSX: 'ca', BOVESPA: 'br', DAX: 'de', FTSE: 'gb', CAC: 'fr',
  STOXX50: 'eu', IBEX: 'es', FTSEMIB: 'it', SMI: 'ch', AEX: 'nl', NIKKEI: 'jp', HSI: 'hk', SSEC: 'cn', ASX200: 'au', KOSPI: 'kr', SENSEX: 'in',
  US13W: 'us', US5Y: 'us', US10Y: 'us', US30Y: 'us',
}
export const countryOf = (s: string) => COUNTRY[s.toUpperCase()] ?? ''
export function currencyOf(s: string): string {
  const i = find(s)
  if (!i) return 'USD'
  if (i.category === 'Forex') return i.base
  if (i.category === 'Index') {
    const c: Record<string, string> = { ca: 'CAD', br: 'BRL', de: 'EUR', fr: 'EUR', eu: 'EUR', es: 'EUR', it: 'EUR', nl: 'EUR', gb: 'GBP', ch: 'CHF',
      jp: 'JPY', hk: 'HKD', cn: 'CNY', au: 'AUD', kr: 'KRW', in: 'INR' }
    return c[countryOf(s)] ?? 'USD'
  }
  return 'USD'
}
const CCY_NAMES: Record<string, string> = {
  USD: 'U.S. Dollar', EUR: 'Euro', GBP: 'British Pound', JPY: 'Japanese Yen', CHF: 'Swiss Franc', CAD: 'Canadian Dollar', AUD: 'Australian Dollar',
  NZD: 'New Zealand Dollar', CNH: 'Chinese Yuan (offshore)', MXN: 'Mexican Peso', ZAR: 'South African Rand', TRY: 'Turkish Lira', SEK: 'Swedish Krona',
  NOK: 'Norwegian Krone', SGD: 'Singapore Dollar', HKD: 'Hong Kong Dollar', PLN: 'Polish Zloty', INR: 'Indian Rupee', BRL: 'Brazilian Real',
}
export const currencyName = (c: string) => (CCY_NAMES[c] ? wt(CCY_NAMES[c]) : c)
/** "EUR/USD", "BTC/USD", "S&P 500", "AAPL" */
export function marketLabel(s: string): string {
  const i = find(s)
  if (!i) return s
  if (i.category === 'Forex') return `${i.base}/${i.quote}`
  if (i.category === 'Crypto') return i.symbol.slice(0, -3) + '/USD'
  if (i.category === 'Stock') return i.yahoo.includes('-') ? i.yahoo : i.symbol
  const short: Record<string, string> = { DOW: 'Dow Jones', VIX: 'VIX', DAX: 'DAX', GASOLINE: 'Gasoline (RBOB)' }
  return short[i.symbol] ?? i.name
}
export function categoryLabel(c: Instrument['category']): string {
  return { Forex: wt('Forex'), Index: wt('Indices'), Commodity: wt('Commodities'), Stock: wt('Stocks'), Crypto: wt('Crypto'), Bond: wt('Bonds') }[c]
}

// ------------------------------------------------------------------------------------------------ icons
function badge(g: G, x: number, y: number, d: number, s: string) {
  ellipse(g, x + d / 2, y + d / 2, d / 2, d / 2, M('#2a2722'))
  textIn(g, mono(6, 700), M('#8a867e'), R(x, y, d, d), AL.C, s.slice(0, 2).toUpperCase())
}
function disc(g: G, x: number, y: number, d: number, c: string) {
  const cx = x + d / 2, cy = y + d / 2
  const gr = g.createRadialGradient(cx - d * 0.2, cy - d * 0.25, 0, cx - d * 0.2, cy - d * 0.25, d * 0.75)
  gr.addColorStop(0, lighter(c, 150)); gr.addColorStop(1, darker(c, 115))
  ellipse(g, cx, cy, d / 2 - 0.4, d / 2 - 0.4, gr, darker(c, 160), 0.8)
}
function barrel(g: G, x: number, y: number, d: number) {
  const bx = x + d / 2 - d * 0.3, by = y + 0.5, bw = d * 0.6, bh = d - 1
  const dw = isDefault()
  const body = dw ? '#3d7fd6' : roles().energy
  rrect(g, bx, by, bw, bh, 1.2); g.fillStyle = body; g.fill()
  g.strokeStyle = dw ? '#9cc4f5' : lighter(body, 160); g.lineWidth = 0.9
  for (const k of [0.33, 0.66]) { g.beginPath(); g.moveTo(bx, by + bh * k); g.lineTo(bx + bw, by + bh * k); g.stroke() }
}
function flame(g: G, x: number, y: number, d: number) {
  const cx = x + d / 2, w = d * 0.36, top = y + 0.5, bot = y + d - 0.5
  g.beginPath(); g.moveTo(cx, top)
  g.bezierCurveTo(cx + w * 1.4, top + d * 0.35, cx + w * 1.3, bot, cx, bot)
  g.bezierCurveTo(cx - w * 1.3, bot, cx - w * 1.4, top + d * 0.45, cx - w * 0.2, top + d * 0.3)
  g.closePath()
  const gr = g.createLinearGradient(0, y, 0, y + d)
  if (isDefault()) { gr.addColorStop(0, '#ffb33a'); gr.addColorStop(1, '#f05a1e') } else { gr.addColorStop(0, lighter(roles().energy, 140)); gr.addColorStop(1, roles().energy) }
  g.fillStyle = gr; g.fill()
}
/** Width of the icon of a market at height h (pairs are wider). */
export function iconWidth(s: string, h: number): number {
  const i = find(s)
  if (!i) return h
  if (i.category === 'Forex') return Math.floor((h - 1) * 1.42) + 7
  if (i.category === 'Index' || i.category === 'Bond') return Math.floor((h - 1) * 1.42) + 1
  return h + 2
}
/** watch::instrumentIcon painted at (x, y): pair flags, index flag, coin logo, commodity glyph, stock monogram. */
export function drawIcon(g: G, s: string, x: number, y: number, h: number, bg = col.panel()) {
  const i = find(s)
  if (!i) return
  if (i.category === 'Forex') {
    const fh = h - 1, fw = Math.floor(fh * 1.42)
    drawFlag(g, i.base, x, y, fw, fh - 1)
    g.fillStyle = bg; g.fillRect(x + 6, y + 0.5, fw + 1, fh + 0.5)
    drawFlag(g, i.quote, x + 7, y + 1, fw, fh)
  } else if (i.category === 'Index' || i.category === 'Bond') {
    const c = countryOf(i.symbol), fw = Math.floor((h - 1) * 1.42)
    if (c) drawFlag(g, c, x, y + 1, fw, h - 2)
    else badge(g, x + (fw - h) / 2 + 1, y, h, i.symbol)
  } else if (i.category === 'Crypto') {
    const coin = i.symbol.slice(0, -3).toLowerCase()
    if (drawSvg(g, `/watch/crypto/${coin}.svg`, x + 1, y, h, h) === 'missing') badge(g, x + 1, y, h, coin)
  } else if (i.category === 'Commodity') {
    const dw = isDefault(), sx = x + 1
    if (i.symbol === 'XAUUSD') disc(g, sx, y, h, dw ? '#e0a82a' : roles().precious)
    else if (i.symbol === 'XAGUSD') disc(g, sx, y, h, dw ? '#b8c0cc' : mix(roles().precious, roles().text, 0.6))
    else if (i.symbol === 'COPPER') disc(g, sx, y, h, dw ? '#e07848' : roles().industrial)
    else if (i.symbol === 'WTI' || i.symbol === 'BRENT') barrel(g, sx, y, h)
    else if (i.symbol === 'NATGAS') flame(g, sx, y, h)
    else badge(g, sx, y, h, i.name)
  } else {
    ellipse(g, x + 1 + h / 2, y + h / 2, h / 2, h / 2, M('#e8e4dc'))
    textIn(g, sans(Math.floor(h * 0.62), 900), M('#14100a'), R(x + 1, y, h, h - 0.5), AL.C, i.symbol.slice(0, 1))
  }
}
export const stockNameColor = () => M(isDark() ? '#3b372f' : '#5a564e')
export { alpha, cond }
