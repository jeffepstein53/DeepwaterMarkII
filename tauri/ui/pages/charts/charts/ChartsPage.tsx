// Charts › Charts (the Qt app's src/pages/charts, itself a port of quant-terminal's web app, MIT, Copyright (c) 2026 Lewis
// Jackson — docs/charts/NOTICE.md): charts with 92 indicators, drawings, layouts of 1 to 16 charts, alerts, screener,
// heatmap, strategy tester, seasonals, financials, bar replay, paper trading, custom JS / Pine indicators and order flow.
// The tab is quant-terminal's own imperative web code (ported to TypeScript in ../app.ts, ../pane.ts, ../panels) mounted
// here; it follows the page's visibility (live feeds, timers and order flow pause while hidden) and Deepwater's theme.
// Charts drawn with TradingView Lightweight Charts™ 5.2.1 (Apache-2.0; attribution logo on the charts and in the settings).
// Hooks: DW_CHARTS_STEPS="step;step" (UI steps for screenshots, see ../steps.ts).
import { useEffect, useRef } from 'react'
import { usePageActive, usePageFocused, useAppVisible, hook } from '../../../core/page'
import { useThemeRevision } from '../../../core/theme'
import { App } from '../app'
import { runSteps } from '../steps'
import '../charts.css'

export default function ChartsPage() {
  const ref = useRef<HTMLDivElement>(null)
  const appRef = useRef<App | null>(null)
  const active = usePageActive()
  // the window minimised or hidden pauses the charts too (live feeds, order-flow polls, the 1 s tick); paper orders
  // still waiting keep their quotes (panels: syncQuoteTimer)
  const shown = useAppVisible()
  const focused = usePageFocused()
  const rev = useThemeRevision()
  const activeRef = useRef(active && shown)
  activeRef.current = active && shown
  const focusedRef = useRef(focused)
  focusedRef.current = focused
  useEffect(() => {
    const el = ref.current
    if (!el) return
    const app = new App(el)
    appRef.current = app
    app.focused = focusedRef.current
    ;(window as any).__charts = app   // checks and screenshots (playwright scripts)
    let dead = false
    app.init().then(() => {
      if (dead) return
      app.setVisible(activeRef.current)
      const steps = hook('DW_CHARTS_STEPS')
      if (steps) void runSteps(app, steps)
      // the side panel's own steps (Qt DW_CHARTS_SIDE: side:, wl:, cal:, calf:, alert, alert3, alert-create)
      const side = hook('DW_CHARTS_SIDE')
      if (side) void runSteps(app, side)
    }).catch((e) => { console.error('[charts]', e); el.textContent = `Startup failed: ${e?.message ?? e}` })
    return () => { dead = true; app.destroy(); appRef.current = null }
  }, [])
  useEffect(() => { appRef.current?.setVisible(active && shown) }, [active, shown])
  // the split view: typed letters open the symbol search only in the framed pane
  useEffect(() => { if (appRef.current) appRef.current.focused = focused }, [focused])
  useEffect(() => { if (rev) appRef.current?.restyle() }, [rev])
  return <div style={{ position: 'relative', width: '100%', height: '100%', overflow: 'hidden' }}><div ref={ref} /></div>
}
