// UI steps for screenshots and checks (the Qt app's registerUiStep / DW_CHARTS_STEPS): "side:<tab>", "bottom:<tab>",
// "modal:symbol[:<q>]", "modal:indicators", "modal:indsettings[:<n>]", "modal:settings", "modal:alert", "modal:footprint",
// "layout:<id>", "tool:<id>", "type:<id>", "tf:<tf>", "theme:light|dark", "symbol:<id>", "ind:<id>", "toast:<text>",
// "wait:<ms>", "close", "replay:<bars back>", "draw:<type>". Run in order, 1.5 s after the tab is ready.
import type { App } from './app'

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

export async function runSteps(app: App, steps: string) {
  await sleep(1500)
  for (const raw of steps.split(';').map((s) => s.trim()).filter(Boolean)) {
    const i = raw.indexOf(':')
    const k = i < 0 ? raw : raw.slice(0, i), arg = i < 0 ? '' : raw.slice(i + 1)
    try { await step(app, k, arg) } catch (e) { console.warn('[charts step]', raw, e) }
    await sleep(250)
  }
}

async function step(app: App, k: string, arg: string) {
  const p = app.active
  switch (k) {
    case 'wait': await sleep(Number(arg) || 1000); break
    case 'side': app.panels.showSide(arg); break
    case 'bottom': app.panels.showBottom(arg); break
    case 'layout': app.setLayout(arg); break
    case 'tool': app.setTool(arg); break
    case 'type': if (p) { p.cfg.type = arg; await p.render(true); app.syncToolbar() } break
    case 'tf': app.setTf(arg); break
    case 'symbol': app.setSymbol(arg); break
    case 'theme': app.settings.theme = arg === 'light' ? 'light' : 'dark'; app.restyle(); break
    case 'ind': p?.addIndicator(arg); break
    case 'toast': app.toast(arg); break
    case 'close': app.closeModal(); break
    case 'zoom': if (p) { const n = p.shown.length, k = Number(arg) || 40; p.chart.timeScale().setVisibleLogicalRange({ from: n - k, to: n + 2 } as any) } break
    case 'hover': {   // hover:x,y — a mouse move inside the active chart (crosshair, tooltips)
      const [x, y] = arg.split(',').map(Number)
      p?.el.querySelector('.chart canvas')?.dispatchEvent(new MouseEvent('mousemove', { clientX: x, clientY: y, bubbles: true }))
      break
    }
    case 'replay': if (p) p.startReplay(p.bars.length - 1 - (Number(arg) || 60)); break
    case 'modal':
      if (arg.startsWith('symbol')) app.openSymbolSearch(arg.split(':')[1] || '')
      else if (arg === 'indicators') app.openIndicatorPicker()
      else if (arg.startsWith('indsettings') && p) { const n = Number(arg.split(':')[1] || 0); const ind = p.cfg.indicators[n]; if (ind) app.openIndicatorSettings(p, ind) }
      else if (arg === 'settings') app.openSettings()
      else if (arg === 'alert') app.panels.openAlertDialog()
      else if (arg === 'footprint') app.openFootprintSettings()
      break
    case 'draw':
      if (p && p.shown.length > 40) {
        const n = p.shown.length, a = p.shown[n - 40], b = p.shown[n - 5]
        const pts = [{ time: a.time, price: a.low }, { time: b.time, price: b.high }, { time: b.time, price: b.low }].slice(0, arg === 'channel' ? 3 : 2)
        const items = [...p.drawings.items, { id: `d${Date.now()}`, type: arg || 'trend', points: pts }]
        app.saveDrawings(p.cfg.symbol, items)
        p.setDrawingItems(app.getDrawings(p.cfg.symbol))
      }
      break
  }
}
