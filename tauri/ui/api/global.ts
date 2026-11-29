// Typed wrappers of the global domain (Rust: crates/dw-global): the user's clock (DW_TZ / DW_NOW hooks), the four FX
// sessions, day segments and overlaps, and the currency strength of the eight majors (+ helpers to read it and move its
// last bar with live quotes, as the Qt FxStrength does).
import { call } from '../core/ipc'
import { t } from '../core/i18n'
import { isDefault, isDark, roles, mix, map } from '../core/theme'
import type { Quote } from '../core/quotes'

// ------------------------------------------------------------------------------------------------ clock
export interface ClockInfo { zone: string; offsetMs: number; nowUtc: string; offsetLabel: string }
export const clock = { info: () => call<ClockInfo>('clock.info') }
let clockOffset = 0
let clockZone = Intl.DateTimeFormat().resolvedOptions().timeZone
/** Loads the clock hooks once (call at page start); nowMs() and userZone() follow them afterwards. */
export async function loadClock(): Promise<ClockInfo> {
  const c = await clock.info()
  clockOffset = c.offsetMs; clockZone = c.zone
  return c
}
export const nowMs = () => Date.now() + clockOffset
export const userZone = () => clockZone

// ------------------------------------------------------------------------------------------------ sessions
export interface Session {
  id: 'sydney' | 'tokyo' | 'london' | 'newyork'; name: string; nameText: string; tz: string; open: string; close: string; flag: string
  bright: string; bar: string; barText: string; arc: string; accent: string; lat: number; lon: number; shortName: string
}
export interface Span { open: string; close: string }
export interface SessionState { id: string; name: string; open: boolean; current: Span | null; next: Span | null; hours: string; seconds: number | null }
export interface SessionsState { utc: string; zone: string; offsetLabel: string; sessions: SessionState[]; live: number; status: string }
export interface DaySegment { startMin: number; endMin: number; span: Span }
export interface Overlap { startMin: number; endMin: number; sessions: number[] }
export interface SessionDay { day: string; zone: string; segments: DaySegment[][]; overlaps: Overlap[]; nowMin: number | null }
export const sessions = {
  list: () => call<Session[]>('sessions.list'),
  /** Open / next spans, live count and the status line ("LONDON · NEW YORK OVERLAP") at utc (default: now). */
  state: (utc?: string) => call<SessionsState>('sessions.state', { utc }),
  /** Segments of each session on a day of a zone (default: today, the user's zone), minutes 0..1440. */
  day: (day?: string, zone?: string) => call<SessionDay>('sessions.day', { day, zone }),
}
/** "1d 22h 41m"; under one hour "41m 12s". */
export function countdown(secs: number): string {
  secs = Math.max(0, Math.floor(secs))
  const d = Math.floor(secs / 86400), h = Math.floor((secs % 86400) / 3600), m = Math.floor((secs % 3600) / 60), s = secs % 60
  if (d > 0) return t('global', '%1d %2h %3m', d, h, m)
  if (h > 0) return t('global', '%1h %2m', h, m)
  return t('global', '%1m %2s', m, String(s).padStart(2, '0'))
}
export type Tone = 'bright' | 'bar' | 'barText' | 'arc' | 'accent'
/** Session colours in the current theme (Deepwater: the measured colours; other themes: four hue-distinct bases). */
export function sessionColour(s: Session, tone: Tone): string {
  if (isDefault()) return s[tone]
  const dark = isDark(), r = roles()
  const base = s.id === 'sydney' ? (dark ? '#a78bfa' : '#7a5bd0') : s.id === 'tokyo' ? r.down : s.id === 'london' ? r.up : dark ? '#e3c23a' : '#b07d10'
  switch (tone) {
    case 'bright': return base
    case 'bar': return mix(base, r.panel, dark ? 0.35 : 0.15)
    case 'arc': return mix(base, r.panel, dark ? 0.5 : 0.45)
    case 'accent': return mix(base, r.panel, 0.4)
    case 'barText': return dark ? mix(base, '#000000', 0.7) : '#ffffff'
  }
  return map(base)
}

// ------------------------------------------------------------------------------------------------ FX strength
export type Timeframe = 'M5' | 'M15' | 'H1' | 'H4' | 'D1' | 'W1'
export const TIMEFRAMES: Timeframe[] = ['M5', 'M15', 'H1', 'H4', 'D1', 'W1']
export const TIMEFRAME_LABELS = ['5m', '15m', '1H', '4H', 'D', 'W']
export const TIMEFRAME_SECONDS: Record<Timeframe, number> = { M5: 300, M15: 900, H1: 3600, H4: 14400, D1: 86400, W1: 7 * 86400 }
export const TIMEFRAME_REFRESH_SEC: Record<Timeframe, number> = { M5: 120, M15: 300, H1: 600, H4: 1800, D1: 1800, W1: 3600 }
export interface FxPair { symbol: string; base: number; quote: number }
export interface Strength {
  timeframe: Timeframe; currencies: string[]; pairs: FxPair[]; times: number[]; close: (number | null)[][]
  error: string; loaded: number; total: number; sourceNote: string; loadedAt: string | null
}
export const fxStrength = {
  /** From memory while younger than the timeframe's refresh period (refresh: reload). Progress: 'fxStrength' events. */
  load: (timeframe: Timeframe, refresh = false) => call<Strength>('fxStrength.load', { timeframe, refresh }),
  info: () => call<{ currencies: string[]; timeframes: string[]; pairs: FxPair[] }>('fxStrength.info'),
}
/** % strength of currency index `ccy` since bar `from` at bar `i` (mean of its moves against the seven others). */
export function strengthValue(s: Strength, ccy: number, from: number, i: number): number | null {
  let sum = 0, n = 0
  s.pairs.forEach((pr, p) => {
    if (pr.base !== ccy && pr.quote !== ccy) return
    const a = s.close[p]?.[from], b = s.close[p]?.[i]
    if (!(a != null && b != null && a > 0 && b > 0)) return
    sum += pr.base === ccy ? b / a - 1 : a / b - 1
    n++
  })
  return n ? (sum / n) * 100 : null
}
const london = new Intl.DateTimeFormat('en-GB', { timeZone: 'Europe/London', year: 'numeric', month: '2-digit', day: '2-digit' })
/** Bar bucket of a UTC second (days / weeks on the London date; Saturday → Friday, Sunday → Monday). */
export function bucket(tSec: number, tf: Timeframe): number {
  if (tf === 'D1' || tf === 'W1') {
    const p = london.formatToParts(new Date(tSec * 1000))
    const g = (k: string) => Number(p.find((x) => x.type === k)!.value)
    let day = Math.floor(Date.UTC(g('year'), g('month') - 1, g('day')) / 86400000)
    const dow = ((day + 3) % 7 + 7) % 7   // 0 = Monday
    if (dow === 5) day -= 1; else if (dow === 6) day += 1
    if (tf === 'D1') return day * 86400
    return (day - (((day + 3) % 7 + 7) % 7)) * 86400
  }
  const s = TIMEFRAME_SECONDS[tf]
  return Math.floor(tSec / s) * s
}
/** Moves the last bar with live quotes (a new bar starts when a quote falls in the next bucket). True when changed. */
export function applyQuotes(s: Strength, quotes: Quote[]): boolean {
  if (!s.times.length) return false
  let any = false
  for (const q of quotes) {
    const p = s.pairs.findIndex((x) => x.symbol === q.symbol)
    if (p < 0 || q.price == null || !q.time) continue
    const b = bucket(q.time, s.timeframe)
    const last = s.times[s.times.length - 1]
    if (b < last) continue
    if (b > last) {
      if (b - last > 8 * TIMEFRAME_SECONDS[s.timeframe] && (s.timeframe !== 'D1' && s.timeframe !== 'W1')) continue   // a gap (weekend)
      s.times.push(b)
      for (const c of s.close) c.push(c[c.length - 1])
    }
    s.close[p][s.close[p].length - 1] = q.price
    any = true
  }
  return any
}
