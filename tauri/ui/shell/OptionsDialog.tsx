// Options (gear, Cmd+, and macOS's Deepwater › Settings…): the Qt app's OptionsDialog, in categories chosen in a
// sidebar on the left (a row of tabs under the title on a phone):
//   GENERAL     language, menu (classic header or always the ☰ accordion: setting `ui.menu`), the side drawer (`ui.drawer`)
//   APPEARANCE  theme (each card drawn in its own theme's colours), zoom
//   DATA        data kept fresh in the background and while the app is closed (the daemon), the daily backup
//   ALERTS      system notifications
//   KEYMAP      the keyboard shortcuts (KeymapSection; not on a phone)
//   PRESETS     tabs, filters and watchlist saved by name (PresetsSection)
// Changes apply immediately and are saved. Esc closes. The dialog reopens on the last category. Its size follows the
// window (860 x 680 at most) and the category's content scrolls inside it.
import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { TipBox } from '../kit'
import { mobileOs } from '../core/touch'
import { t, lang, setLang } from '../core/i18n'
import { THEMES, current, setTheme, useThemeRevision, pal, map, alpha } from '../core/theme'
import { useEvent, useRpc } from '../core/page'
import { touchEnabled } from '../core/touch'
import { openPath, inTauri } from '../core/ipc'
import * as app from '../api/app'
import { LEVELS, saved as savedZoom, choose as chooseZoom } from './zoom'
import { KeymapSection } from './KeymapSection'
import { PresetsSection } from './PresetsSection'
import { askNotifications } from './notify'
import { keysOf, label as keyLabel } from './keymap'
import { useSetting } from '../core/settings'
import './help.css'

const otr = (s: string, ...a: unknown[]) => t('options', s, ...a)
const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
const isWin = /Win/.test(navigator.platform)
// iOS / Android: no daily copy (it would fill the phone's storage unseen, the Qt app's Backup::start)
// (an iPad's webview says "Macintosh": mobileOs knows it by its touch points)
const isMobile = mobileOs()
// a phone: no keyboard to map (an iPad can have one: it keeps the keymap)
const isTouchOnly = /iPhone|Android/.test(navigator.userAgent)

/** The menu choice's picture: tabs in a row, or the ☰ with its folded list. */
type Cat = 'general' | 'appearance' | 'data' | 'alerts' | 'keymap' | 'presets'
const CATS: { id: Cat; label: string }[] = [
  { id: 'general', label: 'GENERAL' }, { id: 'appearance', label: 'APPEARANCE' }, { id: 'data', label: 'DATA' },
  { id: 'alerts', label: 'ALERTS' }, { id: 'keymap', label: 'KEYMAP' }, { id: 'presets', label: 'PRESETS' },
]
let lastCat: Cat = 'general'   // for the session: the dialog reopens where it was left

/** The categories' pictures in the sidebar (16 px, the current colour). */
function CatGlyph({ id }: { id: Cat }) {
  const p = { width: 16, height: 16, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.3, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const }
  switch (id) {
    case 'general': return <svg {...p}><line x1={2} y1={4} x2={14} y2={4} /><line x1={2} y1={8} x2={14} y2={8} /><line x1={2} y1={12} x2={14} y2={12} /><circle cx={5} cy={4} r={1.6} fill="var(--opt-bg)" /><circle cx={11} cy={8} r={1.6} fill="var(--opt-bg)" /><circle cx={7} cy={12} r={1.6} fill="var(--opt-bg)" /></svg>
    case 'appearance': return <svg {...p}><circle cx={8} cy={8} r={6} /><path d="M8 2a6 6 0 0 0 0 12z" fill="currentColor" /></svg>
    case 'data': return <svg {...p}><ellipse cx={8} cy={3.5} rx={5.5} ry={2} /><path d="M2.5 3.5v9c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2v-9" /><path d="M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2" /></svg>
    case 'alerts': return <svg {...p}><path d="M4 11V7a4 4 0 0 1 8 0v4l1.2 1.5H2.8z" /><path d="M6.5 14a1.6 1.6 0 0 0 3 0" /></svg>
    case 'keymap': return <svg {...p}><rect x={1.5} y={4} width={13} height={8.5} rx={1.2} /><line x1={4} y1={7} x2={4.5} y2={7} /><line x1={7} y1={7} x2={7.5} y2={7} /><line x1={10} y1={7} x2={10.5} y2={7} /><line x1={5} y1={10} x2={11} y2={10} /></svg>
    case 'presets': return <svg {...p}><path d="M4 2h8v12l-4-3-4 3z" /></svg>
  }
}

function MenuGlyph({ accordion, color }: { accordion: boolean; color: string }) {
  return (
    <svg width="26" height="16" viewBox="0 0 26 16" fill="none" stroke={color} strokeWidth="1.4" strokeLinecap="round">
      {accordion
        ? <>{[3, 8, 13].map((y) => <line key={y} x1={1} y1={y} x2={9} y2={y} />)}<line x1={13} y1={3} x2={25} y2={3} /><line x1={15} y1={8} x2={25} y2={8} /><line x1={15} y1={13} x2={25} y2={13} /></>
        : <>{[1, 10, 19].map((x) => <rect key={x} x={x} y={4} width={6} height={4} rx={0.5} />)}<line x1={1} y1={13} x2={25} y2={13} /></>}
    </svg>
  )
}

export function OptionsDialog({ onClose }: { onClose: () => void }) {
  useThemeRevision()
  const c = pal()
  const recording = useRef(false)   // the keymap is recording a key: Esc cancels that, not the dialog
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight })
  useEffect(() => { const f = () => setSize({ w: window.innerWidth, h: window.innerHeight }); window.addEventListener('resize', f); return () => window.removeEventListener('resize', f) }, [])
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape' && !recording.current) { e.stopPropagation(); onClose() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [onClose])
  const bg = useRpc<boolean>('background.get', null, [])
  const daemon = useRpc<app.DaemonState>('daemon.status', null, [])
  const alerts = useRpc<app.AlertSettings>('alerts.get', null, [])
  const backup = useRpc<app.BackupStatus>('backup.status', null, [])
  useEvent('backup', () => backup.reload())
  const [zoom, setZoom] = useState(savedZoom())
  // dragged by its title row (not on a phone: it fills the width there; nor on a touch screen), as the Qt dialog
  const [off, setOff] = useState({ x: 0, y: 0 })
  const drag = useRef<{ x: number; y: number } | null>(null)
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  useEffect(() => {
    const move = (e: MouseEvent) => { const d = drag.current; if (d) setOff({ x: e.clientX - d.x, y: e.clientY - d.y }) }
    const up = () => { drag.current = null }
    window.addEventListener('mousemove', move); window.addEventListener('mouseup', up)
    return () => { window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up) }
  }, [])
  const [cat, setCatState] = useState<Cat>(lastCat)
  const setCat = (c: Cat) => { lastCat = c; setCatState(c); paneRef.current?.scrollTo({ top: 0 }) }
  const paneRef = useRef<HTMLDivElement>(null)
  const cats = CATS.filter((x) => !(x.id === 'keymap' && isTouchOnly))
  const shown = cats.some((x) => x.id === cat) ? cat : 'general'
  // a phone or a narrow window: the categories in a row under the title; otherwise a sidebar on the left
  const phoneLayout = size.w < 760
  const w = phoneLayout ? size.w - 16 : Math.min(860, size.w - 48)
  const h = Math.min(680, size.h - 16)
  const SIDE = 188
  const cw = phoneLayout ? w : w - SIDE - 1   // the content's width
  const narrow = cw < 560
  const pad = narrow ? 16 : 26
  const half = (cw - 2 * pad - 10) / 2
  const fr = lang() === 'fr'
  const card = (on: boolean): React.CSSProperties => ({ borderColor: on ? c.accent : undefined, background: on ? c.accentDim : undefined, color: on ? c.accent : undefined })
  useSetting('ui.keymap', null)   // the zoom's keys below follow the keymap
  const [menuMode, setMenuMode] = useSetting<string>('ui.menu', 'classic')
  const [drawerOn, setDrawerOn] = useSetting<boolean>('ui.drawer', false)
  const zoomKeys = (['zoom.in', 'zoom.out', 'zoom.reset'] as const).map((id) => keysOf(id)[0]).filter(Boolean).map(keyLabel)
  const zoomHint = zoomKeys.length ? otr('Size of the whole interface (%1).', zoomKeys.join(' / ')) : otr('Size of the whole interface.')
  const b = backup.data
  const lastCopy = b?.last ? new Date(b.last) : null
  const backupHint = b?.running ? otr('Copying…') : b?.error ? b.error
    : otr('Settings, journal and records, copied once a day on this computer; the last 14 days are kept.') + ' ' +
      (lastCopy ? otr('Last copy: %1.', `${lastCopy.getDate()} ${new Intl.DateTimeFormat(fr ? 'fr-FR' : 'en-US', { month: 'short' }).format(lastCopy)} ${String(lastCopy.getHours()).padStart(2, '0')}:${String(lastCopy.getMinutes()).padStart(2, '0')}`) : otr('No copy yet.'))
  const alertHint = isWin ? otr('A Windows notification when a figure is published or when something is wrong with the data. Never on prices.')
    : otr('A system notification when a figure is published or when something is wrong with the data. Never on prices.')
  const daemonOn = daemon.data?.enabled !== false
  const daemonLast = daemon.data?.status?.last ? new Date(daemon.data.status.last) : null
  const phone = daemon.data?.mode === 'ios-background' || daemon.data?.mode === 'android-work'
  const daemonHint = (phone
    ? otr('When the phone allows it (about every 30 minutes, more often for the apps you use most), Deepwater fetches the calendar, the news (their images, and their translation on iPhone) and the central banks in the background.')
    : otr('A light background process started with your session: no window, about 45 MB, asleep between refreshes. It records the calendar\'s results, the news (their images and their translation, ready when you open the feed) and the central banks while Deepwater is closed, and stops while it is open.'))
    + ' ' + (daemonLast ? otr('Last background refresh: %1.', `${daemonLast.getDate()} ${new Intl.DateTimeFormat(fr ? 'fr-FR' : 'en-US', { month: 'short' }).format(daemonLast)} ${String(daemonLast.getHours()).padStart(2, '0')}:${String(daemonLast.getMinutes()).padStart(2, '0')}`) : otr('No background refresh yet.'))
  const toggle = (text: string, on: boolean, click: () => void) => (
    <button className={`opt-btn${on ? ' on' : ''}`} onClick={click} style={{ height: 46, width: '100%', padding: `0 ${narrow ? 12 : 16}px`, font: `700 ${narrow ? 11 : 12}px var(--mono)`, letterSpacing: 1 }}>
      <span style={{ flex: 1, minWidth: 0, textAlign: 'left', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{text}</span>
      <span style={{ font: '500 10px var(--mono)', letterSpacing: 1.5, color: on ? alpha(c.accent, 200) : c.textMute }}>{on ? otr('ON') : otr('OFF')}</span>
    </button>
  )
  const button = (text: string, click: () => void) => (
    <button className="opt-btn" onClick={click} style={{ height: 46, flex: 1, justifyContent: 'center', font: `700 ${narrow ? 10 : 11}px var(--mono)`, letterSpacing: 1 }}>{text}</button>
  )
  const section = (label: string, hint: string) => <><div className="opt-label">{label}</div><div className="opt-hint">{hint}</div></>
  const note = <div style={{ font: '11px/1.45 var(--sans)', color: c.textFaint }}>{otr('Changes apply immediately and are saved.  Esc closes.')}</div>
  return (
    <div className="dw-dlg-back" style={{ background: 'transparent', ['--opt-bg' as string]: map('#0e0a05') } as React.CSSProperties} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="dw-dlg" style={{ width: w, height: h, background: map('#0b0804'), transform: off.x || off.y ? `translate(${off.x}px, ${off.y}px)` : undefined }}>
        <i className="br tl" /><i className="br br2" />
        <div className="dw-dlg-title" style={{ padding: `0 ${phoneLayout ? 16 : 26}px` }}
          onMouseDown={(e) => { if (!phoneLayout && !touchEnabled() && !(e.target as HTMLElement).closest('button')) { drag.current = { x: e.clientX - off.x, y: e.clientY - off.y }; e.preventDefault() } }}>
          <i className="dot" /><span className="t" style={{ marginLeft: 5 }}>{otr('OPTIONS')}</span><span style={{ flex: 1 }} />
          <button className="help-x" onClick={onClose}><svg width="14" height="14" viewBox="-7 -7 14 14" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><line x1={-6} y1={-6} x2={6} y2={6} /><line x1={6} y1={-6} x2={-6} y2={6} /></svg></button>
        </div>
        <div className={`opt-frame${phoneLayout ? ' row' : ''}`}>
          <nav className="opt-cats" style={phoneLayout ? undefined : { width: SIDE }}>
            {cats.map((x) => (
              <button key={x.id} className={`opt-cat${shown === x.id ? ' on' : ''}`} onClick={() => setCat(x.id)}>
                <CatGlyph id={x.id} /><span>{otr(x.label)}</span>
              </button>
            ))}
            {phoneLayout ? null : <div style={{ flex: 1 }} />}
            {phoneLayout ? null : <div style={{ padding: '0 6px 4px' }}>{note}</div>}
          </nav>
          <div ref={paneRef} className="opt-pane" style={{ padding: `26px ${pad}px 22px` }}>
            {shown === 'general' ? <>
              <div className="opt-section">{section(otr('LANGUAGE'), otr('Interface language. Numbers keep the 1,234.56 format.'))}</div>
              <div style={{ display: 'flex', gap: 10 }}>
                {(['en', 'fr'] as const).map((l) => {
                  const on = (l === 'fr') === fr
                  return (
                    <button key={l} className={`opt-btn${on ? ' on' : ''}`} onClick={() => setLang(l)} style={{ width: half, height: 46, padding: `0 ${narrow ? 12 : 16}px`, font: `700 13px var(--mono)`, letterSpacing: narrow ? 1 : 1.5 }}>
                      <span style={{ flex: 1, textAlign: 'left' }}>{l === 'en' ? 'ENGLISH' : 'FRANÇAIS'}</span>
                      <span style={{ font: '500 10px var(--mono)', letterSpacing: 1.5, color: on ? alpha(c.accent, 170) : c.textMute }}>{l.toUpperCase()}</span>
                    </button>
                  )
                })}
              </div>
              {isTouchOnly ? null : <>
                <div className="opt-section">{section(otr('MENU'), otr('Classic: the tabs along the top, folded into the ☰ menu when the window is narrow or on a phone. Accordion: always the ☰ menu, whatever the window\'s size.'))}</div>
                <div style={{ display: 'flex', gap: 10 }}>
                  {(['classic', 'accordion'] as const).map((m) => {
                    const on = menuMode === m
                    return (
                      <button key={m} className={`opt-btn${on ? ' on' : ''}`} onClick={() => setMenuMode(m)} style={{ width: half, height: 46, padding: `0 ${narrow ? 12 : 16}px`, font: `700 13px var(--mono)`, letterSpacing: narrow ? 1 : 1.5 }}>
                        <span style={{ flex: 1, textAlign: 'left' }}>{m === 'classic' ? otr('CLASSIC') : otr('ACCORDION')}</span>
                        <MenuGlyph accordion={m === 'accordion'} color={on ? c.accent : c.textMute} />
                      </button>
                    )
                  })}
                </div>
              </>}
              <div className="opt-section">{section(otr('SIDE DRAWER'), otr('Tools at the edge of the window, over whatever page is shown: Notes for now. A click on a handle opens its tool. In edit mode (the pencil), drag the handles to the left or right edge.'))}</div>
              {toggle(otr('Show the side drawer'), drawerOn, () => setDrawerOn(!drawerOn))}
            </> : null}
            {shown === 'appearance' ? <>
              <div className="opt-section">{section(otr('THEME'), otr('Colours of the whole application. Hover a theme for its description.'))}</div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '8px 10px' }}>
                {THEMES.map((th) => {
                  const r = th.roles, on = th.id === current().id
                  const kind = th.id === 'deepwater' ? otr('DEFAULT') : th.dark ? otr('DARK') : otr('LIGHT')
                  const sw = [r.panel, r.accent, r.up, r.down, r.text]
                  return (
                    <button key={th.id} className={`opt-theme${on ? ' on' : ''}`} onClick={() => setTheme(th.id)}
                      onMouseEnter={(e) => setTip({ x: e.clientX, y: e.clientY, text: t('theme', th.description) })}
                      onMouseMove={(e) => setTip({ x: e.clientX, y: e.clientY, text: t('theme', th.description) })} onMouseLeave={() => setTip(null)}
                      style={{ position: 'relative', height: narrow ? 58 : 54, background: r.background, borderRadius: 3, cursor: 'pointer', padding: 0, textAlign: 'left' }}>
                      {narrow ? <>
                        <span style={{ position: 'absolute', left: 10, top: 8, right: 24, font: '700 12px var(--mono)', letterSpacing: 1, color: r.accent, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{t('theme', th.name).toUpperCase()}</span>
                        <span style={{ position: 'absolute', left: 10, top: 34, display: 'flex', gap: 3 }}>{sw.map((x, i) => <i key={i} style={{ width: 10, height: 10, borderRadius: 2, background: x, border: `1px solid ${r.panelLine}` }} />)}</span>
                        <span style={{ position: 'absolute', right: 8, top: 33, font: '500 9px var(--mono)', letterSpacing: 1, color: r.textDim }}>{kind}</span>
                      </> : <>
                        <span style={{ position: 'absolute', left: 12, top: 12, display: 'flex', gap: 3 }}>{sw.map((x, i) => <i key={i} style={{ width: 12, height: 12, borderRadius: 2, background: x, border: `1px solid ${r.panelLine}` }} />)}</span>
                        <span style={{ position: 'absolute', left: 12 + 5 * 15 + 8, top: 10, font: '700 12px var(--mono)', letterSpacing: 1.5, color: r.accent }}>{t('theme', th.name).toUpperCase()}</span>
                        <span style={{ position: 'absolute', left: 12, top: 32, font: '500 9px var(--mono)', letterSpacing: 1.2, color: r.textDim }}>{kind}</span>
                      </>}
                      {on ? <svg style={{ position: 'absolute', right: narrow ? 6 : 12, top: narrow ? 12 : 20 }} width="16" height="14" viewBox="-8 -7 16 14" fill="none" stroke={r.accent} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><polyline points="-6,0 -2,4 6,-5" /></svg> : null}
                    </button>
                  )
                })}
              </div>
              <div className="opt-section">{section(otr('ZOOM'), zoomHint)}</div>
              <div style={{ display: 'flex', gap: 8 }}>
                {LEVELS.map((z) => (
                  <button key={z} className={`opt-btn${z === zoom ? ' on' : ''}`} onClick={() => { chooseZoom(z); setZoom(z) }}
                    style={{ flex: 1, height: 40, justifyContent: 'center', font: '700 12px var(--mono)', letterSpacing: 1 }}>{z} %</button>
                ))}
              </div>
            </> : null}
            {shown === 'data' ? <>
              <div className="opt-section">{section(otr('IN THE BACKGROUND'), otr('Quotes every minute, news and calendar at each source\'s own pace, even when their page is not shown. A little more battery and network.'))}</div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {toggle(otr('Keep data fresh when its page is not shown'), bg.data !== false, async () => { await app.backgroundSet(bg.data === false); bg.reload() })}
                {toggle(otr('Keep data fresh while Deepwater is closed'), daemonOn, async () => { await app.daemonSetEnabled(!daemonOn); daemon.reload() })}
                <div className="opt-hint">{daemonHint}</div>
              </div>
              {isMobile ? null : <>
                <div className="opt-section">{section(otr('BACKUP'), backupHint)}</div>
                <div style={{ display: 'flex', gap: 10 }}>
                  {button(otr('COPY NOW'), () => { app.backupRun().then(() => backup.reload()) })}
                  {button(otr('OPEN THE FOLDER'), async () => { const f = await app.backupFolder(); if (inTauri) openPath(f); else console.info('[backup] folder', f) })}
                </div>
              </>}
            </> : null}
            {shown === 'alerts' ? <>
              <div className="opt-section">{section(otr('ALERTS'), alertHint)}</div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {toggle(otr('Results of high-impact releases'), !!alerts.data?.results, async () => { const on = !alerts.data?.results; if (on) await askNotifications(); await app.alertsSet('results', on); alerts.reload() })}
                {toggle(otr('Problems found by the data check'), !!alerts.data?.problems, async () => { const on = !alerts.data?.problems; if (on) await askNotifications(); await app.alertsSet('problems', on); alerts.reload() })}
                <div style={{ display: 'flex', gap: 10 }}>
                  <div style={{ flex: 1 }}>{toggle(otr('Sound'), !!alerts.data?.sound, async () => { await app.alertsSet('sound', !alerts.data?.sound); alerts.reload() })}</div>
                  {button(otr('TRY ONE'), async () => { await askNotifications(); await app.alertsTry() })}
                </div>
              </div>
            </> : null}
            {shown === 'keymap' ? <>
                <div className="opt-section">{section(otr('KEYMAP'), otr('The keyboard shortcuts of the whole window. Click a key, then press the new one; + adds a key, ✕ removes one, ↺ brings back the default. Esc cancels.'))}</div>
                <KeymapSection narrow={narrow} recording={recording} />
            </> : null}
            {shown === 'presets' ? <>
              <div className="opt-section">{section(otr('PRESETS'), otr('A preset keeps the tabs shown and hidden, the pages\' filters and the watchlist. Save the current ones under a name; load a preset to put them back.'))}</div>
              <PresetsSection narrow={narrow} />
            </> : null}
            {phoneLayout ? <div style={{ marginTop: 22 }}>{note}</div> : null}
          </div>
        </div>
      </div>
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </div>
  )
}
