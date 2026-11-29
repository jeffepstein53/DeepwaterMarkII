// Updates (header icon): the Qt app's UpdateDialog over dw-app's updater (update.status / check / install). Switched off
// in 2.5.0 as in the Qt app: no repository is set, nothing is asked.
import { useEffect } from 'react'
import { t, locale } from '../core/i18n'
import { pal, map, useThemeRevision } from '../core/theme'
import { useEvent, useRpc } from '../core/page'
import { openWebLink } from '../core/ipc'
import { parse } from './markdown'
import * as app from '../api/app'
import './help.css'

const utr = (s: string, ...a: unknown[]) => t('update', s, ...a)

export function UpdateDialog({ onClose }: { onClose: () => void }) {
  useThemeRevision()
  const c = pal()
  const { data: u, reload } = useRpc<app.UpdateStatus>('update.status', null, [])
  useEvent('update', reload)
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [onClose])
  const phone = window.innerWidth < 760
  const w = Math.min(560, window.innerWidth - (phone ? 16 : 48))
  if (!u) return null
  const r = u.latest
  let status = '', detail = ''
  let notes = false, bar = false, primary = false, secondary = true
  switch (u.state) {
    case 'idle': case 'checking': status = utr('Looking for a new version…'); detail = utr('Installed: version %1.', u.current); secondary = false; break
    case 'upToDate': {
      const d = u.lastCheck ? new Date(u.lastCheck) : new Date()
      status = utr('Deepwater is up to date.'); detail = utr('Version %1 · checked at %2.', u.current, `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`); break
    }
    case 'available':
      status = utr('Version %1 is available.', r.version); detail = utr('Installed: version %1.', u.current)
      if (r.published) detail += ' ' + utr('Published on %1.', new Intl.DateTimeFormat(locale(), { dateStyle: 'long' }).format(new Date(r.published)))
      // why it is offered the release page instead (the Qt app's UpdateDialog)
      if (!u.canInstallItself)
        detail += '\n' + (u.os === 'android'
          ? utr('Android does not let an app install itself: download the new .apk from its release page and open it.')
          : u.os === 'ios'
          ? utr('iOS does not let an app install itself: install the new version from its release page (Sideloadly, AltStore, or TestFlight).')
          : u.os === 'windows'
            ? utr('This copy runs from the .zip, outside the installed Deepwater: download the new .zip from the release page, or use the installer once.')
            : utr('This copy does not run from the AppImage: install the new version from its release page.'))
      notes = primary = true
      break
    case 'downloading': status = utr('Downloading version %1… %2 %', r.version, Math.round(u.progress * 100)); detail = utr('Deepwater starts again by itself once it is installed.'); notes = bar = true; secondary = false; break
    case 'installing': status = utr('Installing version %1…', r.version); detail = utr('Deepwater starts again by itself once it is installed.'); notes = true; secondary = false; break
    case 'failed': status = utr('The check did not work.'); detail = utr('Installed: version %1.', u.current); break
    case 'off': status = utr('Updates are switched off.'); detail = utr('Installed: version %1.', u.current) + '\n' + utr('Deepwater has no repository to look at: it asks no one for a new version and installs nothing.'); secondary = false; break
  }
  if (u.error) detail += '\n' + u.error
  const h = Math.min(notes ? 560 : 250, window.innerHeight - 16)
  const pad = w < 520 ? 16 : 26
  return (
    <div className="dw-dlg-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="dw-dlg" style={{ width: w, height: h, background: map('#0b0804') }}>
        <i className="br tl" /><i className="br br2" />
        <div className="dw-dlg-title" style={{ margin: `0 ${pad}px`, padding: '0 0 0 0' }}>
          <i className="dot" /><span className="t" style={{ marginLeft: 6 }}>{utr('UPDATE')}</span><span style={{ flex: 1 }} />
          <button className="help-x" onClick={onClose}><svg width="14" height="14" viewBox="-7 -7 14 14" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><line x1={-6} y1={-6} x2={6} y2={6} /><line x1={6} y1={-6} x2={-6} y2={6} /></svg></button>
        </div>
        <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column', padding: `18px ${pad}px ${pad}px` }}>
          <div style={{ font: '600 15px var(--sans)', color: c.text }}>{status}</div>
          <div style={{ font: '12px var(--sans)', color: u.error ? c.warn : c.textDim, whiteSpace: 'pre-wrap', marginTop: 6 }}>{detail}</div>
          {bar ? <div style={{ height: 6, borderRadius: 3, background: c.panelAlt, margin: '14px 0 6px' }}><div style={{ height: 6, borderRadius: 3, background: c.accent, width: `${Math.round(u.progress * 100)}%` }} /></div> : null}
          {notes ? <div className="upd-notes help-text" style={{ flex: 1, marginTop: 14, background: map('#0e0a05') }}
            onClick={(e) => { const a = (e.target as HTMLElement).closest('a'); if (a) { e.preventDefault(); openWebLink(a.getAttribute('data-href') ?? '') } }}
            dangerouslySetInnerHTML={{ __html: parse('notes', r.notes.trim() || utr('No notes for this version.')).html }} /> : <div style={{ flex: 1 }} />}
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 10, marginTop: 14 }}>
            {secondary ? <button className="upd-btn sec" disabled={u.state === 'checking'} onClick={() => app.updateCheck()}>{utr('Check now')}</button> : null}
            {primary ? <button className="upd-btn primary" onClick={() => (u.canInstallItself ? app.updateInstall() : openWebLink(r.page))}>
              {u.canInstallItself ? utr('Install and restart') : utr('Open the release page')}</button> : null}
          </div>
        </div>
      </div>
    </div>
  )
}
