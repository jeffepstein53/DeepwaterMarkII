// Charts tab — the page and its "app" object. Port of quant-terminal public/js/app.js + index.html (MIT, Copyright (c)
// 2026 Lewis Jackson — docs/charts/NOTICE.md) as the Qt app has it (src/pages/charts/ChartsApp.cpp): Deepwater theme,
// countdown and chart style settings, footprint settings, the phone and narrow-window layouts, the compact topbar.
// Left out (user's choice): the Academy ribbon, the Help link and the PTQ tab.
import * as api from '../../api/charts'
import { on, call } from '../../core/ipc'
import { ChartPane, CHART_TYPES, type PaneCfg, type IndCfg } from './pane'
import { TOOLS } from './drawings'
import { INDICATORS, BY_ID, loadDefs, customIdOf } from './defs'
import { initPanels, type Panels } from './panels'
import { v, setLight, applyVars, isLight, argbCss, toArgb, rgbHex, alphaOf } from './style'
import { esc, ticker, exchange, tr, tx, parseTf, newUid, toCsv, download, h, $, $$, fmtPrice } from './util'
import { ICON, svg, brand } from './icons'

const TF_QUICK = ['1m', '5m', '15m', '1h', '4h', '1D', '1W']
const LAYOUTS: Record<string, number> = { '1': 1, '2v': 2, '2h': 2, '3': 3, '4': 4, '6': 6, '8': 8, '16': 16 }
const LAYOUT_LABELS: [string, string][] = [['1', '1 chart'], ['2v', '2 side by side'], ['2h', '2 stacked'], ['3', '3 charts'], ['4', '4 charts'], ['6', '6 charts'], ['8', '8 charts'], ['16', '16 charts']]
const DEFAULT_WATCHLISTS = { Main: ['BINANCE:BTCUSDT', 'BINANCE:ETHUSDT', 'BINANCE:SOLUSDT', 'US:AAPL', 'US:NVDA', 'US:SPY', 'US:QQQ', 'FX:EURUSD'] }

export interface Settings {
  theme: 'dark' | 'light'; volume: boolean; bars: number; utc: boolean; stayInDrawMode: boolean; syncCrosshair: boolean; countdown: boolean
  syncSymbol?: boolean; syncReplay?: boolean; chartStyle?: Record<string, any>; [k: string]: any
}

/** A <select> as wide as its widest option + its padding (Qt: + 9 + 22 + 24). */
function textWidth(t: string, font = '13px Inter') {
  const c = (textWidth as any).c ?? ((textWidth as any).c = document.createElement('canvas').getContext('2d'))
  c.font = font
  return c.measureText(t).width
}

export class App {
  root: HTMLElement
  state: Record<string, any> = {}
  settings!: Settings
  panes: ChartPane[] = []
  active: ChartPane | null = null
  tool = 'cursor'
  prices: Record<string, number> = {}
  priceListeners = new Set<(sym: string, px: number) => void>()
  pendingAnchor: { pane: ChartPane; uid: string; key: string } | null = null
  panels!: Panels
  visible = true
  /** The page is the split view's framed pane (or alone): its keys are on. */
  focused = true
  private saveTimer = 0
  private savePending = false
  private healthTimer = 0
  private tickTimer = 0
  private offs: (() => void)[] = []
  private lastPut = ''
  private phone = false
  private narrow = false
  private sheetOpen = false
  private drawOpen = false
  private grid!: HTMLElement
  private ready = false
  /** destroy() ran: an init() still awaiting stops there (the page left before the charts' state came) */
  private destroyed = false
  private ro: ResizeObserver | null = null
  /** custom files whose load failure was reported (once each) */
  private customToasted = new Set<string>()

  constructor(root: HTMLElement) {
    this.root = root
    root.classList.add('cht')
    root.tabIndex = -1
  }

  async init() {
    let state: Record<string, any> = {}
    try { state = await api.stateGet() } catch { /* first run */ }
    if (this.destroyed) return
    this.state = {
      layout: '1',
      panes: [{ symbol: 'BINANCE:BTCUSDT', tf: '1D', type: 'candles', indicators: [{ uid: newUid(), id: 'ema', params: { length: 21 } }, { uid: newUid(), id: 'rsi', params: {} }] }],
      watchlists: DEFAULT_WATCHLISTS, activeWatchlist: 'Main', drawings: {}, settings: {}, paper: null, strategies: {},
      ...state,
    }
    if (!this.state.drawings || typeof this.state.drawings !== 'object') this.state.drawings = {}
    if (!this.state.watchlists || typeof this.state.watchlists !== 'object') this.state.watchlists = DEFAULT_WATCHLISTS
    this.settings = { theme: 'dark', volume: true, bars: 3000, utc: false, stayInDrawMode: false, syncCrosshair: false, countdown: true, ...(this.state.settings || {}) }
    this.state.settings = this.settings
    setLight(this.settings.theme === 'light')
    applyVars(this.root)
    try { await loadDefs() } catch (e: any) { if (!this.destroyed) this.toast(tr('Custom indicator %1 failed to load: %2', '', esc(String(e?.message ?? e))), 'err') }
    if (this.destroyed) return
    // the custom .js files that failed to load (Qt ChartsApp's constructor); the .pine ones are reported as the start-up
    // load announces them (charts.customChanged)
    api.customList().then((list) => {
      if (this.destroyed) return
      for (const f of list) if (f.error && f.file.endsWith('.js') && !BY_ID[customIdOf(f.file)]) this.customFailed(f.file, f.error)
    }).catch(() => {})
    this.buildShell()
    this.buildToolbar()
    this.buildDrawbar()
    this.setLayout(String(this.state.layout ?? '1'), false)
    this.panels = initPanels(this)
    this.bindKeys()
    this.listen()
    this.checkHealth()
    this.healthTimer = window.setInterval(() => this.checkHealth(), 60000)
    this.tickTimer = window.setInterval(() => { for (const p of this.panes) p.tick() }, 1000)
    this.ro = new ResizeObserver(() => this.responsive())
    this.ro.observe(this.root)
    this.responsive()
    this.ready = true
  }

  destroy() {
    this.destroyed = true
    if (this.savePending) this.flushPersist()   // a change made in the last 400 ms is written, not lost
    clearTimeout(this.saveTimer); clearInterval(this.healthTimer); clearInterval(this.tickTimer)
    this.ro?.disconnect(); this.ro = null
    this.offs.forEach((f) => f())
    for (const p of this.panes) p.destroy()
    this.panels?.destroy?.()
  }

  /** The page shown / hidden (Deepwater pauses hidden pages). */
  setVisible(on: boolean) {
    if (on === this.visible) return
    this.visible = on
    if (!this.ready) return
    for (const p of this.panes) p.setVisible(on)
    this.panels?.setVisible?.(on)
    clearInterval(this.healthTimer); clearInterval(this.tickTimer)
    if (on) {
      this.checkHealth()
      this.healthTimer = window.setInterval(() => this.checkHealth(), 60000)
      this.tickTimer = window.setInterval(() => { for (const p of this.panes) p.tick() }, 1000)
    }
  }

  // ---------- persistence ----------
  persist() {
    const ps = this.panes.map((p) => p.cfg)
    const old: any[] = Array.isArray(this.state.panes) ? this.state.panes : []
    for (let i = ps.length; i < old.length; i++) ps.push(old[i])   // configs of charts a smaller layout removed stay
    this.state.panes = ps
    this.state.active = this.panes.indexOf(this.active!)
    this.state.settings = this.settings
    clearTimeout(this.saveTimer)
    this.savePending = true
    this.saveTimer = window.setTimeout(() => this.flushPersist(), 400)
  }
  flushPersist() {
    clearTimeout(this.saveTimer)
    this.savePending = false
    const snapshot = JSON.parse(JSON.stringify(this.state))
    this.lastPut = JSON.stringify(snapshot)
    api.statePut(snapshot).catch((e) => this.toast(tr("Couldn't save: %1", esc(String(e?.message ?? e))), 'err'))
  }
  getDrawings(symbol: string) { return structuredClone(this.state.drawings[symbol] || []) }
  saveDrawings(symbol: string, items: any[]) {
    this.state.drawings[symbol] = items.map(({ id, type, points, text, color, rr }) => {
      const o: any = { id, type, points }
      if (text !== undefined) o.text = text
      if (color !== undefined) o.color = color
      if (rr !== undefined) o.rr = rr
      return o
    })
    // panes showing this market's drawings: not one still loading it over another market's chart (its load brings them)
    for (const p of this.panes) if (p.savableDrawings() === symbol && p.drawings.items !== items) p.setDrawingItems(this.getDrawings(symbol))
    this.persist()
  }

  // ---------- shell ----------
  private buildShell() {
    this.root.innerHTML = `
      <header class="topbar"></header>
      <div class="main">
        <nav class="drawbar"></nav>
        <section class="center"><div class="grid"></div><div class="bottom-host"></div></section>
        <aside class="side"></aside>
        <div class="sheet-back hidden"></div>
      </div>
      <div class="modal hidden"><div class="modal-card"></div></div>
      <div class="toasts"></div>`
    this.grid = $('.grid', this.root)
    $('.sheet-back', this.root).onclick = () => this.openSheet(false)
    $('.modal', this.root).onmousedown = (e) => { if ((e.target as HTMLElement).classList.contains('modal')) this.closeModal() }
  }

  private buildToolbar() {
    const tb = $('.topbar', this.root)
    const typeOpts = CHART_TYPES.map(([val, l]) => `<option value="${val}">${esc(tr(l))}</option>`).join('')
    const layoutOpts = LAYOUT_LABELS.map(([val, l]) => `<option value="${val}">${esc(tr(l))}</option>`).join('')
    tb.innerHTML = `
      <div class="brand d" title="Deepwater">${brand()}</div>
      <button class="tb symbol-btn" data-k="symbol" title="${esc(tr('Change symbol (or just start typing)'))}"><span class="sym-label">BTCUSDT</span></button>
      <button class="tb icon phone-only hidden" data-k="side" title="${esc(tr('Side panel'))}">${svg(ICON.side)}</button>
      <select class="tb phone-only hidden" data-k="tfPhone" title="${esc(tr('Any timeframe: 1s, 7m, 2h, 3D, 2W, 3M'))}">${TF_QUICK.map((t) => `<option>${t}</option>`).join('')}</select>
      <div class="sep d"></div>
      <div class="tf-group d">${TF_QUICK.map((t) => `<button data-tf="${t}">${t}</button>`).join('')}</div>
      <input class="tf-custom d" placeholder="7m" title="${esc(tr('Any timeframe: 1s, 7m, 2h, 3D, 2W, 3M'))}" size="4">
      <div class="sep d"></div>
      <select class="tb" data-k="type" title="${esc(tr('Chart type'))}">${typeOpts}</select>
      <button class="fp-gear hidden" data-k="fp" title="${esc(tr('Footprint settings'))}">${svg(ICON.gear)}</button>
      <button class="tb lab" data-k="ind" title="${esc(tr('Indicators'))}">${svg(ICON.indicators)}<span>${esc(tr('Indicators'))}</span></button>
      <button class="tb lab d" data-k="cmp" title="${esc(tr('Compare symbols'))}">${svg(ICON.compare)}<span>${esc(tr('Compare'))}</span></button>
      <div class="sep d"></div>
      <select class="tb d" data-k="layout" title="${esc(tr('Chart layout'))}">${layoutOpts}</select>
      <label class="tb check d" title="${esc(tr('Change the symbol on every chart at once'))}"><input type="checkbox" data-k="sync"> <span>${esc(tr('Sync'))}</span></label>
      <button class="tb lab" data-k="replay" title="${esc(tr('Bar replay'))}">${svg(ICON.replay)}<span>${esc(tr('Replay'))}</span></button>
      <button class="tb lab d" data-k="alert" title="${esc(tr('Create alert'))}">${svg(ICON.alert)}<span>${esc(tr('Alert'))}</span></button>
      <div class="spacer"></div>
      <button class="tb d" data-k="log" title="${esc(tr('Logarithmic price scale'))}">${esc(tr('Log'))}</button>
      <button class="tb icon d" data-k="snap" title="${esc(tr('Download chart image'))}">${svg(ICON.camera)}</button>
      <button class="tb icon d" data-k="csv" title="${esc(tr('Export chart data (CSV)'))}">${svg(ICON.download)}</button>
      <button class="tb icon d" data-k="settings" title="${esc(tr('Settings'))}">${svg(ICON.gear)}</button>
      <button class="tb icon d" data-k="theme" title="${esc(tr('Light / dark'))}">${svg(ICON.moon)}</button>
      <button class="tb icon phone-only hidden" data-k="more" title="${esc(tr('More'))}">${svg(ICON.more)}</button>
      <span class="status" title="${esc(tr('Data status'))}"></span>`
    const k = (key: string) => tb.querySelector<HTMLElement>(`[data-k="${key}"]`)!
    // a <select> is as wide as its widest option + its padding, as the Qt topbar (fitTopbar shrinks it on narrow windows)
    for (const key of ['type', 'layout']) {
      const s = k(key) as HTMLSelectElement
      const w = Math.max(...[...s.options].map((o) => textWidth(o.text)))
      s.dataset.full = String(Math.ceil(w + 9 + 22 + 24))
      s.style.width = `${s.dataset.full}px`
    }
    ;(k('tfPhone') as HTMLSelectElement).style.width = `${Math.ceil(textWidth('15m') + 9 + 22 + 24)}px`
    $('.tf-group', tb).onclick = (e) => { const tf = (e.target as HTMLElement).dataset.tf; if (tf) this.setTf(tf) }
    const custom = $<HTMLInputElement>('.tf-custom', tb)
    custom.onkeydown = (e) => {
      if (e.key !== 'Enter') return
      const val = custom.value.trim().replace(/^(\d+)d$/i, '$1D').replace(/^(\d+)w$/i, '$1W')
      try { parseTf(val); this.setTf(val); custom.value = ''; custom.blur() } catch (err: any) { this.toast(esc(tx(err.message)), 'err') }
    }
    k('type').onchange = (e) => {
      if (!this.active) return
      this.active.cfg.type = (e.target as HTMLSelectElement).value
      void this.active.render(true)
      this.syncToolbar()
      this.persist()
    }
    k('tfPhone').onchange = (e) => this.setTf((e.target as HTMLSelectElement).value)
    k('fp').onclick = () => this.openFootprintSettings()
    k('symbol').onclick = () => this.openSymbolSearch()
    k('ind').onclick = () => this.openIndicatorPicker()
    k('cmp').onclick = () => this.openSymbolSearch('', (sym) => {
      if (!this.active) return
      this.active.cfg.compare.push(sym)
      this.persist()
      void this.active.load({ keepView: true })
    }, tr('Compare with…'))
    k('layout').onchange = (e) => this.setLayout((e.target as HTMLSelectElement).value)
    const sync = tb.querySelector<HTMLInputElement>('[data-k="sync"]')!
    sync.checked = !!this.settings.syncSymbol
    sync.onchange = () => { this.settings.syncSymbol = sync.checked; this.persist() }
    k('replay').onclick = () => {
      if (!this.active) return
      if (this.active.replay) return this.active.stopReplay()
      this.setTool('replay-pick')
      this.toast(tr('Click the bar you want replay to start from.'))
    }
    k('alert').onclick = () => this.panels.openAlertDialog()
    k('log').onclick = () => {
      if (!this.active) return
      this.active.cfg.log = !this.active.cfg.log
      void this.active.render(false)
      this.syncToolbar()
      this.persist()
    }
    k('snap').onclick = () => {
      if (!this.active) return
      const p = this.active
      p.screenshot().toBlob((b) => { if (b) void download(`${ticker(p.cfg.symbol)}-${p.cfg.tf}.png`, b, 'image/png') })
    }
    k('csv').onclick = () => this.exportCsv()
    k('settings').onclick = () => this.openSettings()
    k('theme').onclick = () => {
      this.settings.theme = this.settings.theme === 'dark' ? 'light' : 'dark'
      this.restyle()
      this.persist()
    }
    k('side').onclick = () => this.openSheet(!this.sheetOpen)
    k('more').onclick = (e) => this.moreMenu(e.currentTarget as HTMLElement)
  }

  /** The tab's light / dark or a Deepwater theme change: every pane, panel and painted widget follows. */
  restyle() {
    if (!this.settings) return
    setLight(this.settings.theme === 'light')
    applyVars(this.root)
    for (const p of this.panes) p.applyTheme()
    this.panels?.onTheme?.()
  }

  syncToolbar() {
    const p = this.active
    if (!p) return
    const tb = $('.topbar', this.root)
    $('.sym-label', tb).textContent = ticker(p.cfg.symbol)
    $('[data-k="symbol"]', tb).title = tr('%1 — change symbol (or just start typing)', p.cfg.symbol)
    $$<HTMLElement>('.tf-group button', tb).forEach((b) => b.classList.toggle('active', b.dataset.tf === p.cfg.tf))
    const custom = $<HTMLInputElement>('.tf-custom', tb)
    custom.placeholder = TF_QUICK.includes(p.cfg.tf) ? '7m' : p.cfg.tf
    custom.classList.toggle('on', !TF_QUICK.includes(p.cfg.tf))
    $<HTMLSelectElement>('[data-k="type"]', tb).value = p.cfg.type
    $('[data-k="log"]', tb).classList.toggle('on', !!p.cfg.log)
    $('[data-k="replay"]', tb).classList.toggle('on', !!p.replay)
    $('[data-k="fp"]', tb).classList.toggle('hidden', p.cfg.type !== 'footprint')
    const tfp = $<HTMLSelectElement>('[data-k="tfPhone"]', tb)
    if (![...tfp.options].some((o) => o.value === p.cfg.tf)) tfp.add(new Option(p.cfg.tf, p.cfg.tf))
    tfp.value = p.cfg.tf
    this.fitTopbar()
  }

  setTf(tf: string) {
    if (!this.active) return
    this.active.cfg.tf = tf
    void this.active.load()
    this.syncToolbar()
    this.persist()
  }
  setSymbol(sym: string, pane: ChartPane | null = this.active) {
    if (!pane) return
    const targets = this.settings.syncSymbol ? this.panes : [pane]
    for (const p of targets) {
      p.cfg.symbol = sym
      p.cfg.compare = p.cfg.compare.filter((s) => s !== sym)
      void p.load()
    }
    this.syncToolbar()
    this.persist()
    if (this.phone && this.sheetOpen) this.openSheet(false)
  }

  private buildDrawbar() {
    const bar = $('.drawbar', this.root)
    bar.innerHTML = TOOLS.map((t, i) => `${i === 1 ? '<hr>' : ''}<button data-tool="${t.id}" title="${esc(tr(t.label))}">${svg(t.icon)}</button>`).join('') +
      `<hr><button data-act="alert" title="${esc(tr('Alert when price crosses the selected line'))}">${svg(ICON.alert)}</button>` +
      `<button data-act="delete" title="${esc(tr('Delete selected drawing (Delete key)'))}">${svg(ICON.trash)}</button>` +
      `<button data-act="clear" title="${esc(tr('Remove all drawings on this symbol'))}">${svg(ICON.clearAll)}</button>`
    bar.onclick = async (e) => {
      const b = (e.target as HTMLElement).closest<HTMLElement>('button')
      if (!b) return
      if (b.dataset.tool) this.setTool(this.tool === b.dataset.tool ? 'cursor' : b.dataset.tool)
      if (b.dataset.act === 'alert') this.alertOnSelectedDrawing()
      if (b.dataset.act === 'delete' && this.active && !this.active.deleteSelectedDrawing()) this.toast(tr('Click a drawing first to select it.'))
      if (b.dataset.act === 'clear' && this.active) {
        const pane = this.active
        if (await this.confirm(tr('Remove every drawing on %1?', ticker(pane.cfg.symbol))) && this.panes.includes(pane)) pane.clearDrawings()
      }
    }
    this.setTool('cursor')
  }

  setTool(tool: string) {
    this.tool = tool
    $$<HTMLElement>('.drawbar [data-tool]', this.root).forEach((b) => b.classList.toggle('active', b.dataset.tool === tool))
    for (const p of this.panes) p.setInteractive(tool === 'cursor')
    this.root.style.cursor = tool === 'cursor' ? '' : 'crosshair'
  }

  // ---------- layout ----------
  setLayout(layout: string, save = true) {
    if (!(layout in LAYOUTS)) layout = '1'
    const count = LAYOUTS[layout]
    this.state.layout = layout
    this.grid.dataset.count = String(count)
    const cols = ({ 1: '1fr', 2: layout === '2h' ? '1fr' : '1fr 1fr', 3: '2fr 1fr', 4: '1fr 1fr', 6: '1fr 1fr 1fr', 8: '1fr 1fr 1fr 1fr', 16: 'repeat(4, 1fr)' } as Record<number, string>)[count]
    const rows = ({ 1: '1fr', 2: layout === '2h' ? '1fr 1fr' : '1fr', 3: '1fr 1fr', 4: '1fr 1fr', 6: '1fr 1fr', 8: '1fr 1fr', 16: 'repeat(4, 1fr)' } as Record<number, string>)[count]
    this.grid.dataset.cols = cols
    this.grid.dataset.rows = rows
    // JS `cfgs[i] || {...clone of cfgs[0], tf, indicators: []}`: a null entry counts as missing; after the live panes,
    // the saved configs of charts a smaller layout removed (growing it again brings them back)
    const saved: any[] = Array.isArray(this.state.panes) ? this.state.panes : []
    const cfgs: (PaneCfg | null)[] = this.panes.map((p) => p.cfg)
    for (let i = cfgs.length; i < saved.length; i++) cfgs.push(saved[i] && typeof saved[i] === 'object' ? saved[i] : null)
    if (this.panes.length) this.state.panes = cfgs
    while (this.panes.length > count) {
      const p = this.panes.pop()!
      if (p === this.active) this.active = null
      if (p.replay && !p.replay.follower) this.onReplayStop(p)
      p.destroy()
    }
    const tfs = ['1D', '4h', '1h', '15m', '1W', '5m', '30m', '2h']
    const created: ChartPane[] = []
    for (let i = 0; i < count; i++) {
      if (this.panes[i]) continue
      const el = document.createElement('div')
      this.grid.appendChild(el)
      const base = cfgs[i] || { ...structuredClone(cfgs[0] || {}), tf: tfs[i % tfs.length], indicators: [] }
      const pane = new ChartPane(this, el, base)
      pane.setVisible(this.visible)
      pane.setInteractive(this.tool === 'cursor')
      this.panes.push(pane)
      created.push(pane)
    }
    for (const p of created) void p.load()
    if (!this.active || !this.panes.includes(this.active)) {
      const want = Math.min(Number(this.state.active ?? 0) || 0, count - 1)
      this.setActive(this.panes[want] || this.panes[0])
    }
    this.placePanes()
    $<HTMLSelectElement>('[data-k="layout"]', this.root).value = layout
    if (save) this.persist()
  }
  /** The panes in the grid of the layout; a phone shows the active one alone. */
  private placePanes() {
    if (this.phone) {
      this.grid.style.gridTemplateColumns = '1fr'; this.grid.style.gridTemplateRows = '1fr'
      for (const p of this.panes) { p.el.style.display = p === this.active ? '' : 'none'; p.el.style.gridRow = '' }
      return
    }
    this.grid.style.gridTemplateColumns = this.grid.dataset.cols || '1fr'
    this.grid.style.gridTemplateRows = this.grid.dataset.rows || '1fr'
    for (const p of this.panes) p.el.style.display = ''
    if (this.panes.length === 3) this.panes[0].el.style.gridRow = 'span 2'
    else if (this.panes[0]) this.panes[0].el.style.gridRow = ''
  }

  setActive(pane: ChartPane | null) {
    if (!pane || this.active === pane) return
    this.active?.el.classList.remove('active')
    this.active = pane
    pane.el.classList.add('active')
    if (this.phone) this.placePanes()
    this.syncToolbar()
    this.panels?.onActiveChange?.()
  }
  onPaneLoaded(pane: ChartPane) {
    if (pane === this.active) { this.syncToolbar(); this.panels?.onActiveChange?.() }
  }

  // ---------- modals ----------
  modal(title: string, body: string | HTMLElement, { foot = '' as string | HTMLElement[], wide = false } = {}) {
    const back = $('.modal', this.root), card = $('.modal-card', this.root)
    card.classList.toggle('wide', wide)
    card.innerHTML = `<div class="modal-head"><span>${esc(title)}</span><button data-close title="${esc(tr('Close'))}">${svg(ICON.close)}</button></div><div class="modal-body"></div>`
    const b = $('.modal-body', card)
    if (typeof body === 'string') b.innerHTML = body
    else b.appendChild(body)
    if (foot && (typeof foot === 'string' ? foot : foot.length)) {
      const f = h('div', { class: 'modal-foot' })
      if (typeof foot === 'string') f.innerHTML = foot
      else f.append(...foot)
      card.appendChild(f)
    }
    back.classList.remove('hidden')
    $('[data-close]', card).onclick = () => this.closeModal()
    return card
  }
  closeModal() {
    $('.modal', this.root).classList.add('hidden')
    $('.modal-card', this.root).innerHTML = ''
    this.root.focus({ preventScroll: true })
  }
  modalOpen() { return !$('.modal', this.root).classList.contains('hidden') }
  /** prompt() as a modal (the webview has no native one). */
  prompt(label: string, value = '', title = ''): Promise<string | null> {
    return new Promise((resolve) => {
      let done = false
      const finish = (val: string | null) => { if (done) return; done = true; this.closeModal(); resolve(val) }
      const card = this.modal(title || label, `${title ? `<p class="hint-text">${esc(label)}</p>` : ''}<input class="in" style="width:100%" value="${esc(value)}">`,
        { foot: `<button class="btn" data-no>${esc(tr('Cancel'))}</button><button class="btn primary" data-ok>${esc(tr('OK'))}</button>` })
      const inp = $<HTMLInputElement>('input', card)
      inp.focus(); inp.select()
      inp.onkeydown = (e) => { if (e.key === 'Enter') finish(inp.value); if (e.key === 'Escape') finish(null) }
      $('[data-ok]', card).onclick = () => finish(inp.value)
      $('[data-no]', card).onclick = () => finish(null)
      $('[data-close]', card).onclick = () => finish(null)
      const obs = new MutationObserver(() => { if (!card.contains(inp)) { obs.disconnect(); finish(null) } })
      obs.observe(card, { childList: true })
    })
  }
  confirm(text: string): Promise<boolean> {
    return new Promise((resolve) => {
      let done = false
      const finish = (val: boolean) => { if (done) return; done = true; obs.disconnect(); this.closeModal(); resolve(val) }
      const card = this.modal('Deepwater', `<p style="margin:0">${esc(text)}</p>`, { foot: `<button class="btn" data-no>${esc(tr('Cancel'))}</button><button class="btn primary" data-ok>${esc(tr('OK'))}</button>` })
      $('[data-ok]', card).onclick = () => finish(true)
      $('[data-no]', card).onclick = () => finish(false)
      $('[data-close]', card).onclick = () => finish(false)
      const obs = new MutationObserver(() => { if (!card.querySelector('[data-ok]')) finish(false) })
      obs.observe(card, { childList: true })
    })
  }

  openSymbolSearch(initial = '', onPick: ((sym: string) => void) | null = null, title = tr('Symbol search')) {
    const card = this.modal(title,
      `<input class="search-in" placeholder="${esc(tr('BTC, AAPL, EURUSD, ^FTSE, VOD.L…'))}" autocomplete="off" value="${esc(initial)}"><div class="list"></div><div class="hint-text" style="margin-top:8px">${esc(tr('Crypto: Binance (falls back to Coinbase and Kraken). US stocks and ETFs: Nasdaq. Forex: Kraken. Global indices, futures and non-US stocks use Yahoo symbols (YAHOO:^FTSE, YAHOO:GC=F) when Yahoo is reachable.'))}</div>`)
    const q = $<HTMLInputElement>('.search-in', card), list = $('.list', card)
    let sel = 0, results: api.SearchHit[] = [], query = '', timer = 0
    const pick = (sym: string) => { this.closeModal(); if (onPick) onPick(sym); else this.setSymbol(sym) }
    const draw = () => {
      list.innerHTML = results.map((r, i) => `<div class="item ${i === sel ? 'sel' : ''}" data-i="${i}"><span><b>${esc(ticker(r.symbol))}</b> <span class="muted">${esc(tx(r.name || ''))}</span></span><span class="meta">${esc(tx(r.type || ''))} · ${esc(r.exchange || '')}</span></div>`).join('') ||
        (q.value.trim() ? `<div class="item" data-raw="1"><span>${tr('Open <b>%1</b>', esc(q.value.trim().toUpperCase()))}</span><span class="meta">${esc(tr('press Enter'))}</span></div>` : '')
    }
    const run = async () => {
      const val = q.value.trim()
      if (!val) { results = []; query = ''; draw(); return }
      let hits: api.SearchHit[]
      try { hits = await api.search(val) } catch { hits = [] }
      // a late answer to an older query (typed "A", then "APL") must not replace the results of the current one
      if (q.value.trim() !== val) return
      results = hits; query = val; sel = 0
      draw()
    }
    q.oninput = () => { clearTimeout(timer); timer = window.setTimeout(run, 180) }
    q.onkeydown = (e) => {
      if (e.key === 'ArrowDown') { sel = Math.min(sel + 1, results.length - 1); draw(); e.preventDefault() }
      if (e.key === 'ArrowUp') { sel = Math.max(sel - 1, 0); draw(); e.preventDefault() }
      // the results only count when they answer what the field holds now (else: the typed text as it is)
      if (e.key === 'Enter') pick((query === q.value.trim() && results[sel]?.symbol) || q.value.trim())
    }
    list.onclick = (e) => {
      const it = (e.target as HTMLElement).closest<HTMLElement>('.item')
      if (!it) return
      pick(it.dataset.raw ? q.value.trim() : results[Number(it.dataset.i)].symbol)
    }
    q.focus()
    q.setSelectionRange(q.value.length, q.value.length)
    if (initial) void run()
  }

  openIndicatorPicker() {
    const card = this.modal(tr('Indicators'), `<input class="search-in" placeholder="${esc(tr('Search %1 indicators…', INDICATORS.length))}" autocomplete="off"><div class="list"></div>`,
      { foot: `<span class="hint-text" style="margin-right:auto">${esc(tr('No limit per chart. Write your own in the Indicator editor tab.'))}</span><button class="btn" data-new>${esc(tr('New custom indicator'))}</button>` })
    const q = $<HTMLInputElement>('.search-in', card), list = $('.list', card)
    const draw = () => {
      const term = q.value.trim().toLowerCase()
      const groups: Record<string, typeof INDICATORS> = {}
      for (const d of INDICATORS) {
        if (term && !`${d.name} ${tr(d.name)} ${d.id} ${d.group} ${tr(d.group || '')}`.toLowerCase().includes(term)) continue
        ;(groups[d.group || 'Other'] ||= []).push(d)
      }
      list.innerHTML = Object.entries(groups)
        .sort(([g1], [g2]) => Number(g2 === 'Quant (bonus)') - Number(g1 === 'Quant (bonus)'))
        .map(([g, ds]) => `<div class="group ${g === 'Quant (bonus)' ? 'gold-text' : ''}">${esc(tr(g))}</div>${ds.map((d) => `<div class="item" data-id="${esc(d.id)}"><span>${esc(tr(d.name))}</span><span class="meta">${esc(d.overlay ? tr('on price') : tr('own pane'))}</span></div>`).join('')}`)
        .join('')
    }
    q.oninput = draw
    list.onclick = (e) => {
      const it = (e.target as HTMLElement).closest<HTMLElement>('[data-id]')
      if (!it || !this.active) return
      const id = it.dataset.id!
      const uid = this.active.addIndicator(id)
      const anchor = (BY_ID[id].inputs || []).find((i) => i.type === 'time')
      if (anchor) { this.closeModal(); this.pickAnchor(this.active, uid, anchor.key) }
      else this.toast(tr('Added %1', esc(tr(BY_ID[id].name))))
    }
    $('[data-new]', card).onclick = () => { this.closeModal(); this.panels.showBottom('editor') }
    draw()
    q.focus()
  }

  /** Wait for a click on the chart and anchor indicator `uid` there (Anchored VWAP). Escape keeps the current anchor. */
  pickAnchor(pane: ChartPane, uid: string, key: string) {
    this.pendingAnchor = { pane, uid, key }
    this.setTool('anchor-pick')
    this.toast(tr('Click the bar to anchor it to.'))
  }

  openIndicatorSettings(pane: ChartPane, ind: IndCfg) {
    const def = BY_ID[ind.id]
    if (!def) return
    const fields = (def.inputs || []).map((i) => {
      const val = ind.params?.[i.key] ?? i.default
      const label = esc(tx(i.label || i.key))
      if (i.type === 'source') {
        // Indicators on indicators: any output of another indicator on this chart can be the source.
        const others = pane.cfg.indicators
          .filter((x) => x.uid !== ind.uid && !String(x.params?.source || '').includes(ind.uid) && BY_ID[x.id]?.outputs.length && !BY_ID[x.id]?.drawnOnly)
          .flatMap((x) => BY_ID[x.id].outputs.map((o) => [`ind:${x.uid}:${o.key}`, `${/\(([^)]+)\)$/.exec(tx(BY_ID[x.id].name))?.[1].split(' / ')[0] || tx(BY_ID[x.id].name)} ${pane.indicatorParamsLabel(x)}: ${tx(o.label || o.key)}`]))
        const price = ['close', 'open', 'high', 'low', 'hl2', 'hlc3', 'ohlc4', 'hlcc4'].map((s) => `<option ${s === val ? 'selected' : ''}>${s}</option>`).join('')
        const inds = others.map(([value, l]) => `<option value="${esc(value)}" ${value === val ? 'selected' : ''}>${esc(l)}</option>`).join('')
        return `<label class="field">${label}<select data-k="${i.key}"><optgroup label="${esc(tr('Price'))}">${price}</optgroup>${inds ? `<optgroup label="${esc(tr('Another indicator'))}">${inds}</optgroup>` : ''}</select></label>`
      }
      if (i.type === 'select') return `<label class="field">${label}<select data-k="${i.key}">${(i.options || []).map((s) => `<option value="${esc(s)}" ${s === val ? 'selected' : ''}>${esc(tx(s))}</option>`).join('')}</select></label>`
      if (i.type === 'time') {
        const local = val ? new Date((val - new Date(val * 1000).getTimezoneOffset() * 60) * 1000).toISOString().slice(0, 16) : ''
        return `<label class="field">${label}<input data-k="${i.key}" data-type="time" type="datetime-local" value="${local}"><button class="btn small" type="button" data-pick="${i.key}">${esc(tr('Pick on chart'))}</button></label>`
      }
      return `<label class="field">${label}<input data-k="${i.key}" data-type="${i.type}" type="number" step="${i.type === 'int' ? 1 : 'any'}" value="${esc(val)}"></label>`
    }).join('')
    // outputs drawn in theme colours (Big Trades, SMC liquidity: buy / sell) show the theme's up / down until the user
    // picks one; a colour left at the theme's is not saved, so a theme change follows (Qt openIndicatorSettings)
    const themed = (o: api.IndOutput) => (o.themeColor ? rgbHex(o.themeColor === 'down' ? v().down : v().up) : null)
    const pickerOf = (o: api.IndOutput) => {
      const c = String(ind.colors?.[o.key] || o.color || '').slice(0, 7)
      if (!c && themed(o)) return themed(o)!
      return /^#[0-9a-f]{6}$/i.test(c) ? c : '#000000'   // <input type=color> with an invalid value
    }
    const colors = def.outputs.map((o) => `<label class="field">${esc(tx(o.label || o.key))}<input data-c="${o.key}" type="color" value="${pickerOf(o)}"></label>`).join('')
    const tfSel = `<label class="field">${esc(tr('Timeframe'))}<select data-tf>${['', '5m', '15m', '1h', '4h', '1D', '1W', '1M'].map((t) => `<option value="${t}" ${(ind.tf || '') === t ? 'selected' : ''}>${t || esc(tr('Same as chart (%1)', pane.cfg.tf))}</option>`).join('')}</select></label>`
    const drawnOnly = !!def.drawnOnly   // drawn from trades or the order book, not bars: no timeframe of its own
    const card = this.modal(tx(def.name),
      `<div class="form-grid">${fields || `<span class="hint-text">${esc(tr('No inputs.'))}</span>`}${drawnOnly ? '' : tfSel}</div>${drawnOnly ? '' : `<p class="hint-text">${esc(tr('A higher timeframe shows its value once each of its bars has closed, so history never peeks ahead.'))}</p>`}${colors ? `<h4>${esc(tr('Colours'))}</h4><div class="form-grid">${colors}</div>` : ''}`,
      { foot: `<button class="btn" data-reset>${esc(tr('Defaults'))}</button><button class="btn primary" data-ok>${esc(tr('Apply'))}</button>` })
    $('[data-ok]', card).onclick = () => {
      ind.params = {}
      $$<HTMLInputElement>('[data-k]', card).forEach((el) => {
        ind.params![el.dataset.k!] = el.dataset.type === 'time' ? (el.value ? Math.floor(new Date(el.value).getTime() / 1000) : 0) : el.dataset.type ? Number(el.value) : el.value
      })
      ind.colors = {}
      $$<HTMLInputElement>('[data-c]', card).forEach((el) => {
        const out = def.outputs.find((o) => o.key === el.dataset.c)
        if (out && themed(out) && el.value.toLowerCase() === themed(out)!.toLowerCase()) return
        ind.colors![el.dataset.c!] = el.value
      })
      const tfEl = card.querySelector<HTMLSelectElement>('[data-tf]')
      ind.tf = tfEl?.value || undefined
      if (!ind.tf) delete ind.tf
      this.closeModal()
      void pane.renderIndicators()
      this.persist()
    }
    $$<HTMLElement>('[data-pick]', card).forEach((b) => { b.onclick = () => { this.closeModal(); this.pickAnchor(pane, ind.uid, b.dataset.pick!) } })
    $('[data-reset]', card).onclick = () => { ind.params = {}; ind.colors = {}; this.closeModal(); void pane.renderIndicators(); this.persist() }
  }

  openSettings() {
    const s = this.settings
    const pair = (id: string, a: string, b: string, second: boolean) => `<select id="${id}"><option value="0" ${!second ? 'selected' : ''}>${esc(tr(a))}</option><option value="1" ${second ? 'selected' : ''}>${esc(tr(b))}</option></select>`
    const th = v()
    const cs = (s.chartStyle || {}) as Record<string, any>
    const stored = (k: string, def: string) => (typeof cs[k] === 'string' && cs[k] ? cs[k] : def)
    const flag = (k: string, def: boolean) => (typeof cs[k] === 'boolean' ? cs[k] : def)
    // a colour normalised by the canvas (named colours, hsl…); the chart style keeps the Qt app's #AARRGGBB
    const norm = (c: string) => { const ctx = document.createElement('canvas').getContext('2d')!; ctx.fillStyle = '#9598a1'; ctx.fillStyle = argbCss(c); return ctx.fillStyle }
    const upBody = stored('upBody', th.up), downBody = stored('downBody', th.down)
    const colDefs: Record<string, string> = {
      upBody: th.up, downBody: th.down, upBorder: upBody, downBorder: downBody, upWick: upBody, downWick: downBody,
      background: th.bg, gridV: th.grid, gridH: th.grid, crosshair: '#9598A1', scaleText: th.text,
    }
    // a colour and its opacity (Qt's colour dialog shows the alpha channel: translucent fills, a grid, a volume-like body)
    const col = (k: string) => {
      const c = norm(stored(k, colDefs[k]))
      return `<span class="col-alpha"><input type="color" data-col="${k}" value="${rgbHex(c)}" title="${esc(k === 'upBody' ? tr('Up') : k === 'downBody' ? tr('Down') : tr('Click to choose a colour'))}"><input type="number" data-alpha="${k}" min="0" max="100" step="1" value="${Math.round(alphaOf(c) * 100)}" title="${esc(tr('Opacity (%)'))}" style="width:52px"></span>`
    }
    const box = (k: string, def: boolean) => `<input type="checkbox" data-flag="${k}" ${flag(k, def) ? 'checked' : ''}>`
    const row = (...x: string[]) => `<div class="row">${x.join('')}</div>`
    const fs = Math.max(9, Math.min(16, Number(cs.fontSize) || 11))
    const card = this.modal(tr('Settings'), `<div class="form-grid">
      <label class="field">${esc(tr('Bars to load per chart'))}<input id="sBars" type="number" min="200" max="20000" step="100" value="${s.bars}"></label>
      <label class="field">${esc(tr('Time axis'))}${pair('sUtc', 'My local time', 'UTC', !!s.utc)}</label>
      <label class="field">${esc(tr('Volume on the price chart'))}<select id="sVol"><option value="1" ${s.volume ? 'selected' : ''}>${esc(tr('Show'))}</option><option value="0" ${!s.volume ? 'selected' : ''}>${esc(tr('Hide'))}</option></select></label>
      <label class="field">${esc(tr('After placing a drawing'))}${pair('sStay', 'Back to cursor', 'Keep the tool', !!s.stayInDrawMode)}</label>
      <label class="field">${esc(tr('Crosshair across charts'))}${pair('sSync', 'Independent', 'Synced', !!s.syncCrosshair)}</label>
      <label class="field">${esc(tr('Countdown to bar close'))}${pair('sCd', 'Hide', 'Show', s.countdown !== false)}</label>
    </div>
    <h4 style="margin-top:16px;margin-bottom:8px">${esc(tr('Chart style'))}</h4>
    <div class="form-grid">
      <div class="field">${esc(tr('Candle body (up, down)'))}${row(col('upBody'), col('downBody'))}</div>
      <div class="field">${esc(tr('Candle borders'))}${row(box('borders', false), col('upBorder'), col('downBorder'))}</div>
      <div class="field">${esc(tr('Candle wicks'))}${row(box('wicks', true), col('upWick'), col('downWick'))}</div>
      <div class="field">${esc(tr('Background'))}${row(col('background'))}</div>
      <div class="field">${esc(tr('Vertical grid lines'))}${row(box('gridVVisible', true), col('gridV'))}</div>
      <div class="field">${esc(tr('Horizontal grid lines'))}${row(box('gridHVisible', true), col('gridH'))}</div>
      <div class="field">${esc(tr('Crosshair'))}${row(col('crosshair'))}</div>
      <div class="field">${esc(tr('Scale text (colour, size)'))}${row(col('scaleText'), `<select data-fs style="width:72px">${[9, 10, 11, 12, 13, 14, 15, 16].map((n) => `<option ${n === fs ? 'selected' : ''}>${n}</option>`).join('')}</select>`)}</div>
    </div>
    <p class="hint-text" data-dir style="margin:13px 0;-webkit-user-select:text;user-select:text">${tr("Everything you save lives in the <code>charts</code> folder of Deepwater's data folder (<code>%1</code>), on your machine.", '…')}</p>
    <p class="hint-text" style="margin:0 0 4px">${esc(tr('Charts drawn with TradingView Lightweight Charts™'))} — <a class="link" data-tv>tradingview.com</a></p>`,
      { foot: `<button class="btn" data-reset title="${esc(tr("Back to the theme's colours and size"))}">${esc(tr('Reset chart style'))}</button><button class="btn primary" data-ok>${esc(tr('Save'))}</button>`, wide: true })
    call<{ dataDir: string }>('app.info').then((i) => { const el = card.querySelector('[data-dir]'); if (el) el.innerHTML = tr("Everything you save lives in the <code>charts</code> folder of Deepwater's data folder (<code>%1</code>), on your machine.", esc(`${i.dataDir.replace(/[\\/]$/, '')}/charts`)) }).catch(() => {})
    $('[data-tv]', card).onclick = () => { import('../../core/ipc').then((m) => m.openWebLink('https://www.tradingview.com/')) }
    $('[data-reset]', card).onclick = () => { delete s.chartStyle; this.persist(); this.restyle(); this.closeModal(); setTimeout(() => this.openSettings(), 0) }
    $('[data-ok]', card).onclick = () => {
      const val = (id: string) => $<HTMLInputElement>(`#${id}`, card).value
      const n = Number(val('sBars')) || 3000
      const bars = Math.max(200, Math.min(20000, n))
      const reload = s.bars !== bars || !!s.utc !== (val('sUtc') === '1') || !!s.volume !== (val('sVol') === '1')
      Object.assign(s, { bars, utc: val('sUtc') === '1', volume: val('sVol') === '1', stayInDrawMode: val('sStay') === '1', syncCrosshair: val('sSync') === '1', countdown: val('sCd') === '1' })
      const out: Record<string, any> = {}
      const chosen: Record<string, string> = {}
      $$<HTMLInputElement>('[data-col]', card).forEach((el) => {
        const a = Math.max(0, Math.min(100, Number($<HTMLInputElement>(`[data-alpha="${el.dataset.col}"]`, card)?.value ?? 100)))
        chosen[el.dataset.col!] = toArgb(`rgba(${parseInt(el.value.slice(1, 3), 16)},${parseInt(el.value.slice(3, 5), 16)},${parseInt(el.value.slice(5, 7), 16)},${(Number.isFinite(a) ? a : 100) / 100})`)
      })
      // borders and wicks are compared with the body chosen now (their default), the rest with the theme
      for (const [k, c] of Object.entries(chosen)) {
        let def = colDefs[k]
        if (k === 'upBorder' || k === 'upWick') def = chosen.upBody
        if (k === 'downBorder' || k === 'downWick') def = chosen.downBody
        if (c !== toArgb(norm(def))) out[k] = c
      }
      const flagDefs: Record<string, boolean> = { borders: false, wicks: true, gridVVisible: true, gridHVisible: true }
      $$<HTMLInputElement>('[data-flag]', card).forEach((el) => { if (el.checked !== flagDefs[el.dataset.flag!]) out[el.dataset.flag!] = el.checked })
      const fsz = Number($<HTMLSelectElement>('[data-fs]', card).value)
      if (fsz !== 11) out.fontSize = fsz
      if (Object.keys(out).length) s.chartStyle = out
      else delete s.chartStyle
      this.closeModal()
      this.persist()
      this.restyle()
      if (reload) for (const p of this.panes) void p.load({ keepView: true })
    }
  }

  /** Footprint settings of the active chart (cfg.footprint). */
  openFootprintSettings() {
    const pane = this.active
    if (!pane) return
    const fs = { mode: 'bidask', rows: 0, ratio: 3, minVolume: 0, stack: 3, poc: true, totals: true, buyColor: '', sellColor: '', pocColor: '', ...(pane.cfg.footprint || {}) }
    const th = v()
    const tick = pane.flow.footprintTick()
    const rows = [0, 1, 2, 4, 5, 10, 20, 25, 50, 100, 200, 500, 1000, 2000, 5000, 10000]
    const rowLabel = (k: number) => k === 0 ? tr('Auto (follows the zoom)') : `${k === 1 ? tr('%n tick(s)').replace('%n', '1').replace('(s)', '') : tr('%n tick(s)').replace('%n', String(k)).replace('(s)', 's')}${tick ? ` · ${fmtPrice(tick * k)}` : ''}`
    const sel = (id: string, opts: [any, string][], cur: any) => `<select id="${id}">${opts.map(([val, l]) => `<option value="${esc(val)}" ${String(val) === String(cur) ? 'selected' : ''}>${esc(l)}</option>`).join('')}</select>`
    const showHide = (id: string, on: boolean) => sel(id, [['1', tr('Show')], ['0', tr('Hide')]], on ? '1' : '0')
    const card = this.modal(tr('Footprint settings'), `<div class="form-grid">
      <label class="field">${esc(tr('Display'))}${sel('fMode', [['bidask', tr('Bid x Ask')], ['delta', tr('Delta')], ['profile', tr('Volume profile')]], fs.mode)}</label>
      <label class="field">${esc(tr('Price rows'))}${sel('fRows', rows.map((k) => [k, rowLabel(k)]), fs.rows)}</label>
      <label class="field">${esc(tr('Imbalance ratio'))}<input id="fRatio" type="number" step="any" value="${fs.ratio}"></label>
      <label class="field">${esc(tr('Minimum volume for an imbalance'))}<input id="fMin" type="number" step="any" value="${fs.minVolume}"></label>
      <label class="field">${esc(tr('Stacked imbalances: rows in a row'))}${sel('fStack', [2, 3, 4, 5, 6, 7, 8].map((k) => [k, String(k)]), fs.stack)}</label>
      <label class="field">${esc(tr('Point of control (POC)'))}${showHide('fPoc', fs.poc !== false)}</label>
      <label class="field">${esc(tr('Delta and volume under the candle'))}${showHide('fTot', fs.totals !== false)}</label>
      <div class="field">${esc(tr('Colours: buyers, sellers, POC'))}<div class="row"><input type="color" id="fBuy" value="${fs.buyColor || th.up}"><input type="color" id="fSell" value="${fs.sellColor || th.down}"><input type="color" id="fPocC" value="${fs.pocColor || th.warn}"></div></div>
    </div><p class="hint-text" style="margin:13px 0">${tr('A buy imbalance at a price: buyers there are at least <i>ratio</i> times the sellers one row below (sell imbalance: sellers at least <i>ratio</i> times the buyers one row above). Rows with less than the minimum volume never count. The candle\'s lowest row has no buy imbalance and its highest no sell imbalance.')}</p>`,
      { foot: `<button class="btn" data-reset>${esc(tr('Defaults'))}</button><button class="btn primary" data-ok>${esc(tr('Save'))}</button>` })
    $('[data-reset]', card).onclick = () => { delete pane.cfg.footprint; this.closeModal(); void pane.render(false); this.persist() }
    $('[data-ok]', card).onclick = () => {
      const val = (id: string) => $<HTMLInputElement>(`#${id}`, card).value
      const o: Record<string, any> = { mode: val('fMode'), rows: Number(val('fRows')), ratio: Number(val('fRatio')) || 3, minVolume: Number(val('fMin')) || 0,
        stack: Number(val('fStack')), poc: val('fPoc') === '1', totals: val('fTot') === '1' }
      if (val('fBuy').toLowerCase() !== th.up.toLowerCase()) o.buyColor = val('fBuy')
      if (val('fSell').toLowerCase() !== th.down.toLowerCase()) o.sellColor = val('fSell')
      if (val('fPocC').toLowerCase() !== th.warn.toLowerCase()) o.pocColor = val('fPocC')
      pane.cfg.footprint = o
      this.closeModal()
      void pane.render(false)
      this.persist()
    }
  }

  syncCrosshair(src: ChartPane, logical: number) {
    const utc = src.timeOfLogical(logical)
    if (utc == null) return
    for (const pane of this.panes) {
      if (pane === src || !pane.shown.length) continue
      const l = pane.logicalOf(utc)
      if (l != null && Number.isFinite(l)) pane.setCrosshairAtLogical(l)
    }
  }

  exportCsv() {
    const p = this.active
    if (!p) return
    const extra: Record<string, any[]> = {}
    for (const ind of p.cfg.indicators) {
      const def = BY_ID[ind.id]
      const res = p.indResults[ind.uid] || {}
      for (const o of def?.outputs || []) if (Array.isArray(res[o.key])) extra[`${ind.id}_${o.key}`] = res[o.key]
    }
    void download(`${ticker(p.cfg.symbol)}-${p.cfg.tf}.csv`, toCsv(p.shown, extra))
  }

  // ---------- keys ----------
  private bindKeys() {
    const onKey = (e: KeyboardEvent) => {
      if (!this.visible || !this.focused || !this.root.isConnected || this.root.offsetParent === null) return
      const ae = document.activeElement as HTMLElement | null
      if (ae && ae !== document.body && !this.root.contains(ae)) return   // another page's field, a shell dialog
      const typing = /INPUT|TEXTAREA|SELECT/.test(ae?.tagName || '')
      if (e.key === 'Escape') {
        if (this.modalOpen()) return this.closeModal()
        if (this.tool !== 'cursor') return this.setTool('cursor')
        if (this.active?.drawings.selected) { this.active.drawings.selected = null; this.active.drawings.update() }
        return
      }
      if (typing || e.metaKey || e.ctrlKey || e.altKey) return
      if ((e.key === 'Delete' || e.key === 'Backspace') && this.active?.deleteSelectedDrawing()) { e.preventDefault(); return }
      if (this.modalOpen()) return
      if (/^[a-z0-9^]$/i.test(e.key)) { e.preventDefault(); this.openSymbolSearch(e.key.toUpperCase()) }
    }
    window.addEventListener('keydown', onKey)
    this.offs.push(() => window.removeEventListener('keydown', onKey))
  }

  // A drawn line as an alert condition: trend lines and rays are checked at the line's price on each bar, by the alert
  // checker in Rust, so they fire with this tab closed.
  lineOperandFor(d: any): any {
    const [a, b] = d.points
    const line = (extend: string, label: string) => ({ kind: 'line', label, line: { t1: a.time, p1: a.price, t2: b.time, p2: b.price, extend } })
    switch (d.type) {
      case 'hline': return { kind: 'value', v: Number(a.price.toPrecision(8)) }
      case 'hray': return { kind: 'line', label: 'Horizontal ray', line: { t1: a.time, p1: a.price, t2: a.time + 1, p2: a.price, extend: 'right' } }
      case 'trend': return line('none', 'Trend line (between its two points)')
      case 'ray': return line('right', 'Ray')
      case 'extended': return line('both', 'Extended line')
      case 'channel': return line('none', "Channel's first line")
      default: return null
    }
  }
  alertOnSelectedDrawing() {
    const d = this.active?.drawings.selected
    if (!d) return this.toast(tr('Click a line on the chart first to select it.'))
    const right = this.lineOperandFor(d)
    if (!right) return this.toast(tr('Alerts work on trend lines, rays, extended and horizontal lines.'))
    this.panels.openAlertDialog({ rules: [{ left: { kind: 'price', field: 'close' }, op: 'crosses', right }] })
  }

  // ---------- replay across charts ----------
  syncReplayFrom(pane: ChartPane, bar: api.Bar | undefined) {
    if (!bar) return
    const end = bar.time + parseTf(pane.cfg.tf).seconds
    for (const p of this.panes) if (p !== pane && p.bars.length && !(p.replay && !p.replay.follower)) p.replayTo(end)
  }
  onReplayStart(pane: ChartPane) {
    if (this.settings.syncReplay && !pane.replay?.follower) this.syncReplayFrom(pane, pane.bars[pane.replay!.index])
    this.syncToolbar()
    this.panels?.onReplayChange?.()
  }
  onReplayBar(pane: ChartPane, bar: api.Bar) {
    if (this.settings.syncReplay && !pane.replay?.follower) this.syncReplayFrom(pane, bar)
    this.panels?.onReplayBar?.(pane, bar)
  }
  onReplayStop(pane: ChartPane) {
    for (const p of this.panes) if (p !== pane && p.replay?.follower) p.stopReplay()
    this.syncToolbar()
    this.panels?.onReplayChange?.()
  }

  // ---------- prices, alerts, status ----------
  onPrice(symbol: string, price: number) {
    this.prices[symbol] = price
    for (const fn of this.priceListeners) fn(symbol, price)
  }
  private listen() {
    // a fired alert: toast for 12 s and a beep here (the system notification comes from Rust, any page on screen)
    this.offs.push(on<api.AlertEvent>('charts.alertFired', (e) => {
      this.toast(tr('<b>Alert</b><br>%1', esc(tx(e.text))), 'alert', 12000)
      if (this.visible) this.beep()
      this.panels?.onAlertFired?.(e)
    }))
    this.offs.push(on('charts.alertsChanged', () => this.panels?.onAlertFired?.(null)))
    // a chart's live socket opened: the data status is fine again (Qt LiveFeed::socketOpened)
    this.offs.push(on<{ id: string }>('charts.liveOpen', (e) => { if (this.panes.some((p) => p.id === e?.id)) this.setStatus('ok') }))
    this.offs.push(on<{ id: string }>('charts.pineReady', () => { for (const p of this.panes) void p.renderIndicators() }))
    this.offs.push(on<{ file: string; startup?: boolean; error?: string }>('charts.customChanged', async (e) => {
      try { await loadDefs() } catch { /* keep */ }
      // a file loaded at start-up reports its failure here
      if (e?.error && e.file && !BY_ID[customIdOf(e.file)]) this.customFailed(e.file, e.error)
      else if (e?.file) this.customToasted.delete(e.file)
      for (const p of this.panes) void p.renderIndicators()
      this.panels?.onCustomChanged?.()
    }))
    // PUT /api/state from outside (an AI agent, a script): take the new state as the JS would after a reload
    this.offs.push(on<{ state: any; patch: any }>('charts.stateChanged', (e) => {
      if (JSON.stringify(e.patch) === this.lastPut) return
      this.applyExternalState(e.state, e.patch)
    }))
  }
  private applyExternalState(state: Record<string, any>, patch: Record<string, any>) {
    const rebuild = 'layout' in patch || 'panes' in patch || 'active' in patch
    const oldSettings = this.settings
    this.state = { ...this.state, ...state }
    if (patch.settings) {
      this.settings = { ...oldSettings, ...(state.settings || {}) }
      this.state.settings = this.settings
    } else this.state.settings = this.settings
    if (rebuild) {
      while (this.panes.length) this.panes.pop()!.destroy()
      this.active = null
      this.setLayout(String(this.state.layout ?? '1'), false)
    } else {
      if ('drawings' in patch) for (const p of this.panes) { const sym = p.savableDrawings(); if (sym) p.setDrawingItems(this.getDrawings(sym)) }
      if (patch.settings) {
        this.restyle()
        if (oldSettings.bars !== this.settings.bars || oldSettings.utc !== this.settings.utc || oldSettings.volume !== this.settings.volume)
          for (const p of this.panes) void p.load({ keepView: true })
      }
    }
    this.syncToolbar()
    this.panels?.onActiveChange?.()
    this.panels?.rerender?.()
  }
  private customFailed(file: string, error: string) {
    if (this.customToasted.has(file)) return
    this.customToasted.add(file)
    this.toast(tr('Custom indicator %1 failed to load: %2', esc(file), esc(tx(error))), 'err')
  }
  beep() {
    try {
      const ctx = new AudioContext()
      const o = ctx.createOscillator(), g = ctx.createGain()
      o.connect(g); g.connect(ctx.destination)
      o.frequency.value = 880; g.gain.value = 0.08
      o.start(); o.stop(ctx.currentTime + 0.25)
    } catch { /* no audio */ }
  }
  async checkHealth() {
    try {
      const hh = await api.health()
      const failing = Object.entries(hh.providers || {}).filter(([, x]) => !x.ok).map(([k]) => k)
      this.setStatus(failing.length ? 'warn' : 'ok', failing.length ? tr('Some sources are failing (%1); fallbacks are in use.', failing.join(', ')) : tr('All data sources responding'))
    } catch { this.setStatus('bad', tr('The local server is not responding. Is it still running?')) }
  }
  setStatus(level: string, title?: string) {
    const el = $('.status', this.root)
    el.className = `status ${level}`
    if (title) el.title = title
  }
  toast(html: string, kind = '', ms = 3500) {
    const el = document.createElement('div')
    el.className = `toast ${kind}`
    el.innerHTML = html
    $('.toasts', this.root).appendChild(el)
    setTimeout(() => el.remove(), ms)
  }

  // ---------- phone and narrow windows (the Qt port's applyResponsive) ----------
  // Below 760 px (ui::compact, src/ui/Touch.h kCompactWidth) one chart only (the active one); the topbar keeps the symbol, the timeframe as a list,
  // the chart type, indicators and replay, the rest goes into ⋯; the drawbar opens from ⋯. Up to 900 px the side
  // panel is a sheet over the chart: 300 px on the right, the full width on a phone.
  private responsive() {
    const w = this.root.clientWidth
    if (!w) return
    const ph = w < 760, nr = w <= 900
    const tb = $('.topbar', this.root)
    if (ph !== this.phone) {
      this.phone = ph
      if (!ph) this.drawOpen = false
      this.root.classList.toggle('phone', ph)
      $$<HTMLElement>('.d', tb).forEach((x) => x.classList.toggle('hidden', ph))
      $<HTMLElement>('[data-k="tfPhone"]', tb).classList.toggle('hidden', !ph)
      $<HTMLElement>('[data-k="more"]', tb).classList.toggle('hidden', !ph)
      this.placePanes()
    }
    $<HTMLElement>('[data-k="side"]', tb).classList.toggle('hidden', !(nr && !ph))
    $('.drawbar', this.root).classList.toggle('hidden', ph && !this.drawOpen)
    if (nr !== this.narrow) { this.narrow = nr; if (!nr) this.sheetOpen = false }
    this.root.classList.toggle('narrow', nr)
    const side = $('.side', this.root)
    side.classList.toggle('closed', nr && !this.sheetOpen)
    $('.sheet-back', this.root).classList.toggle('hidden', !(nr && this.sheetOpen))
    if (nr) {
      const back = $('.sheet-back', this.root)
      Object.assign(back.style, { left: '0', top: '0', right: '0', bottom: '0' })
    }
    $('[data-k="side"]', tb).classList.toggle('on', this.sheetOpen)
    this.fitTopbar()
  }
  openSheet(on: boolean) {
    if (!this.narrow) on = false
    if (on === this.sheetOpen) return
    this.sheetOpen = on
    this.responsive()
  }
  /** Narrow windows: before the bar overflows, the labelled buttons drop their text, then the two selects shrink to their
   *  current choice, then the separators and gaps go, then the Sync box loses its word. Only then does it scroll. */
  private fitTopbar() {
    const tb = this.root.querySelector<HTMLElement>('.topbar')
    if (!tb || !tb.clientWidth) return
    const apply = (level: number) => {
      $$<HTMLElement>('.tb.lab', tb).forEach((b) => b.classList.toggle('icononly', level >= 1 || this.phone))
      for (const key of ['type', 'layout']) {
        const s = $<HTMLSelectElement>(`[data-k="${key}"]`, tb)
        const cur = s.selectedOptions[0]?.text || ''
        s.style.width = `${level >= 2 || (this.phone && key === 'type') ? Math.ceil(textWidth(cur) + 9 + 22 + 24) : Number(s.dataset.full)}px`
      }
      $$<HTMLElement>('.sep', tb).forEach((x) => { x.style.display = level >= 3 ? 'none' : '' })
      tb.style.gap = level >= 3 ? '0' : ''
      const sync = $('[data-k="sync"]', tb).parentElement!
      sync.querySelector('span')!.style.display = level >= 4 ? 'none' : ''
      tb.style.padding = level >= 4 ? '0 4px' : ''
      return tb.scrollWidth
    }
    const avail = tb.clientWidth
    let level = 0
    while (level < 4 && apply(level) > avail) level++
    if (level === 4) apply(4)
  }
  private moreMenu(anchor: HTMLElement) {
    this.root.querySelector('.menu')?.remove()
    const m = h('div', { class: 'menu' })
    const item = (label: string, fn: () => void, onState?: boolean) => {
      const d = h('div', { class: onState ? 'on' : '', text: label })
      d.style.position = 'relative'
      d.onclick = () => { m.remove(); fn() }
      m.appendChild(d)
    }
    const k = (key: string) => $<HTMLElement>(`[data-k="${key}"]`, this.root)
    item(tr('Any timeframe: 1s, 7m, 2h, 3D, 2W, 3M'), async () => {
      const val = await this.prompt(tr('Any timeframe: 1s, 7m, 2h, 3D, 2W, 3M'), '', tr('Timeframe'))
      if (!val?.trim()) return
      const inp = $<HTMLInputElement>('.tf-custom', this.root)
      inp.value = val.trim()
      inp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
    })
    item(tr('Compare symbols'), () => k('cmp').click())
    item(tr('Drawing tools'), () => { this.drawOpen = !this.drawOpen; this.responsive() }, this.drawOpen)
    item(tr('Create alert'), () => k('alert').click())
    item(tr('Side panel'), () => { this.narrow = true; this.openSheet(true) })
    item(tr('Logarithmic price scale'), () => k('log').click(), !!this.active?.cfg.log)
    item(tr('Download chart image'), () => k('snap').click())
    item(tr('Export chart data (CSV)'), () => k('csv').click())
    item(tr('Settings'), () => k('settings').click())
    item(tr('Light / dark'), () => k('theme').click())
    this.root.appendChild(m)
    const r = anchor.getBoundingClientRect(), rr = this.root.getBoundingClientRect()
    m.style.top = `${r.bottom - rr.top}px`
    m.style.right = `${rr.right - r.right}px`
    const close = (e: MouseEvent) => { if (!m.contains(e.target as Node)) { m.remove(); document.removeEventListener('mousedown', close, true) } }
    setTimeout(() => document.addEventListener('mousedown', close, true), 0)
  }
}

export { exchange, isLight }
