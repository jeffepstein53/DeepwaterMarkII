// Screener, Heatmap (bottom tabs, panels.js) and Seasonals, Financials (research.js). Port of quant-terminal (MIT,
// Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md) on Deepwater's theme as the Qt port has them
// (src/pages/charts/panels/bottom): heatmap tiles go from the theme's neutral to its up / down colours.
import { createChart, LineSeries, LineStyle, type IChartApi, type Time } from 'lightweight-charts'
import * as api from '../../../api/charts'
import type { App } from '../app'
import { v, MONO, SANS, withAlpha } from '../style'
import { mix } from '../../../core/theme'
import { lang } from '../../../core/i18n'
import { trc, esc, tr, tx, ticker, exchange, fmtPrice, fmtPct, fmtNum, $, $$ } from '../util'
import { ruleHtml, bindRules, readRules, compileRules, type UiRule } from './rules'

// ======================= SCREENER =======================
export class Screener {
  universe = 'crypto'
  rows: api.ScreenerRow[] = []
  sort = 'volume'
  dir = -1
  filters: Record<string, any> = {}
  scan: Record<string, api.ScanRow> | null = null
  rule: UiRule = { left: { kind: 'ind', id: 'rsi', params: { length: 14 }, output: 'value' }, op: '<', right: { kind: 'value', v: 30 } }
  tf = '1D'
  private el: HTMLElement | null = null
  constructor(private app: App) {}
  private async load() {
    const box = this.el?.querySelector<HTMLElement>('[data-table]')
    if (box) box.innerHTML = `<div class="pad hint-text">${esc(tr('Loading…'))}</div>`
    try { this.rows = await api.screener(this.universe as any); this.scan = null } catch (e: any) { this.rows = []; this.app.toast(esc(tx(e.message)), 'err') }
    if (this.el?.isConnected) this.render(this.el)
  }
  private filtered() {
    const f = this.filters, term = (f.q || '').toLowerCase()
    return this.rows.filter((r) => (!term || `${r.ticker} ${r.name}`.toLowerCase().includes(term)) &&
      (f.minPrice == null || (r.price ?? 0) >= f.minPrice) && (f.maxPrice == null || (r.price ?? 0) <= f.maxPrice) &&
      (f.minChg == null || (r.changePct ?? 0) >= f.minChg) && (f.maxChg == null || (r.changePct ?? 0) <= f.maxChg) &&
      (f.minVol == null || (r.volume ?? 0) >= f.minVol) && (f.minCap == null || (r.marketCap || 0) >= f.minCap) &&
      (!f.sector || r.sector === f.sector) && (!this.scan || this.scan[r.symbol]?.pass))
      .sort((a: any, b: any) => this.dir * (typeof a[this.sort] === 'string' ? a[this.sort].localeCompare(b[this.sort]) : (a[this.sort] || 0) - (b[this.sort] || 0)))
  }
  render(el: HTMLElement) {
    this.el = el
    const sectors = [...new Set(this.rows.map((r) => r.sector).filter(Boolean))].sort()
    const n = (k: string, label: string, w = 80) => `<label class="field">${esc(tr(label))}<input data-f="${k}" type="number" step="any" style="width:${w}px" value="${this.filters[k] ?? ''}"></label>`
    el.innerHTML = `<div class="pad"><div class="row-flex">
      <label class="field">${esc(tr('Market'))}<select data-u><option value="crypto">${esc(tr('Crypto (USDT pairs)'))}</option><option value="us">${esc(tr('US stocks'))}</option><option value="etf">${esc(tr('US ETFs'))}</option></select></label>
      <label class="field">${esc(tr('Search'))}<input data-f="q" value="${esc(this.filters.q || '')}" style="width:120px"></label>
      ${n('minPrice', 'Price from')}${n('maxPrice', 'Price to')}${n('minChg', 'Change % from', 70)}${n('maxChg', 'Change % to', 70)}${n('minVol', 'Min volume', 100)}${this.universe !== 'crypto' ? n('minCap', 'Min market cap', 110) : ''}
      ${sectors.length > 1 ? `<label class="field">${esc(tr('Sector'))}<select data-f="sector"><option value="">${esc(tr('All'))}</option>${sectors.map((s) => `<option ${s === this.filters.sector ? 'selected' : ''}>${esc(s)}</option>`).join('')}</select></label>` : ''}
      <button class="btn" data-refresh style="align-self:end">${esc(tr('Refresh'))}</button></div>
      <div class="row-flex" style="margin-top:8px"><span class="hint-text">${esc(tr('Technical filter:'))}</span><div class="rules" data-rule style="margin:0">${ruleHtml(this.rule)}</div><label class="field">${esc(trc('On', 'screener: the timeframe it scans'))}<select data-tf>${['1h', '4h', '1D', '1W'].map((t) => `<option ${t === this.tf ? 'selected' : ''}>${t}</option>`).join('')}</select></label><button class="btn primary" data-scan style="align-self:end">${esc(tr('Scan top 100'))}</button>${this.scan ? `<button class="btn" data-clear style="align-self:end">${esc(tr('Clear scan'))}</button>` : ''}</div></div>
      <div data-table></div>`
    const u = $<HTMLSelectElement>('[data-u]', el)
    u.value = this.universe
    u.onchange = () => { this.universe = u.value; this.filters = {}; this.rows = []; this.render(el); void this.load() }
    $$<HTMLInputElement>('[data-f]', el).forEach((x) => {
      x.oninput = () => { const val = x.value.trim(); const num = x.type === 'number' ? Number(val) : val; this.filters[x.dataset.f!] = val === '' || (x.type === 'number' && !Number.isFinite(num as number)) ? null : num; this.draw() }
    })
    const ruleBox = $('[data-rule]', el)
    bindRules(ruleBox)
    ruleBox.querySelector('.x')?.remove()
    $('[data-refresh]', el).onclick = () => this.load()
    const clear = el.querySelector<HTMLElement>('[data-clear]')
    if (clear) clear.onclick = () => { this.scan = null; this.render(el) }
    $('[data-scan]', el).onclick = async () => {
      const [rule] = readRules(ruleBox)
      this.rule = rule
      this.tf = $<HTMLSelectElement>('[data-tf]', el).value
      const c = compileRules({ rules: [rule] })
      const prev = this.scan
      this.scan = null
      const targets = this.filtered().sort((a, b) => (b.volume ?? 0) - (a.volume ?? 0)).slice(0, 100).map((r) => r.symbol)
      this.scan = prev
      $('[data-scan]', el).textContent = tr('Scanning %1…', targets.length)
      try {
        const res = await api.scan(targets, this.tf, c.indicators, c.rules)
        this.scan = Object.fromEntries(res.map((x) => [x.symbol, x]))
        this.app.toast(tr('%1 of %2 match.', res.filter((x) => x.pass).length, targets.length))
      } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err') }
      if (this.el === el && el.isConnected) this.render(el)
    }
    if (!this.rows.length) void this.load()
    else this.draw()
  }
  private draw() {
    const box = this.el?.querySelector<HTMLElement>('[data-table]')
    if (!box) return
    const rows = this.filtered()
    const cols: [string, string][] = [['ticker', 'Symbol'], ['name', 'Name'], ['price', 'Price'], ['changePct', 'Change %'], ['volume', this.universe === 'crypto' ? 'Volume (USDT)' : 'Volume'],
      ...(this.universe !== 'crypto' ? [['marketCap', 'Market cap'], ['sector', 'Sector']] as [string, string][] : [])]
    box.innerHTML = `<table class="t"><thead><tr>${cols.map(([k, l]) => `<th data-k="${k}" class="${k === 'name' || k === 'sector' ? 'l' : ''}">${esc(tr(l))}${this.sort === k ? (this.dir < 0 ? ' ↓' : ' ↑') : ''}</th>`).join('')}</tr></thead><tbody>${rows.slice(0, 500)
      .map((r) => `<tr data-s="${esc(r.symbol)}"><td><b>${esc(r.ticker)}</b></td><td class="l muted">${esc((r.name || '').slice(0, 40))}</td><td>${fmtPrice(r.price)}</td><td class="${(r.changePct ?? 0) >= 0 ? 'up' : 'down'}">${fmtPct(r.changePct)}</td><td>${fmtNum(r.volume, 0)}</td>${this.universe !== 'crypto' ? `<td>${fmtNum(r.marketCap, 0)}</td><td class="l muted">${esc(r.sector)}</td>` : ''}</tr>`).join('')}</tbody></table><div class="pad hint-text">${esc((rows.length === 1 ? tr('%1 match%2. ', rows.length, rows.length > 500 ? tr(' (showing 500)') : '') : tr('%1 matches%2. ', rows.length, rows.length > 500 ? tr(' (showing 500)') : '')) + tr('Click a row to open its chart.'))}${this.universe !== 'crypto' ? ` ${esc(tr('Live prices for the 200 largest companies; the rest show the last close.'))}` : ''}</div>`
    $('thead', box).onclick = (e) => {
      const k = (e.target as HTMLElement).closest<HTMLElement>('th')?.dataset.k
      if (!k) return
      this.dir = this.sort === k ? -this.dir : -1
      this.sort = k
      this.draw()
    }
    $('tbody', box).onclick = (e) => { const s = (e.target as HTMLElement).closest<HTMLElement>('tr')?.dataset.s; if (s) this.app.setSymbol(s) }
  }
}

// ======================= HEATMAP =======================
interface Tile { x: number; y: number; w: number; h: number; value: number; row?: api.ScreenerRow; name?: string }
function squarify<T extends { value: number }>(items: T[], x: number, y: number, w: number, h: number): (T & { x: number; y: number; w: number; h: number })[] {
  const out: (T & { x: number; y: number; w: number; h: number })[] = []
  let rest = items.filter((i) => i.value > 0)
  const total = rest.reduce((a, i) => a + i.value, 0)
  if (!total) return out
  const scale = (w * h) / total
  let rx = x, ry = y, rw = w, rh = h
  while (rest.length) {
    const short = Math.min(rw, rh)
    const row: T[] = []
    let best = Infinity
    for (const it of rest) {
      const test = [...row, it]
      const s = test.reduce((a, i) => a + i.value * scale, 0)
      const max = Math.max(...test.map((i) => i.value * scale)), min = Math.min(...test.map((i) => i.value * scale))
      const worst = Math.max((short * short * max) / (s * s), (s * s) / (short * short * min))
      if (worst > best) break
      best = worst
      row.push(it)
    }
    const area = row.reduce((a, i) => a + i.value * scale, 0)
    const thick = area / short
    let off = 0
    for (const it of row) {
      const len = (it.value * scale) / thick
      if (rw >= rh) out.push({ ...it, x: rx, y: ry + off, w: thick, h: len })
      else out.push({ ...it, x: rx + off, y: ry, w: len, h: thick })
      off += len
    }
    if (rw >= rh) { rx += thick; rw -= thick } else { ry += thick; rh -= thick }
    rest = rest.slice(row.length)
  }
  return out
}
export class Heatmap {
  universe = 'us'
  size = 'marketCap'
  rows: api.ScreenerRow[] | null = null
  private tiles: (Tile & { row: api.ScreenerRow })[] = []
  private canvas: HTMLCanvasElement | null = null
  private tip: HTMLElement | null = null
  private ro: ResizeObserver | null = null
  constructor(private app: App) {}
  async render(el: HTMLElement) {
    this.ro?.disconnect()
    el.innerHTML = `<div class="pad row-flex"><label class="field">${esc(tr('Market'))}<select data-u><option value="us">${esc(tr('US stocks (200 largest)'))}</option><option value="crypto">${esc(tr('Crypto (100 most traded)'))}</option></select></label><label class="field">${esc(tr('Size by'))}<select data-s><option value="marketCap">${esc(tr('Market cap'))}</option><option value="volume">${esc(tr('Volume'))}</option></select></label><span class="hint-text" style="align-self:end">${esc(tr("Colour = today's change. Click a tile to open its chart."))}</span></div><div class="heatmap-wrap" style="height:calc(100% - 64px)"><canvas></canvas></div>`
    const u = $<HTMLSelectElement>('[data-u]', el), s = $<HTMLSelectElement>('[data-s]', el)
    u.value = this.universe; s.value = this.size
    u.onchange = () => { this.universe = u.value; this.rows = null; void this.render(el) }
    s.onchange = () => { this.size = s.value; this.draw() }
    this.canvas = $<HTMLCanvasElement>('canvas', el)
    this.ro = new ResizeObserver(() => this.draw())
    this.ro.observe(this.canvas)
    this.bind()
    if (!this.rows) {
      try {
        const rows = await api.screener(this.universe as any)
        this.rows = this.universe === 'us' ? rows.filter((r) => (r.marketCap ?? 0) > 0).sort((a, b) => (b.marketCap ?? 0) - (a.marketCap ?? 0)).slice(0, 200)
          : rows.sort((a, b) => (b.volume ?? 0) - (a.volume ?? 0)).slice(0, 100)
      } catch (e: any) { this.app.toast(esc(tx(e.message)), 'err'); return }
    }
    this.draw()
  }
  private color(ch: number | null) {
    const cap = this.universe === 'us' ? 3 : 8
    const t = Math.max(-1, Math.min(1, (ch ?? 0) / cap))
    const V = v()
    return mix(mix(V.bg, V.muted, 0.42), t >= 0 ? V.up : V.down, Math.abs(t))
  }
  private val(r: api.ScreenerRow) {
    const x = this.size === 'volume' ? (r.volume ?? 0) * (this.universe === 'us' ? (r.price ?? 0) : 1) : r.marketCap || r.volume || 0
    return Number.isFinite(x) ? Math.max(1, x) : NaN
  }
  draw() {
    const c = this.canvas
    if (!c || !this.rows || !c.isConnected) return
    const dpr = window.devicePixelRatio || 1, W = c.clientWidth, H = c.clientHeight
    if (!W || !H) return
    c.width = W * dpr; c.height = H * dpr
    const ctx = c.getContext('2d')!
    ctx.scale(dpr, dpr)
    ctx.clearRect(0, 0, W, H)
    const V = v()
    let tiles: (Tile & { row: api.ScreenerRow })[] = []
    if (this.universe === 'us') {
      const bySector: Record<string, api.ScreenerRow[]> = {}
      for (const r of this.rows) (bySector[r.sector || 'Other'] ||= []).push(r)
      const groups = Object.entries(bySector).map(([name, rs]) => ({ name, value: rs.reduce((a, r) => a + this.val(r), 0), rs })).sort((a, b) => b.value - a.value)
      for (const g of squarify(groups, 0, 0, W, H)) {
        const inner = squarify(g.rs.map((r) => ({ row: r, value: this.val(r) })).sort((a, b) => b.value - a.value), g.x + 1, g.y + 14, g.w - 2, g.h - 15)
        tiles.push(...inner)
        ctx.fillStyle = V.panel; ctx.fillRect(g.x, g.y, g.w, g.h)
        ctx.fillStyle = V.muted; ctx.font = `600 10px ${SANS}`; ctx.textBaseline = 'top'
        if (g.w > 50) ctx.fillText(g.name.toUpperCase().slice(0, Math.floor(g.w / 7)), g.x + 4, g.y + 2)
      }
    } else tiles = squarify(this.rows.map((r) => ({ row: r, value: this.val(r) })).sort((a, b) => b.value - a.value), 0, 0, W, H)
    for (const t of tiles) {
      ctx.fillStyle = this.color(t.row.changePct)
      ctx.fillRect(t.x + 0.5, t.y + 0.5, t.w - 1, t.h - 1)
      if (t.w > 34 && t.h > 22) {
        const fs = Math.max(10, Math.min(22, Math.sqrt(t.w * t.h) / 5))
        ctx.fillStyle = '#fff'; ctx.textAlign = 'center'; ctx.textBaseline = 'middle'
        ctx.font = `600 ${Math.round(fs)}px ${SANS}`
        ctx.fillText(t.row.ticker.replace(/USDT$/, ''), t.x + t.w / 2, t.y + t.h / 2 - (t.h > 40 ? fs * 0.45 : 0))
        if (t.h > 40) { ctx.font = `${Math.round(fs * 0.75)}px ${SANS}`; ctx.fillText(fmtPct(t.row.changePct), t.x + t.w / 2, t.y + t.h / 2 + fs * 0.6) }
        ctx.textAlign = 'left'
      }
    }
    this.tiles = tiles
  }
  private bind() {
    const c = this.canvas!
    const at = (e: MouseEvent) => { const r = c.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top; return this.tiles.find((q) => x >= q.x && x <= q.x + q.w && y >= q.y && y <= q.y + q.h) }
    c.onmousemove = (e) => {
      const t = at(e)
      if (!t) { this.tip?.remove(); this.tip = null; return }
      if (!this.tip) { this.tip = document.createElement('div'); this.tip.className = 'cht-tip'; this.app.root.appendChild(this.tip) }
      const r = t.row
      this.tip.innerHTML = `<b>${esc(r.ticker)}</b> ${esc(r.name || '')}<br>${fmtPrice(r.price)} <span class="${(r.changePct ?? 0) >= 0 ? 'up' : 'down'}">${fmtPct(r.changePct)}</span>${r.marketCap ? `<br>${esc(tr('Market cap') + ' ' + fmtNum(r.marketCap))}` : ''}`
      this.tip.style.left = `${e.clientX + 14}px`; this.tip.style.top = `${e.clientY + 14}px`
    }
    c.onmouseleave = () => { this.tip?.remove(); this.tip = null }
    c.onclick = (e) => { const t = at(e); if (t) this.app.setSymbol(t.row.symbol) }
  }
  destroy() { this.ro?.disconnect(); this.tip?.remove() }
}

// ======================= SEASONALS (research.js) =======================
const PALETTE = ['#2962ff', '#ff9800', '#e91e63', '#00bcd4', '#8bc34a', '#9c27b0', '#795548', '#607d8b', '#cddc39', '#3f51b5']
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
export class Seasonals {
  years = 6
  private chart: IChartApi | null = null
  private seq = 0
  constructor(private app: App) {}
  async render(el: HTMLElement) {
    const my = ++this.seq
    const sym = this.app.active?.cfg.symbol || ''
    el.innerHTML = `<div class="seas"><div class="seas-left"><div class="row-flex pad" style="padding-bottom:4px"><b>${esc(ticker(sym) + ' ' + tr('by calendar year'))}</b><label class="field" style="flex-direction:row;align-items:center;gap:6px">${esc(tr('Years'))}<select data-years>${[3, 6, 10, 20].map((n) => `<option ${n === this.years ? 'selected' : ''}>${n}</option>`).join('')}</select></label><span class="hint-text" data-note>${esc(tr('Loading daily history…'))}</span></div><div class="seas-chart" data-chart></div><div class="seas-legend" data-legend></div></div><div class="seas-right" data-table></div></div>`
    $<HTMLSelectElement>('[data-years]', el).onchange = (e) => { this.years = Number((e.target as HTMLSelectElement).value); void this.render(el) }
    let s: api.Seasonals
    try { s = await api.seasonals({ symbol: sym, tf: '1D', limit: 8000 }) } catch (e: any) { if (my === this.seq) $('[data-note]', el).textContent = tx(e.message); return }
    if (my !== this.seq || this.app.active?.cfg.symbol !== sym || !el.isConnected) return
    $('[data-note]', el).textContent = tr('%1 years of daily bars · average of %2 complete years', s.years.length, s.completeYears)
    this.chart?.remove()
    const box = $('[data-chart]', el)
    const T0 = Date.UTC(2000, 0, 1) / 1000
    // "Mar 14", in French "14 mars" (the Qt port's md())
    const md = (t: number) => new Date(t * 1000).toLocaleDateString(lang() === 'fr' ? 'fr-FR' : 'en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })
    const V = v()
    this.chart = createChart(box, {
      autoSize: true,
      layout: { background: { color: V.bg }, textColor: V.text, fontSize: 10, fontFamily: MONO, attributionLogo: false },
      grid: { vertLines: { color: V.grid }, horzLines: { color: V.grid } },
      rightPriceScale: { borderColor: V.border },
      timeScale: { borderColor: V.border, tickMarkFormatter: (t: Time) => md(t as number) },
      localization: { timeFormatter: (t: Time) => md(t as number), priceFormatter: (p: number) => `${p >= 0 ? '+' : ''}${p.toFixed(1)}%` },
    })
    const recent = s.years.slice(-this.years)
    const legend: string[] = []
    recent.forEach((y, k) => {
      const current = y.year === new Date().getUTCFullYear()
      const color = current ? V.text : PALETTE[k % PALETTE.length]
      const line = this.chart!.addSeries(LineSeries, { color, lineWidth: current ? 3 : 1, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false })
      const seen = new Set<number>()
      line.setData(y.points.filter((p) => p.pct != null && !seen.has(p.doy) && seen.add(p.doy)).map((p) => ({ time: (T0 + (p.doy - 1) * 86400) as Time, value: p.pct! })))
      legend.push(`<span><i style="background:${color}"></i>${y.year} <b class="${(y.total ?? 0) >= 0 ? 'up' : 'down'}">${fmtPct(y.total)}</b></span>`)
    })
    if (s.average.length) {
      const avg = this.chart.addSeries(LineSeries, { color: '#9598a1', lineWidth: 2, lineStyle: LineStyle.Dashed, priceLineVisible: false, lastValueVisible: false })
      avg.setData(s.average.filter((p) => p.pct != null).map((p) => ({ time: (T0 + (p.doy - 1) * 86400) as Time, value: p.pct! })))
      legend.push(`<span><i style="background:#9598a1"></i>${esc(tr('Average of %1 years', s.completeYears))}</span>`)
    }
    this.chart.timeScale().fitContent()
    $('[data-legend]', el).innerHTML = legend.join('')
    const cell = (val: number | null | undefined) => {
      if (val == null) return '<td class="muted">·</td>'
      const a = Math.min(1, Math.abs(val) / 15)
      const bg = val >= 0 ? withAlpha(V.up, 0.12 + a * 0.55) : withAlpha(V.down, 0.12 + a * 0.55)
      return `<td style="background:${bg}">${val >= 0 ? '+' : ''}${val.toFixed(1)}</td>`
    }
    $('[data-table]', el).innerHTML = `<table class="t seas-table"><thead><tr><th>${esc(tr('Year'))}</th>${MONTHS.map((m) => `<th>${esc(tr(m))}</th>`).join('')}<th>${esc(tr('Year'))}</th></tr></thead><tbody>
      ${[...s.monthly].reverse().map((r) => `<tr><td class="l"><b>${r.year}</b></td>${r.months.map(cell).join('')}${cell(r.total)}</tr>`).join('')}
      <tr class="seas-sum"><td class="l">${esc(tr('Average'))}</td>${s.monthAvg.map((m) => cell(m?.avg ?? null)).join('')}<td></td></tr>
      <tr class="seas-sum"><td class="l">${esc(tr('% of years up'))}</td>${s.monthAvg.map((m) => `<td>${m ? `${Math.round(m.upPct ?? 0)}%` : '·'}</td>`).join('')}<td></td></tr>
    </tbody></table><p class="hint-text pad">${esc(tr("Monthly moves in %. Past seasonality doesn't make next year's move."))}</p>`
  }
  destroy() { this.chart?.remove(); this.chart = null }
}

// ======================= FINANCIALS (research.js) =======================
export class Financials {
  freq: 'annual' | 'quarterly' = 'annual'
  tab = 'income'
  private seq = 0
  constructor(private app: App) {}
  async render(el: HTMLElement) {
    const my = ++this.seq
    const sym = this.app.active?.cfg.symbol || ''
    if (exchange(sym) !== 'US') {
      el.innerHTML = `<div class="pad hint-text">${esc(tr('Company financials are for US-listed stocks. Open one (AAPL, NVDA, JPM…) to see its income statement, balance sheet, cash flow and key stats.'))}</div>`
      return
    }
    el.innerHTML = `<div class="pad hint-text">${esc(tr('Loading financials…'))}</div>`
    let f: api.Financials
    try { f = await api.financials(sym, this.freq) } catch (e: any) { if (my === this.seq) el.innerHTML = `<div class="pad hint-text">${esc(tx(e.message))}</div>`; return }
    if (my !== this.seq || this.app.active?.cfg.symbol !== sym || !el.isConnected) return
    const tables: Record<string, [string, api.FinTable | null]> = { income: ['Income statement', f.income], balance: ['Balance sheet', f.balance], cashflow: ['Cash flow', f.cashflow], ratios: ['Ratios', f.ratios] }
    const t = tables[this.tab][1]
    const find = (re: RegExp) => f.income?.rows.find((r) => re.test(r.label || ''))
    const rev = find(/^total revenue/i), ni = find(/^net income$/i) || find(/net income/i)
    const toNum = (x: any) => { const str = String(x ?? '').trim(), n = parseFloat(str.replace(/[$,()]/g, '')); return Number.isFinite(n) ? (str.startsWith('(') ? -Math.abs(n) : n) : null }
    let bars = ''
    if (rev && f.income) {
      const periods = f.income.periods.map((p, k) => ({ p, r: toNum(rev.values[k]), n: ni ? toNum(ni.values[k]) : null })).reverse()
      const max = Math.max(...periods.map((x) => Math.abs(x.r || 0)), 1)
      const money = (x: number | null) => (x == null ? '—' : `$${(x / 1e6).toFixed(1)}B`)
      bars = `<div class="fin-bars">${periods.map((x) => `<div class="fin-col"><div class="fin-stack"><div class="fin-bar rev" style="height:${(Math.abs(x.r || 0) / max) * 100}%" title="${esc(tr('Revenue %1', money(x.r)))}"></div><div class="fin-bar ni ${(x.n ?? 0) < 0 ? 'neg' : ''}" style="height:${(Math.abs(x.n || 0) / max) * 100}%" title="${esc(tr('Net income %1', money(x.n)))}"></div></div><div class="sub">${esc(x.p)}</div><div class="sub">${money(x.r)} · ${money(x.n)}</div></div>`).join('')}</div><div class="hint-text">${esc(tr('Blue: revenue. Green: net income.'))}</div>`
    }
    el.innerHTML = `<div class="tester"><div class="left">
        <h4 style="margin-top:0">${esc(ticker(sym) + ' ' + tr('key stats'))}</h4>
        <div class="fin-stats">${f.stats.map((x) => `<div><span class="muted">${esc(tx(x.label))}</span><b>${esc(x.value)}</b></div>`).join('')}</div>
        ${f.nextEarnings ? `<p class="hint-text">${esc(tx(f.nextEarnings))}</p>` : ''}
        ${bars}
      </div><div class="right">
        <div class="row-flex">${Object.entries(tables).map(([k, [label, tb]]) => `<button class="btn small ${k === this.tab ? 'primary' : ''}" data-tab="${k}" ${tb ? '' : 'disabled'}>${esc(tr(label))}</button>`).join('')}<span class="spacer"></span><select class="in" data-freq><option value="annual">${esc(tr('Annual'))}</option><option value="quarterly">${esc(tr('Quarterly'))}</option></select></div>
        ${t ? `<table class="t"><thead><tr><th class="l"></th>${t.periods.map((p) => `<th>${esc(p)}</th>`).join('')}</tr></thead><tbody>${t.rows.map((r) => `<tr><td class="l">${esc(tx(r.label || ''))}</td>${r.values.map((x) => `<td>${esc(x)}</td>`).join('')}</tr>`).join('')}</tbody></table>` : `<p class="hint-text">${esc(tr('Not available for this company.'))}</p>`}
        <p class="hint-text">${esc(tx(f.note))} ${esc(tr('Source: Nasdaq.'))}</p>
      </div></div>`
    const fr = $<HTMLSelectElement>('[data-freq]', el)
    fr.value = this.freq
    fr.onchange = () => { this.freq = fr.value as any; void this.render(el) }
    $$<HTMLElement>('[data-tab]', el).forEach((b) => { b.onclick = () => { this.tab = b.dataset.tab!; void this.render(el) } })
  }
}
