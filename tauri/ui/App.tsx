// The window: header + pages. Navigation is saved in `ui.page`; ?page=tab/sub in the URL opens a page (tests).
import { useEffect, useState } from 'react'
import { Header } from './shell/Header'
import { PageHost } from './shell/PageHost'
import { OptionsDialog } from './shell/OptionsDialog'
import { TABS, findPage, pageId } from './shell/nav'
import { hiddenNow, fallback, isHidden } from './shell/hidden'
import { get, set, useSetting } from './core/settings'
import { useThemeRevision } from './core/theme'
import { shellHooks } from './shell/hooks'

// page ids renamed 2026-11-18 in the Qt app (Facts → Data, Chains → Macro data, Markets → Charts Data → Technical data,
// Sources › Data → Sources graph): a saved page of an older version still opens
const RENAMED: Record<string, string> = { 'facts/chains': 'data/macro-data', 'facts/markets': 'data/technical-data',
  'data/charts-data': 'data/technical-data', 'sources/data': 'sources/sources-graph' }

export function initialPage(): string {
  const q = new URLSearchParams(location.search).get('page')
  if (q && findPage(q)) return q
  const first = pageId(TABS[0].id, TABS[0].subs[0].id)
  const saved = get<string>('ui.page', first)
  const id = RENAMED[saved] ?? saved
  const p = findPage(id) ?? findPage(first)!
  // a page the user hid since (an edited setting): the first shown one instead
  const h = hiddenNow()
  if (!isHidden(h, p.main, p.sub)) return pageId(TABS[p.main].id, TABS[p.main].subs[p.sub].id)
  const f = fallback(h, p.main, p.sub)
  return pageId(TABS[f.main].id, TABS[f.main].subs[f.sub].id)
}

export function App() {
  const [page, setPage] = useState(initialPage)
  const [options, setOptions] = useState(false)
  const [language] = useSetting<string>('ui.language', 'en')
  useThemeRevision()
  const pos = findPage(page)!
  const navigate = (m: number, s: number) => {
    const id = pageId(TABS[m].id, TABS[m].subs[s].id)
    setPage(id)
    set('ui.page', id)
  }
  useEffect(() => shellHooks.register({ navigate: (id: string) => { const p = findPage(id); if (p) navigate(p.main, p.sub) }, openOptions: () => setOptions(true) }), [])
  return (
    <div className="dw-app" key={language}>
      <Header main={pos.main} sub={pos.sub} onNavigate={navigate} onOptions={() => setOptions(true)}
        onHelp={() => shellHooks.help()} onUpdate={() => shellHooks.update()} />
      <PageHost current={page} />
      {options ? <OptionsDialog onClose={() => setOptions(false)} /> : null}
    </div>
  )
}
