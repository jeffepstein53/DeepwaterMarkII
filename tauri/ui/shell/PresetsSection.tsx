// Options › Presets (shell/presets): a name and SAVE (REPLACE when a preset has that name) keep the current tabs,
// filters and watchlist; each preset saved has LOAD and DELETE (a second click confirms it).
import { useState } from 'react'
import { t, lang } from '../core/i18n'
import { useSetting } from '../core/settings'
import { pal } from '../core/theme'
import { presets, savePreset, loadPreset, deletePreset } from './presets'

const otr = (s: string, ...a: unknown[]) => t('options', s, ...a)

export function PresetsSection({ narrow }: { narrow: boolean }) {
  const c = pal()
  useSetting('ui.presets', null)   // redrawn when the list changes
  const list = presets()
  const [name, setName] = useState('')
  const [armed, setArmed] = useState<string | null>(null)   // the preset whose DELETE waits for its confirmation
  const [note, setNote] = useState('')
  const n = name.trim()
  const taken = !!n && list.some((p) => p.name.toLowerCase() === n.toLowerCase())
  const save = () => {
    if (!n) return
    const replaced = savePreset(n)
    setNote(replaced ? otr('“%1” replaced.', n) : otr('“%1” saved.', n))
    setName(''); setArmed(null)
  }
  const when = (iso: string) => {
    const d = new Date(iso)
    if (!Number.isFinite(d.getTime())) return ''
    return new Intl.DateTimeFormat(lang() === 'fr' ? 'fr-FR' : 'en-US', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }).format(d)
  }
  const btn = (text: string, onClick: () => void, opts: { on?: boolean; disabled?: boolean; w?: number; danger?: boolean } = {}) => (
    <button className={`opt-btn${opts.on ? ' on' : ''}`} onClick={onClick} disabled={opts.disabled}
      style={{ height: 32, width: opts.w, padding: '0 12px', justifyContent: 'center', font: `700 ${narrow ? 10 : 11}px var(--mono)`, letterSpacing: 1,
        opacity: opts.disabled ? 0.4 : 1, cursor: opts.disabled ? 'default' : 'pointer', color: opts.danger ? c.down : undefined, borderColor: opts.danger ? c.down : undefined }}>{text}</button>
  )
  return (
    <div>
      <div style={{ display: 'flex', gap: 10 }}>
        <input value={name} onChange={(e) => { setName(e.target.value); setNote('') }} onKeyDown={(e) => { if (e.key === 'Enter') save() }}
          placeholder={otr('Preset name')} maxLength={60} spellCheck={false} aria-label={otr('Preset name')}
          style={{ flex: 1, minWidth: 0, height: 46, padding: '0 14px', background: 'var(--opt-bg)', border: `1px solid ${c.border}`, borderRadius: 3,
            color: c.text, font: '13px var(--mono)', outline: 'none' }} />
        <button className="opt-btn" onClick={save} disabled={!n}
          style={{ height: 46, width: narrow ? 110 : 140, justifyContent: 'center', font: `700 ${narrow ? 10 : 11}px var(--mono)`, letterSpacing: 1, opacity: n ? 1 : 0.4, cursor: n ? 'pointer' : 'default' }}>
          {taken ? otr('REPLACE') : otr('SAVE')}
        </button>
      </div>
      {note ? <div style={{ font: '11px var(--sans)', color: c.textDim, marginTop: 6 }}>{note}</div> : null}
      <div style={{ marginTop: 10 }}>
        {list.length ? list.map((p) => (
          <div key={p.name} data-preset={p.name} style={{ display: 'flex', alignItems: 'center', gap: 8, borderTop: `1px solid ${c.border}`, padding: '7px 0', flexWrap: narrow ? 'wrap' : 'nowrap' }}>
            <div style={{ flex: 1, minWidth: narrow ? '100%' : 0 }}>
              <div style={{ font: '700 13px var(--mono)', color: c.text, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{p.name}</div>
              <div style={{ font: '10px var(--mono)', color: c.textMute, marginTop: 2 }}>{when(p.saved)}</div>
            </div>
            {btn(otr('LOAD'), () => { loadPreset(p.name); setArmed(null); setNote(otr('“%1” loaded.', p.name)) })}
            {armed === p.name
              ? btn(otr('CONFIRM'), () => { deletePreset(p.name); setArmed(null); setNote(otr('“%1” deleted.', p.name)) }, { danger: true })
              : btn(otr('DELETE'), () => setArmed(p.name))}
          </div>
        )) : <div style={{ borderTop: `1px solid ${c.border}`, padding: '10px 0', font: '12px var(--sans)', color: c.textMute }}>{otr('No preset yet.')}</div>}
      </div>
    </div>
  )
}
