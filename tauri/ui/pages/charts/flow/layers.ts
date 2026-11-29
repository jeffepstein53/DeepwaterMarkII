// Order flow of one chart pane (the Qt port's src/pages/charts/flow): the footprint chart type, Big Trades bubbles and
// the order book / liquidation layers (heatmap, liqmap, smcliq). This file wires them to the pane; each layer lives in
// its own file of this folder.
import type { MouseEventParams, Time } from 'lightweight-charts'
import type { Bar, IndicatorDef, IndResult } from '../../../api/charts'
import type { ChartPane, IndCfg } from '../pane'

export class FlowLayers {
  constructor(private pane: ChartPane) {}
  attachMain() {}
  detachMain() {}
  onLoad() {}
  onRender() {}
  onLive() {}
  onCrosshair(_p: MouseEventParams<Time>) {}
  footprintBars(raw: Bar[]): Bar[] { return raw }
  beginIndicators() {}
  indicator(_ind: IndCfg, _def: IndicatorDef, _res: IndResult) {}
  endIndicators() {}
  legendStatus(_ind: IndCfg): string | null { return null }
  notes(): string[] { return [] }
  footprintTick(): number | null { return null }
  pause(_on: boolean) {}
  destroy() {}
}
