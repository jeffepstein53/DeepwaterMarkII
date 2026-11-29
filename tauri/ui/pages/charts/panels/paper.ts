// Paper trading (bottom tab). Port of quant-terminal public/js/panels.js (MIT, Copyright (c) 2026 Lewis Jackson —
// docs/charts/NOTICE.md). While the active chart is in bar replay, paper trading uses a separate practice account that
// fills at the replayed bar's prices, so replay trades never mix with the live paper account. The account lives in
// state.json (paper, replayPaper) like the Qt and JS apps.
import * as api from '../../../api/charts'
import type { App } from '../app'
import type { ChartPane } from '../pane'
import type { Panels } from './index'
import { trc, esc, tr, ticker, fmtPrice, fmtPct, fmtNum, $, localeDateTime } from '../util'

const freshAccount = () => ({ initial: 100000, cash: 100000, feePct: 0.05, positions: {} as Record<string, { qty: number; avg: number }>, orders: [] as any[], history: [] as any[] })

export class Paper {
  private el: HTMLElement | null = null
  constructor(private app: App, private P: Panels) {
    app.priceListeners.add((sym, px) => {
      this.checkOrders(sym, px)
      if (this.el?.isConnected && this.app.state.paper?.positions?.[sym]) this.drawNumbers()
    })
  }
  private replayPane(): ChartPane | null { return this.app.active?.replay ? this.app.active : null }
  private live() { return (this.app.state.paper ||= freshAccount()) }
  private acct() { return this.replayPane() ? (this.app.state.replayPaper ||= freshAccount()) : this.live() }
  private price(s: string): number | null | undefined {
    const rp = this.replayPane()
    if (rp && s === rp.cfg.symbol) return rp.bars[rp.replay!.index]?.close
    return rp ? null : this.app.prices[s]
  }
  private fill(sym: string, side: 'buy' | 'sell', qty: number, px: number, note = '', acct: any = null) {
    const p = acct || this.acct()
    const rp = acct ? null : this.replayPane()
    const signed = side === 'buy' ? qty : -qty
    const pos = p.positions[sym] || { qty: 0, avg: 0 }
    const fee = Math.abs(qty * px) * (p.feePct / 100)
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
    p.cash -= signed * px + fee
    p.history.unshift({ time: rp ? rp.bars[rp.replay!.index].time * 1000 : Date.now(), symbol: sym, side, qty, price: px, fee, realized: realized - fee, note })
    p.history = p.history.slice(0, 500)
    this.app.persist()
    this.app.toast(tr('Paper %1 %2 %3 at %4', tr(side), fmtNum(qty, 4), esc(ticker(sym)), fmtPrice(px)))
  }
  private checkOrders(sym: string, px: number) {
    const p = this.app.state.paper
    if (!p?.orders?.length) return
    let changed = false
    for (const o of [...p.orders]) {
      if (o.symbol !== sym) continue
      const hit = o.type === 'limit' ? (o.side === 'buy' ? px <= o.price : px >= o.price) : o.side === 'buy' ? px >= o.price : px <= o.price
      if (!hit) continue
      p.orders = p.orders.filter((x: any) => x !== o && (!o.oco || x.oco !== o.oco))
      this.fill(sym, o.side, o.qty, o.type === 'limit' ? o.price : px, o.note || `${o.type} order`, p)
      changed = true
    }
    if (changed && this.el?.isConnected) this.render(this.el)
  }
  private equity() {
    const p = this.acct()
    return p.cash + Object.entries(p.positions).reduce((a, [s, pos]: [string, any]) => a + pos.qty * (this.price(s) ?? pos.avg), 0)
  }
  private drawNumbers() {
    const el = this.el
    if (!el) return
    const p = this.acct(), eq = this.equity()
    const eqEl = el.querySelector('[data-eq]')
    if (eqEl) eqEl.innerHTML = `<div class="stat"><div class="k">${esc(tr('Equity'))}</div><div class="v">${fmtPrice(eq)}</div></div><div class="stat"><div class="k">${esc(tr('Cash'))}</div><div class="v">${fmtPrice(p.cash)}</div></div><div class="stat"><div class="k">${esc(tr('Total P&L'))}</div><div class="v ${eq >= p.initial ? 'up' : 'down'}">${fmtPrice(eq - p.initial)} (${fmtPct(((eq - p.initial) / p.initial) * 100)})</div></div>`
    const pos = el.querySelector('[data-pos]')
    if (pos) pos.innerHTML = Object.entries(p.positions).map(([s, x]: [string, any]) => {
      const px = this.price(s) ?? x.avg, pnl = x.qty * (px - x.avg)
      return `<tr data-s="${esc(s)}"><td><b>${esc(ticker(s))}</b></td><td>${esc(x.qty > 0 ? tr('Long') : tr('Short'))}</td><td>${fmtNum(Math.abs(x.qty), 4)}</td><td>${fmtPrice(x.avg)}</td><td>${fmtPrice(px)}</td><td class="${pnl >= 0 ? 'up' : 'down'}">${fmtPrice(pnl)} (${fmtPct(((px - x.avg) / x.avg) * 100 * Math.sign(x.qty))})</td><td><button class="btn small" data-close="${esc(s)}">${esc(trc('Close', 'close a position'))}</button></td></tr>`
    }).join('') || `<tr><td colspan="7" class="l muted">${esc(tr('No open positions.'))}</td></tr>`
  }
  render(el: HTMLElement) {
    this.el = el
    const p = this.acct()
    const sym = this.app.active?.cfg.symbol || ''
    const px = this.price(sym) ?? this.app.active?.bars.at(-1)?.close
    el.innerHTML = `<div class="tester"><div class="left">
      <h4 style="margin-top:0">${esc(tr('Order ticket') + ' · ' + ticker(sym))} ${px ? `<span class="muted">${fmtPrice(px)}</span>` : ''}</h4>
      <div class="row-flex"><label class="field">${esc(tr('Type'))}<select data-type><option value="market">${esc(trc('Market', 'order type'))}</option><option value="limit">${esc(tr('Limit'))}</option><option value="stop">${esc(tr('Stop'))}</option></select></label><label class="field">${esc(tr('Price'))}<input data-price type="number" step="any" value="${px ? Number(px.toPrecision(6)) : ''}" style="width:110px"></label><label class="field">${esc(tr('Amount ($)'))}<input data-amt type="number" step="any" value="1000" style="width:100px"></label></div>
      <div class="row-flex" style="margin-top:6px"><label class="field">${esc(tr('Stop loss % (optional)'))}<input data-sl type="number" step="any" style="width:90px"></label><label class="field">${esc(tr('Take profit % (optional)'))}<input data-tp type="number" step="any" style="width:90px"></label></div>
      <div class="row-flex" style="margin-top:10px"><button class="btn primary" data-buy style="background:var(--c-up);border-color:var(--c-up)">${esc(tr('Buy'))}</button><button class="btn primary" data-sell style="background:var(--c-down);border-color:var(--c-down)">${esc(tr('Sell / short'))}</button></div>
      <h4>${esc(tr('Account'))}</h4><div class="row-flex"><label class="field">${esc(tr('Starting balance'))}<input data-init type="number" value="${p.initial}" style="width:110px"></label><label class="field">${esc(tr('Fee % per trade'))}<input data-fee type="number" step="any" value="${p.feePct}" style="width:80px"></label><button class="btn danger" data-reset style="align-self:end">${esc(tr('Reset account'))}</button></div>
      <p class="hint-text">${this.replayPane() ? tr("<b>Replay trading.</b> Orders fill at the replayed bars' prices in a separate practice account. Step or play the replay to fill limit and stop orders. Exit replay to go back to your live paper account.") : esc(tr('Simulated fills at the live price. No real money, no exchange connection.'))}</p>
    </div><div class="right"><div class="stats" data-eq></div>
      <h4>${esc(tr('Positions'))}</h4><table class="t"><thead><tr><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Qty'))}</th><th>${esc(tr('Avg price'))}</th><th>${esc(tr('Last'))}</th><th>${esc(tr('P&L'))}</th><th></th></tr></thead><tbody data-pos></tbody></table>
      <h4>${esc(tr('Working orders'))}</h4><table class="t"><thead><tr><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Type'))}</th><th>${esc(tr('Price'))}</th><th>${esc(tr('Qty'))}</th><th></th></tr></thead><tbody>${p.orders.map((o: any) => `<tr><td><b>${esc(ticker(o.symbol))}</b></td><td>${esc(tr(o.side))}</td><td>${esc(tr(o.type))}${o.oco ? esc(tr(' (bracket)')) : ''}</td><td>${fmtPrice(o.price)}</td><td>${fmtNum(o.qty, 4)}</td><td><button class="btn small" data-cancel="${esc(o.id)}">${esc(tr('Cancel'))}</button></td></tr>`).join('') || `<tr><td colspan="6" class="l muted">${esc(tr('None.'))}</td></tr>`}</tbody></table>
      <h4>${esc(tr('History'))}</h4><table class="t"><thead><tr><th>${esc(tr('Time'))}</th><th>${esc(tr('Symbol'))}</th><th>${esc(tr('Side'))}</th><th>${esc(tr('Qty'))}</th><th>${esc(tr('Price'))}</th><th>${esc(tr('Realised'))}</th></tr></thead><tbody>${p.history.slice(0, 100).map((x: any) => `<tr><td>${localeDateTime(Number(x.time))}</td><td>${esc(ticker(x.symbol))}</td><td>${esc(tr(x.side))}</td><td>${fmtNum(x.qty, 4)}</td><td>${fmtPrice(x.price)}</td><td class="${x.realized >= 0 ? 'up' : 'down'}">${x.realized ? fmtPrice(x.realized) : ''}</td></tr>`).join('')}</tbody></table>
    </div></div>`
    this.drawNumbers()
    const val = (k: string) => $<HTMLInputElement>(`[data-${k}]`, el).value
    const place = async (side: 'buy' | 'sell') => {
      const type = val('type'), amt = Number(val('amt'))
      let cur = this.price(sym) ?? this.app.active?.bars.at(-1)?.close
      if (!cur) { try { cur = (await api.quotes([sym]))[sym]?.price ?? undefined } catch { /* none */ } }
      if (!cur || !(amt > 0)) return this.app.toast(tr('Need a live price and an amount.'), 'err')
      const qty = amt / cur
      const sl = Number(val('sl')), tp = Number(val('tp'))
      const entry = type === 'market' ? cur : Number(val('price'))
      const exitSide = side === 'buy' ? 'sell' : 'buy', dir = side === 'buy' ? 1 : -1
      const addBracket = () => {
        const oco = sl > 0 && tp > 0 ? `oco${Date.now()}` : null
        if (sl > 0) this.acct().orders.push({ id: `o${Date.now()}s`, symbol: sym, side: exitSide, type: 'stop', price: entry * (1 - (dir * sl) / 100), qty, oco, note: 'stop loss' })
        if (tp > 0) this.acct().orders.push({ id: `o${Date.now()}t`, symbol: sym, side: exitSide, type: 'limit', price: entry * (1 + (dir * tp) / 100), qty, oco, note: 'take profit' })
      }
      if (type === 'market') { this.fill(sym, side, qty, cur); addBracket() }
      else {
        if (!(entry > 0)) return this.app.toast(tr('Set a price for the order.'), 'err')
        this.acct().orders.push({ id: `o${Date.now()}`, symbol: sym, side, type, price: entry, qty: amt / entry })
        addBracket()
        this.app.toast(tr('%1 %2 order placed.', tr(type), tr(side)))
      }
      this.app.persist()
      this.render(el)
      void this.P.refreshQuotes()
    }
    $('[data-buy]', el).onclick = () => place('buy')
    $('[data-sell]', el).onclick = () => place('sell')
    $('[data-reset]', el).onclick = async () => {
      if (!(await this.app.confirm(tr('Reset the paper account? Positions, orders and history are cleared.')))) return
      const init = Number(val('init')) || 100000
      this.app.state[this.replayPane() ? 'replayPaper' : 'paper'] = { initial: init, cash: init, feePct: Number(val('fee')) || 0, positions: {}, orders: [], history: [] }
      this.app.persist()
      this.render(el)
    }
    $<HTMLInputElement>('[data-fee]', el).onchange = (e) => { this.acct().feePct = Number((e.target as HTMLInputElement).value) || 0; this.app.persist() }
    el.onclick = (e) => {
      const t = e.target as HTMLElement
      const close = t.closest<HTMLElement>('[data-close]')?.dataset.close
      if (close) {
        const pos = this.acct().positions[close]
        if (pos) {
          this.fill(close, pos.qty > 0 ? 'sell' : 'buy', Math.abs(pos.qty), this.price(close) ?? pos.avg, 'closed')
          this.acct().orders = this.acct().orders.filter((o: any) => o.symbol !== close)
          this.app.persist()
          this.render(el)
        }
      }
      const cancel = t.closest<HTMLElement>('[data-cancel]')?.dataset.cancel
      if (cancel) { this.acct().orders = this.acct().orders.filter((o: any) => o.id !== cancel); this.app.persist(); this.render(el) }
    }
  }
  /** Limit and stop orders in the replay account fill when a replayed bar's range reaches them. */
  private paperRenderAt = 0
  onReplayBar(pane: ChartPane, bar: api.Bar, visibleBody: HTMLElement | null) {
    if (pane !== this.app.active || !bar) return
    const p = this.app.state.replayPaper
    if (p?.orders?.length) {
      for (const o of [...p.orders]) {
        if (o.symbol !== pane.cfg.symbol) continue
        let px: number | null = null
        if (o.type === 'limit' && o.side === 'buy' && bar.low <= o.price) px = Math.min(o.price, bar.open)
        if (o.type === 'limit' && o.side === 'sell' && bar.high >= o.price) px = Math.max(o.price, bar.open)
        if (o.type === 'stop' && o.side === 'buy' && bar.high >= o.price) px = Math.max(o.price, bar.open)
        if (o.type === 'stop' && o.side === 'sell' && bar.low <= o.price) px = Math.min(o.price, bar.open)
        if (px == null) continue
        p.orders = p.orders.filter((x: any) => x !== o && (!o.oco || x.oco !== o.oco))
        this.fill(o.symbol, o.side, o.qty, px, o.note || `${o.type} order`)
      }
    }
    if (visibleBody && Date.now() - this.paperRenderAt > 250) { this.paperRenderAt = Date.now(); this.render(visibleBody) }
  }
}
