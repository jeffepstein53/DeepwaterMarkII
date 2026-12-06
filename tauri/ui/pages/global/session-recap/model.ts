// Data behind Global › Session Recap (port of the Qt app's src/pages/global/session-recap/RecapModel): 15-minute bars
// of 12 tracked markets (Yahoo, 60 days), the session / week windows (wire.sessions), releases (the economic calendar)
// and wire headlines (wire archive), and the rule-based "automated read" (no model), EN or FR.
import { t } from '../../../core/i18n'
import { candles, type Series } from '../../../api/market'
import type { Session as WireSession, WireItem } from '../../../api/wire'
import { zoned, addDays, weekNumber, fmtAt } from '../time'

export interface Asset { symbol: string; name: string; section: string; decimals: number; hint: string }
// Index futures (around the clock) so Tokyo and London sessions have index bars too.
export const ASSETS: Asset[] = [
  { symbol: 'ES=F', name: 'S&P 500', section: 'INDICES', decimals: 1, hint: 'E-mini S&P 500 futures (Yahoo ES=F)' },
  { symbol: 'XAUUSD', name: 'Gold', section: 'METALS', decimals: 1, hint: 'Gold futures (Yahoo GC=F)' },
  { symbol: 'EURUSD', name: 'EUR/USD', section: 'FOREX', decimals: 4, hint: 'EUR/USD spot (Yahoo EURUSD=X)' },
  { symbol: 'BTCUSD', name: 'Bitcoin', section: 'CRYPTO', decimals: 1, hint: 'Bitcoin in USD (Yahoo BTC-USD)' },
  { symbol: 'NQ=F', name: 'Nasdaq 100', section: 'INDICES', decimals: 1, hint: 'E-mini Nasdaq 100 futures (Yahoo NQ=F)' },
  { symbol: 'XAGUSD', name: 'Silver', section: 'METALS', decimals: 2, hint: 'Silver futures (Yahoo SI=F)' },
  { symbol: 'USDJPY', name: 'USD/JPY', section: 'FOREX', decimals: 2, hint: 'USD/JPY spot (Yahoo USDJPY=X)' },
  { symbol: 'ETHUSD', name: 'Ethereum', section: 'CRYPTO', decimals: 1, hint: 'Ether in USD (Yahoo ETH-USD)' },
  { symbol: 'YM=F', name: 'Dow Jones', section: 'INDICES', decimals: 1, hint: 'E-mini Dow futures (Yahoo YM=F)' },
  { symbol: 'WTI', name: 'WTI Crude', section: 'ENERGY', decimals: 2, hint: 'WTI crude futures (Yahoo CL=F)' },
  { symbol: 'EURGBP', name: 'EUR/GBP', section: 'FOREX', decimals: 4, hint: 'EUR/GBP spot (Yahoo EURGBP=X)' },
  { symbol: 'NATGAS', name: 'Natural Gas', section: 'ENERGY', decimals: 3, hint: 'Henry Hub natural gas futures (Yahoo NG=F)' },
]
/** Display name in the interface language ("Gold" → "Or"). */
export const assetName = (i: number) => t('wire', ASSETS[i].name)
export const SECTIONS = ['INDICES', 'METALS', 'FOREX', 'CRYPTO', 'ENERGY']

// ------------------------------------------------------------------------------------------------ windows
export interface Window {
  week: boolean
  session: WireSession | null   // when !week
  monday: string                // when week, "YYYY-MM-DD"
  start: number; end: number    // UTC ms
}
export const winKey = (w: Window) => (w.week ? 'W' + w.monday : w.session!.key)
export const winCode = (w: Window) => (w.week ? 'WEEK' : w.session!.code)
export const winFlag = (w: Window) => (w.week ? '' : w.session!.flag)
export const winTitle = (w: Window) => (w.week ? t('wire', 'WEEK %1', weekNumber(w.monday)) : t('wire', '%1 SESSION', w.session!.name))
export const winLive = (w: Window, now = Date.now()) => now >= w.start && now < w.end
export const bucketMinutes = (w: Window) => (w.week ? 120 : 15)

export function sessionWindows(sessions: WireSession[]): Window[] {
  return sessions.map((s) => ({ week: false, session: s, monday: '', start: Date.parse(s.start), end: Date.parse(s.end) }))
}
/** Weeks (newest first): a week starts with Tokyo's Monday session and ends with New York's Friday close. `sessions`
 *  covers the weeks asked (Tokyo Mondays and New York Fridays). */
export function weekWindows(weeks: number, sessions: WireSession[], now = Date.now()): Window[] {
  // a week starts with Tokyo's Monday session: "today" in Tokyo, not the local date
  const tk = zoned(now, 'Asia/Tokyo')
  const today = `${tk.y}-${String(tk.mo).padStart(2, '0')}-${String(tk.d).padStart(2, '0')}`
  let mon = addDays(today, 1 - tk.dow)
  const out: Window[] = []
  for (let i = 0; i < weeks; i++, mon = addDays(mon, -7)) {
    const tok = sessions.find((s) => s.market === 'Tokyo' && s.date === mon)
    const ny = sessions.find((s) => s.market === 'NewYork' && s.date === addDays(mon, 4))
    if (!tok) continue
    const start = Date.parse(tok.start)
    const end = ny ? Date.parse(ny.end) : NaN
    if (start > now || !Number.isFinite(end)) continue
    out.push({ week: true, session: null, monday: mon, start, end })
  }
  return out
}

// ------------------------------------------------------------------------------------------------ bars
export interface Stat { open: number; close: number; hi: number; lo: number; chg: number; t: number[]; c: number[] }
export const statOk = (s: Stat | undefined): s is Stat => !!s && Number.isFinite(s.chg)
export class Model {
  series: Series[] = ASSETS.map((a) => ({ symbol: a.symbol, interval: '15m', range: '60d', bars: [], error: '', stale: false, timezone: '' }))
  pending = 0; ok = 0; started = false; error = ''
  private gen = 0
  private fullAt: number[] = []
  loaded() { return this.pending === 0 && this.started }
  /** (Re)fetches the 12 series; live → short cache. Calls changed() once, when all the series have answered. */
  load(live: boolean, changed: () => void) {
    this.started = true
    this.pending = ASSETS.length
    this.ok = 0; this.error = ''
    const gen = ++this.gen
    // a live refresh of a series loaded fully in the last 4 days asks only for its last 5 days (a few hundred bars, not
    // ~4000) and puts them over the end of what it has
    const now = Date.now()
    ASSETS.forEach((a, i) => {
      const had = this.series[i], tail = live && had.bars.length > 0 && now - (this.fullAt[i] ?? 0) < 4 * 86400_000
      candles(a.symbol, '15m', tail ? '5d' : '60d', live ? 90 : 900).then((s) => {
        if (!tail || s.error || !s.bars.length) return s
        const first = s.bars[0].t
        return { ...s, range: had.range, bars: had.bars.filter((b) => b.t < first).concat(s.bars) }
      }, (e) => ({ ...this.series[i], bars: [], error: String(e?.message ?? e) } as Series)).then((s) => {
        if (gen !== this.gen) return
        const good = !s.error && s.bars.length > 0
        if (good && !tail) this.fullAt[i] = now
        if (good || !this.series[i].bars.length) this.series[i] = s
        if (!good && !this.error) this.error = a.name + ': ' + s.error
        this.ok = this.series.filter((x) => !x.error && x.bars.length).length
        if (--this.pending <= 0) { this.pending = 0; changed() }
      })
    })
  }
  stats(w: Window): Stat[] {
    const a = w.start / 1000, b = w.end / 1000
    return this.series.map((sr) => {
      const bars = sr.bars
      let lo = 0, hi = bars.length
      while (lo < hi) { const m = (lo + hi) >> 1; if (bars[m].t < a) lo = m + 1; else hi = m }
      const s: Stat = { open: NaN, close: NaN, hi: NaN, lo: NaN, chg: NaN, t: [], c: [] }
      for (let k = lo; k < bars.length && bars[k].t < b; k++) {
        const x = bars[k]
        if (!s.t.length) s.open = x.o
        s.t.push(x.t); s.c.push(x.c)
        s.close = x.c
        s.hi = Number.isFinite(s.hi) ? Math.max(s.hi, x.c) : x.c
        s.lo = Number.isFinite(s.lo) ? Math.min(s.lo, x.c) : x.c
      }
      if (s.t.length >= 2 && s.open > 0) s.chg = (s.close / s.open - 1) * 100
      return s
    })
  }
  topMover(s: Stat[]): number {
    let best = -1
    s.forEach((x, i) => { if (statOk(x) && (best < 0 || Math.abs(x.chg) > Math.abs(s[best].chg))) best = i })
    return best
  }
}

// ------------------------------------------------------------------------------------------------ releases, wire
export interface Release { time: number; currency: string; title: string; impact: number; actual: string; forecast: string; previous: string }
export function assetTag(h: string): string {
  const m: [RegExp, string][] = [
    [/\b(WTI|crude|oil)\b/i, 'WTI'], [/\bnat(ural)?\s?gas\b/i, 'NATGAS'], [/\bgold\b/i, 'GOLD'], [/\bsilver\b/i, 'SILVER'],
    [/\b(bitcoin|BTC)\b/i, 'BTC'], [/\b(ether|ethereum|ETH)\b/i, 'ETH'], [/\b(S&P 500|S&P|SPX|ES)\b/, 'SPX'], [/\b(Nasdaq|NQ)\b/, 'NDX'],
    [/\b(Dow|YM)\b/, 'DOW'], [/EUR\/?USD/, 'EURUSD'], [/USD\/?JPY|\byen\b/i, 'USDJPY'], [/EUR\/?GBP/, 'EURGBP'],
  ]
  for (const [re, tag] of m) if (re.test(h)) return tag
  return ''
}
const REGION: Record<string, string> = { USD: 'US', EUR: 'EU', GBP: 'UK', JPY: 'JP', CHF: 'CH', CAD: 'CA', AUD: 'AU', NZD: 'NZ', CNY: 'CN', CNH: 'CN', SEK: 'SE', NOK: 'NO',
  MXN: 'MX', ZAR: 'ZA', TRY: 'TR', INR: 'IN', BRL: 'BR', KRW: 'KR', SGD: 'SG', HKD: 'HK', PLN: 'PL' }
/** "US", "EU", "UK" … prefix used in release headlines. */
export const currencyRegion = (ccy: string) => REGION[ccy.toUpperCase()] ?? ccy.toUpperCase()

// ------------------------------------------------------------------------------------------------ automated read
export interface Read { headline: string; lead: string; sections: { label: string; assets: number[]; text: string }[] }
const notable = (section: string) => (section === 'INDICES' ? 0.75 : section === 'METALS' ? 1 : section === 'FOREX' ? 0.35 : section === 'CRYPTO' ? 2.5 : 1.5)
const isFr = (l: string) => l === 'FR'
const pctAbs = (v: number, lang: string) => { const n = Math.abs(v).toFixed(2); return isFr(lang) ? n.replace('.', ',') + ' %' : n + '%' }
const cap = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s)
function nameIn(i: number, lang: string, first: boolean): string {
  const n = ASSETS[i].name
  if (isFr(lang)) {
    const m: Record<string, string> = { 'S&P 500': 'le S&P 500', 'Nasdaq 100': 'le Nasdaq 100', 'Dow Jones': 'le Dow Jones', Gold: "l'or", Silver: "l'argent", 'EUR/USD': "l'EUR/USD",
      'USD/JPY': "l'USD/JPY", 'EUR/GBP': "l'EUR/GBP", Bitcoin: 'le bitcoin', Ethereum: "l'ether", 'WTI Crude': 'le pétrole WTI', 'Natural Gas': 'le gaz naturel' }
    return m[n] ?? n
  }
  const m: Record<string, string> = { 'S&P 500': 'the S&P 500', 'Nasdaq 100': 'the Nasdaq 100', 'Dow Jones': 'the Dow Jones', Gold: 'gold', Silver: 'silver', Ethereum: 'Ethereum', 'Natural Gas': 'natural gas' }
  if (n === 'WTI Crude') return first ? 'WTI crude oil' : 'oil'
  return m[n] ?? n
}
function moveVerb(c: number, section: string, lang: string, k: number): string {
  const r = Math.abs(c) / notable(section)
  const p = pctAbs(c, lang)
  if (Math.abs(c) < 0.005) return isFr(lang) ? 'est resté stable' : 'was flat'
  if (isFr(lang)) {
    if (c > 0) {
      if (r < 0.2) return 'a légèrement progressé de ' + p
      if (r < 1) return ['a progressé de ', 'a gagné ', 'a pris '][k % 3] + p
      if (r < 2) return 'a grimpé de ' + p
      if (r < 3) return 'a bondi de ' + p
      return "s'est envolé de " + p
    }
    if (r < 0.2) return 'a légèrement reculé de ' + p
    if (r < 1) return ['a reculé de ', 'a cédé ', 'a perdu '][k % 3] + p
    if (r < 2) return 'a chuté de ' + p
    if (r < 3) return 'a plongé de ' + p
    return "s'est effondré de " + p
  }
  if (c > 0) {
    if (r < 0.2) return 'edged up ' + p
    if (r < 1) return ['rose ', 'gained ', 'added '][k % 3] + p
    if (r < 2) return 'climbed ' + p
    if (r < 3) return 'jumped ' + p
    return 'surged ' + p
  }
  if (r < 0.2) return 'eased ' + p
  if (r < 1) return ['fell ', 'declined ', 'slipped '][k % 3] + p
  if (r < 2) return 'dropped ' + p
  if (r < 3) return 'slid ' + p
  return 'tumbled ' + p
}
function joinList(l: string[], lang: string): string {
  if (!l.length) return ''
  if (l.length === 1) return l[0]
  if (l.length === 2) return l[0] + (isFr(lang) ? ' et ' : ' and ') + l[1]
  return l.slice(0, -1).join(', ') + (isFr(lang) ? ' et ' : ', and ') + l[l.length - 1]
}
/** The figure of a release ("1.02M" → 1,020,000: the suffix scales the value). */
export function parseNum(s: string): number | null {
  s = s.trim().replace(/[%,$€£]/g, '')
  let mult = 1
  if (s) {
    const u = s[s.length - 1].toUpperCase()
    if (u === 'K') mult = 1e3; else if (u === 'M') mult = 1e6; else if (u === 'B') mult = 1e9; else if (u === 'T') mult = 1e12
    if (mult !== 1) s = s.slice(0, -1)
  }
  if (!s || !/^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(s)) return null
  return Number(s) * mult
}
function releaseSentence(r: Release, lang: string): string {
  const who = currencyRegion(r.currency) + ' ' + r.title
  const a = parseNum(r.actual), f = parseNum(r.forecast)
  if (!r.actual) return ''
  if (isFr(lang)) {
    if (a != null && f != null) {
      if (Math.abs(a - f) < 1e-9) return `${who} est ressorti à ${r.actual}, conforme à la prévision`
      return `${who} est ressorti à ${r.actual}, ${a > f ? 'au-dessus' : 'en dessous'} de la prévision ${r.forecast}`
    }
    return `${who} est ressorti à ${r.actual}${r.previous ? ' (précédent ' + r.previous + ')' : ''}`
  }
  if (a != null && f != null) {
    if (Math.abs(a - f) < 1e-9) return `${who} matched the ${r.forecast} forecast`
    return `${who} came in at ${r.actual}, ${a > f ? 'above' : 'below'} the ${r.forecast} forecast`
  }
  return `${who} printed ${r.actual}${r.previous ? ' (previous ' + r.previous + ')' : ''}`
}
function headlineClause(i: number, c: number, lang: string): string {
  const r = Math.abs(c) / notable(ASSETS[i].section)
  const n = ASSETS[i].name
  const strong = r >= 2
  if (isFr(lang)) {
    const s: Record<string, string> = { 'WTI Crude': 'Le pétrole', 'Natural Gas': 'Le gaz', Gold: "L'or", Silver: "L'argent", Bitcoin: 'Le bitcoin', Ethereum: "L'ether" }
    if (n === 'EUR/USD') return c > 0 ? "l'euro se raffermit" : "l'euro recule"
    if (n === 'USD/JPY') return c > 0 ? 'le yen faiblit' : 'le yen se raffermit'
    if (n === 'EUR/GBP') return c > 0 ? 'la livre recule' : 'la livre se raffermit'
    return (s[n] ?? n) + (c > 0 ? (strong ? " s'envole" : ' monte') : strong ? ' plonge' : ' recule')
  }
  const s: Record<string, string> = { 'WTI Crude': 'Oil', 'Natural Gas': 'Gas', Ethereum: 'Ether' }
  if (n === 'EUR/USD') return c > 0 ? 'Euro Firms' : 'Euro Slips'
  if (n === 'USD/JPY') return c > 0 ? 'Yen Weakens' : 'Yen Firms'
  if (n === 'EUR/GBP') return c > 0 ? 'Sterling Slips' : 'Sterling Firms'
  return (s[n] ?? n) + (c > 0 ? (strong ? ' Surges' : ' Climbs') : strong ? ' Slides' : ' Falls')
}

export function compose(w: Window | null, stIn: Stat[], rel: Release[], wire: WireItem[], lang: string): Read {
  const out: Read = { headline: '', lead: '', sections: [] }
  const st = ASSETS.map((_, i) => stIn[i])
  const F = isFr(lang)
  const idx: number[] = [], others: number[] = []
  ASSETS.forEach((a, i) => { if (statOk(st[i])) (a.section === 'INDICES' ? idx : others).push(i) })
  let ups = 0, downs = 0, avg = 0
  for (const i of idx) { if (st[i].chg >= 0) ups++; else downs++; avg += st[i].chg }
  if (idx.length) avg /= idx.length
  const usSession = !!w && !w.week && w.session?.market === 'NewYork'
  let eq = ''
  if (idx.length) {
    if (F) {
      const who = usSession || w?.week ? 'Actions US' : 'Futures US'
      eq = downs === 0 ? who + (avg >= 0.75 ? ' en net rebond' : ' en hausse') : ups === 0 ? who + (avg <= -0.75 ? ' en net repli' : ' en baisse') : who + ' en ordre dispersé'
    } else {
      const who = usSession || w?.week ? 'US Equities' : 'US Futures'
      eq = downs === 0 ? who + (avg >= 0.75 ? ' Rally' : ' Rise') : ups === 0 ? who + (avg <= -0.75 ? ' Slide' : ' Fall') : who + ' Mixed'
    }
  }
  let top = -1, topR = 0
  for (const i of others) { const r = Math.abs(st[i].chg) / notable(ASSETS[i].section); if (r > topR) { topR = r; top = i } }
  if (top >= 0 && topR >= 1) {
    let clause = headlineClause(top, st[top].chg, lang)
    if (F && eq && clause) clause = clause[0].toLowerCase() + clause.slice(1)
    out.headline = !eq ? cap(clause) : eq + (F ? ' ; ' : '; ') + clause
  } else if (eq) out.headline = eq + (F ? ' ; le reste du marché reste calme' : '; Other Markets Calm')
  else out.headline = F ? 'Pas encore de données pour cette fenêtre' : 'No Market Data for This Window Yet'
  if (!F) {
    const k = out.headline.indexOf('; ')
    if (k >= 0 && k + 2 < out.headline.length) out.headline = out.headline.slice(0, k + 2) + out.headline[k + 2].toUpperCase() + out.headline.slice(k + 3)
  }
  // ---- lead
  const lead: string[] = []
  if (idx.length) {
    const up: string[] = [], dn: string[] = []
    for (const i of idx) (st[i].chg >= 0 ? up : dn).push(nameIn(i, lang, true))
    let s: string
    if (F) {
      if (!dn.length) s = cap(joinList(up, lang)) + (up.length > 1 ? ' ont progressé ensemble' : ' a progressé')
      else if (!up.length) s = cap(joinList(dn, lang)) + (dn.length > 1 ? ' ont reculé ensemble' : ' a reculé')
      else s = cap(joinList(dn, lang)) + (dn.length > 1 ? ' ont reculé' : ' a reculé') + ' tandis que ' + joinList(up, lang) + (up.length > 1 ? ' ont progressé' : ' a progressé')
    } else {
      if (!dn.length) s = cap(joinList(up, lang)) + ' rose together'
      else if (!up.length) s = cap(joinList(dn, lang)) + ' fell together'
      else s = cap(joinList(dn, lang)) + ' declined while ' + joinList(up, lang) + (up.length > 1 ? ' moved higher' : ' edged higher')
    }
    lead.push(s + '.')
  }
  let beats = 0, misses = 0, inl = 0
  for (const r of rel) {
    const a = parseNum(r.actual), f = parseNum(r.forecast)
    if (a == null || f == null || !r.actual) continue
    if (Math.abs(a - f) < 1e-9) inl++; else if (a > f) beats++; else misses++
  }
  if (rel.length) {
    const scored = beats + misses + inl
    if (scored === 0) {
      if (F) lead.push(`${rel.length} publication${rel.length > 1 ? 's' : ''} au calendrier dans la fenêtre, sans résultat enregistré.`)
      else lead.push(`${rel.length} release${rel.length > 1 ? 's were' : ' was'} scheduled in the window, no actual recorded.`)
    } else if (F) {
      const parts: string[] = []
      if (beats) parts.push(`${beats} au-dessus des attentes`)
      if (misses) parts.push(`${misses} en dessous`)
      if (inl) parts.push(`${inl} conforme${inl > 1 ? 's' : ''}`)
      lead.push(`${rel.length} publication${rel.length > 1 ? 's' : ''} dans la fenêtre : ${joinList(parts, lang)}.`)
    } else {
      const parts: string[] = []
      if (beats) parts.push(`${beats} above forecast`)
      if (misses) parts.push(`${misses} below`)
      if (inl) parts.push(`${inl} in line`)
      lead.push(`${rel.length} release${rel.length > 1 ? 's' : ''} fell in the window: ${joinList(parts, lang)}.`)
    }
  }
  const sorted = [...others].sort((a, b) => Math.abs(st[b].chg) / notable(ASSETS[b].section) - Math.abs(st[a].chg) / notable(ASSETS[a].section))
  const moves: string[] = []
  for (let k = 0; k < sorted.length && k < 3; k++) { const i = sorted[k]; moves.push(nameIn(i, lang, false) + ' ' + moveVerb(st[i].chg, ASSETS[i].section, lang, k)) }
  if (moves.length) lead.push(cap(joinList(moves, lang)) + '.')
  if (wire.length && w) {
    const buckets = new Map<number, number>()
    const b = bucketMinutes(w) * 60
    for (const it of wire) { const k = Math.floor(Math.floor(it.t / 1000) / b); buckets.set(k, (buckets.get(k) ?? 0) + 1) }
    let peak = 0, peakN = 0
    for (const [k, n] of buckets) if (n > peakN) { peakN = n; peak = k }
    const when = fmtAt(peak * b * 1000, w.week ? 'ddd HH:mm' : 'HH:mm')
    if (peakN >= 3) lead.push(F ? `Le fil a porté ${wire.length} titres, avec un pic vers ${when} (${peakN}).` : `The wire carried ${wire.length} headlines, busiest around ${when} (${peakN}).`)
    else lead.push(F ? `Le fil a porté ${wire.length} titre${wire.length > 1 ? 's' : ''}.` : `The wire carried ${wire.length} headline${wire.length > 1 ? 's' : ''}.`)
  }
  out.lead = lead.join(' ')
  // ---- sections
  const relBySection = new Map<string, string[]>()
  for (const r of rel) {
    const s = releaseSentence(r, lang)
    if (!s) continue
    const k = r.currency === 'USD' ? 'INDICES' : 'FOREX'
    relBySection.set(k, [...(relBySection.get(k) ?? []), s])
  }
  const frLabel: Record<string, string> = { METALS: 'MÉTAUX', ENERGY: 'ÉNERGIE' }
  for (const sec of SECTIONS) {
    const s = { label: F ? frLabel[sec] ?? sec : sec, assets: [] as number[], text: '' }
    const parts: string[] = []
    let k = 0
    ASSETS.forEach((a, i) => {
      if (a.section !== sec) return
      s.assets.push(i)
      if (statOk(st[i])) parts.push(nameIn(i, lang, k === 0) + ' ' + moveVerb(st[i].chg, sec, lang, k))
      k++
    })
    let text = !parts.length ? (F ? 'Aucune barre de 15 minutes dans cette fenêtre.' : 'No 15-minute bars in this window.') : cap(joinList(parts, lang)) + '.'
    const rs = (relBySection.get(sec) ?? []).slice(0, 4)
    if (rs.length) text += ' ' + cap(rs.join(F ? ' ; ' : '; ')) + '.'
    s.text = text
    out.sections.push(s)
  }
  return out
}
