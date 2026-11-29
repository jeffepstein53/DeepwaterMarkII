// Data › Technical data: the settings of one pair (the Qt app's PairDialog) — the Binance spot pair (checked with
// Binance) or a forex major (Dukascopy), the first day of its history, its timeframes, its footprint / book / open
// interest archives, and its indicators (any Charts indicator with its settings, accepted only once the check found it
// can be stored), with the size it will take. What saving would delete is asked first; so is removing the pair.
// Hooks: DW_TECHNICALDATA_PAIR_KIND=forex, DW_TECHNICALDATA_PAIR_SYMBOL, DW_TECHNICALDATA_PAIR_PICK, DW_TECHNICALDATA_PAIR_TFS,
// DW_TECHNICALDATA_PAIR_START, DW_TECHNICALDATA_PAIR_ADD, DW_TECHNICALDATA_PAIR_SAVE, DW_TECHNICALDATA_PAIR_SCROLL.
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { t } from '../../../core/i18n'
import { hook } from '../../../core/page'
import { Tip } from '../../../kit'
import {
  TIMEFRAMES, binanceSymbol, tdBinanceSymbol, tdCheck, tdDefaults, tdIndicators, tdMajors, tdPairSpec, tdRemovePair, tdSetPairSpec, tdSpecInfo,
  type IndCheck, type IndSpecJson, type Major, type SpecInfo, type SpecJson,
} from '../../../api/technicaldata'
import { int, num, tr, trn } from './common'

const tc = (s: string) => t('charts', s)
const ALL_TFS = TIMEFRAMES.map((x) => x.seconds)
const tfName = (s: number) => TIMEFRAMES.find((x) => x.seconds === s)?.name ?? String(s)
const day = (t: number) => new Date(t * 1000).toISOString().slice(0, 10)
const dayStart = (d: string) => Math.floor(Date.parse(d + 'T00:00:00Z') / 1000)
const today = () => new Date().toISOString().slice(0, 10)
function barsText(n: number): string {
  if (n >= 1e6) return tr('%1 M bars', num(n / 1e6, 1))
  if (n >= 1e4) return tr('%1 k bars', num(n / 1e3, 0))
  return tr('%1 bars', int(n))
}
function bytesText(b: number): string {
  if (b >= 1e9) return tr('%1 GB', num(b / 1e9, 1))
  return tr('%1 MB', num(Math.max(1, Math.floor(b / 1e6)), 0))
}
const daysBetween = (a: string, b: string) => Math.round((Date.parse(b) - Date.parse(a)) / 86400000)
const addMonths = (d: string, n: number) => { const x = new Date(d + 'T00:00:00Z'); x.setUTCMonth(x.getUTCMonth() + n); return x.toISOString().slice(0, 10) }

/** A modal question with a destructive answer (the Qt QMessageBox). */
export function Confirm({ title, text, yes, no, onYes, onNo }: { title: string; text: string; yes: string; no: string; onYes: () => void; onNo: () => void }) {
  const no_ = useRef(onNo)
  no_.current = onNo
  useEffect(() => { // Escape: the rejecting answer, as a QMessageBox
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); no_.current() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [])
  return createPortal(
    <div className="td-modal" onClick={onNo}>
      <div className="td-confirm" onClick={(e) => e.stopPropagation()}>
        <b>{title}</b>
        <div>{text}</div>
        <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
          <button className="td-sec danger" onClick={onYes}>{yes}</button>
          <button className="td-sec" onClick={onNo}>{no}</button>
        </div>
      </div>
    </div>, document.body)
}

export function PairDialog({ market, phone, existing, onClose, onDone }: {
  market: string; phone: boolean; existing: string[]; onClose: () => void; onDone: (market: string, saving: boolean) => void
}) {
  const isNew = !market
  const [fx, setFx] = useState(() => (market ? market.startsWith('DUKASCOPY:') : hook('DW_TECHNICALDATA_PAIR_KIND') === 'forex'))
  const [spec, setSpec] = useState<SpecJson | null>(null)
  const [defaults, setDefaults] = useState<{ crypto: SpecJson; forex: SpecJson } | null>(null)
  const [majors, setMajors] = useState<Major[]>([])
  const [fxPick, setFxPick] = useState('')
  const [symbol, setSymbol] = useState(market ? binanceSymbol(market) : (hook('DW_TECHNICALDATA_PAIR_SYMBOL') ?? '').toUpperCase())
  const [sym, setSym] = useState<{ ok: boolean; text: string; color: string; listing: number; checked: string }>({ ok: false, text: '', color: 'var(--text-dim)', listing: 0, checked: '' })
  const [fromDate, setFromDate] = useState(false)
  const [date, setDate] = useState(`${new Date().getUTCFullYear() - 3}-01-01`)
  const [tfs, setTfs] = useState<number[]>([])
  const [fpVenues, setFpVenues] = useState<string[]>([])
  const [fpFrom, setFpFrom] = useState(true)
  const [fpDate, setFpDate] = useState(addMonths(today(), -3))
  const [depth, setDepth] = useState(false)
  const [oi, setOi] = useState(false)
  const [liveBook, setLiveBook] = useState(false)
  const [inds, setInds] = useState<IndSpecJson[]>([])
  const [info, setInfo] = useState<SpecInfo | null>(null)
  const [defs, setDefs] = useState<any[]>([])
  const [pick, setPick] = useState(hook('DW_TECHNICALDATA_PAIR_PICK') ?? '')
  const [form, setForm] = useState<Record<string, unknown>>({})
  const [check, setCheck] = useState<{ id: string; params: string; res: IndCheck } | null>(null)
  const [outs, setOuts] = useState<Record<string, boolean>>({})
  const [outNames, setOutNames] = useState<Record<string, string>>({})
  const [ask, setAsk] = useState<null | { title: string; text: string; yes: string; then: () => void }>(null)
  const autoAdd = useRef(hook('DW_TECHNICALDATA_PAIR_ADD') != null)
  const autoSave = useRef(hook('DW_TECHNICALDATA_PAIR_SAVE') != null)
  const body = useRef<HTMLDivElement>(null)
  useEffect(() => { // test hook DW_TECHNICALDATA_PAIR_SCROLL: the bottom of the window
    if (hook('DW_TECHNICALDATA_PAIR_SCROLL') == null) return
    const t = setTimeout(() => { if (body.current) body.current.scrollTop = body.current.scrollHeight }, 400)
    return () => clearTimeout(t)
  }, [])

  // load: the pair's spec or the defaults, the indicator list, the majors
  useEffect(() => {
    tdDefaults().then(setDefaults)
    tdIndicators().then((d) => {
      const list = [...d].sort((a, b) => tc(a.group).localeCompare(tc(b.group)))
      setDefs(list)
      setPick((p) => (p && list.some((x) => x.id === p) ? p : list[0]?.id ?? ''))
    })
    tdMajors().then((m) => { const free = m.filter((x) => !existing.includes(x.market)); setMajors(free); setFxPick((p) => p || ((hook('DW_TECHNICALDATA_PAIR_SYMBOL') ?? '').toUpperCase()) || free[0]?.symbol || '') })
    if (market) tdPairSpec(market).then((s) => apply(s))
  }, [])
  useEffect(() => { if (isNew && defaults && !spec) apply(fx ? defaults.forex : { ...defaults.crypto, timeframes: ALL_TFS }) }, [defaults])
  function apply(s: SpecJson) {
    setSpec(s)
    setTfs(s.timeframes)
    if (s.start) { setFromDate(true); setDate(day(s.start)) }
    setInds(s.indicators)
    setFpVenues(s.footprint?.venues ?? [])
    setFpFrom(!s.footprint?.venues?.length || !!s.footprint?.start)
    if (s.footprint?.start) setFpDate(day(s.footprint.start))
    setDepth(!!s.perp?.depth); setOi(!!s.perp?.oi); setLiveBook(!!s.liveBook)
    const ht = hook('DW_TECHNICALDATA_PAIR_TFS')
    if (ht) setTfs(TIMEFRAMES.filter((x) => ht.split(',').includes(x.name)).map((x) => x.seconds))
    const hs = hook('DW_TECHNICALDATA_PAIR_START')
    if (hs) { setDate(hs); setFromDate(true) }
  }
  const setKind = (f: boolean) => {
    setFx(f)
    if (defaults) { const d = f ? defaults.forex : defaults.crypto; setTfs(d.timeframes) }
    setSym({ ok: false, text: '', color: 'var(--text-dim)', listing: 0, checked: '' })
  }
  const major = majors.find((m) => m.symbol === (market ? binanceSymbol(market) : fxPick)) ?? (market && fx ? { symbol: binanceSymbol(market), first: '2003-05-04' } as Major : undefined)

  // Binance: does the pair exist and trade, and its first day
  const symGen = useRef(0)
  useEffect(() => {
    if (fx) {
      if (major) setSym({ ok: true, listing: dayStart(major.first), checked: major.symbol, color: 'var(--up)',
        text: `${major.base ?? ''} / ${major.quote ?? ''}  ·  ${tr('Dukascopy, bid prices')}  ·  ${tr('history from about %1', major.first.slice(0, 7))}` })
      else setSym({ ok: false, listing: 0, checked: '', color: 'var(--text-dim)', text: isNew && !majors.length ? tr('the seven majors are all recorded') : '' })
      return
    }
    const s = symbol.trim().toUpperCase()
    const gen = ++symGen.current
    if (!s) { setSym({ ok: false, text: '', color: 'var(--text-dim)', listing: 0, checked: '' }); return }
    if (isNew) setSym({ ok: false, text: tr('checking with Binance…'), color: 'var(--text-dim)', listing: 0, checked: '' })
    const h = setTimeout(() => {
      tdBinanceSymbol(s, !isNew).then((r) => {
        if (gen !== symGen.current) return
        if (isNew && r.already) { setSym({ ok: false, text: tr('already recorded: open its settings from the list'), color: 'var(--warn)', listing: 0, checked: '' }); return }
        if (!r.ok && !r.already) {
          setSym({ ok: false, listing: 0, checked: '', color: 'var(--down)', text: r.unknown ? tr('Binance has no spot pair %1', s) : tr('Binance did not answer: %1', r.error ?? '') })
          return
        }
        if (r.already) { setSym((x) => ({ ...x, ok: true })); return }
        let text = `${r.pair}  ·  ${r.trading ? tr('trading') : tr('not trading any more: its history only')}`
        if (r.listing) text += '  ·  ' + tr('first bar %1', day(r.listing))
        setSym({ ok: true, text, color: r.trading ? 'var(--up)' : 'var(--warn)', listing: r.listing ?? 0, checked: s })
      }).catch(() => {})
    }, isNew ? 500 : 0)
    return () => clearTimeout(h)
  }, [symbol, fx, fxPick, majors])
  const listing = sym.listing || info?.storedListing || 0

  // the spec as edited, and its columns / deletions / estimate (computed by the store)
  const current = (): SpecJson => {
    let t2 = TIMEFRAMES.map((x) => x.seconds).filter((s) => tfs.includes(s))
    // forex: 4h, 1D and 1W are made from the hours, so 1h stays with them
    if (fx && t2.some((s) => s > 3600) && !t2.includes(3600)) t2 = ALL_TFS.filter((s) => t2.includes(s) || s === 3600)
    const s: SpecJson = { timeframes: t2, start: fromDate ? dayStart(date) : 0, indicators: inds }
    if (!fx && fpVenues.length) s.footprint = { venues: ['spot', 'perp'].filter((v) => fpVenues.includes(v)), start: fpFrom ? dayStart(fpDate) : 0 }
    if (!fx && (depth || oi)) s.perp = { ...(depth ? { depth: true } : {}), ...(oi ? { oi: true } : {}) }
    if (!fx && liveBook) s.liveBook = true
    return s
  }
  const cur = current()
  const curKey = JSON.stringify(cur)
  useEffect(() => { tdSpecInfo(market, cur).then(setInfo).catch(() => {}) }, [curKey])
  const derived = fx && tfs.some((s) => s > 3600)
  // forex: 1h ticked with 4h, 1D or 1W stays ticked when they go (the Qt dialog checks it then)
  useEffect(() => { if (derived && !tfs.includes(3600)) setTfs([...tfs, 3600]) }, [derived, tfs])
  // Escape closes the window as a QDialog does (the question over it first)
  const askRef = useRef(ask)
  askRef.current = ask
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key !== 'Escape' || askRef.current) return; e.stopPropagation(); onClose() } // a question open answers it itself
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [])

  // the indicator picked: its settings as Charts' own; checked on test bars before it can be added
  const def = defs.find((d) => d.id === pick)
  useEffect(() => {
    if (!def) return
    const f: Record<string, unknown> = {}
    for (const i of def.inputs ?? []) if (i.type !== 'time') f[i.key] = i.default
    setForm(f)
  }, [pick, defs.length])
  const formKey = JSON.stringify(form)
  const checkGen = useRef(0)
  useEffect(() => {
    if (!def) return
    const gen = ++checkGen.current
    setCheck(null)
    const h = setTimeout(() => {
      tdCheck(pick, form, ALL_TFS).then((res) => { if (gen === checkGen.current) { setCheck({ id: pick, params: formKey, res }); setOuts(Object.fromEntries((def.outputs ?? []).map((o: any) => [o.key, res.outputs.includes(o.key)]))) } })
    }, 250)
    return () => clearTimeout(h)
  }, [pick, formKey])
  useEffect(() => {
    if (!def || (def.outputs ?? []).length <= 1) { setOutNames({}); return }
    Promise.all((def.outputs ?? []).map((o: any) => tdSpecInfo('', { timeframes: [60], start: 0, indicators: [{ id: pick, params: form, outputs: [o.key] }] }).then((r) => [o.key, r.columns[0] ?? ''])))
      .then((v) => setOutNames(Object.fromEntries(v as [string, string][])))
  }, [pick, formKey])
  const candidate = (): IndSpecJson | null => {
    if (!check) return null
    const i: IndSpecJson = { id: check.id, params: JSON.parse(check.params) }
    if (check.res.running) i.running = true
    if (check.res.tfs.length < ALL_TFS.length) i.tfs = check.res.tfs
    if ((def?.outputs ?? []).length > 1) i.outputs = Object.entries(outs).filter(([, v]) => v).map(([k]) => k)
    return i
  }
  const [dup, setDup] = useState<string[]>([])
  useEffect(() => {
    const c = candidate()
    if (!c || !check?.res.ok) { setDup([]); return }
    Promise.all([tdSpecInfo('', { timeframes: [60], start: 0, indicators: inds }), tdSpecInfo('', { timeframes: [60], start: 0, indicators: [c] })])
      .then(([have, mine]) => setDup(mine.columns.filter((x) => have.columns.includes(x))))
  }, [check, JSON.stringify(outs), JSON.stringify(inds)])
  const canAdd = !!check && check.res.ok && check.id === pick && check.params === formKey && !((def?.outputs ?? []).length > 1 && !candidate()?.outputs?.length) && !dup.length
  const addIndicator = () => { const c = candidate(); if (canAdd && c) setInds([...inds, c]) }
  useEffect(() => { if (autoAdd.current && canAdd) { autoAdd.current = false; addIndicator() } }, [canAdd])
  let checkText = tr('checking it on test bars…'), checkColor = 'var(--text-dim)'
  if (check && check.id === pick) {
    if (!check.res.ok) { checkText = check.res.reason; checkColor = 'var(--down)' }
    else {
      checkText = tr('Can be stored: it never looks ahead, and computed again from %1 bars before new ones it equals the chart\'s values.', 5000)
      checkColor = 'var(--up)'
      if (check.res.running) checkText += ' ' + tr('A running sum from the first bar: carried over from one piece to the next.')
      if (check.res.reason) { checkText += ' ' + check.res.reason; checkColor = 'var(--warn)' }
    }
    if (dup.length) { checkText = tr('Already in the list: %1', dup.join(', ')); checkColor = 'var(--warn)' }
  }

  // size
  const now = Date.now() / 1000
  const from = cur.start ? Math.max(cur.start, listing) : listing
  let nBars = 0, size = 0
  const per: string[] = []
  for (const tf of cur.timeframes) {
    const n = from ? (fx && tf < 604800 ? Math.floor((Math.floor((now - from) / tf) * 5) / 7) : Math.floor((now - from) / tf)) : 0
    const k = info?.columnsPerTf[String(tf)] ?? 0
    nBars += n
    size += n * (95 + (k > 0 ? 26 + 10 * k : 0))
    if (n) per.push(`${tfName(tf)} ${barsText(n)}`)
  }
  let fpDays = 0
  for (const v of cur.footprint?.venues ?? []) {
    const first = v === 'spot' ? '2017-08-17' : '2019-12-31'
    const start = cur.footprint?.start ? day(cur.footprint.start) : ''
    fpDays += Math.max(0, daysBetween(start > first ? start : first, today()))
  }
  size += fpDays * 135000
  if (fpDays) per.push(trn('footprint %n day(s)', fpDays))
  if (cur.perp?.depth) size += Math.max(0, daysBetween('2023-01-01', today())) * 120000
  if (cur.perp?.oi) size += Math.max(0, daysBetween('2020-09-01', today())) * 17000
  const nCols = info?.columns.length ?? 0

  let problem = ''
  if (!cur.timeframes.length) problem = tr('Pick at least one timeframe.')
  else if (isNew && !sym.ok && !fx) problem = symbol.trim() ? '' : tr('Type a Binance spot pair, e.g. ETHUSDT.')
  if (cur.start && listing && cur.start <= listing && fromDate) problem = tr('That day is before the pair\'s first bar: its whole history.')
  const canSave = cur.timeframes.length > 0 && (!isNew || sym.ok)
  const marketKey = market || (fx ? (major ? `DUKASCOPY:${major.symbol}` : '') : `BINANCE:${symbol.trim().toUpperCase()}`)
  const save = () => {
    if (isNew && !fx && (!symbol.trim() || !sym.ok || sym.checked !== symbol.trim().toUpperCase())) return
    if (!marketKey) return
    const go = () => { onDone(marketKey, true); tdSetPairSpec(marketKey, cur).then(() => onDone(marketKey, false)); onClose() }
    const del = info?.deletions ?? []
    if (del.length) setAsk({ title: tr('Delete stored bars?'), yes: tr('Delete and save'), then: go,
      text: tr('Saving deletes, from %1:\n\n• %2\n\nThey would have to be downloaded again to come back.', binanceSymbol(marketKey), del.join('\n• ')) })
    else go()
  }
  useEffect(() => { if (autoSave.current && !autoAdd.current && canSave && listing && info) { autoSave.current = false; setTimeout(save, 300) } }, [canSave, listing, info])
  const remove = () => setAsk({
    title: tr('Remove %1?', binanceSymbol(market)), yes: tr('Remove'),
    text: tr('Every bar and indicator stored for %1 is deleted (%2), and it is no longer collected.', binanceSymbol(market), barsText(info?.storedBars ?? 0)),
    then: () => { onDone(market, true); tdRemovePair(market).then(() => onDone(market, false)); onClose() },
  })

  const fromFirstText = fx ? tr('From the pair\'s first day on Dukascopy (about %1)', listing ? day(listing) : '') : listing ? tr('From the pair\'s first day on Binance (%1)', day(listing)) : tr('From the pair\'s first day on Binance')
  const toggle = (on: boolean, text: string, onClick: () => void, extra = '', tip?: string) => {
    const b = <button className={`td-tf${on ? ' on' : ''}${extra}`} onClick={onClick}>{text}</button>
    return tip ? <Tip text={tip}>{b}</Tip> : b
  }
  const radio = (on: boolean, text: ReactNode, onClick: () => void) => (
    <label className="radio"><input type="radio" checked={on} onChange={onClick} />{text}</label>
  )
  const w = phone ? window.innerWidth - 24 : 720
  const formInputs = (def?.inputs ?? []).filter((i: any) => i.type !== 'time')
  return createPortal(
    <div className="td-modal">
      {/* the Qt dialog's window title ('Add a pair' / '%1 settings'): the modal's accessible name */}
      <div className={`td-dialog${phone ? ' phone' : ''}`} style={{ width: w, minWidth: phone ? 0 : 680 }} role="dialog" aria-modal="true"
        aria-label={isNew ? tr('Add a pair') : tr('%1 settings', binanceSymbol(market))}>
        <div className="body" ref={body}>
          <span className="td-title">{isNew ? tr('ADD A PAIR') : tr('%1 · SETTINGS', binanceSymbol(market))}</span>
          <div className="note" style={{ color: 'var(--text-dim)' }}>{fx
            ? tr('Forex from Dukascopy\'s historical data feed (no key): bid prices, each timeframe chosen from the first day chosen; the trading day runs from 17:00 to 17:00 New York. Dukascopy publishes a day once it is over: the newest bars are yesterday\'s. Indicators are Charts\' engine.')
            : tr('Binance spot: closed bars of each timeframe chosen, from the first day chosen, then kept up to date every minute while Deepwater runs. Indicators are Charts\' engine, on each series\' whole history.')}</div>
          {isNew ? <div style={{ display: 'flex', gap: 6 }}>
            {toggle(!fx, tr('CRYPTO · BINANCE'), () => setKind(false), phone ? '' : ' wide')}
            {toggle(fx, tr('FOREX · DUKASCOPY'), () => setKind(true), phone ? '' : ' wide')}
          </div> : null}
          <div className="section">{tr('Pair')}</div>
          <div style={{ display: 'flex', flexDirection: phone ? 'column' : 'row', gap: 8, alignItems: phone ? 'stretch' : 'center' }}>
            {fx && isNew
              ? <select value={fxPick} onChange={(e) => setFxPick(e.target.value)} style={{ minWidth: 200 }}>{majors.map((m) => <option key={m.symbol} value={m.symbol}>{m.symbol}</option>)}</select>
              : <input type="text" value={symbol} placeholder="ETHUSDT" readOnly={!isNew} style={{ maxWidth: 200 }}
                  onChange={(e) => setSymbol(e.target.value.replace(/[^A-Za-z0-9]/g, '').slice(0, 20).toUpperCase())} />}
            <span style={{ font: '11px var(--mono)', color: sym.color }}>{sym.text}</span>
          </div>
          <div className="section">{tr('History')}</div>
          {radio(!fromDate, fromFirstText, () => setFromDate(false))}
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            {radio(fromDate, tr('From'), () => setFromDate(true))}
            <DayField value={date} min={fx ? major?.first ?? '2003-05-04' : '2017-01-01'} onChange={(d) => { setDate(d); setFromDate(true) }} />
          </div>
          <div className="section">{tr('Timeframes')}</div>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {TIMEFRAMES.map((x) => {
              const kept = fx && x.seconds === 3600 && derived
              return <span key={x.seconds}>{toggle(tfs.includes(x.seconds) || kept, x.name, () => { if (!kept) setTfs(tfs.includes(x.seconds) ? tfs.filter((s) => s !== x.seconds) : [...tfs, x.seconds]) }, '', kept ? tr('Kept: 4h, 1D and 1W are made from it') : undefined)}</span>
            })}
          </div>
          <div className="note">{fx
            ? tr('1h to 1W come from Dukascopy\'s monthly files (about 280 a pair from 2003: hours). 1m, 5m and 15m need its minute files, one a day (about 6 000 a pair, some 15 s each: days). 4h, 1D and 1W are made from 1h, which comes with them.')
            : tr('1m is about 4.9 million bars from 2017 for BTCUSDT (≈ 2 GB with 23 indicator columns); 1h, 81 000.')}</div>
          {!fx ? <>
            <div className="section">{tr('Footprint')}</div>
            <div className="note">{tr('Buyers and sellers at every price level, minute by minute, from Binance\'s daily trade archives (data.binance.vision, no key): every trade of the day, read once. Levels of one basis point (0.01 % of the price), the same grid in every year. About 130 KB a day per market.')}</div>
            <div style={{ display: 'flex', gap: 6 }}>
              {['spot', 'perp'].map((v) => <span key={v}>{toggle(fpVenues.includes(v), v === 'spot' ? tr('Spot') : tr('Perpetual USD-M'), () => setFpVenues(fpVenues.includes(v) ? fpVenues.filter((x) => x !== v) : [...fpVenues, v]), ' wide')}</span>)}
            </div>
            {radio(!fpFrom, tr('From the first archive (spot 2017-08-17, perpetual 2019-12-31)'), () => setFpFrom(false))}
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              {radio(fpFrom, tr('From'), () => setFpFrom(true))}
              <DayField value={fpDate} min="2017-08-17" onChange={(d) => { setFpDate(d); setFpFrom(true) }} />
            </div>
            <div className="section">{tr('Order book and positions')}</div>
            <div className="note">{tr('From Binance\'s daily archives of the USD-M perpetual, each from its first day: the order book\'s depth out to ±0.2, 1, 2, 3, 4 and 5 % of the price every 30 seconds (from 2023), and the open interest with the long/short ratios every 5 minutes (from 2020). The live book is kept in memory while Deepwater runs (spot and perpetual, for live trading): never written to disk, gone when Deepwater closes.')}</div>
            <div style={{ display: 'flex', gap: 6, flexDirection: phone ? 'column' : 'row' }}>
              {toggle(depth, tr('Book depth'), () => setDepth(!depth), ' wide')}
              {toggle(oi, tr('Open interest'), () => setOi(!oi), ' wide')}
              {toggle(liveBook, tr('Live book (memory)'), () => setLiveBook(!liveBook), ' wide', tr('The order book and the trades of the spot market and the perpetual, kept in memory while Deepwater runs, never written to disk: the agents read the live book and today\'s footprint from them'))}
            </div>
          </> : null}
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <div className="section" style={{ flex: 1 }}>{tr('Indicators')}</div>
            <Tip text={tr('The 23 columns BTCUSDT records by default: averages 20/50/200, Bollinger, RSI 14, MACD, ATR, DMI, Stochastic, OBV, VWAP')}>
              <button className="td-sec" onClick={() => defaults && setInds(defaults.crypto.indicators)}>{tr('DEFAULT LIST')}</button>
            </Tip>
            <button className="td-sec" onClick={() => setInds([])}>{tr('NONE')}</button>
          </div>
          <div>
            {!inds.length ? <div className="note">{tr('No indicator: only the bars are recorded.')}</div> : inds.map((ind, i) => {
              const d = info?.indicators[i]
              const where = ind.tfs?.length ? '  ' + tr('(only %1)', ind.tfs.map(tfName).join(' ')) : ''
              return (
                <div key={i} className="td-indrow" style={phone ? { flexWrap: 'wrap' } : undefined}>
                  <span style={{ flex: 1, font: '12px var(--sans)', color: 'var(--text)' }}>{d?.describe ?? ind.id}</span>
                  <span style={{ font: '10px var(--mono)', color: 'var(--text-dim)', userSelect: 'text' }}>{(d?.columns ?? []).join('  ') + where}</span>
                  <Tip text={tr('Remove')}><button className="td-sec" style={{ border: 0, fontSize: 15, padding: '0 6px', color: 'var(--text-mute)' }} onClick={() => setInds(inds.filter((_, k) => k !== i))}>×</button></Tip>
                </div>
              )
            })}
          </div>
          <div className="td-addbox">
            <span className="dw-micro">{tr('ADD AN INDICATOR')}</span>
            <select value={pick} onChange={(e) => setPick(e.target.value)}>
              {defs.map((d) => <option key={d.id} value={d.id}>{tc(d.group) + '  ·  ' + tc(d.name)}</option>)}
            </select>
            <div style={{ display: 'grid', gridTemplateColumns: phone ? '1fr' : 'auto 1fr auto 1fr auto 1fr', gap: '4px 10px', alignItems: 'center' }}>
              {!formInputs.length ? <span className="note">{tr('No setting.')}</span> : formInputs.map((i: any) => (
                <InputField key={i.key} def={i} value={form[i.key]} onChange={(v) => setForm({ ...form, [i.key]: v })} />
              ))}
            </div>
            {(def?.outputs ?? []).length > 1 ? (
              <div style={{ display: 'grid', gridTemplateColumns: phone ? 'auto 1fr' : 'auto 1fr auto 1fr', gap: '3px 8px', alignItems: 'center' }}>
                {(def.outputs as any[]).map((o) => {
                  const usable = !!check?.res.outputs.includes(o.key)
                  const tip = check?.res.ahead.includes(o.key) ? tr('Looks ahead: its values change once later bars come') : !usable ? tr('No value with these settings') : undefined
                  return [
                    <Tip key={o.key + 'c'} text={tip}><label className={`check${usable ? '' : ' dis'}`}><input type="checkbox" disabled={!usable} checked={!!outs[o.key] && usable} onChange={(e) => setOuts({ ...outs, [o.key]: e.target.checked })} />{tc(o.label)}</label></Tip>,
                    <span key={o.key + 'n'} style={{ font: '10px var(--mono)', color: 'var(--text-mute)' }}>{outNames[o.key] ?? ''}</span>,
                  ]
                })}
              </div>
            ) : null}
            <div style={{ display: 'flex', gap: 8, alignItems: 'flex-start' }}>
              <span className="note" style={{ flex: 1, color: checkColor }}>{checkText}</span>
              <button className="td-sec" disabled={!canAdd} onClick={addIndicator}>{tr('ADD')}</button>
            </div>
          </div>
          <div className="section">{tr('Size')}</div>
          <span style={{ font: '700 12px var(--mono)', color: 'var(--text)' }}>{from ? tr('≈ %1  ·  ≈ %2 on disk', barsText(nBars), bytesText(size)) : '—'}</span>
          <div className="note" style={{ whiteSpace: 'pre-wrap' }}>{from ? per.join('  ·  ') + '\n' + trn('%n indicator column(s). From the database\'s own size: about 95 bytes a bar and 10 a value.', nCols) : tr('Known once Binance gives the pair\'s first day.')}</div>
        </div>
        {phone ? (
          // phones: the note on a row of its own, then REMOVE, then CANCEL and SAVE (one row is too narrow for the three)
          <div className="foot">
            {problem ? <span style={{ width: '100%', font: '11px var(--sans)', color: 'var(--warn)' }}>{problem}</span> : null}
            {!isNew ? <div style={{ width: '100%' }}><button className="td-sec danger" onClick={remove}>{tr('REMOVE THE PAIR')}</button></div> : null}
            <span style={{ flex: 1 }} />
            <button className="td-sec" onClick={onClose}>{tr('CANCEL')}</button>
            <button className="td-primary" disabled={!canSave} onClick={save}>{isNew ? tr('ADD THE PAIR') : tr('SAVE')}</button>
          </div>
        ) : (
          <div className="foot">
            {!isNew ? <button className="td-sec danger" onClick={remove}>{tr('REMOVE THE PAIR')}</button> : null}
            <span style={{ flex: 1, font: '11px var(--sans)', color: 'var(--warn)' }}>{problem}</span>
            <button className="td-sec" onClick={onClose}>{tr('CANCEL')}</button>
            <button className="td-primary" disabled={!canSave} onClick={save}>{isNew ? tr('ADD THE PAIR') : tr('SAVE')}</button>
          </div>
        )}
      </div>
      {ask ? <Confirm title={ask.title} text={ask.text} yes={ask.yes} no={tr('Cancel')} onYes={() => { const f = ask.then; setAsk(null); f() }} onNo={() => setAsk(null)} /> : null}
    </div>, document.body)
}

function InputField({ def, value, onChange }: { def: any; value: unknown; onChange: (v: unknown) => void }) {
  const label = <span style={{ font: '11px var(--sans)', color: 'var(--text-dim)' }}>{tc(def.label)}</span>
  let field: ReactNode
  if (def.type === 'int' || def.type === 'float') {
    field = <input type="number" style={{ minWidth: 110, width: '100%', boxSizing: 'border-box' }} value={String(value ?? '')} step={def.type === 'int' ? 1 : def.step ?? 0.1}
      min={def.min ?? undefined} max={def.max ?? undefined}
      onChange={(e) => { const v = def.type === 'int' ? parseInt(e.target.value) : parseFloat(e.target.value); if (Number.isFinite(v)) onChange(v) }} />
  } else {
    const opts: string[] = def.type === 'source' ? ['close', 'open', 'high', 'low', 'hl2', 'hlc3', 'ohlc4', 'hlcc4', 'volume'] : def.options ?? []
    field = <select style={{ minWidth: 110 }} value={String(value ?? '')} onChange={(e) => onChange(e.target.value)}>{opts.map((o) => <option key={o} value={o}>{tc(o)}</option>)}</select>
  }
  return <>{label}{field}</>
}

/** A day as the Qt QDateEdit shows it (yyyy-MM-dd), kept within [min, today]. */
function DayField({ value, min, onChange }: { value: string; min: string; onChange: (d: string) => void }) {
  const [text, setText] = useState(value)
  useEffect(() => setText(value), [value])
  const commit = (t: string) => {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(t) || Number.isNaN(Date.parse(t + 'T00:00:00Z'))) { setText(value); return }
    const d = t < min ? min : t > today() ? today() : t
    setText(d)
    if (d !== value) onChange(d)
  }
  return <input type="text" value={text} style={{ maxWidth: 150 }} onChange={(e) => setText(e.target.value)} onBlur={(e) => commit(e.target.value)}
    onKeyDown={(e) => { if (e.key === 'Enter') commit((e.target as HTMLInputElement).value) }} />
}
