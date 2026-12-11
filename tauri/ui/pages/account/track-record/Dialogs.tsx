// Dialogs of the Track Record page (the Qt app's TrDialogs): + LOG TRADE / edit, account form, import (statement files
// and the live bridge).
import { useEffect, useMemo, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { num } from '../../../core/format'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { useQuotes, instruments, type Instrument } from '../../../core/quotes'
import { useEvent } from '../../../core/page'
import { openPath } from '../../../core/ipc'
import { mobileOs } from '../../../core/touch'
import * as api from '../../../api/account'
import { Dialog, Field, ask, pickFile, pickFolder, isUri, readPicked } from '../ui'
import { parseNumber, fxRate, fxSymbolsFor } from '../fx'
import { longDate, unitLabel, localeMonth } from '../kit'

const numText = (v: number | null | undefined) => (v != null && Number.isFinite(v) ? String(+v.toPrecision(10)) : '')
const numOf = (s: string) => (s.trim() ? parseNumber(s, true) : NaN)
const toLocalInput = (ms: number) => { const d = new Date(ms); const p = (n: number) => String(n).padStart(2, '0'); return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}` }
const fromLocalInput = (s: string) => new Date(s).getTime()

/** The Qt app's QDateTimeEdit ("dd MMM yyyy  HH:mm", the interface language's month names, calendar popup): typed
 *  text is read when the field is left (or Enter), the up / down arrows step the section under the caret. The value is
 *  a datetime-local string ("2026-11-29T09:36"). */
function DateTimeField({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const show = (v: string) => {
    const d = new Date(v)
    if (!Number.isFinite(d.getTime())) return v
    const p = (n: number) => String(n).padStart(2, '0')
    return `${p(d.getDate())} ${localeMonth(d.getMonth() + 1)} ${d.getFullYear()}  ${p(d.getHours())}:${p(d.getMinutes())}`
  }
  const [text, setText] = useState(show(value))
  useEffect(() => setText(show(value)), [value])
  const picker = useRef<HTMLInputElement>(null)
  const parse = (s: string): string | null => {
    const m = s.trim().match(/^(\d{1,2})\s+(\S+)\s+(\d{4})\s+(\d{1,2}):(\d{2})$/)
    if (!m) return null
    const key = (x: string) => x.toLowerCase().replace('.', '')
    let mon = -1
    for (let k = 1; k <= 12; k++) if (key(localeMonth(k)) === key(m[2]) || key(['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][k - 1]) === key(m[2])) mon = k
    const d = new Date(Number(m[3]), mon - 1, Number(m[1]), Number(m[4]), Number(m[5]))
    if (mon < 0 || d.getDate() !== Number(m[1]) || Number(m[4]) > 23 || Number(m[5]) > 59) return null
    return toLocalInput(d.getTime())
  }
  const commit = () => { const v = parse(text); if (v) onChange(v); else setText(show(value)) }
  const step = (e: React.KeyboardEvent<HTMLInputElement>, dir: number) => {
    const d = new Date(value)
    if (!Number.isFinite(d.getTime())) return
    const at = e.currentTarget.selectionStart ?? 0
    const s = show(value), first = s.indexOf(' '), second = s.indexOf(' ', first + 1), year = s.indexOf(' ', second + 1), colon = s.lastIndexOf(':')
    if (at <= first) d.setDate(d.getDate() + dir)
    else if (at <= second) d.setMonth(d.getMonth() + dir)
    else if (at <= year) d.setFullYear(d.getFullYear() + dir)
    else if (at <= colon) d.setHours(d.getHours() + dir)
    else d.setMinutes(d.getMinutes() + dir)
    const caret = at
    onChange(toLocalInput(d.getTime()))
    const el = e.currentTarget
    requestAnimationFrame(() => el.setSelectionRange(caret, caret))
  }
  return (
    <span style={{ position: 'relative', display: 'block' }}>
      <input value={text} onChange={(e) => setText(e.target.value)} onBlur={commit} style={{ paddingRight: 26 }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit()
          else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); step(e, e.key === 'ArrowUp' ? 1 : -1) }
        }} />
      {/* the calendar popup: the platform's date and time picker over the field's drop-down arrow */}
      <input ref={picker} type="datetime-local" value={value} tabIndex={-1} aria-hidden onChange={(e) => { if (e.target.value) onChange(e.target.value) }}
        style={{ position: 'absolute', right: 0, top: 0, width: 24, height: '100%', minHeight: 0, opacity: 0, padding: 0, border: 0, cursor: 'pointer' }}
        onClick={(e) => { try { (e.currentTarget as HTMLInputElement & { showPicker?: () => void }).showPicker?.() } catch { /* not supported: the field stays typed */ } }} />
      <svg width="8" height="5" viewBox="0 0 8 5" style={{ position: 'absolute', right: 9, top: '50%', marginTop: -2, pointerEvents: 'none' }}>
        <path d="M0.5 0.5L4 4L7.5 0.5" fill="none" stroke="currentColor" strokeWidth="1.2" />
      </svg>
    </span>
  )
}

/** Instruments of the form (no bonds) with their display names and specs. */
export function useCatalogue() {
  const [cat, setCat] = useState<{ list: Instrument[]; specs: Record<string, api.Spec> } | null>(null)
  useEffect(() => {
    instruments().then(async (list) => {
      const specs = await api.specs(list.map((i) => i.symbol))
      setCat({ list, specs })
    }).catch(() => {})
  }, [])
  return cat
}

export function TradeDialog({ trade, ccy, isNew, phone, onClose, onSaved }: { trade: api.Trade | null; ccy: string; isNew: boolean; phone: boolean; onClose: () => void; onSaved: () => void }) {
  const cat = useCatalogue()
  const [strats, setStrats] = useState<string[]>([])
  useEffect(() => { api.strategies().then(setStrats).catch(() => {}) }, [])
  const now = Date.now()
  const [sym, setSym] = useState(trade ? trade.display : 'EUR/USD')
  const [side, setSide] = useState<api.Side>(trade?.side ?? 'long')
  const [open, setOpen] = useState(toLocalInput(trade?.open ?? now - 3600e3))
  const [close, setClose] = useState(toLocalInput(trade?.close ?? now))
  const [entry, setEntry] = useState(numText(trade?.entry))
  const [exit, setExit] = useState(numText(trade?.exit))
  const [lots, setLots] = useState(numText(trade?.lots))
  const [sl, setSl] = useState(numText(trade?.sl))
  const [tp, setTp] = useState(numText(trade?.tp))
  const [pnl, setPnl] = useState(isNew ? '' : numText(trade?.pnl))
  const [comm, setComm] = useState(isNew ? '' : numText(trade?.commission))
  const [swap, setSwap] = useState(isNew ? '' : numText(trade?.swap))
  const [strat, setStrat] = useState(trade?.strategy ?? '')
  const [comment, setComment] = useState(trade?.comment ?? '')
  const [err, setErr] = useState('')
  const names = useMemo(() => (cat ? cat.list.filter((i) => i.category !== 'Bond').map((i) => cat.specs[i.symbol]?.display ?? i.symbol) : []), [cat])
  const symbolOf = (txt: string) => {
    const s = txt.trim()
    if (cat) for (const i of cat.list) if ((cat.specs[i.symbol]?.display ?? '').toLowerCase() === s.toLowerCase()) return i.symbol
    return s
  }
  const symbol = symbolOf(sym)
  const sp: api.Spec | undefined = cat?.specs[symbol]
  const spec = sp ?? { display: sym, contract: 1, unit: 'units', priceUnit: 1, quoteCcy: 'USD' } as api.Spec
  // subscribe to the conversion rate so the estimate is in the account currency
  const need = cat ? fxSymbolsFor(cat.list, spec.quoteCcy, ccy) : []
  const q = useQuotes(need)
  const estimate = (en: number, ex: number, lo: number) => {
    if (!Number.isFinite(en) || !Number.isFinite(ex) || !Number.isFinite(lo) || !cat) return NaN
    const move = (side === 'long' ? ex - en : en - ex) * lo * spec.contract * spec.priceUnit
    const rate = fxRate(cat.list, q, spec.quoteCcy, ccy)
    return Number.isFinite(rate) ? move * rate : NaN
  }
  const est = estimate(numOf(entry), numOf(exit), numOf(lots))
  const hint = t('account', '1 lot of %1 = %2 %3. Leave P&L empty to use the estimate from prices and size%4.', spec.display, num(spec.contract, 0), unitLabel(spec.unit),
    spec.quoteCcy === ccy ? '' : t('account', ' (converted from %1 at today\'s rate, not the rate of the trade day)', spec.quoteCcy))
  const save = async () => {
    const bad: string[] = []
    if (!symbol) bad.push(t('account', 'instrument'))
    const en = numOf(entry), ex = numOf(exit), lo = numOf(lots)
    if (!Number.isFinite(en) || en <= 0) bad.push(t('account', 'entry price'))
    if (!Number.isFinite(ex) || ex <= 0) bad.push(t('account', 'exit price'))
    if (!Number.isFinite(lo) || lo <= 0) bad.push(t('account', 'size'))
    if (fromLocalInput(close) < fromLocalInput(open)) bad.push(t('account', 'close time before open time'))
    let p = numOf(pnl)
    if (!Number.isFinite(p)) p = estimate(en, ex, lo)
    if (!Number.isFinite(p)) bad.push(t('account', 'P&L (no estimate available: enter it)'))
    const stop = numOf(sl), target = numOf(tp)
    if (Number.isFinite(stop) && Number.isFinite(en) && stop === en) bad.push(t('account', 'stop equal to entry'))
    if (bad.length) { setErr(t('account', 'Check: %1.', bad.join(', '))); return }
    const cm = numOf(comm), sw = numOf(swap)
    try {
      await api.saveTrade({ id: isNew ? undefined : trade!.id, symbol, side, open: fromLocalInput(open), close: fromLocalInput(close), entry: en, exit: ex, lots: lo,
        sl: Number.isFinite(stop) ? stop : null, tp: Number.isFinite(target) ? target : null, pnl: p, commission: Number.isFinite(cm) ? cm : 0,
        swap: Number.isFinite(sw) ? sw : 0, strategy: strat.trim(), comment: comment.trim() })
      onSaved(); onClose()
    } catch (e) { setErr(String((e as Error).message ?? e)) }
  }
  return (
    <Dialog width={600} phone={phone} onClose={onClose} footer={<>
      <span style={{ flex: 1 }} />
      <button className="acct-btn" onClick={onClose}>{t('account', 'CANCEL')}</button>
      <button className="acct-btn primary" onClick={save}>{isNew ? t('account', 'SAVE TRADE') : t('account', 'SAVE CHANGES')}</button>
    </>}>
      <div className="acct-title">{isNew ? t('account', 'LOG A CLOSED TRADE') : t('account', 'EDIT TRADE')}</div>
      <div className="acct-grid">
        <Field label={t('account', 'Instrument')}>
          <input list="acct-instruments" value={sym} onChange={(e) => setSym(e.target.value)} />
          <datalist id="acct-instruments">{names.map((n) => <option key={n} value={n} />)}</datalist>
        </Field>
        <Field label={t('account', 'Side')}>
          <div className="acct-row">
            <button className={`acct-btn long${side === 'long' ? ' on' : ''}`} style={{ flex: 1 }} onClick={() => setSide('long')}>↗ LONG</button>
            <button className={`acct-btn short${side === 'short' ? ' on' : ''}`} style={{ flex: 1 }} onClick={() => setSide('short')}>↘ SHORT</button>
          </div>
        </Field>
        <Field label={t('account', 'Opened (local time)')}><DateTimeField value={open} onChange={setOpen} /></Field>
        <Field label={t('account', 'Closed (local time)')}><DateTimeField value={close} onChange={setClose} /></Field>
        <Field label={t('account', 'Entry price')}><input value={entry} onChange={(e) => setEntry(e.target.value)} /></Field>
        <Field label={t('account', 'Exit price')}><input value={exit} onChange={(e) => setExit(e.target.value)} /></Field>
        <Field label={t('account', 'Size (lots)')}><input value={lots} onChange={(e) => setLots(e.target.value)} /></Field>
        <Field label={t('account', 'P&L (%1)', ccy)}><input value={pnl} placeholder={Number.isFinite(est) ? num(est, 2) : t('account', 'required')} onChange={(e) => setPnl(e.target.value)} /></Field>
        <Field label={t('account', 'Stop loss (optional)')}><input value={sl} onChange={(e) => setSl(e.target.value)} /></Field>
        <Field label={t('account', 'Take profit (optional)')}><input value={tp} onChange={(e) => setTp(e.target.value)} /></Field>
        <Field label={t('account', 'Commission')}><input value={comm} placeholder="0" onChange={(e) => setComm(e.target.value)} /></Field>
        <Field label={t('account', 'Swap')}><input value={swap} placeholder="0" onChange={(e) => setSwap(e.target.value)} /></Field>
        <Field label={t('account', 'Strategy')}>
          <input list="acct-strategies" value={strat} onChange={(e) => setStrat(e.target.value)} />
          <datalist id="acct-strategies">{strats.map((n) => <option key={n} value={n} />)}</datalist>
        </Field>
        <Field label={t('account', 'Comment')}><input value={comment} onChange={(e) => setComment(e.target.value)} /></Field>
      </div>
      <div className="acct-note">{hint}</div>
      {err ? <div className="acct-note error">{err}</div> : null}
    </Dialog>
  )
}

const CCYS = ['USD', 'EUR', 'GBP', 'JPY', 'CHF', 'CAD', 'AUD', 'NZD', 'SGD', 'HKD', 'SEK', 'NOK', 'PLN', 'ZAR']
const PLATFORMS: [string, () => string][] = [['Manual', () => t('account', 'Manual')], ['MT4', () => 'MT4'], ['MT5', () => 'MT5'], ['cTrader', () => 'cTrader'], ['Other', () => t('account', 'Other')]]

/** Resolves with the account typed (null: cancelled). */
export function AccountDialog({ a, isNew, phone, onClose, onDone }: { a: api.AccountIn & { demo?: boolean }; isNew: boolean; phone: boolean; onClose: () => void; onDone: (a: api.AccountIn) => void }) {
  const [name, setName] = useState(a.name)
  const [ccy, setCcy] = useState(a.currency)
  const [bal, setBal] = useState(a.balance > 0 ? a.balance.toFixed(2) : '')
  const [plat, setPlat] = useState(PLATFORMS.some(([k]) => k === a.platform) ? a.platform : 'Manual')
  const [err, setErr] = useState('')
  const ok = () => {
    const b = parseNumber(bal, true)
    const c3 = ccy.trim().toUpperCase()
    if (!name.trim()) { setErr(t('account', 'Give the account a name.')); return }
    if (c3.length !== 3) { setErr(t('account', 'Currency: a 3-letter code (USD, EUR…).')); return }
    if (bal.trim() && (!Number.isFinite(b) || b < 0)) { setErr(t('account', 'Starting balance: a positive number.')); return }
    onDone({ id: a.id, name: name.trim(), currency: c3, balance: Number.isFinite(b) ? b : 0, platform: plat })
    onClose()
  }
  return (
    <Dialog width={460} phone={phone} onClose={onClose} footer={<>
      <span style={{ flex: 1 }} />
      <button className="acct-btn" onClick={onClose}>{t('account', 'CANCEL')}</button>
      <button className="acct-btn primary" onClick={ok}>{isNew ? t('account', 'ADD ACCOUNT') : t('account', 'SAVE')}</button>
    </>}>
      <div className="acct-title">{isNew ? t('account', 'ADD ACCOUNT') : t('account', 'EDIT ACCOUNT')}</div>
      <Field label={t('account', 'Name')}><input value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>
      <Field label={t('account', 'Account currency')}>
        <input list="acct-ccys" value={ccy} onChange={(e) => setCcy(e.target.value)} />
        <datalist id="acct-ccys">{CCYS.map((x) => <option key={x} value={x} />)}</datalist>
      </Field>
      <Field label={t('account', 'Starting balance')}><input value={bal} placeholder="e.g. 10000" onChange={(e) => setBal(e.target.value)} /></Field>
      <div className="acct-note">{t('account', 'Deposits minus withdrawals. Percentages (drawdown, % of balance) are computed from it.')}</div>
      <Field label={t('account', 'Platform')}>
        <select value={plat} onChange={(e) => setPlat(e.target.value)}>{PLATFORMS.map(([k, l]) => <option key={k} value={k}>{l()}</option>)}</select>
      </Field>
      {a.demo ? <div className="acct-note error">{t('account', 'This is the demo account: its trades are invented sample data.')}</div> : null}
      {err ? <div className="acct-note error">{err}</div> : null}
    </Dialog>
  )
}

const offLabel = (h: number) => (h === 0 ? 'UTC' : `UTC${h > 0 ? '+' : '−'}${Math.abs(h)}`)

export function ImportDialog({ phone, onClose, openAccount }: { phone: boolean; onClose: () => void; openAccount: (a: api.AccountIn) => Promise<api.AccountIn | null> }) {
  const [accounts, setAccounts] = useState<api.AccountRow[]>([])
  const [target, setTarget] = useState('')
  const [off, setOff] = useState<number>(getSetting<number>('account.import.serverOffsetMin', 0))
  const [path, setPath] = useState('')
  const [res, setRes] = useState<api.Preview | null>(null)
  const [busy, setBusy] = useState(false)
  const [done, setDone] = useState('')
  const [bridge, setBridge] = useState<api.BridgeStatus | null>(null)
  const [bridgeNote, setBridgeNote] = useState('')
  const fill = async () => {
    const l = await api.list()
    setAccounts(l)
    const cur = l.find((a) => a.current && !a.demo)
    setTarget(cur ? cur.id : '')
  }
  useEffect(() => { fill(); api.bridgeStatus().then(setBridge).catch(() => {}) }, [])
  useEvent('account.bridge', () => { api.bridgeStatus().then(setBridge).catch(() => {}) })
  // a mobile picker's URI (Android content://): its bytes and name, read once (the Qt app's QFile opened the URI)
  const picked = useRef<{ uri: string; data: string; name: string } | null>(null)
  const parse = async (p: string, o: number) => {
    if (!p) return
    setBusy(true); setDone('')
    try {
      if (isUri(p)) {
        if (picked.current?.uri !== p) picked.current = { uri: p, ...(await readPicked(p)) }
        setRes(await api.importParseData(picked.current.data, picked.current.name, o))
      } else setRes(await api.importParse(p, o))
    } catch (e) { setRes({ ok: false, error: String((e as Error).message ?? e) } as api.Preview) }
    setBusy(false)
  }
  const choose = async () => {
    const start = getSetting<string>('account.import.lastDir', '')
    const f = await pickFile(t('account', 'Statement or history file'), t('account', 'Statements (*.htm *.html *.csv *.txt)'), ['htm', 'html', 'csv', 'txt'], start || undefined)
    if (!f) return
    if (!isUri(f)) setSetting('account.import.lastDir', f.replace(/[\\/][^\\/]*$/, ''))
    setPath(f)
    parse(f, off)
  }
  const changeOff = async (o: number) => {
    setOff(o)
    setSetting('account.import.serverOffsetMin', o)
    if (!path || !res || !res.count) { parse(path, o); return }
    try { setRes(await api.importReoffset(res.token, o)) } catch { parse(path, o) }   // the file is not read again
  }
  let preview = '', previewOk = false
  if (res) {
    if (!res.ok) preview = res.error || t('account', 'No trades found.')
    else {
      previewOk = true
      preview = t('account', res.count === 1 ? '%1 · %2 closed trade · %3 → %4' : '%1 · %2 closed trades · %3 → %4', t('account', res.format), res.count, longDate(res.first), longDate(res.last))
      if (res.deposits != null) preview += t('account', ' · deposits %1 %2', num(res.deposits, 2), res.currency)
      if (res.login) preview += t('account', ' · account %1', res.login)
      if (res.skipped) preview += t('account', res.skipped === 1 ? ' · %1 row not read' : ' · %1 rows not read', res.skipped)
      if (res.warnings.length) preview += '\n' + res.warnings.join(' ')
    }
  }
  const doImport = async () => {
    if (!res?.ok) return
    let id = target
    let newAcc: api.AccountIn | undefined
    if (!id) {
      const platform = res.platform || 'Other'
      let name = res.login ? `${platform} ${res.login}` : t('account', '%1 account', platform)
      if (res.broker) name += ' · ' + res.broker
      const a = await openAccount({ name, currency: res.currency || 'USD', balance: res.deposits ?? 0, platform })
      if (!a) return
      newAcc = a
    } else {
      const a = accounts.find((x) => x.id === id)
      if (a && res.currency && a.currency && res.currency.toUpperCase() !== a.currency.toUpperCase()) {
        // the profits are stored as they are, in the account's currency: a mismatch is the user's call, never silent
        if (!(await ask(t('account', 'Another currency'), t('account', 'This statement is in %1 but the account "%2" is in %3. Its profits would be added as %3 without conversion.\n\nImport into it anyway?', res.currency, a.name, a.currency)))) return
      }
    }
    try {
      const c = await api.importCommit(res.token, id, newAcc)
      let msg = t('account', c.added === 1 ? 'Imported %1 new trade (%2 already in the journal).' : 'Imported %1 new trades (%2 already in the journal).', c.added, c.already)
      if (c.fixed) msg += ' ' + t('account', c.fixed === 1 ? 'Times of %1 trade corrected to this offset.' : 'Times of %1 trades corrected to this offset.', c.fixed)
      setDone(msg)
      setRes(null)
      id = c.accountId
      await fill()
      setTarget(id)
    } catch (e) { setDone(String((e as Error).message ?? e)) }
  }
  const chooseFolder = async () => {
    const start = bridge?.folder || bridge?.candidates[0] || undefined
    const dir = await pickFolder(t('account', 'Folder with the Deepwater_*.csv files'), start)
    if (!dir) return
    setBridge(await api.bridgeSetFolder(dir))
    setBridgeNote('')
  }
  const saveSources = async () => {
    const dir = await pickFolder(t('account', 'Save the bridge sources into'))
    if (!dir) return
    const r = await api.bridgeExport(dir)
    setBridgeNote(r.files.length ? t('account', 'Saved %1 files in %2', r.files.length, r.dir) : t('account', 'Could not write the files.'))
    if (r.files.length) openPath(r.dir).catch(() => {})
  }
  return (
    <Dialog width={680} phone={phone} onClose={onClose} footer={<><span style={{ flex: 1 }} /><button className="acct-btn" onClick={onClose}>{t('account', 'CLOSE')}</button></>}>
      <div className="acct-title">{t('account', 'IMPORT TRADES')}</div>
      <div className="acct-note">{t('account', 'No broker password is needed: export the history from your platform, or let the read-only bridge write it for you. Everything stays on this computer.')}</div>
      <div className="acct-section">{t('account', 'FROM A STATEMENT FILE')}</div>
      <div className="acct-note">{t('account', 'MT4: Account History › right click › All History, then Save as Detailed Report (.htm).\nMT5: History › right click › Report › HTML.   cTrader: History › export CSV.   Any CSV with a header row (symbol, side, open/close time, prices, size, profit) works too.')}</div>
      <div className="acct-row">
        <span className="acct-field"><span>{t('account', 'Statement times are in').toUpperCase()}</span></span>
        <select style={{ width: 120 }} value={off} onChange={(e) => changeOff(Number(e.target.value))}>
          {Array.from({ length: 27 }, (_, i) => i - 12).map((h) => <option key={h} value={h * 60}>{offLabel(h)}</option>)}
        </select>
      </div>
      <div className="acct-note">{t('account', 'MetaTrader statements use the broker\'s server time (often UTC+2 in winter, UTC+3 in summer). cTrader exports say their zone in the column titles.')}</div>
      <div className="acct-row">
        <button className="acct-btn" onClick={choose}>{t('account', 'CHOOSE FILE…')}</button>
        <span className="acct-note" style={{ flex: 1, overflow: 'hidden', textOverflow: 'ellipsis' }}>{path ? (isUri(path) && picked.current?.uri === path && picked.current.name ? picked.current.name : path.split(/[\\/]/).pop()) : t('account', 'No file chosen.')}</span>
      </div>
      {busy ? <div className="acct-note">…</div> : preview ? <div className={`acct-note ${previewOk ? 'ok' : 'error'}`}>{preview}</div> : null}
      {done ? <div className="acct-note ok">{done}</div> : null}
      <div className="acct-row">
        <span className="acct-field"><span>{t('account', 'Into').toUpperCase()}</span></span>
        <select style={{ flex: 1 }} value={target} onChange={(e) => setTarget(e.target.value)}>
          {accounts.filter((a) => !a.demo).map((a) => <option key={a.id} value={a.id}>{a.name + '  ·  ' + a.currency}</option>)}
          <option value="">{t('account', 'New account (from the file)')}</option>
        </select>
        <button className="acct-btn primary" disabled={!res?.ok} onClick={doImport}>{t('account', 'IMPORT')}</button>
      </div>
      {/* the bridge runs beside MetaTrader or cTrader on a computer; a phone or tablet has no folder picker */}
      {mobileOs() ? null : <>
        <div className="acct-section" style={{ marginTop: 14 }}>{t('account', 'LIVE SYNC · READ-ONLY BRIDGE')}</div>
        <div className="acct-note">{t('account', 'A small Expert Advisor (MT4 / MT5) or cBot (cTrader) writes your closed trades to a file; Deepwater watches the folder and adds new trades as they close. The bridge never sends orders. Save the bridge files, install them in your platform (instructions in README.txt), then choose the folder the files are written to: MetaTrader\'s Common/Files, or Documents/Deepwater for cTrader.')}</div>
        <div className="acct-row" style={phone ? { flexWrap: 'wrap' } : undefined}>
          <input readOnly value={bridge?.folder ?? ''} placeholder={t('account', 'No folder: live sync off')} style={{ flex: 1, minWidth: phone ? '100%' : 0 }} />
          <button className="acct-btn" onClick={chooseFolder}>{t('account', 'CHOOSE FOLDER…')}</button>
          <button className="acct-btn" disabled={!bridge?.folder} onClick={async () => setBridge(await api.bridgeSetFolder(''))}>{t('account', 'STOP')}</button>
        </div>
        {bridge?.candidates.length ? <div className="acct-note">{t('account', 'Found on this computer: %1', bridge.candidates.join('   ·   '))}</div> : null}
        <div className="acct-note ok">{bridgeNote || bridge?.status || ''}</div>
        <div className="acct-row"><button className="acct-btn" onClick={saveSources}>{t('account', 'SAVE BRIDGE FILES…')}</button></div>
      </>}
    </Dialog>
  )
}
