// Paper trading (bottom tab). Port of quant-terminal public/js/panels.js (MIT, Copyright (c) 2026 Lewis Jackson —
// docs/charts/NOTICE.md) as the Qt app has it (src/pages/charts/panels/bottom/Paper.cpp). While the active chart is in bar
// replay, paper trading uses a separate practice account that fills at the replayed bar's prices, so replay trades never
// mix with the live paper account. The account lives in state.json (paper, replayPaper) like the Qt and JS apps.
// Qt's details kept: a limit / stop entry's stop loss and take profit wait on the entry (stored on the order as sl / tp,
// placed when it fills, live and in replay); a marketable limit fills at the better market price; an order an earlier
// fill took out (the other half of its bracket) never fills too; the ticket keeps what the user typed (only the right
// column is rebuilt on fills and replay bars); orders keep filling while the page is hidden (the side panel polls their
// symbols' quotes) and a fill then is a system notification.
import * as api from '../../../api/charts'
import type { App } from '../app'
import type { ChartPane } from '../pane'
import type { Panels } from './index'
import { notify } from '../../../shell/notify'
import { trc, esc, tr, ticker, fmtPrice, fmtPct, fmtNum, $, localeDateTime } from '../util'

type Side = 'buy' | 'sell'
interface Account { initial: number; cash: number; feePct: number; positions: Record<string, { qty: number; avg: number }>; orders: any[]; history: any[] }
const freshAccount = (): Account => ({ initial: 100000, cash: 100000, feePct: 0.05, positions: {}, orders: [], history: [] })
const num = (x: any) => (typeof x === 'number' && Number.isFinite(x) ? x : Number(x) || 0)
/** The bars' market (cfg names the new one while a switch loads; Qt barsKey). */
const barsSymbol = (p: ChartPane) => p.barsSymbol || p.cfg.symbol
/** The number typed in a field (NaN when empty or not a number). */
const inputNumber = (el: Element | null) => { const t = (el as HTMLInputElement | null)?.value?.trim() ?? ''; return t ? Number(t) : NaN }

export class Paper {
  private el: HTMLElement | null = null
  private paperRenderAt = 0
  // the ticket as typed survives the next render (Qt TicketDraft)
  private draft = { sym: '', acct: '', type: 'market', price: '', priceTyped: false, amt: '1000', sl: '', tp: '', init: '' }
  constructor(private app: App, private P: Panels, private isOpen: () => boolean = () => true) {
    app.priceListeners.add((sym, px) => {
      this.checkOrders(sym, px)
      if (this.open() && this.app.state.paper?.positions?.[sym]) this.drawNumbers()
    })
  }
  /** The tab is shown in the bottom panel, on the body it rendered. */
  private open() { return !!this.el?.isConnected && !!this.el.querySelector('[data-paper]') && this.isOpen() }
  private replayPane(): ChartPane | null { return this.app.active?.replay ? this.app.active : null }
  private accountKey() { return this.replayPane() ? 'replayPaper' : 'paper' }
  private acct(): Account {
    const k = this.accountKey()
    if (!this.app.state[k] || typeof this.app.state[k] !== 'object') this.app.state[k] = freshAccount()
    return this.app.state[k]
  }
  private price(s: string): number | null {
    const rp = this.replayPane()
    // the replayed bars are the market they were loaded for: right after a symbol switch cfg already names the new one
    if (rp && s === barsSymbol(rp)) { const b = rp.bars[rp.replay!.index]; return b ? b.close : null }
    if (rp) return null
    return this.app.prices[s] ?? null
  }
  /** The live price of the active chart's symbol, else its last close when its bars are this symbol's. */
  private tickerPrice(sym: string): number | null {
    const a = this.app.active
    const px = this.price(sym)
    if (px == null && a && a.bars.length && barsSymbol(a) === sym) return a.bars[a.bars.length - 1].close
    return px
  }
  /** The symbols of the live account's pending orders: polled while the page is hidden (SidePanel::syncQuoteTimer). */
  orderSymbols(): string[] {
    const out = new Set<string>()
    for (const o of this.app.state.paper?.orders || []) if (o?.symbol) out.add(o.symbol)
    return [...out]
  }

  private fill(sym: string, side: Side, qty: number, px: number, note = '', acctKey = '') {
    const key = acctKey || this.accountKey()
    const p: Account = acctKey ? this.app.state[key] : this.acct()
    const rp = acctKey ? null : this.replayPane()
    const signed = side === 'buy' ? qty : -qty
    const pos = p.positions[sym] || { qty: 0, avg: 0 }
    const fee = Math.abs(qty * px) * (num(p.feePct) / 100)
    let realized = 0
    if (pos.qty !== 0 && Math.sign(pos.qty) !== Math.sign(signed)) {
      const closing = Math.sign(signed) * Math.min(Math.abs(signed), Math.abs(pos.qty))
      realized = -closing * (px - pos.avg)
    }
    const nq = pos.qty + signed
    if (nq === 0) delete p.positions[sym]
    else if (pos.qty === 0 || Math.sign(nq) !== Math.sign(pos.qty)) p.positions[sym] = { qty: nq, avg: px }
    else if (Math.sign(signed) === Math.sign(pos.qty)) p.positions[sym] = { qty: nq, avg: (pos.qty * pos.avg + signed * px) / nq }
    else p.positions[sym] = { qty: nq, avg: pos.avg }
    p.cash = num(p.cash) - (signed * px + fee)
    // the replay index can sit past the bars while they reload
    const ri = rp ? rp.replay!.index : -1
    const time = rp && ri >= 0 && ri < rp.bars.length ? rp.bars[ri].time * 1000 : Date.now()
    p.history = [{ time, symbol: sym, side, qty, price: px, fee, realized: realized - fee, note }, ...(p.history || [])].slice(0, 500)
    this.app.persist()
    this.app.toast(tr('Paper %1 %2 %3 at %4', tr(side), fmtNum(qty, 4), esc(ticker(sym)), fmtPrice(px)))
  }

  /** Limit and stop orders of the live account at a new price of `sym`. */
  private checkOrders(sym: string, px: number) {
    const p: Account | undefined = this.app.state.paper
    if (!p?.orders?.length) return
    let changed = false
    for (const o of [...p.orders]) {
      if (o.symbol !== sym) continue
      const op = num(o.price), buy = o.side === 'buy', limit = o.type === 'limit'
      const hit = limit ? (buy ? px <= op : px >= op) : buy ? px >= op : px <= op
      if (!hit) continue
      // an earlier fill of this loop may have taken it out (its bracket partner): it must not fill too
      const cur: Account = this.app.state.paper
      if (changed && !cur.orders.includes(o)) continue
      cur.orders = cur.orders.filter((x: any) => x !== o && (!o.oco || x.oco !== o.oco))
      // a limit fills at the first price that reaches it, never worse than its limit: a marketable limit (a buy above
      // the market) fills at the market, as the replay path does with the bar's open
      const fillPx = limit ? (buy ? Math.min(op, px) : Math.max(op, px)) : px
      const qty = num(o.qty)
      this.fill(sym, o.side, qty, fillPx, o.note || `${o.type} order`, 'paper')
      this.addBracket('paper', sym, o.side, qty, fillPx, num(o.sl), num(o.tp), String(o.id ?? ''))
      changed = true
      // the toast is drawn on the Charts page: from another page (orders are watched while it is hidden) the fill would go unseen
      if (!this.app.visible)
        void notify(tr('Deepwater · Paper trading'), tr('Paper %1 %2 %3 at %4', tr(o.side), fmtNum(qty, 4), ticker(sym), fmtPrice(fillPx)), 'charts/charts')
    }
    if (changed) this.refresh()
  }

  /** The stop loss / take profit of an entry that filled: an OCO pair when both are set. */
  private addBracket(acctKey: string, sym: string, side: Side, qty: number, entryPx: number, sl: number, tp: number, baseId: string) {
    if (!(sl > 0) && !(tp > 0)) return
    if (!(qty > 0) || !(entryPx > 0)) return
    const exitSide = side === 'buy' ? 'sell' : 'buy', dir = side === 'buy' ? 1 : -1
    // ids and the OCO group from the entry's id: unique even when several entries fill in the same millisecond
    const oco = sl > 0 && tp > 0 ? `oco${baseId}` : null
    const acct: Account = this.app.state[acctKey]
    if (!acct) return
    if (sl > 0) acct.orders.push({ id: `${baseId}s`, symbol: sym, side: exitSide, type: 'stop', price: entryPx * (1 - (dir * sl) / 100), qty, oco, note: 'stop loss' })
    if (tp > 0) acct.orders.push({ id: `${baseId}t`, symbol: sym, side: exitSide, type: 'limit', price: entryPx * (1 + (dir * tp) / 100), qty, oco, note: 'take profit' })
    this.app.persist()
  }

  private equity() {
    const p = this.acct()
    return num(p.cash) + Object.entries(p.positions).reduce((a, [s, pos]) => a + pos.qty * (this.price(s) ?? pos.avg), 0)
  }
  private drawNumbers() {
    const el = this.el
    if (!el) return
    const p = this.acct(), eq = this.equity()
    const eqEl = el.querySelector('[data-eq]')
    if (eqEl) eqEl.innerHTML = `<div class="stat"><div class="k">${esc(tr('Equity'))}</div><div class="v">${fmtPrice(eq)}</div></div><div class="stat"><div class="k">${esc(tr('Cash'))}</div><div class="v">${fmtPrice(p.cash)}</div></div><div class="stat"><div class="k">${esc(tr('Total P&L'))}</div><div class="v ${eq >= p.initial ? 'up' : 'down'}">${fmtPrice(eq - p.initial)} (${fmtPct(((eq - p.initial) / p.initial) * 100)})</div></div>`
    const pos = el.querySelector('[data-pos]')
    if (pos) pos.innerHTML = Object.entries(p.positions).map(([s, x]) => {
      const px = this.price(s) ?? x.avg, pnl = x.qty * (px - x.avg)
      return `<tr data-s="${esc(s)}"><td><b>${esc(ticker(s))}</b></td><td>${esc(x.qty > 0 ? tr('Long') : tr('Short'))}</td><td>${fmtNum(Math.abs(x.qty), 4)}</td><td>${fmtPrice(x.avg)}</td><td>${fmtPrice(px)}</td><td class="${pnl >= 0 ? 'up' : 'down'}">${fmtPrice(pnl)} (${fmtPct(((px - x.avg) / x.avg) * 100 * Math.sign(x.qty))})</td><td><button class="btn small" data-close="${esc(s)}">${esc(trc('Close', 'close a position'))}</button></td></tr>`
    }).join('') || `<tr><td colspan="7" class="l muted">${esc(tr('No open positions.'))}</td></tr>`
  }
  private titleHtml(sym: string, px: number | null) {
    return `${esc(tr('Order ticket') + ' · ' + ticker(sym))} ${px != null ? `<span class="muted">${fmtPrice(px)}</span>` : ''}`
  }

  render(el: HTMLElement) {
    this.el = el
    const p = this.acct()
    const sym = this.app.active?.cfg.symbol || ''
    const px = this.tickerPrice(sym)
    const d = this.draft
    // a price typed for another symbol, a starting balance typed for the other account, don't carry over
    if (d.sym !== sym) { d.sym = sym; d.priceTyped = false }
    if (d.acct !== this.accountKey()) { d.acct = this.accountKey(); d.init = '' }
    const priceVal = d.priceTyped ? d.price : px != null ? String(Number(px.toPrecision(6))) : ''
    el.innerHTML = `<div class="tester" data-paper><div class="left">
      <h4 style="margin-top:0" data-title>${this.titleHtml(sym, px)}</h4>
      <div class="row-flex"><label class="field">${esc(tr('Type'))}<select data-type><option value="market">${esc(trc('Market', 'order type'))}</option><option value="limit">${esc(tr('Limit'))}</option><option value="stop">${esc(tr('Stop'))}</option></select></label><label class="field">${esc(tr('Price'))}<input data-price type="number" step="any" value="${esc(priceVal)}" style="width:110px"></label><label class="field">${esc(tr('Amount ($)'))}<input data-amt type="number" step="any" value="${esc(d.amt)}" style="width:100px"></label></div>
      <div class="row-flex" style="margin-top:6px"><label class="field">${esc(tr('Stop loss % (optional)'))}<input data-sl type="number" step="any" value="${esc(d.sl)}" style="width:90px"></label><label class="field">${esc(tr('Take profit % (optional)'))}<input data-tp type="number" step="any" value="${esc(d.tp)}" style="width:90px"></label></div>
      <div class="row-flex" style="margin-top:10px"><button class="btn primary" data-buy style="background:var(--c-up);border-color:var(--c-up)">${esc(tr('Buy'))}</button><button class="btn primary" data-sell style="background:var(--c-down);border-color:var(--c-down)">${esc(tr('Sell / short'))}</button></div>
      <h4>${esc(tr('Account'))}</h4><div class="row-flex"><label class="field">${esc(tr('Starting balance'))}<input data-init type="number" value="${esc(d.init || String(p.initial))}" style="width:110px"></label><label class="field">${esc(tr('Fee % per trade'))}<input data-fee type="number" step="any" value="${p.feePct}" style="width:80px"></label><button class="btn danger" data-reset style="align-self:end">${esc(tr('Reset account'))}</button></div>
      <p class="hint-text">${this.replayPane() ? tr("<b>Replay trading.</b> Orders fill at the replayed bars' prices in a separate practice account. Step or play the replay to fill limit and stop orders. Exit replay to go back to your live paper account.") : esc(tr('Simulated fills at the live price. No real money, no exchange connection.'))}</p>
    </div><div class="right" data-right></div></div>`
    const field = <T extends HTMLElement = HTMLInputElement>(k: string) => $<T>(`[data-${k}]`, el)
    const type = field<HTMLSelectElement>('type')
    type.value = d.type
    type.onchange = () => { d.type = type.value }
    // only the user's typing pins the price (the field follows the market until then)
    field('price').oninput = (e) => { const t = (e.target as HTMLInputElement).value; d.price = t; d.priceTyped = !!t.trim() }
    field('amt').oninput = (e) => { d.amt = (e.target as HTMLInputElement).value }
    field('sl').oninput = (e) => { d.sl = (e.target as HTMLInputElement).value }
    field('tp').oninput = (e) => { d.tp = (e.target as HTMLInputElement).value }
    field('init').oninput = (e) => { d.init = (e.target as HTMLInputElement).value }
    field('buy').onclick = () => this.place('buy')
    field('sell').onclick = () => this.place('sell')
    field('reset').onclick = async () => {
      if (!(await this.app.confirm(tr('Reset the paper account? Positions, orders and history are cleared.')))) return
      const init = inputNumber(field('init')), fee = inputNumber(field('fee'))
      const i0 = Number.isFinite(init) && init ? init : 100000
      this.app.state[this.accountKey()] = { ...freshAccount(), initial: i0, cash: i0, feePct: Number.isFinite(fee) && fee ? fee : 0 }
      this.app.persist()
      d.init = ''   // the field shows the account's balance again
      if (this.el) this.render(this.el)
    }
    field('fee').onchange = () => {
      const fee = inputNumber(field('fee'))
      this.acct().feePct = Number.isFinite(fee) && fee ? fee : 0
      this.app.persist()
    }
    this.renderRight()
  }

  /** The right column alone (stats, positions, working orders, history): rebuilt on fills, the ticket stays. */
  private renderRight() {
    const right = this.el?.querySelector<HTMLElement>('[data-right]')
    if (!right) return
    const p = this.acct()
    right.innerHTML = `<div class="stats" data-eq></div>
      <h4>${esc(tr('Positions'))}</h4><table class="t"><thead><tr><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Qty'))}</th><th>${esc(tr('Avg price'))}</th><th>${esc(tr('Last'))}</th><th>${esc(tr('P&L'))}</th><th></th></tr></thead><tbody data-pos></tbody></table>
      <h4>${esc(tr('Working orders'))}</h4><table class="t"><thead><tr><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Type'))}</th><th>${esc(tr('Price'))}</th><th>${esc(tr('Qty'))}</th><th></th></tr></thead><tbody>${p.orders.map((o: any) => {
        // a limit / stop entry that will place its stop loss / take profit when it fills is a bracket too
        const bracket = !!o.oco || num(o.sl) > 0 || num(o.tp) > 0
        return `<tr><td><b>${esc(ticker(o.symbol))}</b></td><td>${esc(tr(o.side))}</td><td>${esc(tr(o.type))}${bracket ? esc(tr(' (bracket)')) : ''}</td><td>${fmtPrice(o.price)}</td><td>${fmtNum(o.qty, 4)}</td><td><button class="btn small" data-cancel="${esc(o.id)}">${esc(tr('Cancel'))}</button></td></tr>`
      }).join('') || `<tr><td colspan="6" class="l muted">${esc(tr('None.'))}</td></tr>`}</tbody></table>
      <h4>${esc(tr('History'))}</h4><table class="t"><thead><tr><th>${esc(tr('Time'))}</th><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Qty'))}</th><th>${esc(tr('Price'))}</th><th>${esc(tr('Realised'))}</th></tr></thead><tbody>${(p.history || []).slice(0, 100).map((x: any) => `<tr><td>${localeDateTime(Number(x.time))}</td><td>${esc(ticker(x.symbol))}</td><td>${esc(tr(x.side))}</td><td>${fmtNum(x.qty, 4)}</td><td>${fmtPrice(x.price)}</td><td class="${x.realized >= 0 ? 'up' : 'down'}">${x.realized ? fmtPrice(x.realized) : ''}</td></tr>`).join('')}</tbody></table>`
    this.drawNumbers()
    right.onclick = (e) => {
      const t = e.target as HTMLElement
      const close = t.closest<HTMLElement>('[data-close]')?.dataset.close
      if (close) {
        const pos = this.acct().positions[close]
        if (!pos) return
        this.fill(close, pos.qty > 0 ? 'sell' : 'buy', Math.abs(pos.qty), this.price(close) ?? pos.avg, 'closed')
        this.acct().orders = this.acct().orders.filter((o: any) => o.symbol !== close)
        this.app.persist()
        this.refresh()
        return
      }
      const cancel = t.closest<HTMLElement>('[data-cancel]')?.dataset.cancel
      if (cancel) { this.acct().orders = this.acct().orders.filter((o: any) => String(o.id) !== cancel); this.app.persist(); this.refresh() }
    }
  }

  /** After a fill or a replayed bar: the right column again, the ticket's title and price follow, what was typed stays. */
  refresh() {
    if (!this.open()) return
    const sym = this.app.active?.cfg.symbol || ''
    if (sym !== this.draft.sym || this.draft.acct !== this.accountKey()) { this.render(this.el!); return }   // another symbol / account
    this.renderRight()
    const px = this.tickerPrice(sym)
    const title = this.el!.querySelector<HTMLElement>('[data-title]')
    if (title) title.innerHTML = this.titleHtml(sym, px)
    // the price field follows the market until the user types in it
    const price = this.el!.querySelector<HTMLInputElement>('[data-price]')
    if (price && px != null && !this.draft.priceTyped && document.activeElement !== price) price.value = String(Number(px.toPrecision(6)))
  }

  private async place(side: Side) {
    const a = this.app.active
    const sym = a?.cfg.symbol || ''
    const el = this.el
    if (!el) return
    const f = {
      type: $<HTMLSelectElement>('[data-type]', el).value,
      amt: inputNumber($('[data-amt]', el)), sl: inputNumber($('[data-sl]', el)), tp: inputNumber($('[data-tp]', el)), price: inputNumber($('[data-price]', el)),
    }
    // the chart's last close only when its bars are this symbol's: right after a switch they are still the previous
    // symbol's, and a market order filled at that price (a quote is asked instead)
    let cur = this.tickerPrice(sym)
    if (cur == null) { try { cur = (await api.quotes([sym]))[sym]?.price ?? null } catch { cur = null } }
    const amt = f.amt
    if (!cur || !Number.isFinite(cur) || !(amt > 0)) return this.app.toast(tr('Need a live price and an amount.'), 'err')
    const sl = Number.isFinite(f.sl) ? f.sl : 0, tp = Number.isFinite(f.tp) ? f.tp : 0
    const id = `o${Date.now()}`
    if (f.type === 'market') {
      const qty = amt / cur
      this.fill(sym, side, qty, cur)
      this.addBracket(this.accountKey(), sym, side, qty, cur, sl, tp, id)
    } else {
      const entry = f.price
      if (!(entry > 0)) return this.app.toast(tr('Set a price for the order.'), 'err')
      // The stop loss / take profit wait on the entry: live before it fills they closed a position not opened yet
      // (a take profit above the market sold at once and opened a short). They are placed when it fills.
      const o: any = { id, symbol: sym, side, type: f.type, price: entry, qty: amt / entry }
      if (sl > 0) o.sl = sl
      if (tp > 0) o.tp = tp
      this.acct().orders.push(o)
      this.app.toast(tr('%1 %2 order placed.', tr(f.type), tr(side)))
    }
    this.app.persist()
    this.refresh()
    void this.P.refreshQuotes()
  }

  /** Limit and stop orders in the replay account fill when a replayed bar's range reaches them. */
  private checkReplayOrders(pane: ChartPane, bar: api.Bar) {
    const p: Account | undefined = this.app.state.replayPaper
    if (!p?.orders?.length) return
    // the bars replayed are the market they were loaded for (cfg names the new one while a switch loads)
    const sym = barsSymbol(pane)
    for (const o of [...p.orders]) {
      if (o.symbol !== sym) continue
      // the loop walks a snapshot: an order an earlier fill of this bar removed (the other half of its bracket) is
      // skipped, or the stop loss and the take profit both filled on one bar
      const cur: Account = this.app.state.replayPaper
      if (!cur.orders.includes(o)) continue
      const op = num(o.price)
      let px: number | null = null
      if (o.type === 'limit' && o.side === 'buy' && bar.low <= op) px = Math.min(op, bar.open)
      if (o.type === 'limit' && o.side === 'sell' && bar.high >= op) px = Math.max(op, bar.open)
      if (o.type === 'stop' && o.side === 'buy' && bar.high >= op) px = Math.max(op, bar.open)
      if (o.type === 'stop' && o.side === 'sell' && bar.low <= op) px = Math.min(op, bar.open)
      if (px == null) continue
      cur.orders = cur.orders.filter((x: any) => x !== o && (!o.oco || x.oco !== o.oco))
      this.fill(o.symbol, o.side, num(o.qty), px, o.note || `${o.type} order`)
      this.addBracket('replayPaper', o.symbol, o.side, num(o.qty), px, num(o.sl), num(o.tp), String(o.id ?? ''))
    }
  }
  onReplayBar(pane: ChartPane, bar: api.Bar) {
    if (pane !== this.app.active || !bar) return
    this.checkReplayOrders(pane, bar)
    if (this.open() && Date.now() - this.paperRenderAt > 250) {
      this.paperRenderAt = Date.now()
      this.refresh()   // not render(): the order ticket being typed stays
    }
  }
}
