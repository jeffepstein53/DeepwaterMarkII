// Options › Keymap: every window-wide shortcut (shell/keymap) and its keys. A click on a key records a new one in its
// place (the next combination pressed; Esc cancels), + adds one more, ✕ removes one, ↺ brings back the action's own
// keys; a key another action had moves here and the line says so. RESET ALL brings back every default.
import { useEffect, useRef, useState } from 'react'
import { t } from '../core/i18n'
import { useSetting } from '../core/settings'
import { pal } from '../core/theme'
import { ACTIONS, keysOf, isDefault, setKeys, resetAll, comboOf, refusal, label, setRecording, isMac } from './keymap'

const kt = (s: string, ...a: unknown[]) => t('keymap', s, ...a)
type Rec = { id: string; at: number }   // at: the key replaced, or -1 for a new one

/** The keymap's rows. `recording` tells the dialog a key is being recorded (its Esc then cancels that, not the dialog). */
export function KeymapSection({ narrow, recording }: { narrow: boolean; recording: React.MutableRefObject<boolean> }) {
  const c = pal()
  useSetting('ui.keymap', null)   // redrawn when the keymap changes
  const [rec, setRec] = useState<Rec | null>(null)
  const [note, setNote] = useState<{ id: string; text: string; bad?: boolean } | null>(null)
  const recRef = useRef(rec)
  recRef.current = rec
  useEffect(() => {
    recording.current = !!rec
    setRecording(!!rec)
    if (!rec) return
    // first in line (capture, on window): no shortcut, menu or dialog key runs while recording
    const k = (e: KeyboardEvent) => {
      const r = recRef.current
      if (!r) return
      e.preventDefault(); e.stopPropagation()
      if (e.key === 'Escape' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) { setRec(null); setNote(null); return }
      const combo = comboOf(e)
      if (!combo) return   // a modifier alone: wait for the key
      const why = refusal(combo)
      if (why) { setNote({ id: r.id, text: why, bad: true }); return }
      const cur = keysOf(r.id)
      const next = r.at >= 0 ? cur.map((x, i) => (i === r.at ? combo : x)) : [...cur, combo]
      const lost = setKeys(r.id, [...new Set(next)])
      const from = ACTIONS.filter((a) => lost.includes(a.id)).map((a) => a.label())
      setNote(from.length ? { id: r.id, text: kt('%1 was the key of: %2. It is now this one.', label(combo), from.join(', ')) } : null)
      setRec(null)
    }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [rec])
  useEffect(() => () => { recording.current = false; setRecording(false) }, [])
  const chip = (text: string, on: boolean, onClick: () => void, title?: string) => (
    <button className={`opt-btn${on ? ' on' : ''}`} onClick={onClick} title={title}
      style={{ height: 26, padding: '0 8px', font: `700 ${isMac ? 12 : 10}px var(--mono)`, letterSpacing: isMac ? 1 : 0.5, whiteSpace: 'nowrap' }}>{text}</button>
  )
  const small = (text: string, onClick: () => void, title: string) => (
    <button className="opt-btn" onClick={onClick} title={title} aria-label={title}
      style={{ height: 26, width: 26, justifyContent: 'center', font: '12px var(--mono)', padding: 0 }}>{text}</button>
  )
  return (
    <div>
      {ACTIONS.map((a) => {
        const keys = keysOf(a.id)
        const mine = rec?.id === a.id
        return (
          <div key={a.id} data-action={a.id} style={{ borderTop: `1px solid ${c.border}`, padding: '6px 0' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: narrow ? 'wrap' : 'nowrap' }}>
              <span style={{ flex: 1, minWidth: narrow ? '100%' : 0, font: '12px var(--sans)', color: c.text }}>{a.label()}</span>
              {keys.map((k, i) => (
                <span key={k} style={{ display: 'inline-flex', alignItems: 'center' }}>
                  {chip(mine && rec!.at === i ? kt('Press keys…') : label(k), mine && rec!.at === i, () => { setNote(null); setRec(mine && rec!.at === i ? null : { id: a.id, at: i }) }, kt('Click, then press the new keys'))}
                  <button className="kmx" onClick={() => { setRec(null); setNote(null); setKeys(a.id, keys.filter((x) => x !== k)) }} title={kt('Remove this key')} aria-label={kt('Remove this key')}
                    style={{ border: 0, background: 'none', color: c.textMute, cursor: 'pointer', padding: '0 4px', font: '11px var(--mono)' }}>✕</button>
                </span>
              ))}
              {mine && rec!.at < 0 ? chip(kt('Press keys…'), true, () => setRec(null)) : keys.length < 3 ? small('+', () => { setNote(null); setRec({ id: a.id, at: -1 }) }, kt('Add a key')) : null}
              {isDefault(a.id) ? <span style={{ width: 26 }} /> : small('↺', () => { setRec(null); setNote(null); setKeys(a.id, null) }, kt('Back to the default keys'))}
            </div>
            {note?.id === a.id ? <div style={{ font: '11px var(--sans)', color: note.bad ? c.down : c.textDim, marginTop: 4 }}>{note.text}</div> : null}
          </div>
        )
      })}
      <div style={{ display: 'flex', borderTop: `1px solid ${c.border}`, paddingTop: 10 }}>
        <button className="opt-btn" onClick={() => { setRec(null); setNote(null); resetAll() }}
          style={{ height: 36, flex: 1, justifyContent: 'center', font: `700 ${narrow ? 10 : 11}px var(--mono)`, letterSpacing: 1 }}>{kt('RESET ALL')}</button>
      </div>
    </div>
  )
}
