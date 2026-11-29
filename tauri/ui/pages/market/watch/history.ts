// Daily closes for the list's 1W / 1M change (the Qt app's WatchHistory). The Qt app reads them through Yahoo's batched
// spark endpoint (20 markets per request, 3 months, cached 30 min). Here: the method `quotes.dailyCloses` asked of
// dw-market (see the report: not yet on the branch); until it exists, each market's daily candles through `candles.get`
// (1d / 2y: the same requests as the Technical Heatmap's scan, so they share its cache), three at a time.
// Retries: a market that arrived is asked again after 30 min, a failed request after 1 min, a market without data 10 min.
import { call } from '../../../core/ipc'
import { candles } from '../../../api/market'

interface Closes { dates: string[]; c: number[] }
const closes = new Map<string, Closes>()
const asked = new Set<string>()
const retryAt = new Map<string, number>()
const subs = new Set<() => void>()
let noBatch = false
export let pending = 0

export function onHistory(f: () => void): () => void { subs.add(f); return () => { subs.delete(f) } }
const emit = () => subs.forEach((f) => f())

/** Exchange-local date of a UTC timestamp. */
function localDay(t: number, tz: string): string {
  try { return new Intl.DateTimeFormat('en-CA', { timeZone: tz || 'UTC', year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date(t * 1000)) }
  catch { return new Date(t * 1000).toISOString().slice(0, 10) }
}

export function ensure(symbols: string[]) {
  const now = Date.now()
  const want = symbols.filter((s) => !asked.has(s) && (retryAt.get(s) ?? 0) <= now)
  if (!want.length) return
  want.forEach((s) => asked.add(s))
  const done = (batch: string[], got: Set<string>, okReq: boolean) => {
    const t = Date.now(), missing = t + (okReq ? 10 * 60000 : 60000)
    for (const s of batch) { asked.delete(s); retryAt.set(s, got.has(s) ? t + 1800 * 1000 : missing) }
    emit()
  }
  const viaCandles = (list: string[]) => {
    let i = 0
    const next = async () => {
      while (i < list.length) {
        const s = list[i++]
        pending++
        try {
          const ser = await candles(s, '1d', '2y')
          const got = new Set<string>()
          if (!ser.error && ser.bars.length) {
            const c: Closes = { dates: [], c: [] }
            for (const b of ser.bars) if (Number.isFinite(b.c)) { c.dates.push(localDay(b.t, ser.timezone)); c.c.push(b.c) }
            if (c.dates.length) { closes.set(s, c); got.add(s) }
          }
          pending--; done([s], got, !ser.error)
        } catch { pending--; done([s], new Set(), false) }
      }
    }
    for (let k = 0; k < 3; k++) next()
  }
  if (noBatch) { viaCandles(want); return }
  for (let k = 0; k < want.length; k += 20) {
    const batch = want.slice(k, k + 20)
    pending++
    call<{ symbol: string; dates: string[]; closes: number[] }[]>('quotes.dailyCloses', { symbols: batch, range: '3mo' })
      .then((res) => {
        pending--
        const got = new Set<string>()
        for (const r of res) if (r.dates.length) { closes.set(r.symbol, { dates: r.dates, c: r.closes }); got.add(r.symbol) }
        done(batch, got, true)
      })
      .catch((e) => {
        pending--
        if (String(e?.message ?? e).includes('unknown method')) { noBatch = true; batch.forEach((s) => asked.delete(s)); viaCandles(batch) }
        else done(batch, new Set(), false)
      })
  }
}

/** Close of the last session on or before `day` (YYYY-MM-DD) and its date, or null. */
export function closeOnOrBefore(s: string, day: string): { close: number; date: string } | null {
  const c = closes.get(s)
  if (!c) return null
  for (let i = c.dates.length - 1; i >= 0; i--) if (c.dates[i] <= day) return { close: c.c[i], date: c.dates[i] }
  return null
}
