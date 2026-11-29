// The cube's EVALUATION dialog (the Qt app's CubeCard::editEvaluation): evaluation mode on/off and its UTC moment, blind
// trials, the evaluation protocol (period, horizon, decisions, repeats, trials; probe its memory / run), the forward test.
// The text and fields scroll above OK / Cancel at every size.
import { useEffect, useState } from 'react'
import * as ai from '../../../api/ai'
import { tr } from '../common'

const isoUtc = (secs: number) => new Date(secs * 1000).toISOString().slice(0, 16)   // "2026-11-22T00:00"
const dayUtc = (secs: number) => new Date(secs * 1000).toISOString().slice(0, 10)
const fromIso = (v: string) => (v ? Math.floor(Date.parse(v + (v.length <= 10 ? 'T00:00:00Z' : ':00Z')) / 1000) : 0)

// Qt's QDateTimeEdit / QDateEdit with displayFormat "yyyy-MM-dd HH:mm 'UTC'" / "yyyy-MM-dd" and a calendar popup: the field
// shows the ISO form whatever the system's locale (a browser's date input would show it as the locale writes dates), the
// popup is the system's picker (a transparent native input over the ▾). `value`: "2026-11-22T00:00" or "2026-11-22".
function IsoDate({ value, onChange, time, disabled, max }: { value: string; onChange: (v: string) => void; time?: boolean; disabled?: boolean; max?: string }) {
  const shown = time ? value.replace('T', ' ') : value
  const [text, setText] = useState(shown)
  useEffect(() => setText(shown), [shown])
  const re = time ? /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})$/ : /^(\d{4})-(\d{2})-(\d{2})$/
  const commit = (t: string) => {
    const v = t.trim().replace(' ', 'T')
    if (!re.test(t.trim()) || !Number.isFinite(fromIso(v))) { setText(shown); return }
    onChange(max && v > max ? max : v)
  }
  return (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, position: 'relative', alignSelf: 'flex-start', opacity: disabled ? 0.5 : 1 }}>
      <input className="ai-edit" disabled={disabled} value={text} onChange={(e) => setText(e.target.value)} onBlur={(e) => commit(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter') commit((e.target as HTMLInputElement).value) }} style={{ width: time ? 150 : 110 }} />
      {time ? <span style={{ font: '12px var(--mono)', color: 'var(--text-dim)' }}>UTC</span> : null}
      <span style={{ position: 'relative', width: 18, textAlign: 'center', color: 'var(--text-dim)', fontSize: 10 }}>▾
        <input type={time ? 'datetime-local' : 'date'} disabled={disabled} value={value} max={max} onChange={(e) => e.target.value && onChange(e.target.value)}
          style={{ position: 'absolute', inset: 0, opacity: 0, width: '100%', cursor: disabled ? 'default' : 'pointer' }} />
      </span>
    </span>
  )
}

export default function EvalDialog({ env, slot, phone, onClose, onChat }: { env: number; slot?: ai.SlotView; phone: boolean; onClose: () => void; onChat: () => void }) {
  const now = Math.floor(Date.now() / 1000)
  const cur = slot?.asOf ?? 0
  const [on, setOn] = useState(cur > 0)
  const [when, setWhen] = useState(isoUtc(cur > 0 ? cur : Math.floor(now / 86400) * 86400 - 7 * 86400))
  const [blind, setBlind] = useState(!!slot?.blind)
  const [st, setSt] = useState<ai.EvalStatus | null>(null)
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [horizon, setHorizon] = useState(4)
  const [count, setCount] = useState(10)
  const [repeats, setRepeats] = useState(1)
  const [mode, setMode] = useState(0)
  const [step, setStep] = useState(6)
  const [err, setErr] = useState('')
  useEffect(() => {
    ai.evalStatus(env).then((s) => {
      setSt(s)
      const last = s.lastBar || now
      setFrom(dayUtc(last - 15 * 86400)); setTo(dayUtc(last - 2 * 86400))
    }).catch(() => {})
  }, [env])
  const market = st?.market ?? 'BINANCE:BTCUSDT'
  const ok = () => { ai.setAsOf(env, on ? Math.min(now, fromIso(when)) : 0, on && blind).finally(onClose) }
  const started = (why: string | null) => { if (why) setErr(why); else onChat() }
  const running = !!st?.running
  const fRunning = !!st?.forwardRunning
  return (
    <div className="dw-modal-back" onMouseDown={onClose}>
      <div className="dw-modal ev" onMouseDown={(e) => e.stopPropagation()} style={phone ? { width: 'calc(100vw - 24px)', minWidth: 0 } : undefined}>
        <div className="ev-in">
          <h2 style={{ margin: 0 }}>{tr('Evaluation mode · environment %1', env + 1)}</h2>
          <p>{tr("The environment's tools answer as of the date below, as if it were then: the bars closed by that time, the order flow stored up to it, the macro facts published by then, backtests on the history before it. A later date asked is refused, and the tools that only know the present (prices, news, the live book, the pages) are off. The model is told the date; the tools enforce it. Its own memory of later events is not erased: compare with dates after its training.")}</p>
          <label><input type="checkbox" checked={on} onChange={(e) => setOn(e.target.checked)} />{tr('Evaluation mode on')}</label>
          <IsoDate time disabled={!on} value={when} max={isoUtc(now)} onChange={setWhen} />
          <label style={{ opacity: on ? 1 : 0.5 }}><input type="checkbox" disabled={!on} checked={blind} onChange={(e) => setBlind(e.target.checked)} />{tr("Blind: dates shifted, the market's name and price level masked")}</label>
          <div style={{ height: 10 }} />
          <h3>{tr('Evaluation protocol')}</h3>
          <p>{tr("At each moment of the period, the clock is set there (a fresh conversation) and the model decides LONG, SHORT or FLAT for the next hours with its tools; Deepwater scores each decision on the stored 1-hour bars after costs, against buy & hold, the trend rule, flat and an ML model without LLM. Probe the model's memory first: only the decisions after the last month it remembers count (tier A). Each decision is a full answer of the model: a dozen take several minutes.")}</p>
          <div className="ev-form" style={phone ? { gridTemplateColumns: '1fr' } : undefined}>
            <span>{tr('Market')}</span><span style={{ color: 'var(--text)' }}>{market + tr(' (1-hour bars, 15 bp a side)')}</span>
            <span>{tr('From')}</span><IsoDate value={from} onChange={setFrom} />
            <span>{tr('To')}</span><IsoDate value={to} onChange={setTo} />
            <span>{tr('Horizon')}</span>
            <select className="ai-edit" value={horizon} onChange={(e) => setHorizon(Number(e.target.value))}>{[1, 4, 12, 24].map((h) => <option key={h} value={h}>{tr('%1 h', h)}</option>)}</select>
            <span>{tr('Decisions')}</span><input className="ai-edit" type="number" min={2} max={60} value={count} onChange={(e) => setCount(Math.max(2, Math.min(60, Number(e.target.value) || 2)))} />
            <span>{tr('Repeats')}</span><input className="ai-edit" type="number" min={1} max={5} value={repeats} onChange={(e) => setRepeats(Math.max(1, Math.min(5, Number(e.target.value) || 1)))} />
            <span>{tr('Trials')}</span>
            <select className="ai-edit" value={mode} onChange={(e) => setMode(Number(e.target.value))}>
              <option value={0}>{tr('named')}</option><option value={1}>{tr('blind')}</option><option value={2}>{tr('both, at each moment')}</option>
            </select>
          </div>
          <p>{st && st.frontier > 0 ? tr('Memory probed: last month it remembers: %1.', st.lastKnown) : tr('Memory not probed yet for this environment.')}</p>
          <div className="ev-row" style={phone ? { flexDirection: 'column', alignItems: 'stretch' } : undefined}>
            <button className="dw-btn" disabled={running} onClick={() => ai.evalProbe(env).then(started)}>{tr('Probe its memory')}</button>
            <button className="dw-btn" onClick={() => {
              if (running) { ai.evalStop().then(onClose); return }
              ai.evalRun({ env, market, horizonHours: horizon, from: fromIso(from), to: fromIso(to), decisions: count, repeats, mode, costBp: 15 }).then(started)
            }}>{running ? tr('Stop the evaluation') : tr('Run the evaluation')}</button>
          </div>
          <div style={{ height: 8 }} />
          <h3>{tr('Forward test (tier C)')}</h3>
          <p>{tr('The same question asked in the present, now and then every few hours while Deepwater runs (the horizon and the number of decisions above): no memory of the model can know what follows. Each decision is scored once its horizon has passed; a time missed (Deepwater closed, the environment busy or in evaluation mode) counts as missed, never asked late. Keep the same model and skills throughout: a change is reported.')}</p>
          <p>{st?.forward || tr('No forward test in this environment.')}</p>
          <div className="ev-row" style={phone ? { flexDirection: 'column', alignItems: 'stretch' } : undefined}>
            <label style={{ gap: 6 }}><input className="ai-edit" type="number" min={1} max={72} value={step} onChange={(e) => setStep(Math.max(1, Math.min(72, Number(e.target.value) || 1)))} style={{ width: 70 }} />{tr(' h between decisions')}</label>
            <button className="dw-btn" onClick={() => {
              if (fRunning) { ai.evalStopForward(env).then(onClose); return }
              ai.evalForward({ env, market, horizonHours: horizon, decisions: count, costBp: 15 }, step).then(started)
            }}>{fRunning ? tr('Stop the forward test') : tr('Start the forward test')}</button>
          </div>
          {err ? <p style={{ color: 'var(--down)' }}>{err}</p> : null}
        </div>
        <div className="ev-foot">
          <button className="dw-btn" onClick={onClose}>{tr('Cancel')}</button>
          <button className="dw-btn primary" onClick={ok}>OK</button>
        </div>
      </div>
    </div>
  )
}
