// The window: header + pages. Navigation is saved in `ui.page`; ?page=tab/sub in the URL opens a page (tests).
import { useEffect, useState } from 'react'
import { Header } from './shell/Header'
import { PageHost } from './shell/PageHost'
import { OptionsDialog } from './shell/OptionsDialog'
import { TABS, findPage, pageId } from './shell/nav'
import { get, set, useSetting } from './core/settings'
import { useThemeRevision } from './core/theme'
import { shellHooks } from './shell/hooks'

function initialPage(): string {
  const q = new URLSearchParams(location.search).get('page')
  if (q && findPage(q)) return q
  const saved = get<string>('ui.page', 'global/overview')
  return findPage(saved) ? saved : 'global/overview'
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
