// The strategy tester (bottom tab) and its gold "Bonus: quant checks" box. Port of quant-terminal public/js/panels.js
// renderTester / runTester / showResult and quantui.js (MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md),
// with the Qt port's Pine strategies (custom .pine files that declare strategy()). Backtests and checks run in dw-charts.
// Bars: Data › Technical data's stored history of the chart's market and timeframe when it holds more than the chart
// (the newest 100 000 bars for rules, 20 000 for a Pine strategy; settings key testerStoredBars, on by default), else the
// chart's own bars (in bar replay: up to the replayed bar).
import { createChart, AreaSeries, LineSeries, type IChartApi, type Time } from 'lightweight-charts'
import * as api from '../../../api/charts'
import type { App } from '../app'
import { v, MONO } from '../style'
import { trc, esc, tr, tx, ticker, fmtPrice, fmtPct, parseTf, download, localeDate, localeNum, $, $$, localeDateTime } from '../util'
import { call } from '../../../core/ipc'
import { lang } from '../../../core/i18n'
import { ruleHtml, bindRules, readRules, compileRules, toOperand, defaultRule, type UiRule } from './rules'

const GROUPS = ['entryLong', 'exitLong', 'entryShort', 'exitShort'] as const
const MONEY = ['initialCapital', 'positionPct', 'feePct', 'slippagePct', 'spreadPct', 'intrabar']
const STORED_RULES = 100000, STORED_PINE = 20000   // newest stored bars a test takes (the gold box runs 26 more)
interface StoredSource { market: string; tf?: number; count?: number; first?: number; last?: number }

export class Tester {
  private groups: Record<string, UiRule[]> | null = null
  private settings: Record<string, any> = {
    direction: 'long', stopLossPct: 0, takeProfitPct: 0, trailingStopPct: 0, exitMatch: 'all', maxBarsInTrade: 0,
    initialCapital: 10000, positionPct: 100, feePct: 0.1, slippagePct: 0.05, spreadPct: 0, intrabar: 'worst',
  }
  private name = ''
  private examples: { name: string; strategy: api.Strategy }[] = []
  private pine: api.CustomFile[] = []
  private pineStrategy: { file: string; code: string } | null = null
  private lastResult: any = null
  private equityChart: IChartApi | null = null
  private el: HTMLElement | null = null
  private storedRunning = false
  private runGen = 0
  constructor(private app: App) {
    api.exampleStrategies().then((x) => {
      this.examples = x
      if (!this.groups) { const s = x.find((e) => e.name === 'EMA cross (9/21)') ?? x[0]; if (s) this.toUi(s.strategy) }
      if (this.el?.isConnected) this.render(this.el)
    }).catch(() => {})
  }
  private toUi(s: api.Strategy) {
    const ind = s.indicators || {}
    const g = (k: string) => ((s as any)[k] || []).map((r: any) => ({ left: toOperand(r.left, ind), op: r.op, right: toOperand(r.right, ind) }))
    this.groups = { entryLong: g('entryLong'), exitLong: g('exitLong'), entryShort: g('entryShort'), exitShort: g('exitShort') }
    for (const k of ['stopLossPct', 'takeProfitPct', 'trailingStopPct', 'maxBarsInTrade']) this.settings[k] = (s as any)[k] || 0
    this.settings.exitMatch = s.exitMatch === 'any' ? 'any' : 'all'
  }
  private read(el: HTMLElement): api.Strategy {
    const groups: Record<string, UiRule[]> = {}
    for (const k of GROUPS) groups[k] = readRules($(`[data-g="${k}"]`, el))
    this.groups = groups
    $$<HTMLInputElement>('[data-s]', el).forEach((x) => { this.settings[x.dataset.s!] = x.type === 'number' ? Number(x.value) : x.value })
    return { ...compileRules(groups), ...this.settings } as api.Strategy
  }

  render(el: HTMLElement) {
    this.el = el
    if (!this.groups) this.groups = { entryLong: [defaultRule()], exitLong: [], entryShort: [], exitShort: [] }
    const group = (k: string, title: string) => `<h4>${esc(tr(title))}</h4><div class="rules" data-g="${k}">${(this.groups![k] || []).map(ruleHtml).join('')}</div><button class="btn small" data-add="${k}">${esc(tr('+ Condition'))}</button>`
    const num = (k: string, label: string, step = 'any') => `<label class="field">${esc(tr(label))}<input data-s="${k}" type="number" step="${step}" value="${this.settings[k]}"></label>`
    const saved = Object.keys(this.app.state.strategies || {})
    const pineOpts = this.pine.length ? `<optgroup label="${esc(tr('Pine strategies'))}">${this.pine.map((p) => `<option value="pn:${esc(p.file)}">${esc(p.file.replace(/\.pine$/, ''))}</option>`).join('')}</optgroup>` : ''
    el.innerHTML = `<div class="tester"><div class="left">
      <div class="row-flex"><select class="in" data-preset><option value="">${esc(tr('Load a strategy…'))}</option><optgroup label="${esc(tr('Examples'))}">${this.examples.map((x) => `<option value="ex:${esc(x.name)}">${esc(tr(x.name))}</option>`).join('')}</optgroup>${saved.length ? `<optgroup label="${esc(tr('Saved'))}">${saved.map((n) => `<option value="sv:${esc(n)}">${esc(n)}</option>`).join('')}</optgroup>` : ''}${pineOpts}</select><button class="btn primary" data-run>${esc(tr('Run on chart'))}</button></div>
      <div class="row-flex"><label class="field">${esc(tr('Bars'))}<select class="in" data-bars disabled><option>${esc(tr('The chart has no bars yet'))}</option></select></label></div>
      ${this.pineStrategy ? `<p class="hint-text">${tr('<b>%1</b> is a Pine strategy: its own entries, exits, position size and costs apply, filled by PineTS as TradingView fills orders. Pick another strategy to go back to the rules. To change its inputs, edit the file in the Indicator editor.', esc(this.pineStrategy.file))}</p>` : ''}
      <div data-rules-part${this.pineStrategy ? ' hidden' : ''}>
      <p class="hint-text">${esc(tr("Entry conditions must all be true. Exits can need all of theirs or just one. Leave a section empty to skip it. Signals use the bar's close and fill at the next bar's open."))}</p>
      ${group('entryLong', 'Buy (enter long) when')}${group('exitLong', 'Sell (exit long) when')}${group('entryShort', 'Enter short when')}${group('exitShort', 'Exit short when')}
      <h4>${esc(tr('Exits'))}</h4><div class="row-flex"><label class="field">${esc(tr('Exit when'))}<select class="in" data-s="exitMatch"><option value="all"${this.settings.exitMatch === 'any' ? '' : ' selected'}>${esc(tr('all exit conditions are true'))}</option><option value="any"${this.settings.exitMatch === 'any' ? ' selected' : ''}>${esc(tr('any one exit condition is true'))}</option></select></label>${num('maxBarsInTrade', 'Exit after this many bars (0 = off)', '1')}</div>
      <h4>${esc(tr('Risk'))}</h4><div class="row-flex">${num('stopLossPct', 'Stop loss %')}${num('takeProfitPct', 'Take profit %')}${num('trailingStopPct', 'Trailing stop %')}</div>
      <h4>${esc(tr('Money'))}</h4><div class="row-flex">${num('initialCapital', 'Starting capital')}${num('positionPct', 'Position size %')}${num('feePct', 'Fee % per side')}${num('slippagePct', 'Slippage % per side')}${num('spreadPct', 'Spread % (bid to ask)')}<button class="btn small" data-spread title="${esc(tr('Read the live bid and ask (crypto)'))}">${esc(tr('Live spread'))}</button></div>
      <h4>${esc(tr('Fills inside a bar'))}</h4><div class="row-flex"><label class="field">${esc(tr('Stops and targets'))}<select class="in" data-s="intrabar">${[
        ['worst', 'Stop first when a bar touches both (cautious)'], ['ohlc', "TradingView's path: open, nearer extreme, far extreme, close"], ['magnifier', 'Bar magnifier: real lower-timeframe bars inside each bar'],
      ].map(([val, t]) => `<option value="${val}"${this.settings.intrabar === val ? ' selected' : ''}>${esc(tr(t))}</option>`).join('')}</select></label></div>
      <h4>${esc(tr('Your own data'))}</h4><div class="row-flex"><button class="btn small" data-imp="bars">${esc(tr('Import bars (CSV)'))}</button><button class="btn small" data-imp="signal">${esc(tr('Import signal (CSV)'))}</button><input type="file" data-file accept=".csv,.txt,text/csv" hidden></div>
      <p class="hint-text">${esc(tr("Bars: time, open, high, low, close and volume, one symbol per file (an Alpaca export works as it is). They chart as CSV:NAME on their own timeframe and longer. Signal: time and position, 1 long, 0 flat, -1 short, from that bar's close. It loads here as rules, so Run on chart and the quant checks test your strategy as written."))}</p>
      <div class="row-flex" style="margin-top:12px"><button class="btn" data-save>${esc(tr('Save strategy'))}</button><button class="btn" data-json>${esc(tr('Edit as JSON'))}</button></div>
      </div>
    </div><div class="right" data-out><div class="hint-text">${tr('Pick or build a strategy, then press <b>Run on chart</b>. It runs on the active chart\'s symbol and timeframe.')}</div></div></div>`
    for (const k of GROUPS) bindRules($(`[data-g="${k}"]`, el))
    $$<HTMLElement>('[data-add]', el).forEach((b) => { b.onclick = () => $(`[data-g="${b.dataset.add}"]`, el).insertAdjacentHTML('beforeend', ruleHtml(defaultRule())) })
    $<HTMLSelectElement>('[data-preset]', el).onchange = async (e) => {
      const val = (e.target as HTMLSelectElement).value
      if (!val) return
      if (val.startsWith('pn:')) {
        const file = val.slice(3)
        const code = await api.customRead(file).catch(() => null)
        if (code == null) { this.app.toast(tr("Couldn't read %1", esc(file)), 'err'); return }
        this.pineStrategy = { file, code }
        this.name = file
        this.render(el)
        return
      }
      this.pineStrategy = null
      const s = val.startsWith('ex:') ? this.examples.find((x) => x.name === val.slice(3))?.strategy : this.app.state.strategies[val.slice(3)]
      if (!s) return
      this.toUi(s)
      this.name = val.slice(3)
      for (const k of MONEY) if ((s as any)[k] != null) this.settings[k] = (s as any)[k]
      this.render(el)
    }
    $('[data-run]', el).onclick = () => this.run(el)
    const barsSel = $<HTMLSelectElement>('[data-bars]', el)
    barsSel.onchange = () => { this.app.settings.testerStoredBars = barsSel.value === 'stored'; this.app.persist() }
    void this.refreshBarsSource()
    const file = $<HTMLInputElement>('[data-file]', el)
    let impKind = 'bars'
    $$<HTMLElement>('[data-imp]', el).forEach((b) => { b.onclick = () => { impKind = b.dataset.imp!; file.value = ''; file.click() } })
    file.onchange = async () => {
      const f = file.files?.[0]
      if (!f) return
      try {
        this.app.toast(tr('Reading %1…', esc(f.name)))
        const text = await f.text()
        if (impKind === 'bars') {
          const r = await api.importBars(f.name, text)
          if (r.error) throw new Error(r.error)
          const pane = this.app.active
          if (pane && r.tf && parseTf(pane.cfg.tf).seconds < parseTf(r.tf).seconds) pane.cfg.tf = r.tf
          this.app.setSymbol(r.symbol)
          this.app.toast(tr('Imported %1 %2 bars as %3%4. Pick any timeframe from %2 up.', (r.bars ?? 0).toLocaleString('en-US'), r.tf, r.symbol, r.skipped ? tr(' (skipped %1 rows with no price)', r.skipped) : ''))
        } else {
          const r = await api.importSignal(f.name, text)
          this.toUi(r.strategy)
          this.name = `Signal ${r.name}`
          this.pineStrategy = null
          this.render(el)
          this.app.toast(tr('Loaded your signal %1: %2 position changes. Open the bars it was made on, then press Run on chart.', esc(r.name), r.changes.toLocaleString('en-US')))
        }
      } catch (err: any) { this.app.toast(esc(tx(err.message)), 'err') }
    }
    $('[data-spread]', el).onclick = async () => {
      const sym = this.app.active?.cfg.symbol
      if (!sym) return
      try {
        const r = await api.spread(sym)
        const pct = Number(r.spreadPct.toPrecision(2))
        $<HTMLInputElement>('[data-s="spreadPct"]', el).value = String(pct)
        this.app.toast(tr('%1 on %2: bid %3, ask %4. Spread set to %5%.', ticker(r.symbol), r.source, fmtPrice(r.bid), fmtPrice(r.ask), pct))
      } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err') }
    }
    $('[data-save]', el).onclick = async () => {
      const name = await this.app.prompt(tr('Name this strategy:'))
      if (!name) return
      this.app.state.strategies = { ...(this.app.state.strategies || {}), [name]: this.read(el) }
      this.app.persist()
      this.app.toast(tr('Saved "%1".', esc(name)))
    }
    $('[data-json]', el).onclick = () => {
      const card = this.app.modal(tr('Strategy JSON'), `<p class="hint-text">${esc(tr('The same format your AI agent can write. Operands: numbers, price fields, indicator keys, or key.output.'))}</p><textarea class="in" rows="22">${esc(JSON.stringify(this.read(el), null, 2))}</textarea>`,
        { foot: `<button class="btn primary" data-ok>${esc(tr('Apply'))}</button>`, wide: true })
      $('[data-ok]', card).onclick = () => {
        try {
          const s = JSON.parse($<HTMLTextAreaElement>('textarea', card).value)
          this.toUi(s)
          for (const k of MONEY) if (s[k] != null) this.settings[k] = s[k]
          this.pineStrategy = null
          this.app.closeModal()
          this.render(el)
        } catch (e: any) { this.app.toast(tr('Invalid JSON: %1', esc(e.message)), 'err') }
      }
    }
    if (this.lastResult) this.show(this.lastResult)
  }

  /** Pine strategies among the custom files (refreshed on 'charts.customChanged'). */
  async refreshPine() {
    try {
      const list = await api.customList()
      const out: api.CustomFile[] = []
      for (const f of list.filter((x) => x.file.endsWith('.pine'))) {
        const code = await api.customRead(f.file).catch(() => null)
        if (code && (await api.pineIsStrategy(code).catch(() => false))) out.push(f)
      }
      this.pine = out
    } catch { /* none */ }
  }

  private useStored() { return this.app.settings.testerStoredBars !== false }
  /** Data › Technical data's history of the active chart's market and timeframe, when it holds more than the chart. */
  private async storedSource(): Promise<StoredSource> {
    const p = this.app.active
    if (!p || p.replay) return { market: '' }   // bar replay tests up to the replayed bar: the chart's bars
    let sec = 0
    try { sec = parseTf(p.cfg.tf).seconds } catch { return { market: '' } }
    const s = await call<StoredSource>('technicaldata.storedSource', { symbol: p.cfg.symbol, tfSeconds: sec }).catch((): StoredSource => ({ market: '' }))
    if (!s.market || (s.count ?? 0) <= p.bars.length) return { market: '' }   // the chart already holds as much
    return s
  }
  /** The Bars list: the stored history (when it holds more) and the chart's bars. */
  async refreshBarsSource() {
    const sel = this.el?.querySelector<HTMLSelectElement>('[data-bars]')
    if (!sel) return
    const p = this.app.active
    const src = await this.storedSource()
    if (!sel.isConnected) return
    const cap = this.pineStrategy ? STORED_PINE : STORED_RULES
    const opts: [string, string][] = []
    if (src.market) {
      const n = src.count ?? 0
      opts.push(['stored', n > cap ? tr('Data › Technical data: the newest %1 of %2 stored bars', localeNum(cap), localeNum(n)) : tr('Data › Technical data: %1 bars since %2', localeNum(n), localeDate((src.first ?? 0) * 1000))])
    }
    if (p && p.bars.length) opts.push(['chart', p.replay ? tr("The chart's bars, up to the replayed bar") : tr("The chart's bars: %1 since %2", localeNum(p.bars.length), localeDate(p.bars[0].time * 1000))])
    else opts.push(['chart', tr('The chart has no bars yet')])
    sel.innerHTML = opts.map(([v2, t]) => `<option value="${v2}">${esc(t)}</option>`).join('')
    sel.value = src.market && this.useStored() ? 'stored' : 'chart'
    sel.disabled = opts.length < 2
    sel.title = src.market ? tr("The stored history goes back to the exchange's first day; the bar magnifier then uses the stored lower-timeframe bars.")
      : tr('Data › Technical data stores BTCUSDT (Binance) on 1m, 5m, 15m, 1h, 4h, 1D and 1W; other charts test on their own bars.')
  }
  /** A test on Data › Technical data's newest stored bars (the Qt TesterTab::runStored). */
  private async runStored(el: HTMLElement, src: StoredSource) {
    const p = this.app.active
    if (!p) return
    if (this.storedRunning) return this.app.toast(tr('The test is still running.'))
    const pine = this.pineStrategy
    let strat: api.Strategy | null = null
    if (!pine) {
      try { strat = this.read(el) } catch (e: any) { return this.app.toast(esc(e.message), 'err') }
      if (!strat.entryLong?.length && !strat.entryShort?.length) return this.app.toast(tr('Add at least one entry condition.'), 'err')
    }
    this.storedRunning = true
    const gen = ++this.runGen
    this.app.toast(tr('Testing on Data › Technical data…'))
    const cap = pine ? STORED_PINE : STORED_RULES
    try {
      const bars = await call<api.Bar[]>('technicaldata.newestBars', { market: src.market, tf: src.tf, max: cap })
      let sub: api.Bar[] = [], subTf = ''
      if (!pine && strat!.intrabar === 'magnifier' && bars.length) {
        const m = await call<{ bars: api.Bar[]; tf: string }>('technicaldata.magnifierBars', { market: src.market, tf: src.tf, from: bars[0].time, to: bars[bars.length - 1].time, maxBars: 1000000 })
        sub = m.bars; subTf = m.tf
      }
      if (gen !== this.runGen || this.app.active !== p) return   // the chart changed, or a newer run started meanwhile
      if (!bars.length) return this.app.toast(tr('Data › Technical data has no bars for this chart yet.'), 'err')
      const stored = src.count ?? bars.length
      let note = stored > cap ? tr('Data › Technical data: the newest %1 of %2 stored bars', localeNum(cap), localeNum(stored)) : tr('Data › Technical data: the whole stored history')
      if (sub.length) note += ' · ' + tr('magnifier on %1 stored %2 bars', localeNum(sub.length), subTf)
      if (pine) {
        this.app.toast(tr('Running %1…', esc(pine.file)))
        const r = await api.pineStrategy(pine.code, { bars }, { chartSymbol: p.cfg.symbol, timeframe: undefined })
        if (r.error) throw new Error(r.error)
        this.finish(p, bars, { ...r.result }, { initialCapital: Number(r.config?.initial_capital ?? r.config?.initialCapital ?? 10000) }, null, pine, note)
        return
      }
      const r = await api.backtest({ bars }, strat!, { subBars: sub.length ? sub : undefined })
      this.finish(p, bars, r, strat, sub.length ? sub : null, null, note)
    } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err') } finally { this.storedRunning = false }
  }

  private async run(el: HTMLElement) {
    const p = this.app.active
    if (!p?.bars.length) return this.app.toast(tr('The active chart has no data yet.'), 'err')
    // Data › Technical data holds more of this market and timeframe than the chart: the test runs on the stored history
    if (this.useStored()) {
      const src = await this.storedSource()
      if (src.market) return this.runStored(el, src)
    }
    const bars = p.replay ? p.bars.slice(0, p.replay.index + 1) : p.bars
    if (this.pineStrategy) {
      try {
        this.app.toast(tr('Running %1…', esc(this.pineStrategy.file)))
        const r = await api.pineStrategy(this.pineStrategy.code, { bars }, { chartSymbol: p.cfg.symbol, timeframe: undefined })
        if (r.error) throw new Error(r.error)
        this.finish(p, bars, { ...r.result }, { initialCapital: Number(r.config?.initial_capital ?? r.config?.initialCapital ?? 10000) }, null, this.pineStrategy)
      } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err') }
      return
    }
    let strat: api.Strategy
    try { strat = this.read(el) } catch (e: any) { return this.app.toast(esc(e.message), 'err') }
    if (!strat.entryLong?.length && !strat.entryShort?.length) return this.app.toast(tr('Add at least one entry condition.'), 'err')
    try {
      let subBars: api.Bar[] | undefined
      if (strat.intrabar === 'magnifier') {
        const sec = parseTf(p.cfg.tf).seconds
        const m = await api.magnifierTf(sec, bars[bars.length - 1].time - bars[0].time + sec)
        if (!m) this.app.toast(tr('This chart is already as fine as the bar magnifier goes, so it uses the OHLC path.'))
        else {
          this.app.toast(tr('Loading %1 bars for the bar magnifier…', m.tf))
          const span = bars[bars.length - 1].time - bars[0].time + sec
          const r = await api.candles(p.cfg.symbol, m.tf, Math.ceil(span / m.seconds) + 10)
          subBars = r.candles.filter((c) => c.time >= bars[0].time && c.time < bars[bars.length - 1].time + sec)
        }
      }
      const r = await api.backtest({ bars }, strat, { subBars })
      this.finish(p, bars, r, strat, subBars ?? null, null)
    } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err') }
  }
  private finish(p: any, bars: api.Bar[], r: any, strat: any, subBars: api.Bar[] | null, pine: { file: string; code: string } | null, dataNote = '') {
    this.lastResult = { ...r, symbol: p.cfg.symbol, tf: p.cfg.tf, bars, strat, subBars, pine, dataNote }
    p.extraMarkers = (r.trades as api.Trade[]).flatMap((t) => [
      { time: t.entryTime, position: t.side === 'long' ? 'belowBar' : 'aboveBar', shape: t.side === 'long' ? 'arrowUp' : 'arrowDown', color: t.side === 'long' ? '#2962ff' : '#ff6d00', text: t.side === 'long' ? tr('Buy') : tr('Short') },
      { time: t.exitTime, position: t.side === 'long' ? 'aboveBar' : 'belowBar', shape: 'circle', color: t.pnl >= 0 ? '#089981' : '#f23645', text: `${t.pnlPct >= 0 ? '+' : ''}${t.pnlPct.toFixed(1)}%` },
    ])
    void p.renderIndicators()
    this.show(this.lastResult)
  }

  private show(r: any) {
    const out = this.el?.querySelector<HTMLElement>('[data-out]')
    if (!out) return
    const s: api.Stats = r.stats
    const stat = (k: string, val: any, cls = '') => `<div class="stat"><div class="k">${esc(tr(k))}</div><div class="v ${cls}">${val ?? '—'}</div></div>`
    const pc = (val: number | null) => (val == null ? '—' : `${val >= 0 ? '+' : ''}${val}%`)
    const day = (t: number) => localeDate(t * 1000)
    out.innerHTML = `<div class="row-flex"><b>${esc(ticker(r.symbol))} ${esc(r.tf)}</b><span class="hint-text">${r.bars.length} ${esc(tr('Bars').toLowerCase())} · ${day(r.bars[0].time)} – ${day(r.bars[r.bars.length - 1].time)}${r.dataNote ? ` · ${esc(r.dataNote)}` : ''}${s.feesAndSlippage ? ` · ${esc(tx(s.feesAndSlippage))}` : ''}${s.fills ? ` · ${esc(tx(s.fills))}` : ''}</span><span class="spacer"></span><button class="btn small" data-csv>${esc(tr('Export trades (CSV)'))}</button><button class="btn small" data-clear>${esc(tr('Clear chart marks'))}</button></div>
      <div class="stats">${stat('Net profit', pc(s.netProfitPct), (s.netProfitPct ?? 0) >= 0 ? 'up' : 'down')}${stat('Buy and hold', pc(s.buyHoldPct), (s.buyHoldPct ?? 0) >= 0 ? 'up' : 'down')}${stat('Max drawdown', s.maxDrawdownPct == null ? '—' : `-${s.maxDrawdownPct}%`, 'down')}${stat('Trades', s.totalTrades)}${stat('Win rate', s.winRatePct == null ? '—' : `${s.winRatePct}%`)}${stat('Profit factor', s.profitFactor)}${stat('Sharpe', s.sharpe)}${stat('Sortino', s.sortino)}${stat('Avg trade', pc(s.avgTradePct))}${stat('Time in market', s.exposurePct == null ? '—' : `${s.exposurePct}%`)}</div>
      <div class="equity" data-eq></div>
      <div data-quant></div>
      <table class="t"><thead><tr><th>${esc(tr('Side'))}</th><th>${esc(tr('Entry'))}</th><th>${esc(trc('Exit', 'trade exit time'))}</th><th>${esc(tr('Entry price'))}</th><th>${esc(tr('Exit price'))}</th><th>${esc(tr('P&L %'))}</th><th>${esc(tr('Bars'))}</th><th class="l">${esc(tr('Exit reason'))}</th></tr></thead><tbody>${(r.trades as api.Trade[]).slice().reverse().slice(0, 300)
        .map((t) => `<tr><td>${esc(tr(t.side))}</td><td>${localeDateTime(t.entryTime * 1000)}</td><td>${localeDateTime(t.exitTime * 1000)}</td><td>${fmtPrice(t.entryPrice)}</td><td>${fmtPrice(t.exitPrice)}</td><td class="${t.pnl >= 0 ? 'up' : 'down'}">${t.pnlPct.toFixed(2)}%</td><td>${t.bars}</td><td class="l">${esc(tx(t.exitReason))}</td></tr>`).join('')}</tbody></table>`
    $('[data-csv]', out).onclick = async () => {
      const csv = r.csv ?? (await api.backtest({ bars: r.bars }, r.strat).then((x) => x.csv).catch(() => ''))
      void download(`${ticker(r.symbol)}-${r.tf}-trades.csv`, csv)
    }
    $('[data-clear]', out).onclick = () => { if (this.app.active) { this.app.active.extraMarkers = []; void this.app.active.renderIndicators() } }
    this.equityChart?.remove()
    const el = $('[data-eq]', out)
    const th = v()
    this.equityChart = createChart(el, {
      autoSize: true,
      layout: { background: { color: th.bg }, textColor: th.text, fontSize: 10, fontFamily: MONO, attributionLogo: false },
      grid: { vertLines: { visible: false }, horzLines: { color: th.grid } },
      rightPriceScale: { borderVisible: false }, timeScale: { borderVisible: false },
    })
    const eq = this.equityChart.addSeries(AreaSeries, { lineColor: '#2962ff', topColor: 'rgba(41,98,255,.3)', bottomColor: 'rgba(41,98,255,0)', lineWidth: 2, title: tr('Strategy') })
    eq.setData((r.equity as any[]).filter((e) => e.value != null).map((e) => ({ time: e.time as Time, value: e.value })))
    const bh = this.equityChart.addSeries(LineSeries, { color: '#787b86', lineWidth: 1, title: tr('Buy & hold'), priceLineVisible: false })
    const c0 = r.bars[0].close
    bh.setData(r.bars.map((b: api.Bar) => ({ time: b.time as Time, value: ((r.strat.initialCapital ?? 10000) * b.close) / c0 })))
    this.equityChart.timeScale().fitContent()
    this.mountQuantChecks($('[data-quant]', out), r)
  }

  /** The gold "Bonus: quant checks" box (quantui.js). */
  private mountQuantChecks(el: HTMLElement, result: any) {
    el.innerHTML = `<div class="gold-box">
      <div class="gold-head"><span class="gold-badge">${esc(tr('Bonus'))}</span><b>${esc(tr('Quant checks'))}</b></div>
      <p class="hint-text">${esc(tr('The checks quant desks run before they trust a backtest: walk-forward, overfitting (PBO), deflated Sharpe, cost stress, nearby settings, and a Monte Carlo of these trades. It re-runs this strategy about 25 times with nearby settings, here on your computer.'))}</p>
      <div class="row-flex"><button class="btn gold" data-run>${esc(tr('Run quant checks'))}</button></div><div data-out></div></div>`
    const btn = $<HTMLButtonElement>('[data-run]', el), out = $('[data-out]', el)
    btn.onclick = async () => {
      btn.disabled = true
      btn.textContent = tr('Checking…')
      try {
        let q: api.QuantChecks | null
        if (result.pine) {
          const r = await api.pineQuantChecks(result.pine.code, { bars: result.bars }, { chartSymbol: result.symbol })
          if (r.error) throw new Error(r.error)
          q = r.checks
        } else q = await api.quantChecks({ bars: result.bars }, result.strat, { subBars: result.subBars || undefined, strategyText: JSON.stringify(result.strat) })
        out.innerHTML = q ? renderChecks(q) : ''
      } catch (err: any) { out.innerHTML = `<p class="down">${esc(tx(err.message))}</p>` }
      btn.disabled = false
      btn.textContent = tr('Run again')
    }
  }
  destroy() { this.equityChart?.remove(); this.equityChart = null }
}

function renderChecks(q: api.QuantChecks): string {
  const total = q.gates.length
  const cls = q.passed === total ? 'up' : q.passed >= total / 2 ? 'warn' : 'down'
  const verdict = q.passed === total ? tr('It holds up on every check here. Paper trade it next before any real money.')
    : q.passed === 0 ? tr('It failed every check. The backtest result is most likely luck or tuned to the past.')
    : tr('Some checks failed. Part of this result may be luck or tuned to the past.')
  let html = `<div class="verdict ${cls}">${esc(tr('Passed %1 of %2 checks', q.passed, total))}</div><p>${esc(verdict)}</p>`
  html += `<table class="t"><tbody>${q.gates.map((g) => `<tr><td class="l"><b>${esc(tx(g.label))}</b></td><td class="l muted">${esc(tx(g.value))}</td><td class="${g.pass ? 'up' : 'down'}">${esc(g.pass ? tr('Pass') : tr('Fail'))}</td></tr>`).join('')}</tbody></table>`
  if (q.walkForward) {
    const wf = q.walkForward
    // "Nov 2026", in French "nov. 2026" (the Qt port's QuantChecks)
    const day = (t: number) => (t ? new Date(t * 1000).toLocaleDateString(lang() === 'fr' ? 'fr-FR' : 'en-US', { month: 'short', year: 'numeric' }) : '')
    html += `<h4>${esc(tr('Walk-forward'))}</h4><p class="hint-text">${esc(tr('For each stretch, the settings that had done best up to then, then how they did on the stretch itself. %1 of %2 stretches made money.', wf.positiveFolds, wf.folds.length))}</p>
      <table class="t"><thead><tr><th class="l">${esc(tr('Stretch'))}</th><th>${esc(tr('Settings picked'))}</th><th>${esc(tr('Return'))}</th><th>${esc(tr('Sharpe'))}</th></tr></thead><tbody>${wf.folds.map((f) => `<tr><td class="l">${esc(tr('%1 to %2', day(f.from), day(f.to)))}</td><td>${f.chosen.join(' / ') || esc(tr('as set'))}</td><td class="${(f.testReturnPct ?? 0) >= 0 ? 'up' : 'down'}">${fmtPct(f.testReturnPct)}</td><td>${(f.testSharpe ?? 0).toFixed(2)}</td></tr>`).join('')}</tbody></table>`
  }
  if (q.tunables.length === 2) {
    const [a, b] = q.tunables
    const cell = (x: number[]) => q.variants.find((y) => y.values[0] === x[0] && y.values[1] === x[1])
    html += `<h4>${esc(tr('Nearby settings'))}</h4><p class="hint-text">${esc(tr('Net return for each pair of settings. A real edge is a broad patch of green, not one lucky square. Outlined: yours.'))}</p>
      <table class="t heat"><thead><tr><th class="l">${esc(tx(a.label))} \\ ${esc(tx(b.label))}</th>${b.values.map((x) => `<th>${x}</th>`).join('')}</tr></thead><tbody>${a.values.map((va) => `<tr><td class="l"><b>${va}</b></td>${b.values.map((vb) => {
        const c = cell([va, vb]); const n = c?.netPct ?? 0, k = Math.min(1, Math.abs(n) / 100)
        const bg = n >= 0 ? `rgba(8,153,129,${0.12 + 0.55 * k})` : `rgba(242,54,69,${0.12 + 0.55 * k})`
        return `<td style="background:${bg}" class="${c?.isBase ? 'base' : ''}">${fmtPct(n)}</td>`
      }).join('')}</tr>`).join('')}</tbody></table>`
  } else if (q.tunables.length === 1) {
    const [a] = q.tunables
    html += `<h4>${esc(tr('Nearby settings'))}</h4><table class="t"><thead><tr><th class="l">${esc(tx(a.label))}</th>${q.variants.map((x) => `<th>${x.values[0]}${x.isBase ? esc(tr(' (yours)')) : ''}</th>`).join('')}</tr></thead><tbody><tr><td class="l">${esc(tr('Net return'))}</td>${q.variants.map((x) => `<td class="${(x.netPct ?? 0) >= 0 ? 'up' : 'down'}">${fmtPct(x.netPct)}</td>`).join('')}</tr></tbody></table>`
  }
  const mc = q.monteCarlo
  if (mc) html += `<h4>${esc(tr('Monte Carlo'))}</h4><p>${esc(tr('Reshuffling these %1 trades %2 times: the worst 5% of runs ended at %3, the middle at %4, the best 5% at %5. The usual worst drop was %6%, and 1 run in 20 fell %7% or more. %8% of runs ended down.',
    q.base.trades, mc.runs.toLocaleString('en-US'), fmtPct(mc.p5), fmtPct(mc.p50), fmtPct(mc.p95), (mc.ddP50 ?? 0).toFixed(1), (mc.ddP95 ?? 0).toFixed(1), (mc.lossProb ?? 0).toFixed(0)))}</p>`
  if (!q.tunables.length) html += `<p class="hint-text">${esc(tr("Walk-forward, overfitting and nearby settings need a whole-number setting to vary, like an indicator's length, so they don't run on fixed rules or an imported signal."))}</p>`
  html += `<p class="hint-text">${esc(tr('Probabilistic Sharpe %1; the best Sharpe %2 random versions would be expected to show is %3. These checks use past prices only: passing them doesn\'t mean a strategy will make money.', q.psr == null ? 'n/a' : q.psr.toFixed(3), q.trials, (q.sr0 ?? 0).toFixed(2)))}</p>`
  return html
}
