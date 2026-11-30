// Account › Track Record (the Qt app's TrackRecordPage): the trading journal and its statistics. Toolbar and filter bar
// stay fixed; the view (DASHBOARD, TRADE LOG, ADVANCED DETAILS) scrolls under them.
// Test hooks: DW_ACCOUNT_DEMO=1 adds the demo account, DW_TR_VIEW=dashboard|log|advanced, DW_TR_FILTERS=1, DW_TR_SCROLL=<px>,
// DW_HOVER=x,y (a fixed pointer, page coordinates).
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { num } from '../../../core/format'
import { get as getSetting, set as setSetting } from '../../../core/settings'
import { hook, useEvent, useInterval, usePageActive } from '../../../core/page'
import { onAccent, useThemeRevision } from '../../../core/theme'
import * as api from '../../../api/account'
import { PaintPanel } from '../PaintPanel'
import { ComboChip, DialogHost, MenuHost, acctVars, ask, message, openDialog, showMenu, useSize } from '../ui'
import { c, M, mono, cond, setFont, textIn, rect, A, longDate, signedMoney, tradeDate, roundRect, compact, panelFrame, type R } from '../kit'
import { Toolbar, toolbarHeight, importText, logText } from './Toolbar'
import { DashboardView, dashboardLayout } from './DashboardView'
import { TradeLogView, filterRows, tradeLogLayout } from './TradeLogView'
import { AdvancedView, advancedLayout } from './AdvancedView'
import { AccountDialog, ImportDialog, TradeDialog } from './Dialogs'
import type { TrData } from './data'

const DEMO_NAME = 'Demo account · sample trades'

function emptyBox(w: number) {
  const phone = compact(w)
  if (!phone) {
    const b = rect(w / 2 - 330, 60, 660, 250)
    return { box: b, imp: rect(b.x + b.w / 2 + 8, b.y + 160, 170, 32), log: rect(b.x + b.w / 2 - 178, b.y + 160, 170, 32), phone }
  }
  const b = rect(10, 20, w - 20, 340)
  return { box: b, log: rect(b.x + 20, b.y + 190, b.w - 40, 38), imp: rect(b.x + 20, b.y + 238, b.w - 40, 38), phone }
}

export default function TrackRecordPage() {
  useThemeRevision()
  const root = useRef<HTMLDivElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const { w: W, h: H } = useSize(root)
  const active = usePageActive()
  const [viewIdx, setViewIdx] = useState(() => { const v = hook('DW_TR_VIEW') ?? getSetting<string>('account.track-record.view', 'dashboard'); return v === 'log' ? 1 : v === 'advanced' ? 2 : 0 })
  const [filtersOn, setFiltersOn] = useState(hook('DW_TR_FILTERS') === '1')
  const [year, setYear] = useState(0)
  const [instr, setInstr] = useState('')
  const [side, setSide] = useState(0)
  const [strat, setStrat] = useState('')
  const [v, setV] = useState<api.View | null>(null)
  const [play, setPlay] = useState(0)
  const [tick, setTick] = useState(0)
  const [scrollTop, setScrollTop] = useState(0)
  const [outcome, setOutcome] = useState(0)
  const [query, setQuery] = useState('')
  const [pct, setPct] = useState(false)
  const shownError = useRef('')
  const seq = useRef(0)
  const reload = useCallback(() => {
    const n = ++seq.current
    api.view({ year, instrument: instr, side, strategy: strat }).then((x) => { if (n === seq.current) setV(x) }).catch(console.error)
  }, [year, instr, side, strat])
  useEffect(reload, [reload])
  useEvent('account', reload)
  useEffect(() => {
    if (hook('DW_ACCOUNT_DEMO')) api.addDemo().catch(() => {})
    const sc = hook('DW_TR_SCROLL')
    if (sc) setTimeout(() => { if (scroller.current) scroller.current.scrollTop = Number(sc) }, 900)
  }, [])
  // a journal that cannot be read or saved: said once per message, when the page is shown
  useEffect(() => {
    if (!active || !v?.journalError || v.journalError === shownError.current) return
    shownError.current = v.journalError
    message(t('account', 'Trading journal'), v.journalError)
  }, [active, v?.journalError])
  useInterval(() => setTick((x) => x + 1), viewIdx === 0 ? 100 : null)

  const acc = v?.account ?? null
  const d: TrData = useMemo(() => ({
    accountName: acc?.name ?? '', currency: acc?.currency ?? 'USD', balance: acc?.balance ?? 0, hasAccount: !!v?.hasAccount, demo: !!acc?.demo,
    total: v?.total ?? 0, trades: v?.trades ?? [], stats: v?.stats ?? ({} as api.Stats),
  }), [v])
  // the year shown falls back to all years when its trades are gone
  const yearShown = year && v && !v.years.includes(year) ? 0 : year
  const yearText = yearShown ? String(yearShown) : t('account', 'All years')
  const barH = W ? toolbarHeight(W, yearText) : 86
  const phone = compact(W)
  const filterH = filtersOn ? (phone ? 86 : 39) : 0
  const vw = W, vh = Math.max(0, H - barH - filterH)
  const empty = !d.trades.length
  const rows = useMemo(() => filterRows(d, outcome, query), [d, outcome, query])
  const dashL = useMemo(() => (W && v ? dashboardLayout(vw, vh, d) : null), [vw, vh, d])
  const logL = useMemo(() => (W ? tradeLogLayout(vw, rows.length) : null), [vw, rows.length])
  const advL = useMemo(() => (W ? advancedLayout(vw, vh) : null), [vw, vh])
  const contentH = empty ? Math.max(vh, phone ? 380 : 420) : viewIdx === 0 ? dashL?.height ?? 0 : viewIdx === 1 ? logL?.height ?? 0 : advL?.height ?? 0

  const setView = (i: number) => {
    setViewIdx(i)
    setSetting('account.track-record.view', i === 1 ? 'log' : i === 2 ? 'advanced' : 'dashboard')
    if (scroller.current) scroller.current.scrollTop = 0
    setPlay((p) => p + 1)
  }
  const phoneDlg = compact(window.innerWidth)
  const accountForm = (a: api.AccountIn & { demo?: boolean }, isNew: boolean) => new Promise<api.AccountIn | null>((res) => {
    let got: api.AccountIn | null = null
    openDialog((close) => <AccountDialog a={a} isNew={isNew} phone={phoneDlg} onClose={() => { close(); res(got) }} onDone={(x) => { got = x }} />)
  })
  const ensureAccount = async () => {
    if (v?.hasAccount) return true
    const a = await accountForm({ name: t('account', 'My account'), currency: 'USD', balance: 0, platform: 'Manual' }, true)
    if (!a) return false
    await api.addAccount(a)
    return true
  }
  const logTrade = async (editId?: string) => {
    if (!(await ensureAccount())) return
    const x = await api.view({ year: 0, instrument: '', side: 0, strategy: '' })
    if (!x.account) return
    const tr = editId ? x.trades.find((q) => q.id === editId) ?? null : null
    if (editId && !tr) return
    openDialog((close) => <TradeDialog trade={tr} ccy={x.account!.currency} isNew={!editId} phone={phoneDlg} onClose={close} onSaved={reload} />)
  }
  const deleteTrade = async (id: string) => {
    const tr = d.trades.find((q) => q.id === id)
    if (!tr) return
    const what = t('account', '%1 %2 closed %3, %4', tr.display, tr.side === 'long' ? 'LONG' : 'SHORT', tradeDate(tr.close), signedMoney(tr.net, d.currency))
    if (await ask(t('account', 'Delete trade'), t('account', 'Delete this trade from the journal?\n%1', what))) await api.removeTrade(id)
  }
  const importTrades = () => openDialog((close) => <ImportDialog phone={phoneDlg} onClose={close} openAccount={(a) => accountForm(a, true)} />)
  const yearMenu = (r: R) => {
    const items = [{ text: t('account', 'All years'), checked: yearShown === 0, onPick: () => setYear(0) },
      ...(v?.years ?? []).map((y) => ({ text: String(y), checked: yearShown === y, onPick: () => setYear(y) }))]
    showMenu(r.x, r.y + r.h + 3, items)
  }
  const accountMenu = (r: R) => {
    const accs = v?.accounts ?? []
    const items: { text: string; checked?: boolean; disabled?: boolean; separator?: boolean; onPick?: () => void }[] = accs.map((a) => ({
      text: `${a.demo ? t('account', DEMO_NAME) : a.name}   ${num(a.balance, 0)} ${a.currency}`, checked: a.current, onPick: () => { api.setCurrent(a.id) },
    }))
    if (accs.length) items.push({ text: '', separator: true })
    items.push({ text: t('account', 'Add account…'), onPick: async () => {
      const a = await accountForm({ name: t('account', 'My account'), currency: 'USD', balance: 0, platform: 'Manual' }, true)
      if (a) await api.addAccount(a)
    } })
    items.push({ text: t('account', 'Edit account…'), disabled: !acc, onPick: async () => {
      if (!acc) return
      const a = await accountForm({ id: acc.id, name: acc.name, currency: acc.currency, balance: acc.balance, platform: acc.platform, demo: acc.demo }, false)
      if (a) await api.updateAccount(a)
    } })
    items.push({ text: t('account', 'Remove account…'), disabled: !acc, onPick: async () => {
      if (!acc) return
      let q = t('account', 'Remove "%1" and its %2 trades from the journal?\nThis cannot be undone.', acc.name, acc.trades)
      if (acc.bridgeFile) q += '\n' + t('account', 'The live sync will not create it again; choose the bridge folder again (Import trades › Live sync) to resume it.')
      if (await ask(t('account', 'Remove account'), q)) await api.removeAccount(acc.id)
    } })
    items.push({ text: '', separator: true })
    const hasDemo = accs.some((a) => a.demo)
    items.push({ text: hasDemo ? t('account', 'Show the demo account (sample trades)') : t('account', 'Add demo account with sample trades'), onPick: () => { api.addDemo() } })
    showMenu(r.x, r.y + r.h + 3, items)
  }

  const balText = acc ? num(acc.balance, acc.balance === Math.floor(acc.balance) ? 0 : 2) + ' ' + acc.currency : ''
  const lastText = acc?.lastImport ? t('account', 'Last import %1', longDate(acc.lastImport)) : ''
  const instrItems = [t('account', 'All instruments'), ...(v?.instruments ?? [])]
  const stratItems = [t('account', 'All strategies'), ...(v?.strategies ?? [])]
  const sideItems = [t('account', 'Long & short'), t('account', 'Long only'), t('account', 'Short only')]
  const k = c()
  const eb = emptyBox(vw)
  const viewport = { top: scrollTop, bottom: scrollTop + vh }
  return (
    <div ref={root} className="acct-page" style={{ ...acctVars(), background: k.page }}>
      {W ? <Toolbar width={W} height={barH} view={viewIdx} filtersOn={filtersOn} year={yearText} name={acc ? (acc.demo ? t('account', DEMO_NAME) : acc.name) : ''}
        balance={balText} last={lastText} onView={setView} onFilters={() => setFiltersOn((f) => !f)} onYear={yearMenu} onAccount={accountMenu}
        onLog={() => logTrade()} onImport={importTrades} /> : null}
      {filtersOn && W ? (
        <div style={{ position: 'absolute', left: 0, top: barH, width: W, height: filterH }}>
          <PaintPanel box={{ x: 0, y: 0, w: W, h: filterH }} frame={false} deps={[d.trades.length, d.total]} paint={(g, r) => {
            g.fillStyle = k.divider; g.fillRect(0, r.h - 1, r.w, 1)
            setFont(g, mono(10)); g.fillStyle = M('#3e3a31')
            textIn(g, r.h > 40 ? rect(0, r.h - 46, r.w - 8, 45) : rect(0, 0, r.w - 8, r.h - 1), A.V | A.R, t('account', '%1 of %2 trades', d.trades.length, d.total))
          }} />
          {phone ? <>
            <ComboChip items={instrItems} current={Math.max(0, instrItems.indexOf(instr))} onChange={(i) => setInstr(i ? instrItems[i] : '')} style={{ position: 'absolute', left: 8, top: 6, width: (W - 24) / 2, height: 34 }} />
            <ComboChip items={sideItems} current={side} onChange={setSide} style={{ position: 'absolute', left: 16 + (W - 24) / 2, top: 6, width: (W - 24) / 2, height: 34 }} />
            <ComboChip items={stratItems} current={Math.max(0, stratItems.indexOf(strat))} onChange={(i) => setStrat(i ? stratItems[i] : '')} style={{ position: 'absolute', left: 8, top: 46, width: (W - 24) / 2, height: 34 }} />
          </> : (
            <div style={{ position: 'absolute', left: 8, top: 5, display: 'flex', gap: 9 }}>
              <ComboChip items={instrItems} current={Math.max(0, instrItems.indexOf(instr))} onChange={(i) => setInstr(i ? instrItems[i] : '')} />
              <ComboChip items={sideItems} current={side} onChange={setSide} />
              <ComboChip items={stratItems} current={Math.max(0, stratItems.indexOf(strat))} onChange={(i) => setStrat(i ? stratItems[i] : '')} />
            </div>
          )}
        </div>
      ) : null}
      <div ref={scroller} className="acct-scroll" style={{ top: barH + filterH, bottom: 0 }} onScroll={(e) => setScrollTop((e.target as HTMLElement).scrollTop)}>
        <div style={{ position: 'relative', width: vw, height: contentH }}>
          {!W || !v ? null : empty ? (
            <PaintPanel box={{ x: 0, y: 0, w: vw, h: contentH }} frame={false} deps={[d.hasAccount, d.total]}
              cursor={(p) => (d.total === 0 && (inside(eb.imp, p) || inside(eb.log, p)) ? 'pointer' : 'default')}
              onClick={(p) => { if (d.total !== 0) return; if (inside(eb.imp, p)) importTrades(); else if (inside(eb.log, p)) logTrade() }}
              paint={(g) => paintEmpty(g, eb, d)} />
          ) : viewIdx === 0 && dashL ? <DashboardView d={d} L={dashL} play={play} tick={tick} />
            : viewIdx === 1 && logL ? <TradeLogView d={d} L={logL} rows={rows} outcome={outcome} setOutcome={setOutcome} query={query} setQuery={setQuery}
              viewport={viewport} onEdit={(id) => logTrade(id)} onDelete={deleteTrade} />
            : advL ? <AdvancedView d={d} L={advL} play={play} pct={pct} setPct={setPct} /> : null}
        </div>
      </div>
      <MenuHost />
      <DialogHost />
    </div>
  )
}

const inside = (r: R, p: { x: number; y: number }) => p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h

function paintEmpty(g: CanvasRenderingContext2D, e: ReturnType<typeof emptyBox>, d: TrData) {
  const k = c(), b = e.box
  panelFrame(g, b, true)
  setFont(g, e.phone ? mono(14, true, 1.5) : mono(16, true, 3)); g.fillStyle = k.white
  const noAcc = !d.hasAccount, noTrades = d.total === 0
  textIn(g, e.phone ? rect(b.x + 16, b.y + 22, b.w - 32, 50) : rect(b.x, b.y + 40, b.w, 30), A.C | A.WRAP,
    noAcc ? t('account', 'NO ACCOUNT YET') : noTrades ? t('account', 'NO TRADES YET') : t('account', 'NO TRADE MATCHES THE FILTERS'))
  setFont(g, cond(16, false)); g.fillStyle = k.grey
  const msg = noTrades ? t('account', 'Import a statement from MetaTrader 4, MetaTrader 5 or cTrader, connect the live read-only bridge, or log your trades by hand. Your journal stays on this computer.')
    : t('account', 'Change the year or the filters to see trades again.')
  textIn(g, e.phone ? rect(b.x + 20, b.y + 82, b.w - 40, 100) : rect(b.x + 40, b.y + 82, b.w - 80, 60), A.H | A.T | A.WRAP, msg)
  if (noTrades) {
    roundRect(g, e.imp, 3); g.fillStyle = k.accent; g.fill()
    setFont(g, mono(12, true, 2)); g.fillStyle = onAccent(); textIn(g, e.imp, A.C, importText())
    roundRect(g, rect(e.log.x + 0.5, e.log.y + 0.5, e.log.w - 1, e.log.h - 1), 2); g.strokeStyle = M('#3a3424'); g.lineWidth = 1; g.stroke()
    g.fillStyle = M('#a09988'); textIn(g, e.log, A.C, logText())
    setFont(g, mono(10)); g.fillStyle = k.faint
    textIn(g, e.phone ? rect(b.x + 16, b.y + 290, b.w - 32, 36) : rect(b.x, b.y + 206, b.w, 20), A.C | A.WRAP,
      t('account', 'Just looking? Account box › Add demo account with sample trades (invented data).'))
  }
}
