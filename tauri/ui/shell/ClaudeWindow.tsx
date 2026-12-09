// The Claude window (⌘M, Options › Keymap): one conversation with Claude over every page, reading Deepwater's data
// through its tools (crates/dw-ai/src/assistant.rs). A floating window that stays over the pages and lets them be used:
// moved by its title, resized by its corner (setting `ui.claude.rect`), full screen on a phone. The gear opens its
// settings in place of the conversation: the connection (Claude Code with the user's own sign-in, or an API key kept
// with the Sources tab's keys, never read back), the model, the effort, a check of the connection, and what is sent.
// Enter sends, Shift+Enter breaks the line, STOP ends an answer, Esc closes (the answer goes on).
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useEvent } from '../core/page'
import { get, set } from '../core/settings'
import { t } from '../core/i18n'
import { openWebLink } from '../core/ipc'
import * as ai from '../api/ai'
import { setKey } from '../api/sources'
import { argsText, markdownHtml, splitThinking } from '../pages/ai/agents/chatText'
import { keysOf, label as keyLabel } from './keymap'
import './help.css'
import './claude.css'

const tr = (s: string, ...a: unknown[]) => t('ai', s, ...a)
const RECT_KEY = 'ui.claude.rect'
const MIN_W = 340, MIN_H = 360, EDGE = 8
interface Rect { x: number; y: number; w: number; h: number }

const MODEL_NAMES: Record<string, string> = {
  'claude-opus-5-5': 'Opus 5.5', 'claude-sonnet-5-5': 'Sonnet 5.5', 'claude-haiku-5-5': 'Haiku 5.5', 'claude-fable-5-2': 'Fable 5.2',
  opus: 'Opus', sonnet: 'Sonnet', fable: 'Fable', haiku: 'Haiku',
}
const modelName = (id: string) => MODEL_NAMES[id] ?? id

function clampRect(r: Rect): Rect {
  const W = window.innerWidth, H = window.innerHeight
  const w = Math.min(Math.max(MIN_W, r.w), W - 2 * EDGE), h = Math.min(Math.max(MIN_H, r.h), H - 2 * EDGE)
  return { w, h, x: Math.min(Math.max(EDGE, r.x), W - w - EDGE), y: Math.min(Math.max(EDGE, r.y), H - h - EDGE) }
}
function initialRect(): Rect {
  const saved = get<Rect | null>(RECT_KEY, null)
  if (saved && [saved.x, saved.y, saved.w, saved.h].every((v) => typeof v === 'number' && Number.isFinite(v))) return clampRect(saved)
  const W = window.innerWidth, H = window.innerHeight
  const w = Math.min(460, W - 2 * EDGE), h = Math.min(660, H - 120)
  return clampRect({ x: W - w - 24, y: H - h - 24, w, h })
}

const Gear = () => <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
  <circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h0a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h0a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v0a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
</svg>
const Broom = () => <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
  <path d="M3 6h18" /><path d="M8 6V4h8v2" /><path d="M19 6l-1 14H6L5 6" /><path d="M10 11v6M14 11v6" />
</svg>
const Cross = () => <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round"><path d="M6 6l12 12M18 6L6 18" /></svg>
const Send = () => <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M12 19V5M5 12l7-7 7 7" /></svg>

const hhmm = (ms: number) => new Date(ms).toTimeString().slice(0, 5)

function Message({ m, open, toggle, streaming }: { m: ai.ChatMessage; open: boolean; toggle: () => void; streaming: boolean }) {
  if (m.role === 'tool') {
    const name = m.call?.name ?? ''
    const line = name === '—' ? m.text : `${name}(${argsText(m.call?.arguments)})  →  ` + (m.ok ? tr('%1 characters read', m.text.length.toLocaleString('en-US')) : m.text.slice(0, 200))
    return <p className={'cw-tool' + (m.ok ? '' : ' bad')}><b>{m.ok ? tr('TOOL') : tr('TOOL ✕')}</b>{'  ' + line}</p>
  }
  if (m.role === 'user') return <div className="cw-user"><p>{m.text}</p></div>
  if (m.role !== 'assistant') return null
  const [th, an] = splitThinking(m.text)
  const st = m.stats ?? {}
  const done = Object.keys(st).length > 0
  if (!th && !an && done) return null
  let meta = ''
  if (done && !st.partial) {
    meta = hhmm(m.atMs)
    const n = Number(st.gen_tokens ?? 0)
    if (n > 0) meta += '  ·  ' + tr('%1 tokens', n)
    if (Number(st.duration_ms ?? 0) > 0) meta += '  ·  ' + tr('%1 s', (Number(st.duration_ms) / 1000).toFixed(1))
    if (Number(st.cost_usd ?? 0) > 0) meta += '  ·  $' + Number(st.cost_usd).toFixed(3)
    const r = st.reason
    if (r === 'error') meta += '  ·  ' + tr('error'); else if (r === 'stopped') meta += '  ·  ' + tr('stopped')
    else if (r === 'length') meta += '  ·  ' + tr('cut: answer length limit'); else if (r === 'refusal') meta += '  ·  ' + tr('declined')
    if (st.fallback) meta += '  ·  ' + tr('answered by %1', st.fallback)
  }
  return <div className="cw-claude">
    {th ? <div className="cw-think">
      <a onClick={toggle}>{open ? '− ' : '+ '}{tr('REASONING')}{!done && !an ? ' …' : ''}</a>
      {open ? <p>{th}</p> : null}
    </div> : null}
    {an ? <div className="cw-md" dangerouslySetInnerHTML={{ __html: markdownHtml(an) }} /> : !th && streaming ? <p className="cw-wait">…</p> : null}
    {meta ? <p className="cw-meta">{meta}</p> : null}
  </div>
}

// ------------------------------------------------------------------------------------------------ settings
function Settings({ onBack }: { onBack: () => void }) {
  const [cfg, setCfg] = useState<ai.AssistantConfig | null>(null)
  const [key, setKeyText] = useState('')
  const [editKey, setEditKey] = useState(false)
  const [test, setTest] = useState<{ ok: boolean; text: string } | 'running' | null>(null)
  const load = () => ai.assistantConfig().then(setCfg).catch(() => {})
  useEffect(() => { load(); ai.claudeRefresh().catch(() => {}) }, [])
  useEvent<{ kind: string }>('ai', (e) => { if (e.kind === 'claude' || e.kind === 'chatConfig') load() })
  useEvent('sources', () => load())
  if (!cfg) return <div className="cw-set" />
  const change = (c: Parameters<typeof ai.assistantSetConfig>[0]) => { setTest(null); ai.assistantSetConfig(c).then(setCfg).catch(() => {}) }
  const saveKey = async () => {
    if (!key.trim()) return
    await setKey('anthropic', key.trim()).catch(() => {})
    setKeyText(''); setEditKey(false); setTest(null)
    load()
  }
  const removeKey = async () => { await setKey('anthropic', '').catch(() => {}); setTest(null); load() }
  const c = cfg.claude
  const codeState = !c.probed || c.checking ? tr('Checking Claude Code…')
    : !c.path ? tr('Not installed on this computer.')
    : !c.loggedIn ? tr('Claude Code %1 is installed but not signed in: run claude in a terminal and sign in.', c.version)
    : tr('Claude Code %1, signed in (%2).', c.version, c.authMethod || '—')
  const codeOk = !!c.path && c.loggedIn
  const api = cfg.via === 'api'
  const models = api ? cfg.models : cfg.codeModels
  const cur = api ? cfg.model : cfg.codeModel
  const runTest = () => { setTest('running'); ai.assistantTest().then(setTest).catch((e) => setTest({ ok: false, text: String(e) })) }
  return <div className="cw-set">
    <button className="cw-back" onClick={onBack}>← {tr('CONVERSATION')}</button>
    <h4>{tr('CONNECTION')}</h4>
    <div className={'cw-opt' + (!api ? ' on' : '')} onClick={() => !api || change({ via: 'code' })}>
      <i className="radio" />
      <div>
        <b>Claude Code</b>
        <p>{tr('Your Claude subscription, through the claude program installed on this computer. Deepwater keeps no key.')}</p>
        <p className={'st' + (codeOk ? ' ok' : '')}>{codeState}</p>
        {!c.path && c.probed ? <p><a onClick={(e) => { e.stopPropagation(); openWebLink('https://code.claude.com/docs/en/setup') }}>{tr('How to install Claude Code')}</a></p> : null}
      </div>
    </div>
    <div className={'cw-opt' + (api ? ' on' : '')} onClick={() => api || change({ via: 'api' })}>
      <i className="radio" />
      <div>
        <b>{tr('API key')}</b>
        <p>{tr('Deepwater calls the Claude API with your own key, billed per token by Anthropic. The key is kept with the Sources tab\'s keys and never shown again.')}</p>
        {cfg.hasKey && !editKey
          ? <p className="st ok">{tr('A key is saved.')} <a onClick={(e) => { e.stopPropagation(); setEditKey(true) }}>{tr('Replace')}</a> · <a onClick={(e) => { e.stopPropagation(); removeKey() }}>{tr('Remove')}</a></p>
          : <div className="cw-key" onClick={(e) => e.stopPropagation()}>
            <input type="password" autoComplete="off" spellCheck={false} placeholder="sk-ant-…" value={key} onChange={(e) => setKeyText(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter') saveKey() }} />
            <button className="cw-btn" disabled={!key.trim()} onClick={saveKey}>{tr('SAVE')}</button>
            {cfg.hasKey ? <button className="cw-btn ghost" onClick={() => { setEditKey(false); setKeyText('') }}>{tr('Cancel')}</button> : null}
          </div>}
        <p><a onClick={(e) => { e.stopPropagation(); openWebLink('https://platform.claude.com/settings/keys') }}>{tr('Create a key on platform.claude.com')}</a></p>
      </div>
    </div>
    <h4>{tr('MODEL')}</h4>
    <div className="cw-chips">
      {models.map((m) => <button key={m || 'default'} className={'cw-chip' + (m === cur ? ' on' : '')} onClick={() => change(api ? { model: m } : { codeModel: m })}>
        {m ? modelName(m) : tr('Default')}{api && m === cfg.models[0] ? ' · ' + tr('recommended') : ''}
      </button>)}
    </div>
    {!api ? <p className="cw-note">{tr('Default: the model Claude Code chooses for your account.')}</p> : null}
    <h4>{tr('EFFORT')}</h4>
    <div className="cw-chips">
      {cfg.efforts.map((e) => <button key={e || 'default'} className={'cw-chip' + (e === cfg.effort ? ' on' : '')} onClick={() => change({ effort: e })}>{e ? e.toUpperCase() : tr('Default')}</button>)}
    </div>
    <p className="cw-note">{tr('More effort: deeper answers, slower and dearer. Default: the model\'s own.')}</p>
    <div className="cw-test">
      <button className="cw-btn" disabled={test === 'running'} onClick={runTest}>{tr('CHECK THE CONNECTION')}</button>
      {test && test !== 'running' ? <span className={test.ok ? 'ok' : 'bad'}>{test.text}</span> : test === 'running' ? <span>…</span> : null}
    </div>
    <h4>{tr('WHAT IS SENT')}</h4>
    <p className="cw-note">{tr('Your messages, and the Deepwater data Claude\'s tools read to answer them (markets, news, calendar, positioning, the page you have open, your trading journal), go to Anthropic. Claude has no other tool here: no web, no files, no orders. At most %1 tool calls a question.', 24)}</p>
    <p className="cw-note">{tr('%1 Deepwater tools are offered to Claude.', cfg.tools)}</p>
  </div>
}

// ------------------------------------------------------------------------------------------------ the window
export function ClaudeWindow({ onClose, focusReq }: { onClose: () => void; focusReq: number }) {
  const [rect, setRect] = useState<Rect>(initialRect)
  const [phone, setPhone] = useState(() => window.innerWidth < 600)
  const [view, setView] = useState<ai.AssistantView | null>(null)
  const [cfg, setCfg] = useState<ai.AssistantConfig | null>(null)
  const [settings, setSettings] = useState(false)
  const [input, setInput] = useState('')
  const [open, setOpen] = useState<Set<number>>(new Set())
  const win = useRef<HTMLDivElement>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const pending = useRef(false)

  const load = () => ai.assistantView(0).then(setView).catch(() => {})
  const loadCfg = () => ai.assistantConfig().then(setCfg).catch(() => {})
  // streaming: the last message read again, at most 20 times a second
  const loadLast = () => {
    if (pending.current) return
    pending.current = true
    setTimeout(() => {
      pending.current = false
      setView((cur) => {
        const from = Math.max(0, (cur?.count ?? 1) - 1)
        ai.assistantView(from).then((v) => setView((c) => {
          if (!c || v.count < c.count || v.from > c.messages.length) { load(); return c }
          return { ...v, messages: [...c.messages.slice(0, v.from), ...v.messages], from: 0 }
        })).catch(() => {})
        return cur
      })
    }, 50)
  }
  useEffect(() => { load(); loadCfg() }, [])
  useEvent<{ kind: string }>('ai', (e) => {
    if (e.kind === 'chat') loadLast()
    else if (e.kind === 'chatConfig' || e.kind === 'claude') loadCfg()
  })
  useEvent('sources', () => loadCfg())
  useEffect(() => { if (!settings) box.current?.focus() }, [focusReq, settings])
  useEffect(() => {
    const f = () => { setPhone(window.innerWidth < 600); setRect((r) => clampRect(r)) }
    window.addEventListener('resize', f)
    return () => window.removeEventListener('resize', f)
  }, [])
  // follows the end while the user has not scrolled up
  useLayoutEffect(() => {
    const el = scroller.current
    if (el && follow.current) el.scrollTop = el.scrollHeight
  }, [view, settings])
  // the box grows with its text (6 lines at most)
  useLayoutEffect(() => {
    const b = box.current
    if (!b) return
    b.style.height = 'auto'
    const full = b.scrollHeight + b.offsetHeight - b.clientHeight   // with its borders
    b.style.height = Math.min(full, 132) + 'px'
    b.style.overflowY = full > 132 ? 'auto' : 'hidden'
  }, [input])

  const busy = !!view?.busy
  const send = () => {
    const q = input.trim()
    if (!q || busy) return
    follow.current = true
    ai.assistantAsk(q).then((ok) => { if (ok) setInput('') }).catch(() => {})
  }
  const drag = (e: React.PointerEvent, mode: 'move' | 'size') => {
    if (phone || e.button !== 0) return
    if (mode === 'move' && (e.target as HTMLElement).closest('button')) return
    e.preventDefault()
    const x0 = e.clientX, y0 = e.clientY, r0 = rect
    let last = r0
    const mv = (ev: PointerEvent) => {
      const dx = ev.clientX - x0, dy = ev.clientY - y0
      last = clampRect(mode === 'move' ? { ...r0, x: r0.x + dx, y: r0.y + dy } : { ...r0, w: r0.w + dx, h: r0.h + dy })
      setRect(last)
    }
    const up = () => { window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); set(RECT_KEY, last) }
    window.addEventListener('pointermove', mv)
    window.addEventListener('pointerup', up)
  }

  const via = cfg?.via ?? 'code'
  const notReady = cfg && (via === 'api' ? !cfg.hasKey : cfg.claude.probed && !(cfg.claude.path && cfg.claude.loggedIn))
  const msgs = view?.messages ?? []
  const lastIdx = msgs.length - 1
  const toolName = view?.activeTool?.name
  const sub = (view?.device || (via === 'api' ? 'Claude API · ' + (cfg?.model ?? '') : 'Claude Code')).replace(/claude-[a-z]+-[\d-]+/g, (id) => modelName(id))
  const key = keysOf('claude')[0]
  const style = phone ? { left: 0, top: 0, width: '100%', height: '100%' } : { left: rect.x, top: rect.y, width: rect.w, height: rect.h }
  let body: ReactNode
  if (settings) body = <Settings onBack={() => { setSettings(false); loadCfg() }} />
  else body = <>
    <div ref={scroller} className="cw-view" onScroll={(e) => { const el = e.currentTarget; follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40 }}>
      {!msgs.length ? <div className="cw-empty">
        <p>{tr('Ask Claude about the markets, the news, the calendar, your journal or the page you have open: it reads Deepwater\'s data through its tools before answering.')}</p>
        {notReady ? <p className="warn">{via === 'api' ? tr('No API key saved yet.') : tr('Claude Code is not ready on this computer.')} <a onClick={() => setSettings(true)}>{tr('Set up the connection')}</a></p> : null}
        {key ? <p className="hint">{tr('%1 opens and closes this window.', keyLabel(key))}</p> : null}
      </div> : msgs.map((m, i) => <Message key={m.index} m={m} streaming={busy && i === lastIdx} open={open.has(m.index)}
        toggle={() => setOpen((s) => { const n = new Set(s); if (n.has(m.index)) n.delete(m.index); else n.add(m.index); return n })} />)}
      {busy && toolName ? <p className="cw-wait">{tr('Reading %1…', toolName)}</p> : null}
    </div>
    {view?.error ? <div className="cw-error"><p>{view.error}</p>{/(key|clé|401|installed|installé)/i.test(view.error) ? <a onClick={() => setSettings(true)}>{tr('Settings')}</a> : null}</div> : null}
    <div className="cw-input">
      <textarea ref={box} rows={1} value={input} placeholder={tr('Message Claude')} onChange={(e) => setInput(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send() } }} />
      {busy
        ? <button className="cw-btn stop" onClick={() => ai.assistantCancel()}>{tr('STOP')}</button>
        : <button className="cw-send" disabled={!input.trim()} onClick={send} aria-label={tr('Send')}><Send /></button>}
    </div>
  </>
  // on the page's body: the header the shell layer sits in styles its own buttons
  return createPortal(
    <div ref={win} className={'cw-win' + (phone ? ' phone' : '')} style={style}
      onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } }}>
      <i className="br tl" /><i className="br br2" />
      <div className="cw-title" onPointerDown={(e) => drag(e, 'move')}>
        <i className={'dot' + (busy ? ' busy' : '')} />
        <span className="t">CLAUDE</span>
        <span className="sub">{sub}</span>
        <button className={'cw-ico' + (settings ? ' on' : '')} title={tr('Connection and model')} onClick={() => setSettings((s) => !s)}><Gear /></button>
        <button className="cw-ico" title={tr('Clear the conversation')} disabled={busy || !msgs.length || settings} onClick={() => { ai.assistantClear().then(() => { setOpen(new Set()); load() }) }}><Broom /></button>
        <button className="cw-ico" title={tr('Close (the answer goes on)')} onClick={onClose}><Cross /></button>
      </div>
      <div className="cw-main">{body}</div>
      {phone ? null : <div className="cw-size" onPointerDown={(e) => drag(e, 'size')} />}
    </div>,
    document.body,
  )
}
