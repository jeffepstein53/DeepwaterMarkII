// The phone menu (the Qt app's app/NavDrawer): the ☰ of the compact header opens this drawer over the page, from the left.
// Every main tab with its sub-tabs (the current one marked); a tap on a sub-tab opens it and closes the drawer, a tap
// beside the drawer closes it.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { t } from '../core/i18n'
import { map, pal } from '../core/theme'
import { TABS, pageId } from './nav'
import { preloadPage } from './registry'
import './help.css'

export function NavDrawer({ open, main, sub, onPick, onClose }: { open: boolean; main: number; sub: number; onPick: (m: number, s: number) => void; onClose: () => void }) {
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
  useLayoutEffect(() => {   // the current page's row in view
    if (!open || !panel.current) return
    const el = panel.current.querySelector('.drawer-sub.on') as HTMLElement | null
    if (el) panel.current.scrollTop = Math.max(0, el.offsetTop - panel.current.clientHeight / 3)
  }, [open, shown])
  if (!shown) return null
  const c = pal()
  const pw = Math.min(340, Math.max(220, window.innerWidth - 64))
  return (
    <div className="drawer-back" style={{ background: `rgba(0,0,0,${(150 / 255) * t0})` }} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div ref={panel} className="drawer-panel" style={{ width: pw, left: -pw + pw * t0, background: map('#090603') }}>
        <div style={{ height: 8 }} />
        {TABS.map((tb, i) => (
          <div key={tb.id} style={{ marginBottom: 6 }}>
            <div className="drawer-main" style={{ color: i === main ? c.accent : c.text }}>{t('nav', tb.label).toUpperCase()}</div>
            {tb.subs.map((s, j) => (
              <div key={s.id} className={`drawer-sub${i === main && j === sub ? ' on' : ''}`} onPointerDown={() => preloadPage(pageId(tb.id, s.id))} onClick={() => { onPick(i, j); onClose() }}>{t('nav', s.label).toUpperCase()}</div>
            ))}
          </div>
        ))}
        <div style={{ height: 8 }} />
      </div>
    </div>
  )
}
