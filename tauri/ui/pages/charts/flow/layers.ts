// Order flow of one chart pane (the Qt port's src/pages/charts/flow and ChartPane's syncFootprint / syncBigTrades /
// syncHeatmap / syncLiqMap / SMC): the footprint chart type, Big Trades bubbles and the order book / liquidation /
// liquidity layers. Trades, depth and futures statistics stream in dw-charts (one stream per market however many charts);
// the layers ask for what is on screen and draw it as Lightweight Charts series primitives.
// Hidden pages pause: 30 s after the page is hidden the streams this pane holds are released (a Big Trades with an alert
// and a recording heatmap stay), and showing it again rebuilds them.
import type { MouseEventParams, Time } from 'lightweight-charts'
import * as api from '../../../api/charts'
import type { Bar, IndicatorDef, IndResult } from '../../../api/charts'
import { on } from '../../../core/ipc'
import type { ChartPane, IndCfg } from '../pane'
import { tr, fmtPrice, fmtNum, ticker, esc } from '../util'
import { FootprintLayer, cellVolume } from './footprint'
import { BigTradesLayer } from './bigtrades'
import { HeatmapLayer } from './heatmap'
import { LiqMapLayer } from './liqmap'
import { SmcLayer } from './smc'

const PAUSE_MS = 30000
// each layer holds its stream under its own id: the old layer's close and the new one's open (a market switch) go out
// as concurrent RPCs, and under one shared id a close landing last would drop the new layer's stream
let holdSeq = 0
const holdId = (base: string) => `${base}#${++holdSeq}`

export class FlowLayers {
  fp: FootprintLayer | null = null
  bt = new Map<string, BigTradesLayer>()
  heat = new Map<string, HeatmapLayer>()
  liq = new Map<string, LiqMapLayer>()
  smc = new Map<string, SmcLayer>()
  private seen = new Set<string>()
  private paused = false
  private pauseTimer = 0
  private offFlow: (() => void) | null = null
  private offAlert: (() => void) | null = null
  private lastNote = ''
  private tip: HTMLElement | null = null
  constructor(private pane: ChartPane) {
    this.offFlow = on<api.FlowEvent>('charts.flow', (e) => {
      if (e.symbol !== this.pane.cfg.symbol) return
      this.fp?.onFlow()
      for (const l of this.bt.values()) l.onFlow()
    })
    this.offAlert = on<{ symbol: string; bubble: api.Bubble }>('charts.flow.bigTradeAlert', (e) => {
      if (e.symbol !== this.pane.cfg.symbol) return
      for (const l of this.bt.values()) l.onAlert(e.bubble)
    })
  }
  /** The chart's market streams Binance trades: its own candles, on a price scale (not in compare mode). */
  binance() {
    const p = this.pane
    return (p.provider === 'Binance' || p.provider === 'Binance futures') && !p.cfg.compare.length && p.cfg.symbol.startsWith('BINANCE:')
  }
  attachMain() {
    const main = this.pane.main
    if (!main) return
    if (this.fp) try { main.attachPrimitive(this.fp) } catch { /* attached */ }
    for (const m of [this.bt, this.heat, this.liq, this.smc] as Map<string, any>[])
      for (const [uid, l] of m) if (!this.hiddenKept.has(uid)) try { main.attachPrimitive(l) } catch { /* attached */ }
  }
  detachMain() {
    const main = this.pane.main
    if (!main) return
    for (const l of [this.fp, ...this.bt.values(), ...this.heat.values(), ...this.liq.values(), ...this.smc.values()]) if (l) try { main.detachPrimitive(l) } catch { /* gone */ }
  }
  onLoad() { this.syncFootprint() }
  onRender() { this.syncFootprint() }
  onLive() {}
  private syncFootprint() {
    const want = this.pane.cfg.type === 'footprint' && this.binance() && !this.paused
    if (!want) {
      if (this.fp) { try { this.pane.main.detachPrimitive(this.fp) } catch { /* gone */ } this.fp.destroy(); this.fp = null }
      return
    }
    if (this.fp && (this.fp.symbol !== this.pane.cfg.symbol || this.fp.tf !== this.pane.cfg.tf)) { try { this.pane.main.detachPrimitive(this.fp) } catch { /* gone */ } this.fp.destroy(); this.fp = null }
    if (!this.fp) { this.fp = new FootprintLayer(this.pane, holdId(`${this.pane.id}:fp`)); this.pane.main.attachPrimitive(this.fp) }
    this.fp.setSettings(this.pane.cfg.footprint || {})
    this.fp.request()
  }
  footprintBars(raw: Bar[]): Bar[] { return this.fp ? this.fp.mapBars(raw) : raw }
  footprintTick(): number | null { return this.fp?.tick ?? null }
  /** The footprint's candles changed (history arrived): the main series takes their trade-made OHLC, the view stays. */
  refreshBars() {
    const p = this.pane
    if (p.cfg.type !== 'footprint' || !this.fp) return
    p.refreshShown(this.fp.mapBars(p.replay ? p.bars.slice(0, p.replay.index + 1) : p.bars))
    const note = this.notes().join('|')
    if (note !== this.lastNote) { this.lastNote = note; p.updateLegend() }
  }

  // ---------- indicator layers (built per render from compute's parameters) ----------
  private used = new Set<string>()
  /** indicators hidden with the eye: their models stay while the chart's market is the one they read (Qt hiddenKept) */
  private hiddenKept = new Set<string>()
  beginIndicators() { this.used.clear(); this.hiddenKept.clear() }
  hiddenIndicator(ind: IndCfg) { this.hiddenKept.add(ind.uid) }
  indicator(ind: IndCfg, def: IndicatorDef, res: IndResult) {
    const main = this.pane.main
    if (res.bigTrades) {
      if (!this.binance()) { res.error = 'Big Trades need Binance trades (spot or USD-M perpetual)'; return }
      const alerting = ['Visual', 'Sound', 'Sound and visual'].includes(res.bigTrades.alert)
      if (this.paused && !alerting) return
      let l = this.bt.get(ind.uid)
      if (l && l.symbol !== this.pane.cfg.symbol) { try { main.detachPrimitive(l) } catch { /* gone */ } l.destroy(); this.bt.delete(ind.uid); l = undefined }
      if (!l) { l = new BigTradesLayer(this.pane, holdId(`${this.pane.id}:bt:${ind.uid}`)); this.bt.set(ind.uid, l) }
      try { main.attachPrimitive(l) } catch { /* attached */ }
      l.setInputs(res.bigTrades, { buy: ind.colors?.buy || def.outputs.find((o) => o.key === 'buy')?.color, sell: ind.colors?.sell || def.outputs.find((o) => o.key === 'sell')?.color })
      this.used.add(ind.uid)
    }
    if (res.heatmap) {
      let l = this.heat.get(ind.uid)
      const symbol = HeatmapLayer.bookSymbol(this.pane.cfg.symbol, res.heatmap.book)
      if (!symbol) { res.error = 'The heatmap needs a Binance order book (spot or USD-M perpetual)'; return }
      const recording = res.heatmap.record === 'On'
      if (this.paused && !recording) return
      if (l && l.symbol !== symbol) { try { main.detachPrimitive(l) } catch { /* gone */ } l.destroy(); this.heat.delete(ind.uid); l = undefined }
      if (!l) { l = new HeatmapLayer(this.pane, holdId(`${this.pane.id}:hm:${ind.uid}`), symbol); this.heat.set(ind.uid, l) }
      try { main.attachPrimitive(l) } catch { /* attached */ }
      l.setInputs(res.heatmap)
      this.used.add(ind.uid)
    }
    if (res.liqmap) {
      if (!this.pane.cfg.symbol.startsWith('BINANCE:') || this.pane.cfg.compare.length) { res.error = 'The liquidation heatmap needs a Binance crypto chart (it reads Binance USD-M statistics)'; return }
      let l = this.liq.get(ind.uid)
      if (l && l.symbol !== this.pane.cfg.symbol) { try { main.detachPrimitive(l) } catch { /* gone */ } l.destroy(); this.liq.delete(ind.uid); l = undefined }
      if (!l) { l = new LiqMapLayer(this.pane, this.pane.cfg.symbol); this.liq.set(ind.uid, l) }
      try { main.attachPrimitive(l) } catch { /* attached */ }
      l.setInputs(res.liqmap)
      this.used.add(ind.uid)
    }
    if (res.smcliq) {
      let l = this.smc.get(ind.uid)
      if (!l) { l = new SmcLayer(this.pane); this.smc.set(ind.uid, l) }
      try { main.attachPrimitive(l) } catch { /* attached */ }
      l.setInputs(res.smcliq, ind.colors || {}, def)
      this.used.add(ind.uid)
    }
  }
  endIndicators() {
    const main = this.pane.main
    // Removed indicators go. A hidden one keeps its model while the chart's market is still the one it reads: hiding
    // threw away a history (Big Trades, a liquidation calibration) or a heatmap's book (and its recording), all redone
    // at the next click on the eye. Detached, it draws nothing; a hidden Big Trades fires no alert.
    const sym = this.pane.cfg.symbol, base = (s: string) => s.replace(/\.P$/, '')
    const market = this.binance()
    const keep = (kind: string, uid: string, l: any) => {
      if (!this.hiddenKept.has(uid)) return false
      if (kind === 'smc') return true
      if (kind === 'heat') return market && base(l.symbol) === base(sym)
      return (kind === 'liq' || market) && l.symbol === sym
    }
    for (const [kind, m] of [['bt', this.bt], ['heat', this.heat], ['liq', this.liq], ['smc', this.smc]] as [string, Map<string, any>][])
      for (const [uid, l] of [...m]) {
        if (this.used.has(uid)) continue
        try { main.detachPrimitive(l) } catch { /* gone */ }
        if (keep(kind, uid, l)) { if (kind === 'bt') l.mute(); continue }
        l.destroy(); m.delete(uid)
      }
  }
  legendStatus(ind: IndCfg): string | null {
    const res = this.pane.indResults[ind.uid]
    if (!res || res.error) return null
    if (res.bigTrades) return this.bt.get(ind.uid)?.status() ?? null
    if (res.heatmap) return this.heat.get(ind.uid)?.status() ?? null
    if (res.liqmap) return this.liq.get(ind.uid)?.status() ?? null
    if (res.smcliq) return this.smc.get(ind.uid)?.status() ?? null
    return null
  }
  notes(): string[] {
    const p = this.pane
    if (p.cfg.type !== 'footprint') return []
    if (!this.fp) return p.provider ? [tr('Footprint needs Binance trades (spot or USD-M perpetual): plain candles here')] : []
    return [this.fp.note()]
  }
  onCrosshair(p: MouseEventParams<Time>) {
    let html = ''
    if (p.point && !p.paneIndex) for (const l of this.bt.values()) { const t = l.tipAt(p.point.x, p.point.y); if (t) html = t }
    if (!html && p.point && !p.paneIndex) for (const l of this.heat.values()) { const t = l.tipAt(p.point.x, p.point.y); if (t) html = t }
    if (!html) { this.tip?.remove(); this.tip = null; return }
    if (!this.tip) { this.tip = document.createElement('div'); this.tip.className = 'cht-tip'; this.pane.app.root.appendChild(this.tip) }
    this.tip.innerHTML = html
    const r = this.pane.el.querySelector('.chart')!.getBoundingClientRect()
    this.tip.style.left = `${r.left + p.point!.x + 14}px`
    this.tip.style.top = `${r.top + p.point!.y + 14}px`
  }
  pause(on: boolean) {
    clearTimeout(this.pauseTimer)
    if (on) {
      this.pauseTimer = window.setTimeout(() => {
        this.paused = true
        this.syncFootprint()
        for (const [uid, l] of [...this.bt]) if (!l.alerting) { try { this.pane.main.detachPrimitive(l) } catch { /* gone */ } l.destroy(); this.bt.delete(uid) }
        for (const [uid, l] of [...this.heat]) if (!l.recording) { try { this.pane.main.detachPrimitive(l) } catch { /* gone */ } l.destroy(); this.heat.delete(uid) }
      }, PAUSE_MS)
      return
    }
    if (this.paused) { this.paused = false; if (this.pane.bars.length) void this.pane.render(false) }
    else {   // shown again within PAUSE_MS: the layers skipped their fetches while hidden
      this.fp?.request()
      for (const l of this.bt.values()) l.request()
      for (const l of this.heat.values()) l.request()
      for (const l of this.liq.values()) l.request(0)
    }
  }
  destroy() {
    clearTimeout(this.pauseTimer)
    this.offFlow?.(); this.offAlert?.()
    this.tip?.remove()
    this.fp?.destroy()
    for (const m of [this.bt, this.heat, this.liq, this.smc] as Map<string, any>[]) { for (const l of m.values()) l.destroy(); m.clear() }
  }
}

export { cellVolume, fmtPrice, fmtNum, ticker, esc }
