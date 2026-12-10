// Charts tab — the helpers of quant-terminal public/js/api.js (MIT, Copyright (c) 2026 Lewis Jackson —
// docs/charts/NOTICE.md) as the Qt port has them (src/pages/charts/Format.{h,cpp}, DataText.cpp): fmtPrice, fmtNum,
// fmtPct, esc, ticker, exchange, download, plus the timeframe helpers of lib/series.js and tx(), the display-time French
// of texts built in English by the data layer (Rust).
import { t, lang, fill, frContext } from '../../core/i18n'
import { inTauri } from '../../core/ipc'

/** QCoreApplication::translate("charts", …) */
// Qt's disambiguated messages (translate("charts", text, comment)): i18n/fr.json keeps them under "text\u0004comment",
// and the plain message of such a text under "text\u0004" (scripts/i18n.mjs).
// (frContext: i18n.ts loads fr.json only for French)
export const tr = (text: string, ...args: unknown[]) => { const f = lang() === 'fr' ? frContext('charts')[text + '\u0004'] : undefined; return f ? fill(f, args) : t('charts', text, ...args) }
/** translate("charts", text, comment) */
export const trc = (text: string, comment: string, ...args: unknown[]) => fill((lang() === 'fr' && frContext('charts')[text + '\u0004' + comment]) || text, args)

export const esc = (s: unknown) =>
  String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] as string)

/** "BINANCE:BTCUSDT" → "BTCUSDT"; a spread "SPREAD:BINANCE:BTCUSDT / BINANCE:ETHUSDT" → "BTCUSDT/ETHUSDT". */
export const ticker = (id: string) => {
  const s = String(id || '')
  if (s.startsWith('SPREAD:')) return s.slice(7).split(' ').map((x) => (x.includes(':') ? x.split(':').pop() : x)).join('')
  return s.split(':').pop() || ''
}
export const exchange = (id: string) => String(id || '').split(':')[0]

const nfCache = new Map<string, Intl.NumberFormat>()
/** JS v.toLocaleString(undefined, {min, max}) in en-US (Deepwater keeps the English grouping in both languages). */
export function localeNumber(v: number, minFrac: number, maxFrac: number) {
  const k = `${minFrac}|${maxFrac}`
  let f = nfCache.get(k)
  if (!f) nfCache.set(k, (f = new Intl.NumberFormat('en-US', { minimumFractionDigits: minFrac, maximumFractionDigits: maxFrac })))
  return f.format(v)
}
export function fmtNum(v: number | null | undefined, d = 2): string {
  if (v == null || !Number.isFinite(v)) return '—'
  const a = Math.abs(v)
  if (a >= 1e12) return `${(v / 1e12).toFixed(2)}T`
  if (a >= 1e9) return `${(v / 1e9).toFixed(2)}B`
  if (a >= 1e6) return `${(v / 1e6).toFixed(2)}M`
  if (a >= 1e4) return `${(v / 1e3).toFixed(1)}K`
  return v.toFixed(d)
}
export function fmtPrice(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return '—'
  const a = Math.abs(v)
  if (a >= 1e6) return fmtNum(v)
  const d = a >= 1000 ? 2 : a >= 1 ? (a >= 100 ? 2 : 4) : a >= 0.01 ? 6 : 8
  return localeNumber(v, Math.min(d, 2), d)
}
export const fmtPct = (v: number | null | undefined) => (v == null || !Number.isFinite(v) ? '—' : `${v >= 0 ? '+' : ''}${v.toFixed(2)}%`)

// ---------- timeframes (lib/series.js) ----------
const UNIT_SEC: Record<string, number> = { s: 1, m: 60, h: 3600, D: 86400, W: 604800, M: 2592000 }
export interface Tf { n: number; unit: string; seconds: number }
export function parseTf(tf: string): Tf {
  const m = /^(\d+)?([smhDWM])$/.exec(String(tf).trim())
  if (!m) throw new Error(`Bad timeframe "${tf}". Use forms like 1s, 5m, 4h, 1D, 1W, 1M.`)
  const n = Number(m[1] || 1)
  if (n < 1) throw new Error(`Bad timeframe "${tf}"`)
  return { n, unit: m[2], seconds: n * UNIT_SEC[m[2]] }
}
export const tfSeconds = (tf: string) => { try { return parseTf(tf).seconds } catch { return 86400 } }
export const isIntraday = (tf: string) => { try { return parseTf(tf).seconds < 86400 } catch { return false } }
/** Start of the bucket a bar at time t (UTC seconds) belongs to. */
export function bucketStart(t: number, tf: string): number {
  const { n, unit } = parseTf(tf)
  if (unit === 'M') {
    const d = new Date(t * 1000)
    const months = d.getUTCFullYear() * 12 + d.getUTCMonth()
    const start = months - (months % n)
    return Date.UTC(Math.floor(start / 12), start % 12, 1) / 1000
  }
  if (unit === 'W') {
    const day = Math.floor(t / 86400)
    const monday = day - ((day + 3) % 7)
    const week = Math.floor(monday / 7)
    return (monday - (week % n) * 7) * 86400
  }
  const size = n * UNIT_SEC[unit]
  return Math.floor(t / size) * size
}
// The CME group's futures trade for a date from 17:00 Chicago the evening before (Rust ind::ta::exchange_session): their
// days, weeks and months follow that session, as the VWAP and pivots computed in Rust do; anything else keeps UTC days.
const SESSION_EXCHANGES = new Set(['CME', 'CBOT', 'NYMEX', 'COMEX'])
const chicago = new Intl.DateTimeFormat('en-US', { timeZone: 'America/Chicago', hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric' })
/** The UTC midnight of the trading date of `t` (seconds) on `symbol`'s exchange, or null when it trades on UTC days. */
function tradingDay(t: number, symbol: string): number | null {
  const ex = symbol.split(':')[0]?.toUpperCase()
  if (!symbol.includes(':') || !SESSION_EXCHANGES.has(ex)) return null
  const p = Object.fromEntries(chicago.formatToParts(new Date(t * 1000)).map((x) => [x.type, x.value]))
  const y = +p.year, m = +p.month, d = +p.day, h = +p.hour
  if (![y, m, d, h].every(Number.isFinite)) return null
  // from 17:00 on, the next date's session
  return Date.UTC(y, m - 1, d + (h >= 17 ? 1 : 0)) / 1000
}

/** lib/indicators.js periodKey (session volume profile); with a symbol, on its exchange's trading days. */
export function periodKey(t: number, period: string, symbol = '') {
  const day0 = symbol ? tradingDay(t, symbol) : null
  if (day0 != null) t = day0
  const d = new Date(t * 1000)
  if (period === 'day') return `${d.getUTCFullYear()}-${d.getUTCMonth()}-${d.getUTCDate()}`
  if (period === 'month') return `${d.getUTCFullYear()}-${d.getUTCMonth()}`
  if (period === 'year') return `${d.getUTCFullYear()}`
  const day = Math.floor(t / 86400)
  return `w${Math.floor((day + 3) / 7)}`
}

let uidSeq = 0
/** chart.js newUid */
export const newUid = () => `i${Date.now().toString(36)}${(uidSeq++).toString(36)}`

/** /\(([^)]+)\)$/.exec(def.name)?.[1].split(" / ")[0] || def.name */
export const shortName = (name: string) => /\(([^)]+)\)$/.exec(name)?.[1].split(' / ')[0] || name

/** lib/series.js toCsv (byte for byte as quant-terminal). */
export function toCsv(bars: { time: number; open: number; high: number; low: number; close: number; volume?: number | null }[], extra: Record<string, (number | null)[]> = {}) {
  const keys = Object.keys(extra)
  const head = ['time', 'iso', 'open', 'high', 'low', 'close', 'volume', ...keys].join(',')
  const rows = bars.map((b, i) => [b.time, new Date(b.time * 1000).toISOString(), b.open, b.high, b.low, b.close, b.volume ?? '',
    ...keys.map((k) => { const v = extra[k][i]; return typeof v === 'number' && !Number.isNaN(v) ? v : '' })].join(','))
  return [head, ...rows].join('\n')
}

/** JS download(name, content): a save dialog in the app (Downloads proposed), the browser's download elsewhere. */
export async function download(name: string, content: string | Blob | Uint8Array, type = 'text/csv') {
  if (inTauri) {
    try {
      const { save } = await import('@tauri-apps/plugin-dialog')
      const path = await save({ defaultPath: name })
      if (!path) return
      const fs = await import('@tauri-apps/plugin-fs')
      if (typeof content === 'string') await fs.writeTextFile(path, content)
      else if (content instanceof Uint8Array) await fs.writeFile(path, content)
      else await fs.writeFile(path, new Uint8Array(await content.arrayBuffer()))
    } catch (e) { console.warn('[charts] download', e) }
    return
  }
  const blob = content instanceof Blob ? content : new Blob([content as BlobPart], { type })
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = name
  document.body.appendChild(a)
  a.click()
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove() }, 1000)
}

// ---------- tx: French of texts made in English by the data layer (DataText.cpp) ----------
const TEMPLATES = [
  '%1 couldn\'t be reached (%2)', '%1 returned HTTP %2', '%1 isn\'t reachable from here (trying again in a minute)',
  '%1 sent an answer that isn\'t JSON (%2)', 'No source could load this chart. %1', '%1: no data', 'Polygon can\'t build a %1 futures chart',
  '%1 can\'t build a %2 chart', 'Nasdaq has no data for %1', '"%1" isn\'t a spread', '"%1" isn\'t a symbol', '%1 sent no usable bid and ask',
  '%1 couldn\'t be reached', '%1 refused your key', 'your %1 plan doesn\'t include this', 'Your %1 plan doesn\'t include this',
  '%1 is rate limiting your key', '%1 returned an error', '%1 isn\'t answering right now, so this chart uses %2.', '%1, so this chart uses %2.',
  'Front contract %1 from your Polygon key, not joined to older contracts. Whether it\'s live depends on your Polygon futures plan.',
  'This chart follows %1, a token backed by real gold, until Yahoo\'s gold feed is back.', 'Your file, %1 %2 bars', '%1 / USDT perpetual',
  'There\'s no imported file called %1. Import it from the strategy tester\'s "Your own data" row.', 'Row %1: couldn\'t read the time "%2". %3',
  'Row %1: the position "%2" isn\'t one of 1 (long), 0 (flat) or -1 (short).', 'The file has %1 symbols (%2...). Import one symbol per file.',
  'Only %1 usable bars in the file. It needs at least 10.', '%1 has %2 bars, so it charts at %2 and longer.', 'Your file %1.csv',
  'Your own bars from %1.csv, built from its %2 bars.', 'Your own bars from %1.csv.', 'Signal: %1',
  'Few headlines mention %1 right now, so these are the latest crypto headlines', 'Headlines mentioning %1', 'No headlines found for %1',
  'Headlines for %1 from Nasdaq', 'Nasdaq has no financials for %1 (ETFs and funds don\'t file them).', 'Alert: %1 (price %2)',
  'Unknown operator "%1". Use one of %2', 'Webhook returned HTTP %1', 'failed: %1', '%1 is at or above %2', '%1 is at or below %2',
  '%1 is above %2', '%1 is below %2', '%1 crosses above %2', '%1 crosses below %2', '%1 crosses %2',
  // DataTextCore.cpp
  'Bar magnifier: lower-timeframe bars inside %1 of %2 bars%3', '%1% fee + %2% slippage per side%3', ' + %1% spread',
  '%1 Sharpe on data the settings were never picked on (needs above 0)',
  '%1 probability the edge is real after %2 tries on this data: %3 nearby settings and %4 other strategies (needs above 0.95)',
  '%1% chance the best of the %2 strategies tried on this data is below average on unseen data (needs under 50%)',
  '%1% chance the best-looking settings are below average on unseen data (needs under 50%)',
  '%1 probability the edge is real after %2 version%3 tried (needs above 0.95)', '%1% with double fees and %2% slippage a side%3 (needs above 0)',
  '%1% of nearby settings keep at least half the Sharpe (needs 60%+)', 'Custom indicator %1 took too long (stopped after %2 s)',
  '%1 is too long for Deepwater: at most %2 (%3 per bar, one value per bar is expected)', 'an object with %1 keys', 'a list of %1 values',
  'This indicator doesn\'t follow the format (docs/custom-indicators.md):\n- %1', 'calc() stopped with an error on test bars: %1',
  'markers: each needs a time in seconds, a position (%1) and a shape (%2)', 'input %1: %2', 'output %1: %2', '`type` must be one of %1',
  'a source input\'s default must be one of %1', '`%1` must be a number', '%1\n- %2',
  // generic, last
  '%1: %2', '%1 and %2', '%1 or %2',
]
let compiled: { re: RegExp; order: number[]; src: string }[] | null = null
function templates() {
  if (compiled) return compiled
  compiled = TEMPLATES.map((s) => {
    const order: number[] = []
    let pattern = '^', last = 0
    for (const m of s.matchAll(/%(\d)/g)) {
      pattern += s.slice(last, m.index).replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '([\\s\\S]*?)'
      order.push(Number(m[1]))
      last = (m.index ?? 0) + m[0].length
    }
    pattern += s.slice(last).replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '$'
    return { re: new RegExp(pattern), order, src: s }
  })
  return compiled
}
function translateText(s: string, depth: number): string {
  if (!s) return s
  const e = t('charts', s)
  if (e !== s || depth > 12) return e
  if (s.includes(' | ')) return s.split(' | ').map((p) => translateText(p, depth + 1)).join(' | ')
  for (const tp of templates()) {
    const m = tp.re.exec(s)
    if (!m) continue
    const fr = t('charts', tp.src)
    const args = new Map<number, string>()
    tp.order.forEach((n, k) => args.set(n, translateText(m[k + 1], depth + 1)))
    return fr.replace(/%(\d)/g, (all, d) => (args.has(Number(d)) ? args.get(Number(d))! : all))
  }
  return s
}
const txCache = new Map<string, string>()
/** French, at display time, of a text made in English by dw-charts (errors, notes, alert texts). */
export function tx(english: string): string {
  if (lang() !== 'fr' || !english) return english
  const hit = txCache.get(english)
  if (hit !== undefined) return hit
  const out = translateText(english, 0)
  if (txCache.size > 4000) txCache.clear()
  txCache.set(english, out)
  return out
}

/** Element helper: h('div', {class: 'x'}, ...children) */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, any> = {}, ...kids: (Node | string | null | undefined | false)[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag)
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue
    if (k === 'class') el.className = v
    else if (k === 'style' && typeof v === 'object') Object.assign(el.style, v)
    else if (k.startsWith('on') && typeof v === 'function') (el as any)[k.toLowerCase()] = v
    else if (k === 'html') el.innerHTML = v
    else if (k === 'text') el.textContent = v
    else el.setAttribute(k, v === true ? '' : String(v))
  }
  for (const c of kids) if (c != null && c !== false) el.append(c)
  return el
}
export const $ = <T extends Element = HTMLElement>(s: string, el: ParentNode) => el.querySelector(s) as T
export const $$ = <T extends Element = HTMLElement>(s: string, el: ParentNode) => [...el.querySelectorAll(s)] as T[]

/** A date as the Qt port's localeDate: M/D/YYYY in English, DD/MM/YYYY in French (local time). */
export function localeDate(ms: number): string {
  const d = new Date(ms)
  const two = (k: number) => String(k).padStart(2, '0')
  return lang() === 'fr' ? `${two(d.getDate())}/${two(d.getMonth() + 1)}/${d.getFullYear()}` : `${d.getMonth() + 1}/${d.getDate()}/${d.getFullYear()}`
}
/** A whole number as QLocale().toString: 3,000 in English, 3 000 in French. */
export function localeNum(n: number): string { return Math.round(n).toLocaleString(lang() === 'fr' ? 'fr-FR' : 'en-US') }
/** A time as the Qt port's localeDateTime: "M/D/YYYY, h:mm:ss AM" in English, "DD/MM/YYYY HH:mm:ss" in French (local time). */
export function localeDateTime(ms: number): string {
  const d = new Date(ms)
  const two = (k: number) => String(k).padStart(2, '0')
  if (lang() === 'fr') return `${localeDate(ms)} ${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`
  const h = d.getHours(), h12 = h % 12 === 0 ? 12 : h % 12
  return `${localeDate(ms)}, ${h12}:${two(d.getMinutes())}:${two(d.getSeconds())} ${h < 12 ? 'AM' : 'PM'}`
}

/** Base64 → bytes (the order-flow heatmaps' pixels, up to a few MB a frame): the browser's own decoder when it has one,
 *  else a plain loop (Uint8Array.from with a callback per byte is several times slower). */
export function base64Bytes(s: string): Uint8Array {
  const native = (Uint8Array as any).fromBase64
  if (typeof native === 'function') { try { return native(s) } catch { /* the loop below */ } }
  const bin = atob(s), out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out
}
