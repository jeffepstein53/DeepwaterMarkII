// Time helpers of the Global pages: wall-clock parts in any IANA zone (Intl), UTC offsets ("UTC+1", "UTC+5:30"),
// positions on a day's 24 h axis (DST-scaled, as global::dayMinutes) and Qt's date format strings ("ddd d MMM",
// "dddd, d MMMM yyyy") in the interface language.
import { locale } from '../../core/i18n'

export interface Parts { y: number; mo: number; d: number; h: number; mi: number; s: number; dow: number /* 1 Monday … 7 Sunday */ }
const fmts = new Map<string, Intl.DateTimeFormat>()
function fmt(zone: string) {
  let f = fmts.get(zone)
  if (!f) {
    try { f = new Intl.DateTimeFormat('en-US', { timeZone: zone || undefined, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', weekday: 'short' }) }
    catch { f = new Intl.DateTimeFormat('en-US', { hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', weekday: 'short' }) }
    fmts.set(zone, f)
  }
  return f
}
const DOW: Record<string, number> = { Mon: 1, Tue: 2, Wed: 3, Thu: 4, Fri: 5, Sat: 6, Sun: 7 }
/** Wall-clock parts of the UTC instant t (ms) in `zone` ('' = the system zone). */
export function zoned(t: number, zone = ''): Parts {
  if (!zone) { const d = new Date(t); return { y: d.getFullYear(), mo: d.getMonth() + 1, d: d.getDate(), h: d.getHours(), mi: d.getMinutes(), s: d.getSeconds(), dow: ((d.getDay() + 6) % 7) + 1 } }
  const p: Record<string, string> = {}
  for (const x of fmt(zone).formatToParts(new Date(t))) p[x.type] = x.value
  return { y: +p.year, mo: +p.month, d: +p.day, h: +p.hour % 24, mi: +p.minute, s: +p.second, dow: DOW[p.weekday] ?? 1 }
}
/** Offset of the zone at t, minutes east of UTC. */
export function offsetMin(t: number, zone = ''): number {
  if (!zone) return -new Date(t).getTimezoneOffset()
  const p = zoned(t, zone)
  return Math.round((Date.UTC(p.y, p.mo - 1, p.d, p.h, p.mi, p.s) - Math.floor(t / 1000) * 1000) / 60000)
}
/** "UTC-5", "UTC+5:30", "UTC" (wire::utcLabel / global::utcOffsetLabel). */
export function offsetLabel(t: number, zone = ''): string {
  const off = offsetMin(t, zone)
  if (off === 0) return 'UTC'
  const a = Math.abs(off), h = Math.floor(a / 60), m = a % 60
  return `UTC${off < 0 ? '-' : '+'}${h}${m ? ':' + String(m).padStart(2, '0') : ''}`
}
/** The UTC instant of a wall-clock time in a zone. */
export function localToUtc(y: number, mo: number, d: number, h: number, mi: number, zone = ''): number {
  if (!zone) return new Date(y, mo - 1, d, h, mi).getTime()
  const base = Date.UTC(y, mo - 1, d, h, mi)
  let t = base
  for (let i = 0; i < 3; i++) t = base - offsetMin(t, zone) * 60000
  return t
}
/** Position of t on its own day's 24 h axis, minutes 0..1440 (scaled on 23 h / 25 h days). */
export function dayMinutes(t: number, zone = ''): number {
  const p = zoned(t, zone)
  const d0 = localToUtc(p.y, p.mo, p.d, 0, 0, zone)
  const nx = new Date(Date.UTC(p.y, p.mo - 1, p.d + 1))
  const d1 = localToUtc(nx.getUTCFullYear(), nx.getUTCMonth() + 1, nx.getUTCDate(), 0, 0, zone)
  return d1 > d0 ? ((t - d0) / (d1 - d0)) * 1440 : 0
}
const two = (n: number) => String(n).padStart(2, '0')
/** "HH:mm" / "HH:mm:ss" in a zone. */
export const hm = (t: number, zone = '') => { const p = zoned(t, zone); return `${two(p.h)}:${two(p.mi)}` }
export const hms = (t: number, zone = '') => { const p = zoned(t, zone); return `${two(p.h)}:${two(p.mi)}:${two(p.s)}` }
/** ISO date "YYYY-MM-DD" of t in a zone. */
export const isoDay = (t: number, zone = '') => { const p = zoned(t, zone); return `${p.y}-${two(p.mo)}-${two(p.d)}` }

const names = new Map<string, string[]>()
function nameList(kind: 'dddd' | 'ddd' | 'MMMM' | 'MMM'): string[] {
  const k = `${locale()}|${kind}`
  let l = names.get(k)
  if (!l) {
    if (kind === 'dddd' || kind === 'ddd') {
      const f = new Intl.DateTimeFormat(locale(), { weekday: kind === 'dddd' ? 'long' : 'short', timeZone: 'UTC' })
      l = [1, 2, 3, 4, 5, 6, 7].map((i) => f.format(new Date(Date.UTC(2024, 0, i))))   // 2024-01-01 is a Monday
    } else {
      const f = new Intl.DateTimeFormat(locale(), { month: kind === 'MMMM' ? 'long' : 'short', timeZone: 'UTC' })
      l = Array.from({ length: 12 }, (_, i) => f.format(new Date(Date.UTC(2024, i, 15))))
    }
    names.set(k, l)
  }
  return l
}
/** Qt's QLocale::toString(date, format) for the tokens dddd ddd dd d MMMM MMM MM M yyyy yy HH H mm ss and '…' quotes. */
export function qtFormat(p: Parts, format: string): string {
  let out = ''
  for (let i = 0; i < format.length;) {
    const ch = format[i]
    if (ch === "'") {
      const j = format.indexOf("'", i + 1)
      if (j === i + 1) { out += "'"; i += 2; continue }
      out += format.slice(i + 1, j < 0 ? undefined : j); i = j < 0 ? format.length : j + 1; continue
    }
    let n = 1
    while (format[i + n] === ch) n++
    const run = n
    i += n
    switch (ch) {
      case 'd': out += run >= 4 ? nameList('dddd')[p.dow - 1] : run === 3 ? nameList('ddd')[p.dow - 1] : run === 2 ? two(p.d) : String(p.d); break
      case 'M': out += run >= 4 ? nameList('MMMM')[p.mo - 1] : run === 3 ? nameList('MMM')[p.mo - 1] : run === 2 ? two(p.mo) : String(p.mo); break
      case 'y': out += run >= 4 ? String(p.y) : two(p.y % 100); break
      case 'H': case 'h': out += run >= 2 ? two(p.h) : String(p.h); break
      case 'm': out += run >= 2 ? two(p.mi) : String(p.mi); break
      case 's': out += run >= 2 ? two(p.s) : String(p.s); break
      default: out += ch.repeat(run)
    }
  }
  return out
}
/** qtFormat of an instant in a zone. */
export const fmtAt = (t: number, format: string, zone = '') => qtFormat(zoned(t, zone), format)
/** qtFormat of a calendar date "YYYY-MM-DD". */
export function fmtDay(iso: string, format: string): string {
  const [y, mo, d] = iso.slice(0, 10).split('-').map(Number)
  const dow = ((new Date(Date.UTC(y, mo - 1, d)).getUTCDay() + 6) % 7) + 1
  return qtFormat({ y, mo, d, h: 0, mi: 0, s: 0, dow }, format)
}
/** ISO week number of a date "YYYY-MM-DD" (QDate::weekNumber). */
export function weekNumber(iso: string): number {
  const [y, mo, d] = iso.split('-').map(Number)
  const t = Date.UTC(y, mo - 1, d)
  const dn = (new Date(t).getUTCDay() + 6) % 7
  const thu = t + (3 - dn) * 86400000
  const y0 = Date.UTC(new Date(thu).getUTCFullYear(), 0, 1)
  return 1 + Math.floor((thu - y0) / 86400000 / 7)
}
/** A date "YYYY-MM-DD" moved by n days. */
export function addDays(iso: string, n: number): string {
  const [y, mo, d] = iso.split('-').map(Number)
  const t = new Date(Date.UTC(y, mo - 1, d + n))
  return `${t.getUTCFullYear()}-${two(t.getUTCMonth() + 1)}-${two(t.getUTCDate())}`
}
