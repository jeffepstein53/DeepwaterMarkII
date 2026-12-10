// UI steps for screenshots and checks (the Qt app's registerUiStep / DW_CHARTS_STEPS): "side:<tab>", "bottom:<tab>",
// "modal:symbol[:<q>]", "modal:indicators", "modal:indsettings[:<n>]", "modal:settings", "modal:alert", "modal:footprint",
// "layout:<id>", "tool:<id>", "type:<id>", "tf:<tf>", "theme:light|dark", "symbol:<id>", "ind:<id>", "toast:<text>",
// "wait:<ms>", "close", "replay:<bars back>", "draw:<type>", "modal:compare[:<q>]", "click:<text>" (the visible button
// showing that text), "key:<k>" (a key typed on the page), "wheel:x,y,dx,dy" (the wheel over a page point), and the
// order-flow indicators' "liq:add" / "liq:set:<key>=<value>" (same for heat, big, smc, fp: heatmap, bigtrades, smcliq,
// the footprint chart type). Run in order, 1.5 s after the tab is ready.
// Also (the Qt hooks): the side panel's "wl:<list>", "cal:<view>", "calf:<filter>", "alert", "alert3", "alert-create"
// (DW_CHARTS_SIDE runs these too); the tester's "bt:run", "bt:pick:<ex:name | sv:name | pn:file.pine>",
// "bt:bars:stored|chart", "bt:click:<text>", "bt:scroll:<i>:<px>", "bt:screener:<universe>", "bt:heatmap:<universe>",
// "bt:height:<px>"; the navigator's "nav:view:<bars>", "nav:press|move|release|hover:<fraction>", "nav:drag:<a>,<b>",
// "nav:perf"; and "fp:log", "big:log", "heat:log", "liq:log", "smc:log", "<layer>:perf" (printed and toasted).
import type { App } from './app'
import { tr } from './util'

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

function report(app: App, line: string) { console.info(line); app.toast(line) }
/** Repaints of `frames` pans by a bar, measured (the Qt perf steps). */
async function perf(app: App, what: string) {
  const p = app.active
  const r0 = p?.chart.timeScale().getVisibleLogicalRange()
  if (!p || !r0) return
  const frames = 60
  const t0 = performance.now()
  for (let k = 0; k < frames; k++) {
    const d = (k % 2 ? -1 : 1) * 3
    p.chart.timeScale().setVisibleLogicalRange({ from: r0.from + d, to: r0.to + d } as any)
    await new Promise((r) => requestAnimationFrame(r))
  }
  const ms = (performance.now() - t0) / frames
  p.chart.timeScale().setVisibleLogicalRange(r0)
  report(app, `${what} perf: ${ms.toFixed(2)} ms/frame (${(r0.to - r0.from + 1).toFixed(0)} bars visible)`)
}
/** The navigator's canvas: a pointer event at a fraction of its width. */
function navSend(app: App, type: string, fx: number, down: boolean) {
  const c = app.active?.el.querySelector<HTMLCanvasElement>('.nav canvas')
  if (!c) return
  const r = c.getBoundingClientRect()
  c.dispatchEvent(new PointerEvent(type, { clientX: r.left + fx * r.width, clientY: r.top + r.height / 2, buttons: down ? 1 : 0, button: 0, pointerId: 1, bubbles: true }))
}
/** The status line of the active chart's order-flow layer of that kind (its legend text). */
function flowLog(app: App, k: string) {
  const p = app.active
  if (!p) return
  const id = ({ big: 'bigtrades', heat: 'heatmap', liq: 'liqmap', smc: 'smcliq' } as Record<string, string>)[k]
  if (k === 'fp') {
    const n = p.flow.notes()
    report(app, p.flow.fp ? `fp log: tick ${p.flow.footprintTick() ?? '—'}, ${p.shown.length} candles, ${n.join(' · ')}` : 'fp: no footprint on this pane')
    return
  }
  const map = ({ big: p.flow.bt, heat: p.flow.heat, liq: p.flow.liq, smc: p.flow.smc } as Record<string, Map<string, any>>)[k]
  const inds = p.cfg.indicators.filter((x) => x.id === id)
  if (!map?.size || !inds.length) { report(app, `${k}: no ${id} on this pane`); return }
  for (const ind of inds) report(app, `${k} log ${ind.uid}: ${map.has(ind.uid) ? 'layer' : 'no layer'}${ind.hidden ? ' (hidden)' : ''}, legend "${p.flow.legendStatus(ind) ?? ''}"`)
}

async function step(app: App, k: string, arg: string) {
  const p = app.active
  if (['wl', 'cal', 'calf', 'alert', 'alert3', 'alert-create'].includes(k)) { app.panels.sideStep(k, arg); return }
  switch (k) {
    case 'bt': {
      const [what, ...restParts] = arg.split(':')
      const rest = restParts.join(':')
      const b = app.panels.bottom
      const body = b.body
      if (what === 'run') { if (b.tab !== 'tester' || b.collapsed) b.show('tester'); body.querySelector<HTMLElement>('[data-run]')?.click() }
      else if (what === 'pick') {   // bt:pick:pn:my-strategy.pine, bt:pick:ex:EMA cross (9/21), bt:pick:sv:<name>
        if (b.tab !== 'tester' || b.collapsed) b.show('tester')
        const sel = body.querySelector<HTMLSelectElement>('[data-preset]')
        const val = rest.startsWith('pine:') ? `pn:${rest.slice(5)}` : rest
        if (sel) { sel.value = val; sel.dispatchEvent(new Event('change')) }
      } else if (what === 'bars') { app.settings.testerStoredBars = rest === 'stored'; void b.tester.refreshBarsSource() }
      else if (what === 'click') {
        await sleep(150)
        const btn = [...body.querySelectorAll<HTMLElement>('button')].find((x) => x.offsetParent !== null && ((x.textContent || '').trim() === rest || (x.textContent || '').trim() === tr(rest)))
        if (btn) btn.click(); else console.warn(`bt:click: no visible button "${rest}"`)
      } else if (what === 'scroll') {
        await sleep(200)
        const [i, px] = rest.split(':').map(Number)
        const vis = [body, ...body.querySelectorAll<HTMLElement>('.left, .right')].filter((x) => x.offsetParent !== null && x.scrollHeight > x.clientHeight)
        if (vis[i]) vis[i].scrollTop = px
      } else if (what === 'screener' || what === 'heatmap') {
        b.show(what)
        await sleep(100)
        const sel = body.querySelector<HTMLSelectElement>('select')
        if (sel && rest) { sel.value = rest; sel.dispatchEvent(new Event('change')) }
      } else if (what === 'height') b.el.style.height = `${Number(rest)}px`
      break
    }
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
    case 'nav': {
      if (!p) break
      const [what, ...fs] = arg.split(':')
      const f = (fs.join(':') || '').split(',').filter(Boolean).map(Number)
      if (what === 'log') { report(app, 'nav log: ' + p.nav.log()); break }
      if (what === 'perf') { await perf(app, 'nav'); break }
      if (what === 'view') {   // nav:view:<bars>: the last <bars> bars visible (zoom levels for screenshots)
        const last = p.logicalOfBar(p.shown.length - 1), n = Math.max(1, f[0] || 1)
        p.chart.timeScale().setVisibleLogicalRange({ from: last - n + 1, to: last } as any)
      } else if (what === 'press') navSend(app, 'pointerdown', f[0], true)
      else if (what === 'move') navSend(app, 'pointermove', f[0], true)
      else if (what === 'release') navSend(app, 'pointerup', f[0], false)
      else if (what === 'hover') navSend(app, 'pointermove', f[0], false)
      else if (what === 'drag' && f.length === 2) {
        navSend(app, 'pointerdown', f[0], true)
        for (let s = 1; s <= 10; s++) navSend(app, 'pointermove', f[0] + ((f[1] - f[0]) * s) / 10, true)
        navSend(app, 'pointerup', f[1], false)
      } else break
      await sleep(50)
      report(app, `nav ${arg}: ${p.nav.log()}`)
      break
    }
    case 'click': {   // click:<text> clicks the visible button showing that text (e.g. click:Run on chart)
      const b = [...app.root.ownerDocument.querySelectorAll<HTMLElement>('button, [role=button], .tabs button')]
        .find((x) => x.offsetParent !== null && (x.textContent || '').trim() === arg)
      b?.click()
      break
    }
    case 'key': document.dispatchEvent(new KeyboardEvent('keydown', { key: arg, bubbles: true })); app.root.dispatchEvent(new KeyboardEvent('keydown', { key: arg, bubbles: true })); break
    case 'wheel': {   // wheel:x,y,dx,dy (Qt angle deltas: 120 = a notch, up = positive)
      const [x, y, dx, dy] = arg.split(',').map(Number)
      document.elementFromPoint(x, y)?.dispatchEvent(new WheelEvent('wheel', { clientX: x, clientY: y, deltaX: -dx / 1.2, deltaY: -dy / 1.2, bubbles: true, cancelable: true }))
      break
    }
    case 'liq': case 'heat': case 'big': case 'smc': {   // the order-flow indicators: add, set:<key>=<value>, log, perf
      const id = ({ liq: 'liqmap', heat: 'heatmap', big: 'bigtrades', smc: 'smcliq' } as Record<string, string>)[k]
      if (!p) break
      if (arg === 'log') { flowLog(app, k); break }
      if (arg === 'perf') { await perf(app, k); break }
      if (arg.startsWith('replay:')) { p.startReplay(p.bars.length - Math.max(1, Number(arg.slice(7)) || 1)); break }
      if (arg === 'add') { p.addIndicator(id); break }
      if (arg.startsWith('set:')) {
        const [key, ...rest] = arg.slice(4).split('='), val = rest.join('=')
        const ind = p.cfg.indicators.find((x: any) => x.id === id)
        if (!ind) break
        ind.params = { ...(ind.params || {}), [key]: val !== '' && !isNaN(Number(val)) ? Number(val) : val }
        await p.render(false)
      }
      break
    }
    case 'fp':   // fp:add (the footprint chart type), fp:set:<key>=<value> (its settings), fp:bars:<n>, fp:log, fp:perf
      if (!p) break
      if (arg === 'log') { flowLog(app, 'fp'); break }
      if (arg === 'perf') { await perf(app, 'fp'); break }
      if (arg.startsWith('bars:')) { const n = p.shown.length, k2 = Number(arg.slice(5)) || 40; p.chart.timeScale().setVisibleLogicalRange({ from: n - k2, to: n - 1 } as any); break }
      if (arg === 'add') { p.cfg.type = 'footprint'; await p.render(true); app.syncToolbar(); break }
      if (arg.startsWith('set:')) {
        const [key, ...rest] = arg.slice(4).split('='), val = rest.join('=')
        p.cfg.footprint = { ...(p.cfg.footprint || {}), [key]: val !== '' && !isNaN(Number(val)) ? Number(val) : val }
        await p.render(false)
      }
      break
    case 'zoom': if (p) { const n = p.shown.length, k = Number(arg) || 40; p.chart.timeScale().setVisibleLogicalRange({ from: n - k, to: n + 2 } as any) } break
    case 'hover': {   // hover:x,y — a mouse move inside the active chart (crosshair, tooltips)
      const [x, y] = arg.split(',').map(Number)
      p?.el.querySelector('.chart canvas')?.dispatchEvent(new MouseEvent('mousemove', { clientX: x, clientY: y, bubbles: true }))
      break
    }
    case 'replay': if (p) p.startReplay(p.bars.length - 1 - (Number(arg) || 60)); break
    case 'modal':
      if (arg.startsWith('symbol')) app.openSymbolSearch(arg.split(':')[1] || '')
      else if (arg.startsWith('compare')) app.openSymbolSearch(arg.split(':')[1] || '', () => {}, tr('Compare with…'))
      else if (arg === 'indicators') app.openIndicatorPicker()
      else if (arg.startsWith('indsettings') && p) { const n = Number(arg.split(':')[1] || 0); const ind = p.cfg.indicators[n]; if (ind) app.openIndicatorSettings(p, ind) }
      else if (arg === 'settings') app.openSettings()
      else if (arg === 'alert') app.panels.openAlertDialog()
      else if (arg === 'footprint') app.openFootprintSettings()
      break
    case 'draw': {
      // saved under the market the layer holds, and only while it is the one shown (pane.savableDrawings): during a
      // switch the layer still holds the old market's items, which would be written over the new one's
      const sym = p?.savableDrawings()
      if (p && sym && p.shown.length > 40) {
        const n = p.shown.length, a = p.shown[n - 40], b = p.shown[n - 5]
        const pts = [{ time: a.time, price: a.low }, { time: b.time, price: b.high }, { time: b.time, price: b.low }].slice(0, arg === 'channel' ? 3 : 2)
        const items = [...p.drawings.items, { id: `d${Date.now()}`, type: arg || 'trend', points: pts }]
        app.saveDrawings(sym, items)
        p.setDrawingItems(app.getDrawings(sym))
      }
      break
    }
  }
}
