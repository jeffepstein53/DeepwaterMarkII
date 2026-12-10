// Live quotes (dw-market QuoteHub). One subscription per component, active while its page is visible:
//   const q = useQuotes(['EURUSD', 'SPX'])          // Map<symbol, Quote>, updates every 20 s while on screen
//   const q = useQuotes(tape, { urgent: true })      // first quotes ahead of the queue (a few symbols at the top)
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { call, on } from './ipc'
import { usePage, useAppVisible } from './page'

export interface Quote {
  symbol: string; price: number | null; prevClose: number | null; change: number | null; changePct: number | null
  dayHigh: number | null; dayLow: number | null; volume: number | null; high52: number | null; low52: number | null
  time: number; currency: string; exchangeTz: string; stale: boolean
}
export interface Instrument {
  symbol: string; yahoo: string; name: string; category: 'Forex' | 'Index' | 'Commodity' | 'Stock' | 'Crypto' | 'Bond'
  group: string; decimals: number; base: string; quote: string
}

const all = new Map<string, Quote>()
const subs = new Set<(changed: Quote[]) => void>()
let listening = false
function listen() {
  if (listening) return
  listening = true
  on<{ quotes: Quote[] }>('quotes', ({ quotes }) => {
    for (const q of quotes) all.set(q.symbol, q)
    subs.forEach((f) => f(quotes))
  })
}
export function quote(symbol: string): Quote | undefined { return all.get(symbol) }

let instrumentsP: Promise<Instrument[]> | null = null
export function instruments(): Promise<Instrument[]> {
  // a failed load is asked again next time, not kept
  return (instrumentsP ??= call<Instrument[]>('market.instruments').catch((e) => { instrumentsP = null; throw e }))
}

export function useQuotes(symbols: string[], opts: { urgent?: boolean } = {}): Map<string, Quote> {
  const { id: page, active: onPage } = usePage()
  const shown = useAppVisible()
  const active = onPage && shown   // the window out of sight polls nothing (the hub refreshes the stale quotes as it comes back)
  const uid = useId()
  const owner = `${page}#${uid}`
  const key = symbols.join(',')
  const wanted = useMemo(() => new Set(symbols.map((s) => s.toUpperCase())), [key])
  const [rev, bump] = useState(0)
  const mounted = useRef(false)
  // a hidden page (a preloaded one, the other tab) is not re-rendered for every burst of quotes: it notes it, and
  // renders once as it comes back on screen
  const activeRef = useRef(active)
  activeRef.current = active
  const missed = useRef(false)
  useEffect(() => {
    listen()
    const f = (changed: Quote[]) => {
      if (!changed.some((q) => wanted.has(q.symbol))) return
      if (activeRef.current) bump((n) => n + 1); else missed.current = true
    }
    subs.add(f)
    return () => { subs.delete(f) }
  }, [wanted])
  useEffect(() => { if (active && missed.current) { missed.current = false; bump((n) => n + 1) } }, [active])
  useEffect(() => {
    // no symbols now: the owner's earlier ones are dropped (the hub would keep polling them)
    if (!symbols.length) { if (mounted.current) call('quotes.unsubscribe', { owner }).catch(() => {}); return }
    call<Quote[]>('quotes.subscribe', { owner, symbols, active, urgent: !!opts.urgent })
      .then((qs) => { qs.forEach((q) => all.set(q.symbol, q)); bump((n) => n + 1) }).catch(console.error)
    mounted.current = true
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [owner, key])
  useEffect(() => { if (mounted.current) call('quotes.setActive', { owner, active }).catch(() => {}) }, [owner, active])
  useEffect(() => () => { call('quotes.unsubscribe', { owner }).catch(() => {}) }, [owner])
  // the same Map until a quote of these symbols changes: a page's effects that depend on it run on new quotes only,
  // not on every render
  return useMemo(() => {
    const out = new Map<string, Quote>()
    for (const s of wanted) { const q = all.get(s); if (q) out.set(s, q) }
    return out
  }, [rev, wanted])
}
