// AI › LLM › Integration (the Qt app's pages/ai/IntegrationPage): Claude Code (installed? signed in? model and effort),
// the four environments to load it into, and "Deepwater in Claude" — the MCP server for Claude Code and Claude Desktop
// started by the user (on/off, adding it to each client). Phones (< 1100 px): one column, the choices in selects.
import { useEffect, useState } from 'react'
import { openWebLink } from '../../../core/ipc'
import { useEvent } from '../../../core/page'
import { Panel, PillBar, Tip } from '../../../kit'
import * as ai from '../../../api/ai'
import { tr, trn, useSize, compactWidth } from '../common'

// Qt's QBoxLayout::addSpacing(n): n more than the layout's own spacing once (the panel body's 6 px gap stands on both
// sides of an element here)
const Spacing = ({ px }: { px: number }) => <div style={{ height: Math.max(0, px - 6), marginTop: Math.min(0, px - 6) }} />

export default function Integration({ shown }: { shown: boolean }) {
  const [root, W, H] = useSize<HTMLDivElement>()
  const phone = compactWidth(W, 1100) || (H > 0 && H < 420)
  const [cs, setCs] = useState<Awaited<ReturnType<typeof ai.claudeStatus>> | null>(null)
  const [slots, setSlots] = useState<ai.SlotsView | null>(null)
  const [mcp, setMcp] = useState<ai.McpState | null>(null)
  const [ccError, setCcError] = useState('')
  const [cdError, setCdError] = useState('')
  const [ccBusy, setCcBusy] = useState(false)
  const load = () => { ai.claudeStatus().then(setCs).catch(() => {}); ai.slots().then(setSlots).catch(() => {}); ai.mcpState().then(setMcp).catch(() => {}) }
  // re-read each visit: Claude Code may have been installed meanwhile, the clients changed from a terminal
  useEffect(() => { if (shown) { load(); ai.claudeRefresh().then(load).catch(() => {}) } }, [shown])
  useEvent<{ kind: string }>('ai', (e) => {
    if (e.kind === 'claude') ai.claudeStatus().then(setCs).catch(() => {})
    if (e.kind === 'slots') ai.slots().then(setSlots).catch(() => {})
    if (e.kind === 'mcp') ai.mcpState().then(setMcp).catch(() => {})
  })
  const st = cs?.status
  const found = !!st?.path
  const models = [tr('DEFAULT'), 'OPUS', 'SONNET', 'FABLE', 'HAIKU']
  const efforts = [tr('DEFAULT'), tr('LOW'), tr('MEDIUM'), tr('HIGH'), tr('EXTRA HIGH'), tr('MAX')]
  const mi = Math.max(0, (cs?.models ?? []).indexOf(cs?.model ?? ''))
  const ei = Math.max(0, (cs?.efforts ?? []).indexOf(cs?.effort ?? ''))
  const setModel = (i: number) => { ai.claudeSetModel(cs?.models[i] ?? '').then(() => ai.claudeStatus().then(setCs)) }
  const setEffort = (i: number) => { ai.claudeSetEffort(cs?.efforts[i] ?? '').then(() => ai.claudeStatus().then(setCs)) }
  const big = phone ? { minHeight: 34 } : undefined

  const acct = !found || !st?.probed ? ['—', 'var(--text-mute)'] : st.loggedIn
    ? [st.authMethod === 'claude.ai' ? tr('signed in with a Claude account') : tr('signed in (%1)', st.authMethod), 'var(--up)']
    : [tr('not signed in'), 'var(--warn)']
  const install = !found && st?.probed ? 'install' : found && st?.probed && !st.loggedIn ? 'login' : ''

  const choice = (items: string[], cur: number, on: (i: number) => void) => phone
    ? <select className="ai-edit" style={{ minHeight: 34 }} value={cur} onChange={(e) => on(Number(e.target.value))}>{items.map((s, i) => <option key={i} value={i}>{s}</option>)}</select>
    : <div><PillBar items={items} current={cur} onChange={on} variant="boxed" /></div>

  const ext = mcp?.external ?? false
  const notes: string[] = []
  if (ccError) notes.push('Claude Code: ' + ccError)
  if (cdError) notes.push('Claude Desktop: ' + cdError)
  if (!ext && (mcp?.inClaudeCode || mcp?.inClaudeDesktop)) notes.push(tr('Added but switched off: the client will say Deepwater is not reachable.'))
  const journalDir = (mcp?.journal ?? '')

  return (
    <div ref={root} className="ai-root" style={phone ? { overflowY: 'auto' } : undefined}>
      <div className="ai-head" style={phone ? { flexDirection: 'column', alignItems: 'flex-start', gap: 4 } : undefined}>
        <span className="ai-title">{tr('INTEGRATION')}</span>
        <span className="ai-sub" style={phone ? { whiteSpace: 'normal' } : undefined}>{tr('AI tools installed on this computer that a cube can hold')}</span>
      </div>
      <div className="ig-body" style={phone ? { flexDirection: 'column', flex: 'none' } : undefined}>
        <Panel title="Claude Code">
          <div className="ig-grid" style={{ gridTemplateColumns: 'auto 1fr' }}>
            <span className="ai-micro">{tr('PROGRAM')}</span>
            <span className="ig-v" style={{ color: st?.checking && !st.probed ? 'var(--text-mute)' : found ? 'var(--text)' : 'var(--down)' }}>
              {st?.checking && !st.probed ? tr('checking…') : found ? st!.path : tr('not found on this computer')}</span>
            <span className="ai-micro">{tr('VERSION')}</span>
            <span className="ig-v" style={{ color: st?.version ? 'var(--text)' : 'var(--text-mute)' }}>{st?.version || '—'}</span>
            <span className="ai-micro">{tr('ACCOUNT')}</span>
            <span className="ig-v" style={{ color: acct[1] }}>{acct[0]}</span>
          </div>
          <div><button className="ai-btn" style={big} disabled={!!st?.checking} onClick={() => ai.claudeRefresh().then(load)}>{st?.checking ? tr('CHECKING…') : tr('RECHECK')}</button></div>
          {install ? <p className="ig-p" onClick={(e) => { const h = (e.target as HTMLElement).closest('a')?.getAttribute('href'); if (h) { e.preventDefault(); openWebLink(h) } }}
            dangerouslySetInnerHTML={{ __html: install === 'install'
              ? tr("Install Claude Code (<a href='https://claude.com/claude-code' style='color:%1;'>claude.com/claude-code</a>), sign in once by typing <b>claude</b> in Terminal, then RECHECK.", 'var(--accent-text)')
              : tr('Sign in once by typing <b>claude auth login</b> in Terminal, then RECHECK.') }} /> : null}
          <Spacing px={8} />
          <span className="ai-micro">{tr('MODEL')}</span>
          {choice(models, mi, setModel)}
          <Spacing px={4} />
          <span className="ai-micro">{tr('EFFORT')}</span>
          {choice(efforts, ei, setEffort)}
          <div className="ai-note">{tr("DEFAULT keeps Claude Code's own choice. A change applies from the next question.")}</div>
        </Panel>
        <Panel title={tr('Load into an environment')}>
          <div className="ig-grid" style={{ rowGap: 0 }}>
            {(slots?.slots ?? []).map((s) => {
              const mine = s.repo === ai.INTEGRATION.repo && s.file === ai.INTEGRATION.file
              const label = mine ? tr('EJECT') : s.empty ? tr('LOAD') : tr('REPLACE')
              const btn = <button className="ai-btn" style={{ ...big, justifySelf: 'end' }} onClick={() => (mine ? ai.eject(s.index) : ai.load(s.index, ai.INTEGRATION.repo, ai.INTEGRATION.file)).then(setSlots)}>{label}</button>
              return [
                <span key={'k' + s.index} className="ig-k">{tr('ENVIRONMENT %1', s.index + 1)}</span>,
                <span key={'v' + s.index} style={{ font: '11px var(--mono)', color: mine ? 'var(--up)' : s.empty ? 'var(--text-mute)' : 'var(--text-dim)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', minWidth: phone ? 40 : 0 }}>{s.empty ? tr('empty') : s.displayName}</span>,
                !mine && !s.empty ? <Tip key={'b' + s.index} text={tr('Takes %1 out of this cube and loads Claude Code instead.', s.displayName)}>{btn}</Tip> : <span key={'b' + s.index} style={{ justifySelf: 'end' }}>{btn}</span>,
              ]
            })}
          </div>
          <div className="ai-note">{tr("Or drag Claude Code from the list of AI › Agents onto a cube. Its skill boxes and its chat are on the cube.")}</div>
          <Spacing px={10} />
          <span className="ai-micro">{tr('WHAT IT CAN DO IN A CUBE')}</span>
          <p className="ig-p">{tr("It answers in the cube's chat. Its own tools are switched off: no shell, no access to your files, no web search. It reads Deepwater's data only when a skill box of the cube is ticked, through Deepwater's tools served on this computer (127.0.0.1, a key per cube): each call is shown in the chat and written to the cube's journal.")}</p>
          <p className="ig-p ai-warn">{tr("Unlike a local model, it runs on Anthropic's servers with your own Claude sign-in: your questions and what its tools read are sent to Anthropic, and count against your Claude plan or API usage.")}</p>
        </Panel>
        <Panel title={tr('Deepwater in Claude')}>
          <p className="ig-p">{tr("Your own Claude Code or Claude Desktop can read Deepwater's data while the app is open: markets, news, calendar, economy, positioning (the \"Read Deepwater's data\" tools, never the Sources and AI pages, keys or passwords).")}</p>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <button className="ai-btn primary" style={big} onClick={() => ai.mcpSetExternal(!ext).then(setMcp)}>{ext ? tr('SWITCH OFF') : tr('SWITCH ON')}</button>
            <span style={{ font: '11px var(--mono)', color: ext ? 'var(--up)' : 'var(--text-mute)', flex: 1 }}>
              {ext ? trn('served while Deepwater is open · %n call(s) since launch', mcp?.calls ?? 0) : tr('off: no Claude outside Deepwater can read its data')}</span>
          </div>
          <Spacing px={6} />
          <div className="ig-grid" style={{ rowGap: 0 }}>
            <span className="ig-k">CLAUDE CODE</span>
            <span style={{ font: '11px var(--mono)', color: mcp?.inClaudeCode ? 'var(--up)' : 'var(--text-mute)' }}>{!mcp?.claudeInstalled ? tr('not installed') : mcp.inClaudeCode ? tr('added') : tr('not added')}</span>
            {mcp?.claudeInstalled ? <button className="ai-btn" style={{ ...big, justifySelf: 'end' }} disabled={ccBusy} onClick={() => {
              setCcBusy(true); setCcError('')
              ai.mcpSetClaudeCode(!mcp.inClaudeCode).then((r) => { if (!r.ok) setCcError(r.error); setMcp(r.state) }).finally(() => setCcBusy(false))
            }}>{mcp.inClaudeCode ? tr('REMOVE') : tr('ADD')}</button> : <span />}
            <span className="ig-k">CLAUDE DESKTOP</span>
            <span style={{ font: '11px var(--mono)', color: mcp?.inClaudeDesktop ? 'var(--up)' : 'var(--text-mute)' }}>{!mcp?.desktopInstalled ? tr('not installed') : mcp.inClaudeDesktop ? tr('added') : tr('not added')}</span>
            {mcp?.desktopInstalled ? <button className="ai-btn" style={{ ...big, justifySelf: 'end' }} onClick={() => {
              const want = !mcp.inClaudeDesktop
              setCdError('')
              ai.mcpSetClaudeDesktop(want).then((r) => {
                setCdError(!r.ok ? r.error : want ? tr('Added to Claude Desktop. Quit Claude Desktop completely and open it again, and keep Deepwater open. If Deepwater is not listed there, use the plug-in (see the documentation, Claude).')
                  : tr('Restart Claude Desktop for the change to apply.'))
                setMcp(r.state)
              })
            }}>{mcp.inClaudeDesktop ? tr('REMOVE') : tr('ADD')}</button> : <span />}
          </div>
          {notes.length ? <div className="ai-note ai-warn" style={{ whiteSpace: 'pre-wrap' }}>{notes.join('\n')}</div> : null}
          <Spacing px={6} />
          <div className="ai-note" style={{ overflowWrap: 'anywhere' }}>{tr('The clients start Deepwater\'s bridge (%1 --mcp-stdio), which talks to this open app on 127.0.0.1 with a key it reads from a private file: no key is written into their settings. At most %2 calls a minute; each one is noted in the journal (%3), not the data. ML and backtests stay with the cubes.',
            mcp?.programName ?? 'Deepwater', mcp?.perMinute ?? 30, journalDir)}</div>
          <Spacing px={4} />
          <p className="ig-p ai-warn">{tr('What the tools read is sent to Anthropic with your questions, as with any Claude conversation.')}</p>
        </Panel>
      </div>
    </div>
  )
}
