// The indicator editor (bottom tab): custom JavaScript indicators and Pine Script (.pine) files in <data>/charts/custom.
// Port of quant-terminal public/js/panels.js renderEditor (MIT, Copyright (c) 2026 Lewis Jackson — docs/charts/NOTICE.md)
// with the Qt port's additions (src/pages/charts/panels/bottom/Editor.cpp): New Pine Script, the draft kept across
// re-renders, Deepwater's paths in the help text. Files are checked, saved and loaded by dw-charts.
import * as api from '../../../api/charts'
import type { App } from '../app'
import { loadDefs, BY_ID } from '../defs'
import { esc, tr, tx, $ } from '../util'

export const TEMPLATE = `export default {
  name: 'EMA ribbon squeeze',
  overlay: true, // true = drawn on the price chart, false = its own pane
  inputs: [
    { key: 'fast', label: 'Fast EMA', type: 'int', default: 8 },
    { key: 'slow', label: 'Slow EMA', type: 'int', default: 34 },
  ],
  outputs: [
    { key: 'fast', label: 'Fast', kind: 'line', color: '#26a69a' },
    { key: 'slow', label: 'Slow', kind: 'line', color: '#ef5350' },
  ],
  // bars: [{ time, open, high, low, close, volume }], p: your inputs,
  // ta: sma, ema, rma, wma, hma, rsi, atr, stdev, highest, lowest, crossover, crossunder, source, compute(...)
  calc(bars, p, ta) {
    const close = ta.source(bars, 'close');
    const fast = ta.ema(close, p.fast), slow = ta.ema(close, p.slow);
    const up = ta.crossover(fast, slow);
    return {
      fast,
      slow,
      markers: bars.filter((b, i) => up[i]).map((b) => ({ time: b.time, position: 'belowBar', shape: 'arrowUp', color: '#26a69a', text: 'Cross' })),
    };
  },
};
`
const PINE_TEMPLATE = `//@version=5
indicator("My Pine indicator", overlay=true)
fastLen = input.int(9, "Fast EMA", minval=1)
slowLen = input.int(21, "Slow EMA", minval=1)
fast = ta.ema(close, fastLen)
slow = ta.ema(close, slowLen)
plot(fast, "Fast", color = fast > fast[1] ? color.teal : color.red, linewidth=2)
plot(slow, "Slow", color=color.orange)
plotshape(ta.crossover(fast, slow), "Cross up", shape.triangleup, location.belowbar, color.teal)
plotshape(ta.crossunder(fast, slow), "Cross down", shape.triangledown, location.abovebar, color.red)
`

export class Editor {
  private draftName = ''
  private draftCode = ''
  private el: HTMLElement | null = null
  constructor(private app: App) {}

  async render(el: HTMLElement) {
    this.el = el
    const code = (t: string) => `<code>${esc(t)}</code>`
    el.innerHTML = `<div class="tester"><div class="left"><div class="row-flex"><button class="btn primary" data-new>${esc(tr('New indicator'))}</button><button class="btn" data-pine>${esc(tr('New Pine Script'))}</button></div>
      <h4>${esc(tr('Your indicators'))}</h4><div data-list></div>
      <p class="hint-text">${tr('Each indicator is a small JavaScript file in the %1 folder of Deepwater\'s data folder, in the format in %2 (start from %3). Each one is checked before it\'s saved. You can also ask your AI agent: "add an indicator to Deepwater that…" and it will write the file for you.', code('charts/custom'), code('docs/charts/custom-indicators.md'), code('docs/charts/indicator-template.js'))}</p>
      <p class="hint-text">${esc(tr('Pine Script works too: paste a TradingView script (version 5 or 6) and save it, it becomes a .pine file in the same folder. Its inputs become the indicator\'s settings. Not drawn yet: bgcolor, fill, labels, lines, boxes and tables.'))}</p></div>
      <div class="right"><div class="row-flex"><input class="in" data-name placeholder="${esc(tr('Indicator name'))}" style="flex:1"><button class="btn" data-save>${esc(tr('Save'))}</button><button class="btn primary" data-saveadd>${esc(tr('Save and add to chart'))}</button></div><textarea class="in" data-code spellcheck="false" style="flex:1;min-height:220px"></textarea><div data-err class="down" style="white-space:pre-line"></div></div></div>`
    const codeEl = $<HTMLTextAreaElement>('[data-code]', el), nameEl = $<HTMLInputElement>('[data-name]', el)
    // the draft survives a re-render (collapse, tab switch, theme change); the template only on the first visit
    codeEl.value = this.draftCode || TEMPLATE
    nameEl.value = this.draftCode ? this.draftName : 'EMA ribbon squeeze'
    this.draftCode = codeEl.value; this.draftName = nameEl.value
    codeEl.oninput = () => { this.draftCode = codeEl.value }
    nameEl.oninput = () => { this.draftName = nameEl.value }
    codeEl.onkeydown = (e) => {
      if (e.key !== 'Tab') return
      e.preventDefault()
      codeEl.setRangeText('  ', codeEl.selectionStart, codeEl.selectionEnd, 'end')
      this.draftCode = codeEl.value
    }
    const set = (c: string, n: string) => { codeEl.value = c; nameEl.value = n; this.draftCode = c; this.draftName = n }
    $('[data-new]', el).onclick = () => set(TEMPLATE.replace("'EMA ribbon squeeze'", "'My indicator'"), 'My indicator')
    $('[data-pine]', el).onclick = () => set(PINE_TEMPLATE, 'My Pine indicator')
    const save = async (add: boolean) => {
      const err = $('[data-err]', el)
      err.textContent = ''
      const name = nameEl.value.trim() || 'indicator'
      try {
        const r = await api.customSave(name, codeEl.value)
        if (r.status !== 200) throw new Error(r.body.error || `HTTP ${r.status}`)
        await loadDefs()
        const def = r.body.id ? BY_ID[r.body.id] : undefined
        if (!def) throw new Error(tr('Saved, but the browser could not load it. Check the code.'))
        this.app.toast(tr('Saved %1', esc(r.body.file)))
        if (add) this.app.active?.addIndicator(def.id)
        else for (const p of this.app.panes) void p.renderIndicators()
        void this.renderList()
      } catch (e: any) { err.textContent = tx(String(e?.message ?? e)) }
    }
    $('[data-save]', el).onclick = () => save(false)
    $('[data-saveadd]', el).onclick = () => save(true)
    await this.renderList()
  }

  async renderList() {
    const box = this.el?.querySelector<HTMLElement>('[data-list]')
    if (!box) return
    const list = await api.customList().catch(() => [] as api.CustomFile[])
    if (!box.isConnected) return
    box.innerHTML = list.map((c) => `<div class="card" data-file="${esc(c.file)}"><div class="top"><span>${esc(c.file)}</span><span class="row-flex" style="flex-wrap:nowrap"><button class="btn small" data-act="open">${esc(tr('Edit'))}</button><button class="btn small" data-act="add">${esc(tr('Add to chart'))}</button><button class="btn small danger" data-act="del">${esc(tr('Delete'))}</button></span></div>${c.error ? `<div class="sub down" style="white-space:pre-line">${esc(tx(c.error))}</div>` : ''}</div>`).join('') ||
      `<p class="hint-text">${esc(tr('None yet.'))}</p>`
    box.onclick = async (e) => {
      const btn = (e.target as HTMLElement).closest<HTMLElement>('[data-act]')
      if (!btn || !this.el) return
      const file = btn.closest<HTMLElement>('[data-file]')!.dataset.file!
      const c = list.find((x) => x.file === file)
      if (btn.dataset.act === 'open') {
        const src = await api.customRead(file)
        const codeEl = $<HTMLTextAreaElement>('[data-code]', this.el), nameEl = $<HTMLInputElement>('[data-name]', this.el)
        codeEl.value = src ?? ''
        nameEl.value = file.replace(/\.(js|pine)$/, '').replace(/-/g, ' ')
        this.draftCode = codeEl.value; this.draftName = nameEl.value
      }
      if (btn.dataset.act === 'add') {
        const err = await api.customReload(file).catch((x) => String(x))
        if (typeof err === 'string' && err) { this.app.toast(tr('Custom indicator %1 failed to load: %2', esc(file), esc(tx(err))), 'err'); return }
        await loadDefs()
        const id = c?.id
        if (id && BY_ID[id]) this.app.active?.addIndicator(id)
      }
      if (btn.dataset.act === 'del' && (await this.app.confirm(tr('Delete %1?', file)))) {
        await api.customDelete(file).catch(() => {})
        void this.renderList()
      }
    }
  }
}
