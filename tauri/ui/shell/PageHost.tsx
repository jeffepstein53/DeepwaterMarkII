// Pages: created on first visit and kept mounted (hidden) afterwards, like the Qt app's stacked widget, so a page keeps
// its selection, filters, zoom and scroll. PageContext tells each page whether it is on screen.
import { Suspense, useMemo, useState, Component, type ReactNode } from 'react'
import { PageContext } from '../core/page'
import { t } from '../core/i18n'
import { pageComponent } from './registry'
import { TABS, findPage } from './nav'

class Boundary extends Component<{ id: string; children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null }
  static getDerivedStateFromError(e: unknown) { return { error: String((e as Error)?.stack ?? e) } }
  render() {
    if (this.state.error) return <div className="dw-placeholder" style={{ color: 'var(--down)', whiteSpace: 'pre-wrap', textAlign: 'left' }}>{`${this.props.id}\n${this.state.error}`}</div>
    return this.props.children
  }
}

function Placeholder({ id }: { id: string }) {
  const p = findPage(id)
  const s = p ? TABS[p.main].subs[p.sub] : null
  return <div className="dw-placeholder">{s ? `${t('nav', s.label)} — ${t('nav', s.description)}` : id}</div>
}

export function PageHost({ current }: { current: string }) {
  const [visited, setVisited] = useState<string[]>([])
  const list = useMemo(() => (visited.includes(current) ? visited : [...visited, current]), [visited, current])
  if (list !== visited) queueMicrotask(() => setVisited(list))
  return (
    <div className="dw-pages">
      {list.map((id) => {
        const C = pageComponent(id)
        const active = id === current
        return (
          <div key={id} className="dw-page" hidden={!active} data-page={id}>
            <PageContext.Provider value={{ id, active }}>
              <Boundary id={id}>
                <Suspense fallback={null}>{C ? <C /> : <Placeholder id={id} />}</Suspense>
              </Boundary>
            </PageContext.Provider>
          </div>
        )
      })}
    </div>
  )
}
