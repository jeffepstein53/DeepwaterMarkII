// Market selector (constructor "ctor/market"): picks a market and drives the widgets linked to it (links.ts, as a
// SOURCE: it sends, answers the widgets that ask, never takes a value from them). One choice feeds every kind it can:
//   instrument  a symbol of the instruments list (EURUSD, XAUUSD, SPX, AAPL…): Seasonality, Liquidity, Risk calculator,
//               the Bias lists (their row)…
//   stock       a US stock: an instrument of the Stocks category, or any US ticker found by the search (Nasdaq):
//               the one-stock Equities widgets, Beta
//   index       S&P 500, Nasdaq 100, Dow Jones (SPX, NDX, DOW): Sector performance, Stock heatmap
// Placed on a custom tab it links itself to the widgets already there that show one of these, and the widgets added
// later link to it while it is the tab's only selector (CustomPage); the links are the usual ones (the edit mode shows,
// makes and undoes them). The bar: the market, its price and change, ‹ › through its category, the list (click or
// type: / or any letter) with a search over the instruments and US stocks, the last picks as chips when tall enough.
import { useContext, useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../../core/i18n'
import { instruments, useQuotes, type Instrument } from '../../core/quotes'
import { search } from '../../api/charts'
import { useWidgetSetting } from '../common/util'
import { useLinkSource, linkGroups } from '../links'
import { WidgetContext, type WidgetProps } from '../registry'
import { BoardContext } from '../board'
import './ctor.css'

const tw = (s: string, ...a: unknown[]) => t('widgets', s, ...a)
const CATS: { id: Instrument['category'] | 'US'; label: string }[] = [
  { id: 'Forex', label: 'FX' }, { id: 'Index', label: 'INDICES' }, { id: 'Commodity', label: 'COMMODITIES' }, { id: 'Stock', label: 'STOCKS' },
  { id: 'Crypto', label: 'CRYPTO' }, { id: 'Bond', label: 'BONDS' }, { id: 'US', label: 'US STOCKS' },
]
const INDEX_OF: Record<string, string> = { SPX: 'sp500', NDX: 'ndx', DOW: 'djia' }
const TICKER = /^[A-Z][A-Z0-9.\-]{0,9}$/
const fmt = (v: number | null | undefined, d: number) => (v == null || !Number.isFinite(v) ? '—' : v.toLocaleString(undefined, { minimumFractionDigits: d, maximumFractionDigits: d }))

interface Row { symbol: string; name: string; cat: string }

export function MarketSelectorWidget({ w, h }: WidgetProps) {
  const { uid } = useContext(WidgetContext)
  const board = useContext(BoardContext)
  const [market, setMarket] = useWidgetSetting<string>('market', 'EURUSD')
  const [recent, setRecent] = useWidgetSetting<string[]>('recent', [])
  const [list, setList] = useState<Instrument[]>([])
  useEffect(() => { instruments().then(setList).catch(() => {}) }, [])
  const inst = list.find((i) => i.symbol === market)
  // what it sends for each kind (null: nothing of that kind)
  useLinkSource('instrument', inst ? inst.symbol : null)
  useLinkSource('stock', inst ? (inst.category === 'Stock' ? inst.symbol : null) : list.length > 0 && TICKER.test(market) ? market : null)
  useLinkSource('index', INDEX_OF[market] ?? null)
  const q = useQuotes(inst ? [inst.symbol] : [])
  const quote = inst ? q.get(inst.symbol) : undefined
  const choose = (s: string) => {
    if (!s) return
    setMarket(s)
    setRecent([s, ...recent.filter((x) => x !== s)].slice(0, 12))
  }
  // ‹ ›: the previous / next market of its category
  const same = useMemo(() => (inst ? list.filter((i) => i.category === inst.category) : []), [list, inst])
  const step = (d: number) => { if (!inst || !same.length) return; const i = same.indexOf(inst); choose(same[(i + d + same.length) % same.length].symbol) }
  const [open, setOpen] = useState(false)
  const [first, setFirst] = useState('')
  const self = useRef<HTMLDivElement>(null)
  // a letter typed with the pointer over it (or /) opens the list with it
  const onKey = (e: React.KeyboardEvent) => {
    if (open || e.metaKey || e.ctrlKey || e.altKey) return
    if (e.key === '/' || /^[a-zA-Z0-9]$/.test(e.key)) { e.preventDefault(); setFirst(e.key === '/' ? '' : e.key.toUpperCase()); setOpen(true) }
    else if (e.key === 'ArrowLeft') step(-1)
    else if (e.key === 'ArrowRight') step(1)
  }
  // how many widgets it drives (its groups' other members)
  const linked = useMemo(() => {
    if (!board) return 0
    const g = linkGroups(board.links)
    const mine = g.get(uid)
    if (!mine) return 0
    const keys = new Set(Object.values(mine).map((x) => x!.key))
    let n = 0
    for (const [u, m] of g) if (u !== uid && Object.values(m).some((x) => keys.has(x!.key))) n++
    return n
  }, [board?.links, uid])
  const tall = h >= 78, wide = w >= 300
  const ch = quote?.changePct ?? null
  return (
    <div ref={self} className="dw-msel" tabIndex={0} onKeyDown={onKey}>
      <div className="bar">
        <button className="step" title={tw('Previous in its category (←)')} onClick={() => step(-1)} disabled={!inst}>‹</button>
        <button className="pick" title={tw('Choose a market (type to search)')} onClick={() => { setFirst(''); setOpen(true) }}>
          <span className="sym">{inst ? inst.symbol : market}</span>
          {wide ? <span className="name">{inst?.name ?? (TICKER.test(market) ? tw('US stock') : '')}</span> : null}
          <span className="caret">▾</span>
        </button>
        <button className="step" title={tw('Next in its category (→)')} onClick={() => step(1)} disabled={!inst}>›</button>
        {quote && w >= 220 ? (
          <span className="px">
            <b>{fmt(quote.price, inst?.decimals ?? 2)}</b>
            <i className={ch == null ? '' : ch >= 0 ? 'up' : 'down'}>{ch == null ? '' : `${ch >= 0 ? '+' : '−'}${Math.abs(ch).toFixed(2)}%`}</i>
          </span>
        ) : null}
        {board && w >= 360 ? (
          <span className={`links${linked ? ' on' : ''}`} title={linked ? tw('It drives %1 widgets of this tab.', linked) : tw('Linked to no widget: in the edit mode, drag its node onto a widget.')}>
            {linked ? tw('→ %1', linked) : tw('NOT LINKED')}
          </span>
        ) : null}
      </div>
      {tall && recent.length > 1 ? (
        <div className="recent">
          {recent.filter((s) => s !== market).slice(0, 10).map((s) => <button key={s} onClick={() => choose(s)}>{s}</button>)}
        </div>
      ) : null}
      {open ? <Picker anchor={self.current} list={list} first={first} current={market} onPick={(s) => { choose(s); setOpen(false); self.current?.focus() }} onClose={() => { setOpen(false); self.current?.focus() }} /> : null}
    </div>
  )
}

/** The list under the bar (over the page): a search over the instruments (symbol, name) and, for a ticker-like text,
 *  the US stocks found; grouped by category; ↑ ↓ Enter, Esc. */
function Picker({ anchor, list, first, current, onPick, onClose }: {
  anchor: HTMLElement | null; list: Instrument[]; first: string; current: string; onPick: (s: string) => void; onClose: () => void
}) {
  const [text, setText] = useState(first)
  const [us, setUs] = useState<Row[]>([])
  const [hi, setHi] = useState(0)
  const seq = useRef(0)
  const needle = text.trim().toUpperCase()
  useEffect(() => {
    if (needle.length < 1) { setUs([]); return }
    const n = ++seq.current
    const id = window.setTimeout(() => {
      search(needle).then((r) => {
        if (n !== seq.current) return
        const known = new Set(list.map((i) => i.symbol))
        setUs(r.filter((x) => x.symbol.startsWith('US:')).map((x) => ({ symbol: x.symbol.slice(3).toUpperCase(), name: x.name, cat: 'US' }))
          .filter((x) => TICKER.test(x.symbol) && !known.has(x.symbol)).slice(0, 8))
      }).catch(() => {})
    }, 220)
    return () => clearTimeout(id)
  }, [needle])
  const rows: Row[] = useMemo(() => {
    const m = list.filter((i) => !needle || i.symbol.includes(needle) || i.name.toUpperCase().includes(needle))
      .sort((a, b) => Number(!a.symbol.startsWith(needle)) - Number(!b.symbol.startsWith(needle)))
      .map((i) => ({ symbol: i.symbol, name: i.name, cat: i.category }))
    const ordered = CATS.flatMap((c) => m.filter((r) => r.cat === c.id))
    return [...ordered, ...us]
  }, [list, needle, us])
  useEffect(() => setHi(0), [needle])
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => { box.current?.querySelector('.on')?.scrollIntoView({ block: 'nearest' }) }, [hi])
  // closes on a press outside
  useEffect(() => {
    const down = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node) && !anchor?.contains(e.target as Node)) onClose() }
    window.addEventListener('pointerdown', down, true)
    return () => window.removeEventListener('pointerdown', down, true)
  }, [])
  const r = anchor?.getBoundingClientRect()
  if (!r) return null
  const width = Math.max(300, Math.min(420, r.width))
  const below = window.innerHeight - r.bottom > 260
  const style: React.CSSProperties = { left: Math.min(r.left, window.innerWidth - width - 8), width,
    ...(below ? { top: r.bottom + 4, maxHeight: Math.min(420, window.innerHeight - r.bottom - 16) } : { bottom: window.innerHeight - r.top + 4, maxHeight: Math.min(420, r.top - 16) }) }
  const typed = needle && TICKER.test(needle) && !rows.some((x) => x.symbol === needle)
  const key = (e: React.KeyboardEvent) => {
    e.stopPropagation()
    if (e.key === 'Escape') onClose()
    else if (e.key === 'ArrowDown') { e.preventDefault(); setHi((x) => Math.min(rows.length - 1, x + 1)) }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setHi((x) => Math.max(0, x - 1)) }
    else if (e.key === 'Enter') { const x = rows[hi]; if (x) onPick(x.symbol); else if (typed) onPick(needle) }
  }
  let lastCat = ''
  return createPortal(
    <div ref={box} className="dw-msel-pick" style={style}>
      <input autoFocus value={text} spellCheck={false} placeholder={tw('Search a market or a US ticker')}
        onChange={(e) => setText(e.target.value)} onKeyDown={key} />
      <div className="rows">
        {rows.map((x, i) => {
          const head = x.cat !== lastCat ? (lastCat = x.cat, <div key={`h-${x.cat}`} className="cat">{tw(CATS.find((c) => c.id === x.cat)?.label ?? x.cat)}</div>) : null
          return [head,
            <div key={`${x.cat}-${x.symbol}`} className={`row${i === hi ? ' on' : ''}${x.symbol === current ? ' cur' : ''}`}
              onPointerEnter={() => setHi(i)} onClick={() => onPick(x.symbol)}>
              <span className="s">{x.symbol}</span><span className="n">{x.name}</span>
            </div>]
        })}
        {!rows.length ? <div className="none">{typed ? tw('Enter: the US stock %1', needle) : tw('No market matches.')}</div> : null}
      </div>
    </div>,
    document.body,
  )
}
