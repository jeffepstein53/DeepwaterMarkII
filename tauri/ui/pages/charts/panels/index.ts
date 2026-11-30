// Side panel (Watchlist, Alerts, Calendar, News) and bottom panel (Strategy tester, Screener, Heatmap, Seasonals,
// Financials, Paper trading, Indicator editor). Port of quant-terminal public/js/panels.js and research.js (MIT,
// Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md) as the Qt app has them (src/pages/charts/panels). The PTQ
// tab is left out (user's choice).
import * as api from '../../../api/charts'
import { openWebLink, call } from '../../../core/ipc'
import { locale } from '../../../core/i18n'
import type { App } from '../app'
import type { ChartPane } from '../pane'
import { BY_ID } from '../defs'
import { trc, esc, tr, tx, ticker, exchange, fmtPrice, fmtPct, fmtNum, $, $$, localeDate, localeDateTime } from '../util'
import { ICON, svg } from '../icons'
import { PRICE, OP_LABEL, outputsOf, outputLabel, fieldLabel, ruleHtml, bindRules, readRules, compileRules } from './rules'
import { Bottom } from './bottom'
import { fitTabs } from './tabfit'

export interface Panels {
  showBottom(tab: string, toggle?: boolean): void
  showSide(tab: string): void
  openAlertDialog(preset?: Record<string, any>): void
  onActiveChange(): void
  onAlertFired(e: api.AlertEvent | null): void
  onTheme(): void
  onReplayChange(): void
  onReplayBar(pane: ChartPane, bar: api.Bar): void
  onCustomChanged(): void
  setVisible(on: boolean): void
  rerender(): void
  destroy(): void
  quotes: Record<string, api.Quote>
  paperSymbols(): string[]
  refreshQuotes(): Promise<void>
  /** test steps of the side panel (Qt SidePanel::runUiStep): wl:<list>, cal:<view>, calf:<filter>, alert, alert3, alert-create */
  sideStep(k: string, arg: string): boolean
  bottom: Bottom
}

export function initPanels(app: App): Panels {
  const sideEl = $('.side', app.root)
  sideEl.innerHTML = `<div class="tabs side-tabs">${[['watchlist', 'Watchlist'], ['alerts', 'Alerts'], ['calendar', 'Calendar'], ['news', 'News']]
    .map(([id, l]) => `<button data-tab="${id}">${esc(tr(l))}</button>`).join('')}</div><div class="tab-body side-body"></div>`
  const side = $('.side-body', sideEl)
  fitTabs($('.side-tabs', sideEl), app.root)
  let sideTab = 'watchlist'
  let seq = 0   // stale async answers (a newer render replaced the body)
  const P = {} as Panels
  const bottom = new Bottom(app, P)

  $('.side-tabs', sideEl).onclick = (e) => { const t = (e.target as HTMLElement).dataset.tab; if (t) showSide(t) }
  function showSide(t: string) {
    sideTab = t
    $$<HTMLElement>('.side-tabs button', sideEl).forEach((b) => b.classList.toggle('active', b.dataset.tab === t))
    renderSide()
  }
  const renderSide = () => ({ watchlist: renderWatchlist, alerts: renderAlerts, calendar: renderCalendar, news: renderNews } as Record<string, () => void>)[sideTab]()

  // ======================= WATCHLIST =======================
  P.quotes = {}
  const wlSymbols = (): string[] => app.state.watchlists[app.state.activeWatchlist] || []
  // Watchlist key order: state.json comes back from Rust with sorted keys; the JS keeps insertion order (Object.keys).
  // The order is read once from state.json's text, then kept for the session (new lists at the end; Qt listOrder).
  let listOrder: string[] = []
  call<string[]>('charts.stateKeyOrder', { path: ['watchlists'] }).then((o) => {
    listOrder = [...o, ...listOrder.filter((k) => !o.includes(k))]
    if (sideTab === 'watchlist') renderWatchlist()
  }).catch(() => {})
  const orderedNames = (lists: Record<string, any>) => {
    const out = listOrder.filter((k) => k in lists)
    for (const k of Object.keys(lists)) if (!out.includes(k)) { out.push(k); listOrder.push(k) }
    return [...new Set(out)]
  }
  function renderWatchlist() {
    seq++
    const names = orderedNames(app.state.watchlists)
    side.innerHTML = `<div class="wl-head"><select class="in" data-wl>${names.map((n) => `<option ${n === app.state.activeWatchlist ? 'selected' : ''}>${esc(n)}</option>`).join('')}</select><button class="btn small" data-new title="${esc(tr('New list'))}">${esc(tr('+ List'))}</button><button class="btn small" data-del title="${esc(tr('Delete this list'))}">${esc(tr('Delete'))}</button></div>
      <div style="padding:8px"><input class="in" data-add placeholder="${esc(tr('Add symbol (Enter)'))}" style="width:100%"></div><div class="wl-rows"></div>`
    $<HTMLSelectElement>('[data-wl]', side).onchange = (e) => { app.state.activeWatchlist = (e.target as HTMLSelectElement).value; app.persist(); renderWatchlist(); void refreshQuotes() }
    $('[data-new]', side).onclick = async () => {
      const n = await app.prompt(tr('Name for the new list:'))
      if (!n || app.state.watchlists[n]) return
      app.state.watchlists[n] = []
      app.state.activeWatchlist = n
      app.persist()
      renderWatchlist()
    }
    $('[data-del]', side).onclick = async () => {
      if (names.length < 2) return app.toast(tr('Keep at least one list.'))
      if (!(await app.confirm(tr('Delete the list "%1"?', app.state.activeWatchlist)))) return
      delete app.state.watchlists[app.state.activeWatchlist]
      app.state.activeWatchlist = orderedNames(app.state.watchlists)[0]
      app.persist()
      renderWatchlist()
    }
    const add = $<HTMLInputElement>('[data-add]', side)
    add.onkeydown = async (e) => {
      if (e.key !== 'Enter' || !add.value.trim()) return
      try {
        const r = await api.resolve(add.value.trim())
        const list = wlSymbols()
        if (!list.includes(r.id)) list.push(r.id)
        app.state.watchlists[app.state.activeWatchlist] = list
        add.value = ''
        app.persist()
        drawRows()
        void refreshQuotes()
      } catch (err: any) { app.toast(esc(tx(err.message)), 'err') }
    }
    $('.wl-rows', side).onclick = (e) => {
      const row = (e.target as HTMLElement).closest<HTMLElement>('.wl-row')
      if (!row) return
      if ((e.target as HTMLElement).closest('.x')) {
        app.state.watchlists[app.state.activeWatchlist] = wlSymbols().filter((s) => s !== row.dataset.sym)
        app.persist()
        return drawRows()
      }
      app.setSymbol(row.dataset.sym!)
    }
    drawRows()
  }
  function drawRows() {
    const box = side.querySelector<HTMLElement>('.wl-rows')
    if (!box) return
    const cur = app.active?.cfg.symbol
    box.innerHTML = wlSymbols().map((s) => {
      const q = P.quotes[s] || {}
      const live = app.prices[s] ?? q.price
      const chg = q.changePct
      return `<div class="wl-row ${s === cur ? 'current' : ''}" data-sym="${esc(s)}"><span class="sym">${esc(ticker(s))} <span class="ex">${esc(exchange(s))}</span></span><span class="px">${fmtPrice(live)}</span><span class="chg ${chg != null && chg >= 0 ? 'up' : 'down'}">${fmtPct(chg)}</span><button class="x" title="${esc(tr('Remove'))}">${svg(ICON.close)}</button></div>`
    }).join('') || `<div class="pad hint-text">${esc(tr('Empty list. Add a symbol above.'))}</div>`
  }
  P.paperSymbols = () => {
    const p = app.state.paper
    return p ? [...Object.keys(p.positions || {}), ...(p.orders || []).map((o: any) => o.symbol)] : []
  }
  // The quotes every 5 s: the watchlist and the paper account's symbols while the page is shown; while it is hidden only
  // the symbols of pending paper orders, so limit / stop / stop-loss / take-profit orders keep filling on another page
  // (Qt SidePanel::syncQuoteTimer, the user's choice of 2026-11-19).
  let pageShown = true
  const pendingOrderSymbols = () => bottom.paper.orderSymbols()
  function syncQuoteTimer() {
    const want = pageShown || pendingOrderSymbols().length > 0
    if (want && !quoteTimer) quoteTimer = window.setInterval(refreshQuotes, 5000)
    else if (!want && quoteTimer) { clearInterval(quoteTimer); quoteTimer = 0 }
  }
  async function refreshQuotes() {
    let syms: string[]
    if (pageShown) syms = [...wlSymbols(), ...P.paperSymbols()]
    else {
      // page hidden: only what can fill (the watchlist and the positions' marks wait for the page to be shown)
      syms = pendingOrderSymbols()
      if (!syms.length) { clearInterval(quoteTimer); quoteTimer = 0; return }
    }
    syms = [...new Set(syms)].filter(Boolean).slice(0, 200)
    if (!syms.length) return
    try {
      const q = await api.quotes(syms)
      for (const [s, x] of Object.entries(q)) {
        P.quotes[s] = x.error ? {} as api.Quote : x
        if (!x.error && x.price && Number.isFinite(x.price)) app.onPrice(s, x.price)
      }
      if (sideTab === 'watchlist' && pageShown) drawRows()   // the page's show asks again and redraws
    } catch { /* offline */ }
  }
  P.refreshQuotes = refreshQuotes
  let quoteTimer = window.setInterval(refreshQuotes, 5000)
  void refreshQuotes()

  // ======================= ALERTS =======================
  async function renderAlerts() {
    const my = ++seq
    side.innerHTML = `<div class="pad row-flex"><button class="btn primary" data-new>${esc(tr('New alert'))}</button></div><div class="al-list"></div><h4 class="pad" style="margin:0;padding-bottom:0">${esc(tr('Recent'))}</h4><div class="al-log"></div>`
    $('[data-new]', side).onclick = () => openAlertDialog()
    let list: api.Alert[] = [], log: api.AlertEvent[] = []
    try { [list, log] = await Promise.all([api.alertsList(), api.alertsLog()]) } catch { /* down */ }
    if (my !== seq) return
    const trig: Record<string, string> = { once: tr('only once'), oncePerBar: tr('once per bar'), oncePerBarClose: tr('once per bar close') }
    $('.al-list', side).innerHTML = list.map((a) => `<div class="card" data-id="${esc(a.id)}"><div class="top"><div><b>${a.watchlist ? esc(tr('Watchlist: %1', a.watchlist)) : esc(ticker(a.symbol))}</b> <span class="muted">${esc(a.tf)}</span><div>${esc(describeAlert(a))}</div><div class="sub">${a.active ? esc(tr('Active')) : esc(tr('Stopped'))} · ${esc(trig[a.trigger] || a.trigger)}${a.webhook ? esc(tr('&nbsp;· webhook').replace('&nbsp;', ' ')) : ''}${a.fired ? esc(tr('&nbsp;· fired %1x', a.fired).replace('&nbsp;', ' ')) : ''}</div>${a.loadError ? `<div class="sub down">${esc(tx(a.loadError))}</div>` : ''}</div><div class="row-flex" style="flex-wrap:nowrap"><button class="btn small" data-act="toggle">${a.active ? esc(trc('Stop', 'alert: stop checking it')) : esc(tr('Restart'))}</button><button class="btn small danger" data-act="del">${esc(tr('Delete'))}</button></div></div></div>`).join('') ||
      `<div class="pad hint-text">${esc(tr('No alerts yet. They run inside the app, so they keep firing with this tab closed as long as the app is running.'))}</div>`
    $('.al-log', side).innerHTML = log.slice(0, 30).map((e) => `<div class="card"><div>${esc(tx(e.text))}</div><div class="sub">${esc(localeDateTime(new Date(e.at).getTime()))}${e.webhook ? esc(tr('&nbsp;· webhook %1', tx(e.webhook)).replace('&nbsp;', ' ')) : ''}</div></div>`).join('') ||
      `<div class="pad hint-text">${esc(tr('Nothing has fired yet.'))}</div>`
    $('.al-list', side).onclick = async (e) => {
      const btn = (e.target as HTMLElement).closest<HTMLElement>('[data-act]')
      if (!btn) return
      const id = btn.closest<HTMLElement>('[data-id]')!.dataset.id!
      const a = list.find((x) => x.id === id)
      try {
        if (btn.dataset.act === 'del') await api.alertRemove(id)
        if (btn.dataset.act === 'toggle' && a) await api.alertUpdate(id, { active: !a.active, lastBar: null, lastBars: {} })
      } catch (err: any) { app.toast(esc(tx(err.message)), 'err') }
      void renderAlerts()
    }
  }
  function describeAlert(a: api.Alert): string {
    if (a.message) return a.message
    const name = (x: any) => {
      if (typeof x === 'number') return fmtPrice(x)
      if (PRICE.includes(x)) return x === 'close' ? tr('Price') : fieldLabel(x)
      const [k, out] = String(x).split('.')
      const s = a.indicators?.[k]
      const def = BY_ID[s?.id]
      if (!def) return x
      // the values in the indicator's input order (the alert comes back from Rust with sorted keys: MACD 12 9 26)
      const params: Record<string, any> = s.params || {}
      const ins = (def.inputs || []).map((i) => i.key)
      const keys = [...ins.filter((kk) => kk in params), ...Object.keys(params).filter((kk) => !ins.includes(kk))]
      return `${tx(def.name).replace(/ \(.*\)$/, '')} ${keys.map((kk) => params[kk]).join(' ')}${out && outputsOf(def).length > 1 ? ` ${outputLabel(def, out)}` : ''}`
    }
    const conds = a.conditions?.length ? a.conditions : [{ left: a.left, op: a.op, right: a.right }]
    const nm = (x: any) => (x && typeof x === 'object' && x.line ? tr('your drawn line') : name(x))
    return conds.map((c: any) => `${nm(c.left)} ${tr(OP_LABEL[c.op] || c.op)} ${nm(c.right)}`).join(a.match === 'any' ? tr(' or ') : tr(' and '))
  }
  function openAlertDialog(preset: Record<string, any> = {}) {
    const p = app.active
    const price = p?.shown.at(-1)?.close ?? 0
    const rules = preset.rules || [preset.rule || { left: { kind: 'price', field: 'close' }, op: 'crossesAbove', right: { kind: 'value', v: Number(price.toPrecision(6)) } }]
    const card = app.modal(tr('Create alert'),
      `<div class="form-grid"><label class="field">${esc(tr('Symbol'))}<input data-sym value="${esc(preset.symbol || p?.cfg.symbol || '')}"></label><label class="field">${esc(trc('Check', 'alert: which symbols it checks'))}<select data-scope><option value="">${esc(tr('Just this symbol'))}</option>${Object.keys(app.state.watchlists || {}).map((n) => `<option value="${esc(n)}">${esc(tr('Every symbol on %1', n))}</option>`).join('')}</select></label><label class="field">${esc(tr('Timeframe'))}<input data-tf value="${esc(p?.cfg.tf || '1h')}"></label></div>
      <h4>${esc(tr('Conditions'))}</h4><div class="rules" data-rules>${rules.map(ruleHtml).join('')}</div>
      <div class="row-flex"><button class="btn small" data-add>${esc(tr('+ Condition'))}</button><label class="field" style="flex-direction:row;align-items:center;gap:6px">${esc(tr('Fire when'))}<select data-match><option value="all">${esc(tr('all are true'))}</option><option value="any">${esc(tr('any is true'))}</option></select></label><span class="hint-text">${esc(tr('Up to 5.'))}</span></div>
      <div class="form-grid" style="margin-top:8px"><label class="field">${esc(trc('Trigger', 'alert: when it fires'))}<select data-trig><option value="once">${esc(tr('Only once'))}</option><option value="oncePerBar">${esc(tr('Once per bar'))}</option><option value="oncePerBarClose">${esc(tr('Once per bar close'))}</option></select></label><label class="field">${esc(tr('Message (optional)'))}<input data-msg placeholder="${esc(tr('BTC broke out'))}"></label></div>
      <h4>${esc(tr('Also send to (optional)'))}</h4><div class="row-flex"><input class="in" data-hook placeholder="${esc(tr('Discord, Slack or Telegram webhook URL'))}" style="flex:1"><button class="btn" data-test>${esc(tr('Test'))}</button></div>
      <p class="hint-text">${esc(tr('Telegram: https://api.telegram.org/bot<token>/sendMessage?chat_id=<your id>. Alerts are checked every 15 seconds while the app runs.'))}</p>`,
      { foot: `<button class="btn primary" data-ok>${esc(tr('Create alert'))}</button>`, wide: true })
    const box = $('[data-rules]', card)
    bindRules(box)
    $('[data-add]', card).onclick = () => {
      if (box.querySelectorAll('.rule').length >= 5) return app.toast(tr('An alert can have up to 5 conditions.'))
      box.insertAdjacentHTML('beforeend', ruleHtml({ left: { kind: 'price', field: 'close' }, op: '>', right: { kind: 'value', v: Number(price.toPrecision(6)) } }))
    }
    $('[data-test]', card).onclick = async () => {
      try {
        const r = await api.webhookTest($<HTMLInputElement>('[data-hook]', card).value.trim())
        if (r.error) throw new Error(r.error)
        app.toast(r.ok ? tr('Test message sent.') : tr('Webhook replied HTTP %1', r.status), r.ok ? '' : 'err')
      } catch (e: any) { app.toast(esc(tx(e.message)), 'err') }
    }
    $('[data-ok]', card).onclick = async () => {
      const rs = readRules(box)
      if (!rs.length) return app.toast(tr('Add a condition.'), 'err')
      const c = compileRules({ rules: rs })
      try {
        const watchlist = $<HTMLSelectElement>('[data-scope]', card).value
        await api.alertAdd({
          symbol: $<HTMLInputElement>('[data-sym]', card).value.trim(), watchlist: watchlist || undefined, tf: $<HTMLInputElement>('[data-tf]', card).value.trim(),
          left: c.rules[0].left, op: c.rules[0].op, right: c.rules[0].right, conditions: c.rules, match: $<HTMLSelectElement>('[data-match]', card).value as any,
          indicators: c.indicators, trigger: $<HTMLSelectElement>('[data-trig]', card).value as any, message: $<HTMLInputElement>('[data-msg]', card).value.trim(),
          webhook: $<HTMLInputElement>('[data-hook]', card).value.trim(),
        })
        app.closeModal()
        app.toast(tr('Alert created.'))
        showSide('alerts')
      } catch (e: any) { app.toast(esc(tx(e.message)), 'err') }
    }
  }

  // ======================= CALENDAR =======================
  let calFilter = 'High', calView = 'economic', calMine = false
  async function renderCalendar() {
    const my = ++seq
    side.innerHTML = `<div class="pad row-flex"><select class="in" data-v><option value="economic">${esc(tr('Economic'))}</option><option value="earnings">${esc(tr('Earnings'))}</option><option value="dividends">${esc(tr('Dividends'))}</option></select><span class="spacer"></span>${
      calView === 'economic'
        ? `<select class="in" data-f><option value="all">${esc(trc('All', 'calendar impact filter'))}</option><option value="Medium">${esc(tr('Medium + high'))}</option><option value="High">${esc(tr('High impact'))}</option></select>`
        : `<label class="hint-text" style="display:inline-flex;gap:5px;align-items:center"><input type="checkbox" data-mine ${calMine ? 'checked' : ''}> ${esc(tr('My watchlists'))}</label>`
    }</div><div class="cal-list pad hint-text">${esc(tr('Loading…'))}</div>`
    const vSel = $<HTMLSelectElement>('[data-v]', side)
    vSel.value = calView
    vSel.onchange = () => { calView = vSel.value; void renderCalendar() }
    const fSel = side.querySelector<HTMLSelectElement>('[data-f]')
    if (fSel) { fSel.value = calFilter; fSel.onchange = () => { calFilter = fSel.value; void renderCalendar() } }
    const mineBox = side.querySelector<HTMLInputElement>('[data-mine]')
    if (mineBox) mineBox.onchange = () => { calMine = mineBox.checked; void renderCalendar() }
    const list = $('.cal-list', side)
    const dayHead = (label: string) => `<h4 class="pad" style="margin:0;padding-bottom:0">${esc(label)}</h4>`
    const loc = locale()
    const fmtDay = (iso: string) => new Date(`${iso}T12:00:00Z`).toLocaleDateString(loc, { weekday: 'long', day: 'numeric', month: 'short' })
    const mine = new Set(Object.values(app.state.watchlists || {}).flat() as string[])
    try {
      if (calView === 'economic') {
        const rows = await api.calendar()
        if (my !== seq) return
        const keep = (r: api.CalendarEvent) => calFilter === 'all' || r.impact === 'High' || (calFilter === 'Medium' && r.impact === 'Medium')
        let day = ''
        list.className = 'cal-list'
        list.innerHTML = rows.filter(keep).map((r) => {
          const d = new Date(r.date!)
          const label = d.toLocaleDateString(loc, { weekday: 'long', day: 'numeric', month: 'short' })
          const head = label !== day ? dayHead((day = label)) : ''
          return `${head}<div class="card"><div class="top"><span><b>${esc(r.country)}</b> ${esc(r.title)}</span><span class="impact-${esc(r.impact)}">${esc(trc(r.impact || '', 'economic calendar impact'))}</span></div><div class="sub">${d.toLocaleTimeString(loc, { hour: '2-digit', minute: '2-digit' })}${r.forecast ? esc(tr(' · forecast %1', r.forecast)) : ''}${r.previous ? esc(tr(' · previous %1', r.previous)) : ''}</div></div>`
        }).join('') || `<div class="pad hint-text">${esc(tr('Nothing at this impact level this week.'))}</div>`
        return
      }
      const rows: any[] = (calView === 'earnings' ? await api.earnings(5) : await api.dividends(5)).filter((r: any) => !calMine || mine.has(r.symbol))
      if (my !== seq) return
      rows.sort((x, y) => x.date.localeCompare(y.date) || Number(mine.has(y.symbol)) - Number(mine.has(x.symbol)) || (y.marketCap || 0) - (x.marketCap || 0))
      let day = ''
      list.className = 'cal-list'
      list.innerHTML = rows.slice(0, 250).map((r) => {
        const head = r.date !== day ? dayHead(fmtDay((day = r.date))) : ''
        const star = mine.has(r.symbol) ? ` <span class="up" title="${esc(tr('On your watchlist'))}">●</span>` : ''
        const sub = calView === 'earnings'
          ? `${esc(tr(r.when || ''))}${r.epsForecast ? esc(tr(' · EPS forecast %1', r.epsForecast)) : ''}${r.lastYearEps ? esc(tr(' · last year %1', r.lastYearEps)) : ''}${r.marketCap ? esc(tr(' · cap %1', fmtNum(r.marketCap))) : ''}`
          : `${r.amount != null ? esc(tr('%1 a share', fmtPrice(Number(r.amount)))) : ''}${r.payDate ? esc(tr(' · paid %1', r.payDate)) : ''}${r.annual ? esc(tr(' · %1 a year', fmtPrice(Number(r.annual)))) : ''}`
        return `${head}<div class="card cal-row" data-sym="${esc(r.symbol)}" style="cursor:pointer"><div class="top"><span><b>${esc(r.ticker)}</b>${star} <span class="muted">${esc((r.name || '').slice(0, 34))}</span></span></div><div class="sub">${sub}</div></div>`
      }).join('') || `<div class="pad hint-text">${esc(calMine ? tr('None of your watchlist symbols in the next five trading days.') : tr('Nothing listed for the next five trading days.'))}</div>`
      list.onclick = (e) => { const row = (e.target as HTMLElement).closest<HTMLElement>('.cal-row'); if (row) app.setSymbol(row.dataset.sym!) }
    } catch (e: any) {
      if (my !== seq) return
      list.textContent = tr('Calendar unavailable: %1', tx(e.message))
    }
  }

  // ======================= NEWS (research.js) =======================
  const ago = (t: number | null) => {
    if (!t) return ''
    const m = Math.round((Date.now() - t) / 60000)
    return m < 60 ? tr('%1m ago', m) : m < 1440 ? tr('%1h ago', Math.round(m / 60)) : localeDate(t)
  }
  async function renderNews() {
    const my = ++seq
    const sym = app.active?.cfg.symbol || ''
    side.innerHTML = `<div class="pad row-flex"><b>${esc(ticker(sym))}</b><span class="spacer"></span><button class="btn small" data-refresh>${esc(tr('Refresh'))}</button></div><div class="pad hint-text" data-note>${esc(tr('Loading headlines…'))}</div><div data-list></div>`
    $('[data-refresh]', side).onclick = () => renderNews()
    try {
      const r = await api.news(sym)
      if (my !== seq || app.active?.cfg.symbol !== sym) return
      $('[data-note]', side).textContent = tx(r.note)
      const listEl = $('[data-list]', side)
      listEl.innerHTML = r.items.map((n, i) => `<a class="card news" data-i="${i}" title="${esc(n.url || '')}"><div class="news-title">${esc(n.title)}</div><div class="sub">${esc(n.source || '')}${n.time || n.ago ? ` · ${esc(n.ago || ago(n.time))}` : ''}</div>${n.summary ? `<div class="sub news-sum">${esc(n.summary)}</div>` : ''}</a>`).join('')
      listEl.onclick = (e) => { const a = (e.target as HTMLElement).closest<HTMLElement>('[data-i]'); if (a) void openWebLink(r.items[Number(a.dataset.i)].url) }
    } catch (e: any) {
      if (my !== seq) return
      $('[data-note]', side).textContent = tr('Headlines unavailable: %1', tx(e.message))
    }
  }

  // ---------- hooks for the app ----------
  let lastSymbol: string | null = null
  P.showSide = showSide
  P.showBottom = (t, toggle) => bottom.show(t, toggle)
  P.openAlertDialog = openAlertDialog
  P.onActiveChange = () => {
    if (sideTab === 'watchlist') drawRows()
    const sym = app.active?.cfg.symbol ?? null
    if (sym !== lastSymbol) {
      lastSymbol = sym
      if (sideTab === 'news') void renderNews()
    }
    bottom.onActiveChange()
  }
  P.onAlertFired = () => { if (sideTab === 'alerts') void renderAlerts() }
  P.onTheme = () => bottom.onTheme()
  P.onReplayChange = () => bottom.onReplayChange()
  P.onReplayBar = (pane, bar) => bottom.onReplayBar(pane, bar)
  P.onCustomChanged = () => bottom.onCustomChanged()
  P.setVisible = (on) => {
    pageShown = on
    if (on) {
      clearInterval(quoteTimer)   // restarts the 5 s count: refreshQuotes just below asks
      quoteTimer = window.setInterval(refreshQuotes, 5000)
      void refreshQuotes()
    } else syncQuoteTimer()
  }
  P.rerender = () => { renderSide(); bottom.render() }
  P.bottom = bottom
  P.sideStep = (k, arg) => {
    if (k === 'wl') {
      if (!(arg in (app.state.watchlists || {}))) return false
      app.state.activeWatchlist = arg
      showSide('watchlist')
      void refreshQuotes()
      return true
    }
    if (k === 'cal') { calView = arg; showSide('calendar'); return true }
    if (k === 'calf') { calFilter = arg; showSide('calendar'); return true }
    if (k === 'alert') { openAlertDialog(); return true }
    if (k === 'alert3' || k === 'alert-create') {   // the dialog with three conditions (RSI, price), then "Create alert"
      const v = Number((app.active?.shown.at(-1)?.close ?? 0).toPrecision(6))
      const rsi = BY_ID.rsi
      openAlertDialog({ rules: [
        { left: { kind: 'price', field: 'close' }, op: 'crossesAbove', right: { kind: 'value', v } },
        { left: { kind: 'ind', id: 'rsi', params: {}, output: rsi ? outputsOf(rsi)[0] : 'rsi' }, op: '>', right: { kind: 'value', v } },
        { left: { kind: 'price', field: 'close' }, op: '>', right: { kind: 'value', v } },
      ] })
      if (k === 'alert-create') app.root.querySelector<HTMLElement>('.modal [data-ok]')?.click()
      return true
    }
    return false
  }
  P.destroy = () => { clearInterval(quoteTimer); bottom.destroy() }
  showSide('watchlist')
  return P
}
