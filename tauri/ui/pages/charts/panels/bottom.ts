// The bottom panel: tabs (Strategy tester, Screener, Heatmap, Seasonals, Financials, Paper trading, Indicator editor)
// and the show / hide chevron. Starts collapsed like the JS. Port of quant-terminal public/js/panels.js (MIT, Copyright
// (c) 2026 Lewis Jackson — docs/charts/NOTICE.md).
import type * as api from '../../../api/charts'
import type { App } from '../app'
import type { ChartPane } from '../pane'
import type { Panels } from './index'
import { esc, tr, $, $$ } from '../util'
import { ICON, svg } from '../icons'
import { Tester } from './tester'
import { Screener, Heatmap, Seasonals, Financials } from './research'
import { Paper } from './paper'
import { Editor } from './editor'
import { fitTabs } from './tabfit'

const TABS: [string, string][] = [['tester', 'Strategy tester'], ['screener', 'Screener'], ['heatmap', 'Heatmap'], ['seasonals', 'Seasonals'], ['financials', 'Financials'], ['paper', 'Paper trading'], ['editor', 'Indicator editor']]

export class Bottom {
  el: HTMLElement
  body: HTMLElement
  tab = 'tester'
  tester: Tester
  screener: Screener
  heatmap: Heatmap
  seasonals: Seasonals
  financials: Financials
  paper: Paper
  editor: Editor
  private lastSymbol: string | null = null
  constructor(private app: App, private P: Panels) {
    const host = $('.bottom-host', app.root)
    host.outerHTML = `<div class="bottom collapsed"><div class="tabs bottom-tabs">${TABS.map(([id, l]) => `<button data-tab="${id}" class="${id === 'tester' ? 'active' : ''}">${esc(tr(l))}</button>`).join('')}<div class="spacer"></div><button class="icon toggle" title="${esc(tr('Show / hide panel'))}">${svg(ICON.chevronUp)}</button></div><div class="tab-body bottom-body"></div></div>`
    this.el = $('.bottom', app.root)
    this.body = $('.bottom-body', this.el)
    fitTabs($('.bottom-tabs', this.el), app.root)   // short of room: tighter tabs, then the last ones in ⋯
    this.tester = new Tester(app)
    this.screener = new Screener(app)
    this.heatmap = new Heatmap(app)
    this.seasonals = new Seasonals(app)
    this.financials = new Financials(app)
    this.paper = new Paper(app, P)
    this.editor = new Editor(app)
    $('.bottom-tabs', this.el).onclick = (e) => {
      const t = (e.target as HTMLElement).closest<HTMLElement>('[data-tab]')?.dataset.tab
      if (t) this.show(t, true)
    }
    $('.toggle', this.el).onclick = () => {
      this.el.classList.toggle('collapsed')
      if (!this.collapsed) this.render()
    }
    void this.tester.refreshPine()
  }
  get collapsed() { return this.el.classList.contains('collapsed') }
  show(t: string, toggle = false) {
    if (toggle && t === this.tab && !this.collapsed) { this.el.classList.add('collapsed'); return }
    this.tab = t
    this.el.classList.remove('collapsed')
    $$<HTMLElement>('.bottom-tabs [data-tab]', this.el).forEach((b) => b.classList.toggle('active', b.dataset.tab === t))
    this.render()
  }
  render() {
    if (this.collapsed) return
    this.body.onclick = null
    switch (this.tab) {
      case 'tester': this.tester.render(this.body); break
      case 'screener': this.screener.render(this.body); break
      case 'heatmap': void this.heatmap.render(this.body); break
      case 'seasonals': void this.seasonals.render(this.body); break
      case 'financials': void this.financials.render(this.body); break
      case 'paper': this.paper.render(this.body); break
      case 'editor': void this.editor.render(this.body); break
    }
  }
  onActiveChange() {
    const sym = this.app.active?.cfg.symbol ?? null
    if (sym !== this.lastSymbol) {
      this.lastSymbol = sym
      if (!this.collapsed && this.tab === 'seasonals') void this.seasonals.render(this.body)
      if (!this.collapsed && this.tab === 'financials') void this.financials.render(this.body)
    }
    if (this.tab === 'paper' && !this.collapsed) this.paper.render(this.body)
    if (this.tab === 'tester' && !this.collapsed) void this.tester.refreshBarsSource()
  }
  onTheme() { this.render() }
  onReplayChange() {
    if (this.tab === 'paper' && !this.collapsed) this.paper.render(this.body)
    if (this.tab === 'tester' && !this.collapsed) void this.tester.refreshBarsSource()
  }
  onReplayBar(pane: ChartPane, bar: api.Bar) { this.paper.onReplayBar(pane, bar, this.tab === 'paper' && !this.collapsed ? this.body : null) }
  onCustomChanged() {
    void this.tester.refreshPine().then(() => { if (this.tab === 'tester' && !this.collapsed) this.tester.render(this.body) })
    if (this.tab === 'editor' && !this.collapsed) void this.editor.renderList()
  }
  paperVisible() { return this.tab === 'paper' && !this.collapsed }
  destroy() { this.tester.destroy(); this.seasonals.destroy(); this.heatmap.destroy() }
}
