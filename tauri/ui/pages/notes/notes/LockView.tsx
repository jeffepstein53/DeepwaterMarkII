// Notes › Notes: locked notes, as in Apple Notes (the keys and the encryption: crates/dw-account/src/notes/lock.rs).
//   - LockView: a locked note while the notes are locked, in place of the editor (the Notes tab and the side drawer):
//     its title, a lock, the password. Unlocking opens every locked note until Lock now, the app's quit, or 15 minutes
//     without use. The third wrong password shows the hint (as in Apple Notes).
//   - LockDialog: the password asked for an action (lock a note, remove its lock, export it), set the first time a note
//     is locked (twice, with a hint, and the warning that a forgotten password cannot be recovered), or changed.
// The password goes to Rust and is not kept here: the fields are emptied once it is sent.
import { useEffect, useRef, useState } from 'react'
import './lock.css'
import { t } from '../../../core/i18n'
import * as api from '../../../api/notes'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)

/** The answer of a try: '' (done), or the error shown. */
type Try = () => Promise<string>

/** Wrong passwords before the hint shows. */
const HINT_AFTER = 3
/** The password's field and its OK; the hint from the third wrong try. */
function Unlock({ hint, onDone, autoFocus = true }: { hint: string; onDone: () => void; autoFocus?: boolean }) {
  const [pw, setPw] = useState('')
  const [busy, setBusy] = useState(false)
  const [wrong, setWrong] = useState(0)
  const [err, setErr] = useState('')
  const field = useRef<HTMLInputElement>(null)
  const go = async (e?: React.FormEvent) => {
    e?.preventDefault()
    if (!pw || busy) return
    setBusy(true)
    setErr('')
    try {
      const ok = await api.unlock(pw)
      setPw('')
      if (ok) { onDone(); return }
      setWrong((n) => n + 1)
      field.current?.focus()
    } catch (x) { setErr(String(x)) } finally { setBusy(false) }
  }
  return (
    <form className="ntl-form" onSubmit={go}>
      <div className="ntl-row">
        <input ref={field} type="password" className="ntl-input" value={pw} autoFocus={autoFocus} placeholder={nt('Password')} autoComplete="off"
          aria-label={nt('Password')} onChange={(e) => setPw(e.target.value)} disabled={busy} />
        <button type="submit" className="ntl-ok" disabled={!pw || busy}>{busy ? '…' : nt('OK')}</button>
      </div>
      {wrong ? <div className="ntl-err">{nt('Wrong password.')}{hint && wrong >= HINT_AFTER ? ' ' + nt('Hint: %1', hint) : ''}</div> : null}
      {err ? <div className="ntl-err">{err}</div> : null}
    </form>
  )
}

/** A locked note while the notes are locked: in place of the editor. */
export function LockView({ title, hint, back, onUnlocked }: { title: string; hint: string; back?: () => void; onUnlocked: () => void }) {
  return (
    <div className="nt-main ntl-view">
      {back ? <div className="nt-bar"><button className="nt-back" onClick={back}>{nt('‹ NOTES')}</button></div> : null}
      <div className="ntl-center">
        <div className="ntl-icon" aria-hidden>🔒</div>
        <div className="ntl-title">{title || nt('Untitled')}</div>
        <div className="ntl-text">{nt('This note is locked.')}</div>
        <div className="ntl-text dim">{nt('Enter the notes password to view locked notes.')}</div>
        <Unlock hint={hint} onDone={onUnlocked} />
      </div>
    </div>
  )
}

export type LockAsk = 'setup' | 'unlock' | 'change'

/** The password asked in a dialog: `setup` (the first lock), `unlock` (for an action), `change`. */
export function LockDialog({ mode, hint, onDone, onCancel }: { mode: LockAsk; hint: string; onDone: () => void; onCancel: () => void }) {
  const [old, setOld] = useState('')
  const [pw, setPw] = useState('')
  const [again, setAgain] = useState('')
  const [newHint, setNewHint] = useState(mode === 'change' ? hint : '')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState('')
  useEffect(() => {
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') onCancel() }
    window.addEventListener('keydown', esc)
    return () => window.removeEventListener('keydown', esc)
  }, [onCancel])
  const mismatch = !!again && pw !== again
  const hintIsPw = !!pw && newHint.trim() === pw.trim()
  const ready = !!pw && pw === again && !hintIsPw && (mode !== 'change' || !!old)
  const run = (f: Try) => async (e: React.FormEvent) => {
    e.preventDefault()
    if (!ready || busy) return
    setBusy(true)
    setErr('')
    try {
      const msg = await f()
      if (!msg) { setOld(''); setPw(''); setAgain(''); onDone(); return }
      setErr(msg)
    } catch (x) { setErr(String(x)) } finally { setBusy(false) }
  }
  const setup = run(async () => { await api.lockSetup(pw, newHint); return '' })
  const change = run(async () => ((await api.changePassword(old, pw, newHint)) ? '' : nt('The old password is wrong.')))
  const head = mode === 'setup' ? nt('Create a password for locked notes') : mode === 'change' ? nt('Change the notes password') : nt('Enter the notes password')
  return (
    <div className="ntl-back" onPointerDown={(e) => { if (e.target === e.currentTarget) onCancel() }}>
      <div className="ntl-dialog" role="dialog" aria-label={head}>
        <div className="ntl-dhead">🔒 {head}</div>
        {mode === 'unlock' ? (
          <>
            <div className="ntl-text dim">{nt('One password opens every locked note.')}</div>
            <Unlock hint={hint} onDone={onDone} />
            <div className="ntl-actions"><button className="ntl-cancel" onClick={onCancel}>{nt('CANCEL')}</button></div>
          </>
        ) : (
          <form className="ntl-form" onSubmit={mode === 'setup' ? setup : change}>
            {mode === 'setup' ? <div className="ntl-text dim">{nt('One password locks all your locked notes. Their text and attachments are encrypted on this device.')}</div> : null}
            {mode === 'change' ? (
              <label className="ntl-label">{nt('Old password')}
                <input type="password" className="ntl-input" value={old} autoFocus autoComplete="off" onChange={(e) => setOld(e.target.value)} disabled={busy} />
              </label>
            ) : null}
            <label className="ntl-label">{mode === 'change' ? nt('New password') : nt('Password')}
              <input type="password" className="ntl-input" value={pw} autoFocus={mode === 'setup'} autoComplete="off" onChange={(e) => setPw(e.target.value)} disabled={busy} />
            </label>
            <label className="ntl-label">{nt('Verify')}
              <input type="password" className={`ntl-input${mismatch ? ' bad' : ''}`} value={again} autoComplete="off" onChange={(e) => setAgain(e.target.value)} disabled={busy} />
            </label>
            <label className="ntl-label">{nt('Hint (recommended)')}
              <input className={`ntl-input${hintIsPw ? ' bad' : ''}`} value={newHint} maxLength={200} autoComplete="off" onChange={(e) => setNewHint(e.target.value)} disabled={busy} />
            </label>
            {mismatch ? <div className="ntl-err">{nt('The two passwords differ.')}</div> : null}
            {hintIsPw ? <div className="ntl-err">{nt('The hint cannot be the password.')}</div> : null}
            <div className="ntl-warn">{nt('Important: if you forget this password, your locked notes cannot be opened. Nobody, not even Deepwater, can recover it.')}</div>
            {err ? <div className="ntl-err">{err}</div> : null}
            <div className="ntl-actions">
              <button type="button" className="ntl-cancel" onClick={onCancel}>{nt('CANCEL')}</button>
              <button type="submit" className="ntl-ok" disabled={!ready || busy}>{busy ? '…' : mode === 'setup' ? nt('SET PASSWORD') : nt('CHANGE')}</button>
            </div>
          </form>
        )}
      </div>
    </div>
  )
}
