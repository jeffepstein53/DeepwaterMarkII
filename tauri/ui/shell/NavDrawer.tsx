// The phone menu (the Qt app's app/NavDrawer): the ☰ of the compact header opens this drawer over the page, from the left.
// Every main tab with its sub-tabs (the current one marked); a tap on a sub-tab opens it and closes the drawer, a tap
// beside the drawer closes it. Hidden tabs and sub-tabs (shell/hidden.ts) are left out, but for the current page; EDIT
// at the top is the header's edit mode: a ✕ on each row hides it (a custom tab: deletes it, a second tap confirms), + lists
// what is hidden and brings it back, + NEW TAB makes a custom tab (shell/customtabs.ts); a custom tab's sub-tabs have
// a ✕ (deletes it, a second tap confirms; not its last one) and a + NEW SUB-TAB row after them.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { t } from '../core/i18n'
import { map, pal } from '../core/theme'
import { TABS, pageId, tabLabel, subLabel } from './nav'
import { isCustomTab } from './customtabs'
import { visibleMains, visibleSubs, canHideMain, canHideSub, mainKey, subKey, show, showAll, restorable } from './hidden'
import { preloadPage } from './registry'
import './help.css'

export function NavDrawer({ open, main, sub, onPick, onClose, editing, setEditing, hidden, onHide, onNew, onDelete, armed, onNewSub, onDeleteSub }: {
  open: boolean; main: number; sub: number; onPick: (m: number, s: number) => void; onClose: () => void
  editing: boolean; setEditing: (on: boolean) => void; hidden: string[]; onHide: (key: string) => void
  onNew: () => void; onDelete: (main: number) => void; armed: string
  onNewSub: (main: number) => void; onDeleteSub: (main: number, sub: number) => void
}) {
  const [plus, setPlus] = useState(false)
  useEffect(() => { if (!editing) setPlus(false) }, [editing])
  const [t0, setT0] = useState(0)          // 0 hidden … 1 open (180 ms, ease-out)
  const [shown, setShown] = useState(open)
  const panel = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (open) setShown(true)
    let raf = 0
    const from = t0, to = open ? 1 : 0, start = performance.now()
    const step = (now: number) => {
      const x = Math.min(1, (now - start) / 180), e = 1 - Math.pow(1 - x, 3)
      setT0(from + (to - from) * e)
      if (x < 1) raf = requestAnimationFrame(step)
      else if (!open) setShown(false)
    }
    raf = requestAnimationFrame(step)
    return () => cancelAnimationFrame(raf)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])
  useEffect(() => {   // Esc closes it (a keyboard: the accordion menu on a computer, Options › Menu)
    if (!open) return
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [open, onClose])
  useLayoutEffect(() => {   // the current page's row in view
    if (!open || !panel.current) return
    const el = panel.current.querySelector('.drawer-sub.on') as HTMLElement | null
    if (el) panel.current.scrollTop = Math.max(0, el.offsetTop - panel.current.clientHeight / 3)
  }, [open, shown])
  if (!shown) return null
  const c = pal()
  const pw = Math.min(340, Math.max(220, window.innerWidth - 64))
  const mains = visibleMains(hidden)
  const back = restorable(hidden)
  const x = (label: string, f: () => void) => (
    <button className="drawer-x" aria-label={label} onClick={(e) => { e.stopPropagation(); f() }}>
      <svg width="10" height="10" viewBox="-5 -5 10 10" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round"><path d="M-3.2 -3.2L3.2 3.2M3.2 -3.2L-3.2 3.2" /></svg>
    </button>
  )
  return (
    <div className="drawer-back" style={{ background: `rgba(0,0,0,${(150 / 255) * t0})` }} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div ref={panel} className="drawer-panel" style={{ width: pw, left: -pw + pw * t0, background: map('#090603') }}>
        <div className="drawer-tools">
          <button className={editing ? 'on' : ''} onClick={() => setEditing(!editing)}>{editing ? t('header', 'DONE') : t('header', 'EDIT')}</button>
          {editing ? <button className={plus ? 'on' : ''} onClick={() => setPlus(!plus)}>+ {t('header', 'HIDDEN TABS')} {back.length}</button> : null}
          {editing ? <button onClick={() => { onNew(); onClose() }}>+ {t('header', 'NEW TAB')}</button> : null}
        </div>
        {editing && plus ? (
          <div className="drawer-back-list">
            {back.length ? back.map((it) => (
              <div key={it.key} className="drawer-sub" onClick={() => show(it.key)}>
                + {it.sub == null ? tabLabel(TABS[it.main]).toUpperCase() : `${tabLabel(TABS[it.main]).toUpperCase()} › ${subLabel(TABS[it.main], TABS[it.main].subs[it.sub]).toUpperCase()}`}
              </div>
            )) : <div className="drawer-none">{t('header', 'Nothing is hidden.')}</div>}
            {back.length > 1 ? <div className="drawer-sub" onClick={() => showAll()}>{t('header', 'SHOW ALL')}</div> : null}
          </div>
        ) : null}
        {TABS.map((tb, i) => {
          if (!mains.includes(i) && i !== main) return null
          const vis = visibleSubs(hidden, i)
          return (
            <div key={tb.id} style={{ marginBottom: 6 }}>
              <div className="drawer-main" style={{ color: i === main ? c.accent : c.text }}>
                <span>{tabLabel(tb).toUpperCase()}</span>
                {editing && mains.includes(i) && isCustomTab(tb.id) ? <span className={armed === tb.id ? 'drawer-armed' : ''}>{x(armed === tb.id ? t('header', 'Click again to delete this tab and its widgets') : t('header', 'Delete this tab'), () => onDelete(i))}</span>
                  : editing && mains.includes(i) && canHideMain(hidden, i) ? x(t('header', 'Hide this tab'), () => onHide(mainKey(i))) : null}
              </div>
              {tb.subs.map((s, j) => {
                if (!vis.includes(j) && !(i === main && j === sub)) return null
                return (
                  <div key={s.id} className={`drawer-sub${i === main && j === sub ? ' on' : ''}`} onPointerDown={() => preloadPage(pageId(tb.id, s.id))} onClick={() => { onPick(i, j); onClose() }}>
                    <span>{subLabel(tb, s).toUpperCase()}</span>
                    {editing && isCustomTab(tb.id) && mains.includes(i) && tb.subs.length > 1
                      ? <span className={armed === pageId(tb.id, s.id) ? 'drawer-armed' : ''}>{x(armed === pageId(tb.id, s.id) ? t('header', 'Click again to delete this sub-tab and its widgets') : t('header', 'Delete this sub-tab'), () => onDeleteSub(i, j))}</span>
                      : editing && !isCustomTab(tb.id) && vis.includes(j) && mains.includes(i) && canHideSub(hidden, i, j) ? x(t('header', 'Hide this sub-tab'), () => onHide(subKey(i, j))) : null}
                  </div>
                )
              })}
              {editing && isCustomTab(tb.id) && mains.includes(i) ? <div className="drawer-sub" onClick={() => { onNewSub(i); onClose() }}>+ {t('header', 'NEW SUB-TAB')}</div> : null}
            </div>
          )
        })}
        <div style={{ height: 8 }} />
      </div>
    </div>
  )
}
