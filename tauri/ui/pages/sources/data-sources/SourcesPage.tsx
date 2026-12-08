// Sources › Data Sources (the Qt app's SourcesPage): every declared source with its live status (active / failing /
// disabled / not contacted yet), what Deepwater takes from it, the pages using it, its terms, a switch to turn it off, and
// the key or account fields of the sources that need one. Keys are saved with sources.setKey and never shown back; the
// Myfxbook password goes once to Myfxbook through the positioning domain (retail.login) and is never stored.
// Phones (< 920 px): one column; the header scrolls with the list, the filter pills become a grid of finger-sized cells.
// Test hooks: DW_SOURCES_FILTER=<0..5>, DW_CHECKS_OPEN=1.
import { useMemo, useRef, useState } from 'react'
import { t } from '../../../core/i18n'
import { pal, alpha, useThemeRevision, onAccent, mix } from '../../../core/theme'
import { hook, useEvent, useInterval, useRpc } from '../../../core/page'
import { PillBar, Tip } from '../../../kit'
import * as api from '../../../api/sources'
import { CheckPanel } from './CheckPanel'
import { accessText, ago, fold, pageNames, paceText, shownSource, statusColor, statusText } from '../common'
import { useSize } from '../../account/ui'
import '../sources.css'

function StatusPill({ s }: { s: api.Status }) {
  const col = statusColor(s)
  return (
    <span style={{ width: 132, height: 22, flex: 'none', display: 'flex', alignItems: 'center' }}>
      <span style={{ height: 17, display: 'inline-flex', alignItems: 'center', gap: 7, padding: '0 8px 0 7px', border: `1px solid ${alpha(col, 120)}`, background: alpha(col, 34),
        borderRadius: 3, font: '700 10px var(--mono)', letterSpacing: 1.4, color: col, whiteSpace: 'nowrap' }}>
        <i style={{ width: 7, height: 7, borderRadius: '50%', background: col, flex: 'none' }} />{statusText(s)}
      </span>
    </span>
  )
}

function Switch({ on, onToggle, phone }: { on: boolean; onToggle: (on: boolean) => void; phone: boolean }) {
  const c = pal()
  return (
    <Tip text={t('sources', 'Turn the source off: Deepwater stops contacting it.')}>
      <button className="src-switch" onClick={() => onToggle(!on)} style={{ width: phone ? 48 : 38, height: phone ? 34 : 20 }}>
        <span style={{ position: 'absolute', left: '50%', top: '50%', width: 36, height: 16, marginLeft: -18, marginTop: -7, borderRadius: 8,
          border: `1px solid ${on ? c.accent : c.border}`, background: on ? alpha(c.accent, 70) : c.panelAlt }}>
          <i style={{ position: 'absolute', top: 1, left: on ? 21 : 1, width: 12, height: 12, borderRadius: '50%', background: on ? c.accent : c.textMute }} />
        </span>
      </button>
    </Tip>
  )
}

function KeyField({ s, phone, reload }: { s: api.SourceRow; phone: boolean; reload: () => void }) {
  const c = pal()
  const [v, setV] = useState('')
  const save = async () => { const k = v.trim(); if (!k) return; await api.setKey(s.keyName, k); setV(''); reload() }
  // SEC EDGAR asks for who runs the program, not a key (crates/dw-equities/src/funds.rs)
  const contact = s.keyName === 'sec'
  return (
    <>
      <div className={`src-field${phone ? ' phone' : ''}`}>
        <input type={contact ? 'text' : 'password'} className="src-input" value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') save() }}
          placeholder={s.hasKey ? t('sources', 'Key saved (hidden) — type a new one to replace it') : contact ? t('sources', 'Your name and e-mail: Firstname Lastname name@example.com') : t('sources', 'Paste your API key')} style={{ minWidth: phone ? 0 : 280 }} />
        <div className="src-buttons">
          <button className="src-btn primary" onClick={save}>{t('sources', 'SAVE KEY')}</button>
          {s.hasKey ? <button className="src-btn" onClick={async () => { await api.setKey(s.keyName, ''); reload() }}>{t('sources', 'REMOVE')}</button> : null}
        </div>
        <span style={{ font: '10px var(--mono)', color: c.textDim, whiteSpace: 'nowrap' }}>{s.hasKey ? t('sources', '● KEY SAVED') : t('sources', '○ NO KEY')}</span>
      </div>
      <div style={{ font: '11px var(--sans)', color: c.textMute }}>
        {t('sources', 'Stored on this computer only (settings key keys.%1), never shown back. Used from the next refresh of the pages that read it.', s.keyName)}
      </div>
    </>
  )
}

function AccountFields({ retail, phone, reload }: { retail: api.Retail; phone: boolean; reload: () => void }) {
  const c = pal()
  const [email, setEmail] = useState(retail.email ?? '')
  const [pw, setPw] = useState('')
  const [err, setErr] = useState('')
  const connected = retail.state === 'connected'
  const connect = async () => {
    if (!email.trim() || !pw) return
    setErr('')
    try { await api.retailLogin(email.trim(), pw) } catch (e) { setErr(String((e as Error).message ?? e)) }
    setPw('')   // the password is sent once and forgotten
    reload()
  }
  let st = '', col = c.textDim
  if (!retail.available) { st = 'Myfxbook login not available in this build (the positioning domain provides retail.state / retail.login)'; col = c.textMute }
  else if (retail.state === 'connected') { st = t('sources', '● CONNECTED'); col = c.up }
  else if (retail.state === 'loggingIn') st = t('sources', '… CONNECTING')
  else if (retail.state === 'expired') { st = t('sources', '○ SESSION EXPIRED — CONNECT AGAIN'); col = c.warn }
  else if (retail.state === 'error') { st = t('sources', '✕ %1', retail.message); col = c.down }
  else st = t('sources', '○ NOT CONNECTED')
  return (
    <>
      <div className={`src-field${phone ? ' phone' : ''}`}>
        <input className="src-input" placeholder={t('sources', 'Myfxbook email')} value={email} disabled={connected} onChange={(e) => setEmail(e.target.value)} style={{ minWidth: phone ? 0 : 200 }} />
        {connected ? null : <input type="password" className="src-input" placeholder={t('sources', 'Password')} value={pw} onChange={(e) => setPw(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') connect() }} style={{ minWidth: phone ? 0 : 200 }} />}
        <div className="src-buttons">
          {connected ? <button className="src-btn" onClick={async () => { try { await api.retailLogout() } catch (e) { setErr(String((e as Error).message ?? e)) } reload() }}>{t('sources', 'LOG OUT')}</button>
            : <button className="src-btn primary" onClick={connect}>{t('sources', 'CONNECT')}</button>}
        </div>
      </div>
      <div style={{ font: '700 10px var(--mono)', letterSpacing: 1.2, color: err ? c.down : col }}>{err || st}</div>
      <div style={{ font: '11px var(--sans)', color: c.textMute }}>
        {t('sources', 'Your password is sent once to Myfxbook (HTTPS) to open a session and is never stored; only the session token is kept, until you log out or it expires.')}
      </div>
    </>
  )
}

function Card({ s, retail, phone, reload }: { s: api.SourceRow; retail: api.Retail; phone: boolean; reload: () => void }) {
  const c = pal()
  const st = s.effectiveStatus
  const h = s.health
  const parts: string[] = []
  if (h.lastOk) parts.push(t('sources', 'Last answer %1', ago(h.lastOk)))
  if (h.lastFail) parts.push(t('sources', 'last failure %1 (%2)', ago(h.lastFail), h.lastError.length > 140 ? h.lastError.slice(0, 137) + '…' : h.lastError))
  if (h.okCount + h.failCount > 0) parts.push(t('sources', '%1 answers, %2 failures recorded', h.okCount, h.failCount))
  if (!parts.length) parts.push(t('sources', 'Not contacted yet: it is read when a page that uses it opens.'))
  let health = parts.join('  ·  ')
  if (st === 'disabled' && s.sharingHosts.length) health += '\n' + t('sources', 'Shares its host with %1, which are stopped too while this one is off.', s.sharingHosts.join(', '))
  if (s.access === 'key' && !s.hasKey) health += '\n' + t('sources', 'No key saved: the data it provides stays empty.')
  const meta = `${s.id}  ·  ${s.hosts.length ? s.hosts.join(', ') : '—'}  ·  ${t('sources', '1 request / %1', paceText(s.paceMs))}`
  const access = <span style={{ font: '700 10px var(--mono)', letterSpacing: 1.4, color: s.access === 'keyless' ? c.textDim : c.accentText, whiteSpace: 'nowrap' }}>{accessText(s.access)}</span>
  const sw = <Switch on={!s.disabled} phone={phone} onToggle={async (on) => { await api.setDisabled(s.id, !on); reload() }} />
  const body = (
    <>
      <div style={{ font: '12px var(--sans)', color: c.textDim, whiteSpace: 'pre-wrap' }}>{s.data}</div>
      {s.pages.length ? <div style={{ font: '11px var(--sans)', color: c.textMute, whiteSpace: 'pre-wrap' }}>{t('sources', 'Used by: %1', pageNames(s.pages))}</div> : null}
      {s.terms ? <div style={{ font: '11px var(--sans)', color: c.textMute }}>{t('sources', 'Terms: %1', s.terms)}</div> : null}
      <Tip text={h.lastError.length > 140 ? h.lastError : ''}>
        <div style={{ font: '10px var(--mono)', color: st === 'failing' ? c.down : c.textDim, whiteSpace: 'pre-wrap' }}>{health}</div>
      </Tip>
      {s.keyName ? <KeyField s={s} phone={phone} reload={reload} /> : null}
      {s.id === 'myfxbook' ? <AccountFields retail={retail} phone={phone} reload={reload} /> : null}
    </>
  )
  return (
    <div className="src-card" style={{ background: st === 'disabled' ? c.bg : c.panel, borderColor: c.border, padding: phone ? '10px 12px' : '10px 14px' }}>
      {phone ? (
        <>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}><StatusPill s={st} /><span style={{ flex: 1 }} />{access}{sw}</div>
          <div style={{ font: '700 16px var(--condensed)', color: c.text }}>{s.publisher}</div>
          <div className="src-meta">{meta}</div>
          {body}
        </>
      ) : (
        <div style={{ display: 'grid', gridTemplateColumns: '132px 1fr auto auto', columnGap: 16, rowGap: 4 }}>
          <StatusPill s={st} />
          <div style={{ minWidth: 0 }}>
            <div style={{ font: '700 16px var(--condensed)', color: c.text, whiteSpace: 'nowrap' }}>{s.publisher}</div>
            <div className="src-meta" style={{ marginTop: 2 }}>{meta}</div>
          </div>
          <div style={{ textAlign: 'right' }}>{access}</div>
          <div>{sw}</div>
          <div style={{ gridColumn: '2 / 5', display: 'flex', flexDirection: 'column', gap: 4, minWidth: 0 }}>{body}</div>
        </div>
      )}
    </div>
  )
}

export default function SourcesPage() {
  useThemeRevision()
  const c = pal()
  const root = useRef<HTMLDivElement>(null)
  const { w, h } = useSize(root)
  const phone = w > 0 && w < 920
  const scrollHead = phone || (h > 0 && h < 420)
  const { data, reload } = useRpc<{ sources: api.SourceRow[]; retail: api.Retail }>('sources.page', null, [])
  useEvent('sources', reload)
  useEvent('retail', reload)   // the Myfxbook account's state (login, expiry) is the card's status
  useEvent('settings', (p: { key: string }) => { if (p.key.startsWith('sources.')) reload() })
  useInterval(reload, 30_000)   // relative times ("3 min ago")
  const [filter, setFilter] = useState(() => { const f = Number(hook('DW_SOURCES_FILTER')); return Number.isInteger(f) && f >= 0 && f <= 5 ? f : 0 })
  const [q, setQ] = useState('')
  const all = useMemo(() => (data?.sources ?? []).map(shownSource).sort((a, b) => a.publisher.localeCompare(b.publisher, undefined, { sensitivity: 'base' })), [data])
  const retail: api.Retail = data?.retail ?? { available: false, state: 'notConnected', message: '', email: '' }
  const n = { waiting: 0, active: 0, failing: 0, disabled: 0 } as Record<api.Status, number>
  let keyed = 0
  for (const s of all) { n[s.effectiveStatus]++; if (s.access === 'key' || s.access === 'account' || s.keyName) keyed++ }
  const passes = (s: api.SourceRow) => {
    const st = s.effectiveStatus
    const ok = filter === 0 || (filter === 1 && st === 'active') || (filter === 2 && st === 'failing') || (filter === 3 && st === 'disabled') || (filter === 4 && st === 'waiting')
      || (filter === 5 && (s.access === 'key' || s.access === 'account' || !!s.keyName))
    const qq = fold(q.trim())
    return ok && (!qq || [s.publisher, s.id, s.hosts.join(' '), s.data, pageNames(s.pages)].some((x) => fold(x).includes(qq)))
  }
  const items = [t('sources', 'ALL'), t('sources', 'ACTIVE'), t('sources', 'FAILING'), t('sources', 'DISABLED'), t('sources', 'NOT CONTACTED'), t('sources', 'KEY OR ACCOUNT')]
  const counts = [all.length, n.active, n.failing, n.disabled, n.waiting, keyed]
  const summary = t('sources', '%1 sources · %2 active · %3 failing · %4 disabled', all.length, n.active, n.failing, n.disabled)
  const head = (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingBottom: scrollHead ? 4 : 0 }}>
      <div style={{ display: 'flex', alignItems: phone ? 'flex-start' : 'center', gap: 12, flexDirection: phone ? 'column' : 'row' }}>
        <span style={{ font: '700 13px var(--mono)', letterSpacing: 1.7, color: c.accentText }}>{t('sources', 'DATA SOURCES')}</span>
        <span style={{ font: '11px var(--mono)', letterSpacing: 1, color: c.textDim }}>{summary}</span>
        {phone ? null : <span style={{ flex: 1 }} />}
        <input className="src-input" placeholder={t('sources', 'Search a source, host or page…')} value={q} onChange={(e) => setQ(e.target.value)}
          style={phone ? { width: '100%', height: 36 } : { width: 280 }} />
      </div>
      {phone ? (
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 4 }}>
          {items.map((it, i) => (
            <button key={i} className="src-cell" onClick={() => setFilter(i)}
              style={{ background: i === filter ? c.accentDim : 'transparent', border: i === filter ? '0' : `1px solid ${c.border}`, color: i === filter ? c.accent : c.textDim }}>
              <span>{it}</span><span style={{ color: i === filter ? alpha(c.accent, 150) : c.textMute, fontWeight: 400 }}>{counts[i]}</span>
            </button>
          ))}
        </div>
      ) : <PillBar items={items} current={filter} onChange={setFilter} counts={counts} />}
      <div style={{ font: '11px var(--sans)', color: c.textMute }}>
        {t('sources', 'Status comes from Deepwater\'s own requests (kept across launches): ACTIVE = the source answered; FAILING = it failed twice in a row or never answered; DISABLED = switched off here, Deepwater no longer contacts it.')}
      </div>
    </div>
  )
  void onAccent; void mix
  return (
    <div ref={root} className="src-page" style={{ background: c.bg }}>
      {scrollHead ? null : head}
      <div className={`src-list${phone ? ' phone' : ''}`} style={{ paddingRight: phone ? 0 : 6 }}>
        {scrollHead ? head : null}
        <CheckPanel phone={phone} />
        {all.filter(passes).map((s) => <Card key={s.id} s={s} retail={retail} phone={phone} reload={reload} />)}
      </div>
    </div>
  )
}
