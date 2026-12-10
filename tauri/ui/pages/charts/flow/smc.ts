// Structural liquidity (SMC / ICT) drawn on the chart (indicator "smcliq"; the Qt port's src/pages/charts/flow/SmcLayer).
// The levels come from dw-charts (charts.smc.levels: pivots, equal highs / lows, sweeps, previous day / week and session
// highs and lows), computed on the chart's loaded bars (cut at the replayed bar). Drawing: a zone (or a line) from the bar
// that made the level to its sweep, or to the right edge while it holds; buy-side (above highs) and sell-side (below
// lows) in their colours, opacity from the score (the strongest on screen opaque); a swept level stays greyed for
// `keep` bars, then goes. Only levels in the visible price range; labels never overlap.
import type { ISeriesApi, SeriesType, SeriesAttachedParameter, Time, IPrimitivePaneView, ISeriesPrimitive } from 'lightweight-charts'
import { call } from '../../../core/ipc'
import type { IndicatorDef } from '../../../api/charts'
import type { ChartPane } from '../pane'
import { v, withAlpha, SANS } from '../style'
import { tfSeconds } from '../util'

interface SmcLevel {
  id: number; side: 'buy' | 'sell'; kind: string; label: string; price: number; zoneLow: number; zoneHigh: number; fromTime: number
  members: number; tests: number; swept: boolean; sweptTime: number; sweptBar: number; score: number; dashed: boolean; thick: boolean
}

export class SmcLayer implements ISeriesPrimitive<Time> {
  private series: ISeriesApi<SeriesType> | null = null
  private req: (() => void) | null = null
  private view: IPrimitivePaneView
  private inputs: Record<string, any> = {}
  private colors: Record<string, string> = {}
  private levels: SmcLevel[] = []
  private key = ''
  private market = ''
  private seq = 0
  constructor(private pane: ChartPane) {
    this.view = { zOrder: () => 'bottom', renderer: () => ({ draw: (t) => t.useMediaCoordinateSpace(({ context, mediaSize }) => this.draw(context, mediaSize)) }) }
  }
  attached(p: SeriesAttachedParameter<Time>) { this.series = p.series; this.req = p.requestUpdate }
  detached() { this.series = null }
  paneViews() { return [this.view] }
  updateAllViews() {}
  setInputs(inputs: Record<string, any>, colors: Record<string, string>, def: IndicatorDef) {
    this.inputs = inputs
    this.colors = { buy: colors.buy || def.outputs.find((o) => o.key === 'buy')?.color || '', sell: colors.sell || def.outputs.find((o) => o.key === 'sell')?.color || '' }
    const p = this.pane
    const bars = p.replay ? p.bars.slice(0, p.replay.index + 1) : p.bars
    const last = bars[bars.length - 1]
    const key = `${JSON.stringify(inputs)}|${p.barsSymbol}|${p.cfg.tf}|${bars.length}|${bars[0]?.time}|${last?.time}|${last?.high}|${last?.low}|${last?.close}`
    if (key === this.key) { this.req?.(); return }
    this.key = key
    // another market (or timeframe): the last one's levels go now, not when (if) this one's answer comes; a new bar of
    // the same market keeps them until it is replaced, without a flicker
    const market = `${p.barsSymbol}|${p.barsTf}`
    if (market !== this.market || !bars.length) { this.market = market; this.levels = []; this.req?.() }
    const my = ++this.seq
    call<{ levels: SmcLevel[] }>('charts.smc.levels', { bars, inputs, tfSeconds: tfSeconds(p.cfg.tf) })
      .then((r) => { if (my === this.seq) { this.levels = r.levels; this.req?.() } }).catch(() => {})
  }
  status(): string | null { return null }
  destroy() {}
  private draw(p: CanvasRenderingContext2D, size: { width: number; height: number }) {
    const s = this.series
    if (!s || !this.levels.length) return
    const W = size.width, H = size.height
    const top = s.coordinateToPrice(0), bottom = s.coordinateToPrice(H)
    if (top == null || bottom == null) return
    const pMax = Math.max(top, bottom), pMin = Math.min(top, bottom)
    const p0 = this.pane
    const lastBar = (p0.replay ? p0.replay.index + 1 : p0.bars.length) - 1
    const sv = v()
    const buy = this.colors.buy || sv.down, sell = this.colors.sell || sv.up
    const keep = Math.min(10000, Math.max(0, Number(this.inputs.keep ?? 20)))
    const minScore = Number(this.inputs.minScore ?? 1)
    const zones = this.inputs.style !== 'Lines', labels = this.inputs.labels !== 'Off'
    let maxScore = 0
    for (const l of this.levels) maxScore = Math.max(maxScore, l.score)
    p.font = `10px ${SANS}`
    p.textBaseline = 'alphabetic'
    const drawn: { x: number; y: number; w: number; h: number }[] = []
    for (const l of this.levels) {
      if (l.score < minScore) continue
      if (l.swept && (keep <= 0 || lastBar - l.sweptBar > keep)) continue
      if (l.zoneHigh < pMin || l.zoneLow > pMax) continue
      const xa = p0.timeToX(l.fromTime)
      let x0 = xa ?? 0, x1 = W
      if (l.swept) { const xb = p0.timeToX(l.sweptTime); if (xb == null) continue; x1 = xb }
      if (x1 < 0 || x0 > W) continue
      x0 = Math.max(x0, 0)
      const yp = s.priceToCoordinate(l.price), yz = s.priceToCoordinate(l.side === 'buy' ? l.zoneHigh : l.zoneLow)
      if (yp == null || yz == null) continue
      const alpha = l.swept ? 0.35 : 0.25 + 0.75 * (maxScore > 0 ? l.score / maxScore : 1)
      const c = l.swept ? sv.muted : l.side === 'buy' ? buy : sell
      if (zones) {
        const ya = Math.min(yp, yz), yb = Math.max(yp, yz)
        p.fillStyle = withAlpha(c, 0.18 * alpha)
        p.fillRect(x0, ya, x1 - x0, Math.max(1, yb - ya))
      }
      p.strokeStyle = withAlpha(c, Math.min(1, 0.9 * alpha))
      p.lineWidth = l.thick ? 2 : 1
      p.setLineDash(l.dashed ? [4, 2] : [])
      p.beginPath(); p.moveTo(x0, Math.round(yp) + 0.5); p.lineTo(x1, Math.round(yp) + 0.5); p.stroke()
      p.setLineDash([])
      if (labels) {
        const tw = p.measureText(l.label).width
        const tx = Math.min(Math.max(x1 - tw - 4, x0 + 2), Math.max(x0 + 2, W - tw - 2))
        const lh = 11, dir = l.side === 'buy' ? -1 : 1
        let ty = l.side === 'buy' ? yp - 3 : yp + 11
        for (let tries = 0; tries < 3; tries++) {
          const r = { x: tx, y: ty - lh + 2, w: tw, h: lh }
          if (!drawn.some((o) => o.x < r.x + r.w && r.x < o.x + o.w && o.y < r.y + r.h && r.y < o.y + o.h)) {
            p.fillStyle = withAlpha(c, Math.min(1, 0.9 * alpha))
            p.fillText(l.label, tx, ty)
            drawn.push(r)
            break
          }
          ty += dir * lh
        }
      }
    }
  }
}
