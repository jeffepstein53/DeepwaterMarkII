// AI › Agents: the conversation with the model of one environment (the Qt app's pages/ai/ChatView), shown in place of the
// cubes. Header: back to the cubes, the environment's small cube (lit by the engine's state), model, device and speed, the
// skill boxes, WEB (the constellation), the state, the other lit environments, CLEAR. Transcript from Markdown (reasoning
// folded, tool calls as TOOL lines, the figures check under each answer written from tool data). Enter sends, Shift+Enter
// breaks the line, STOP ends an answer. Beside it the activity panel (its width drags, saved in ai.activityWidth).
// Narrower than 1000 px (a split view's half, a small window): the header on two rows. Phones (< 700 px): the header on
// two rows and the skills under it, the conversation and its input fill the visible page (`fit`, the page then scrolls)
// and the activity panel (or the WEB nodes) comes below.
// Test hooks: DW_AI_CONSTELLATION=0|1 (not saved), DW_AI_CONSTELLATION_FLIP=<ms> (WEB clicked after that long),
// DW_AI_UNTICK_ON_CALL=1 (unticks every skill as soon as the model writes
// a tool call: the call must then be refused).
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { hook, useAnimationFrame, useEvent } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { useCanvas } from '../../../core/canvas'
import { alpha, pal } from '../../../core/theme'
import { Tip } from '../../../kit'
import * as ai from '../../../api/ai'
import { compactWidth, tr, useSize } from '../common'
import { drawVoxel, lightOf, voxel } from './voxel'
import { SkillBox } from './AgentsPage'
import Activity from './Activity'
import Constellation, { phoneNodesHeight, stacked as webStacked } from './Constellation'
import { argsText, figures, foundIn, markdownHtml, splitThinking, withoutCalls } from './chatText'

function MiniCube({ on, state }: { on: boolean; state: ai.EngineState }) {
  const frozen = hook('DW_AI_LIGHT')
  const ref = useCanvas((g, w, h) => {
    const layers = voxel(w, h, window.devicePixelRatio || 1, pal().up)
    drawVoxel(g, layers, 0, 0, !on ? 0 : frozen != null ? Number(frozen) : lightOf(state, performance.now()))
  }, [on, state])
  useAnimationFrame(() => ref.repaint(), 15, on && frozen == null && (state === 'Ready' || state === 'Busy' || state === 'Starting'))
  return <canvas ref={ref} style={{ width: 52, height: 52, flex: 'none' }} />
}

/** Below this width the header's buttons go on a second row (one row needs about 1000 px: the skill boxes alone ~470). */
const TWO_ROWS = 1000
/** The conversation keeps at least this width beside the activity panel. */
const CHAT_MIN = 420

const hhmm = (ms: number) => new Date(ms).toTimeString().slice(0, 5)

function Message({ m, i, msgs, streaming, open, toggle }: { m: ai.ChatMessage; i: number; msgs: ai.ChatMessage[]; streaming: boolean; open: boolean; toggle: () => void }) {
  const p = pal()
  if (m.role === 'tool') {
    const name = m.call?.name ?? ''
    const line = name === '—' ? m.text : `${name}(${argsText(m.call?.arguments)})  →  ` + (m.ok ? tr('%1 characters read', m.text.length.toLocaleString('en-US')) : m.text.slice(0, 200))
    return <p className="ch-tool"><b style={{ color: m.ok ? p.accentText : p.down }}>{m.ok ? tr('TOOL') : tr('TOOL ✕')}</b><span style={{ color: m.ok ? p.textDim : p.down }}>{'  ' + line}</span></p>
  }
  if (m.role === 'report') return <><p className="ch-report">{tr('DEEPWATER · EVALUATION')}</p><div dangerouslySetInnerHTML={{ __html: markdownHtml(m.text) }} /></>
  if (m.role === 'clock') {
    const asOf = Number(m.stats?.as_of ?? 0), blindOn = Number(m.stats?.blind ?? 0) !== 0
    const line = (blindOn ? tr('Blind (dates, name and price level masked for the model) · ') : '') + (asOf > 0
      ? tr('Evaluation mode at %1 UTC from here: the tools answer as of that moment, and the model starts afresh (it no longer sees the messages above).', new Date(asOf * 1000).toISOString().slice(0, 16).replace('T', ' '))
      : tr('Evaluation mode off from here: the tools answer in the present again, and the model starts afresh (it no longer sees the messages above).'))
    return <p className="ch-line">— {line} —</p>
  }
  const me = m.role === 'user'
  const [th, an] = splitThinking(m.text)
  if (!me && !th && !withoutCalls(an) && !streaming && (m.text.includes('<tool_call>') || !m.text.trim())) return null   // only tool calls
  const who = me ? tr('YOU') : (m.model ?? '').split(/[\\/]/).pop()!.replace(/\.[^.]*$/, '').toUpperCase()
  let meta = hhmm(m.atMs)
  const st = m.stats
  if (!me && st && Object.keys(st).length && !st.partial) {
    const n = Number(st.gen_tokens ?? 0), ms = Number(st.gen_ms ?? 0)
    meta += '  ·  ' + tr('%1 tokens', n)
    if (ms > 0 && n > 0) meta += '  ·  ' + tr('%1 tokens/s', ((n * 1000) / ms).toFixed(1))
    if (Number(st.duration_ms ?? 0) > 0) meta += '  ·  ' + tr('%1 s', (Number(st.duration_ms) / 1000).toFixed(1))
    const r = st.reason
    if (r === 'error') meta += '  ·  ' + tr('error'); else if (r === 'stopped') meta += '  ·  ' + tr('stopped')
    else if (r === 'length') meta += '  ·  ' + tr('cut: answer length limit'); else if (r === 'context') meta += '  ·  ' + tr('cut: context full')
    if (Number(st.dropped_messages ?? 0) > 0) meta += '  ·  ' + tr('%1 oldest messages left out (context)', st.dropped_messages)
  }
  let body: ReactNode
  if (!me && !m.text && streaming) body = <p style={{ color: p.textMute }}>…</p>
  else if (me) body = <p style={{ margin: '2px 0', whiteSpace: 'pre-wrap' }}>{m.text}</p>
  else {
    const done = !!st && Object.keys(st).length > 0
    const fold = done && !open && th.length > 260
    body = <>
      {th ? <><p className="ch-think-h">{tr('REASONING')}</p>
        <p className="ch-think">{fold ? th.slice(0, 240).trim() + '…' : th}{done && th.length > 260 ? <a onClick={toggle}>{fold ? tr('show all') : tr('fold')}</a> : null}</p></> : null}
      <div dangerouslySetInnerHTML={{ __html: markdownHtml(withoutCalls(an)) }} />
    </>
  }
  // figures check, for a finished answer written after tool results of the same question
  let figs: ReactNode = null
  if (!me && !streaming && st && Object.keys(st).length && !m.text.includes('<tool_call>')) {
    let pool = '', used = false
    for (let k = i - 1; k >= 0; k--) {
      if (msgs[k].role === 'tool') { if (msgs[k].ok) { pool += msgs[k].text + '\n'; used = true } continue }
      if (msgs[k].role === 'user') { pool += msgs[k].text; break }
    }
    if (used) {
      const raw: string[] = []
      const got = figures(withoutCalls(an), raw)
      const have = figures(pool)
      const missing: string[] = []
      got.forEach((v, k) => { if (!foundIn(v, raw[k], have) && !missing.includes(raw[k])) missing.push(raw[k]) })
      if (got.length) {
        const clean = !missing.length
        figs = <p className="ch-figs" style={{ color: clean ? p.textMute : p.warn }}>{clean ? tr('✓ %1 figures checked: all appear in the data the tools returned.', got.length)
          : tr('⚠ figures not found in the data the tools returned: %1', missing.join(', '))}</p>
      }
    }
  }
  return <>
    <p className={'ch-who' + (i === 0 ? ' first' : '')}><b style={{ color: me ? p.accentText : p.up }}>{who}</b><span>{meta}</span></p>
    {body}{figs}
  </>
}

export default function ChatView({ env, slots, skills, fit = 480, onBack, onEnv, onStacked }: {
  env: number; slots: ai.SlotsView | null; skills: ai.Skill[]; fit?: number; onBack: () => void; onEnv: (k: number) => void
  /** the page must scroll: the layout is stacked (a phone, or the WEB nodes under the conversation) */
  onStacked?: (on: boolean) => void
}) {
  const [root, W] = useSize<HTMLDivElement>()
  const phone = compactWidth(W)
  const twoRows = phone || (W > 0 && W < TWO_ROWS)
  const [view, setView] = useState<ai.ChatView | null>(null)
  const [input, setInput] = useState('')
  const [open, setOpen] = useState<Set<number>>(new Set())
  const [web, setWeb] = useState(() => { const h = hook('DW_AI_CONSTELLATION'); return h != null ? h !== '0' : get<boolean>('ai.constellation', false) })
  const toggleWeb = () => setWeb((w) => { if (hook('DW_AI_CONSTELLATION') == null) set('ai.constellation', !w); return !w })
  // the WEB nodes go under the conversation when they do not fit beside it (the constellation is 28 px narrower)
  const stacked = phone || (web && webStacked(W - 28))
  useEffect(() => { onStacked?.(stacked) }, [stacked])
  // test hook DW_AI_CONSTELLATION_FLIP=<ms>: the WEB box clicked after that long (the conversation goes back beside the panel)
  useEffect(() => {
    const ms = hook('DW_AI_CONSTELLATION_FLIP')
    if (ms == null) return
    const id = setTimeout(toggleWeb, Number(ms) || 0)
    return () => clearTimeout(id)
  }, [])
  const [actW, setActW] = useState(() => Math.max(240, get<number>('ai.activityWidth', 300)))
  const scroller = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const pendingText = useRef(false)
  const slot = slots?.slots[env]
  const untick = hook('DW_AI_UNTICK_ON_CALL') != null

  // the environment shown: an answer (or a 50 ms timer) asked for another one is dropped, else switching while a
  // conversation streams could show environment 1's messages under environment 2
  const shown = useRef(env)
  const load = () => ai.chat(env, 0).then((v) => { if (env === shown.current) setView(v) }).catch(() => {})
  // streaming: only the last message is read again, at most 20 times a second
  const loadLast = () => {
    if (pendingText.current) return
    pendingText.current = true
    setTimeout(() => {
      pendingText.current = false
      if (env !== shown.current) return
      setView((cur) => {
        const from = Math.max(0, (cur?.count ?? 1) - 1)
        ai.chat(env, from).then((v) => {
          if (!v || env !== shown.current) return
          setView((c) => {
            if (!c || v.count < c.count || v.from > c.messages.length) { load(); return c }
            if (untick && v.messages.some((m) => m.text.includes('<tool_call>'))) for (const sk of skills) ai.setSkill(env, sk.id, false)
            return { ...v, messages: [...c.messages.slice(0, v.from), ...v.messages], from: 0 }
          })
        }).catch(() => {})
        return cur
      })
    }, 50)
  }
  useEffect(() => { shown.current = env; setView(null); setOpen(new Set()); setInput(''); follow.current = true; load() }, [env])
  useEvent<{ kind: string; env?: number }>('ai', (e) => {
    if (e.env !== env) { if (e.kind === 'slots') load(); return }
    if (e.kind === 'text') loadLast(); else if (['messages', 'engine', 'tool', 'asof', 'skills', 'slots'].includes(e.kind)) load()
  })
  // Following the end of the conversation (Qt ChatView::followBottom): new lines slide in over 140 ms (OutCubic) instead
  // of jumping, and a later refresh retargets the slide. A jump of more than a screen (opening a long conversation) is
  // made at once. The wheel or a press on the view stops the slide: the user takes over.
  const slide = useRef<{ raf: number; from: number; to: number; t0: number } | null>(null)
  const stopSlide = () => { if (slide.current) { cancelAnimationFrame(slide.current.raf); slide.current = null } }
  const followBottom = (now: boolean) => {
    const el = scroller.current
    if (!el) return
    const to = el.scrollHeight - el.clientHeight
    if (now || to - el.scrollTop > el.clientHeight) { stopSlide(); el.scrollTop = to; return }
    if (Math.abs(to - el.scrollTop) < 1) return
    if (slide.current) { slide.current.to = to; return }
    const a = { raf: 0, from: el.scrollTop, to, t0: performance.now() }
    slide.current = a
    const step = (t: number) => {
      const k = Math.min(1, (t - a.t0) / 140), e = 1 - Math.pow(1 - k, 3)
      el.scrollTop = Math.min(a.from + (a.to - a.from) * e, el.scrollHeight - el.clientHeight)
      if (k < 1 && slide.current === a) a.raf = requestAnimationFrame(step)
      else if (slide.current === a) slide.current = null
    }
    a.raf = requestAnimationFrame(step)
  }
  useEffect(() => stopSlide, [])
  // keeps to the end while the view is at the bottom
  useEffect(() => { if (follow.current) followBottom(false) }, [view])

  const st = view?.state ?? 'Off'
  const busy = st === 'Busy' || !!view?.pending
  const send = () => { if (input.trim()) ai.ask(env, input).then((ok) => { if (ok) { setInput(''); follow.current = true } }) }
  const reads = slot?.skills.includes('read_data') ?? false
  const isClaude = !!view?.isClaude
  const p = pal()
  const sc = st === 'Failed' ? p.down : st === 'Starting' ? p.warn : st === 'Off' ? p.textDim : p.up
  const info: string[] = []
  const dev = view?.device ?? ''
  if (isClaude) { if (dev) info.push(dev) } else if (dev) info.push(dev.startsWith('CPU') ? tr('CPU') : tr('GPU %1', dev.split(' · ').slice(1).join(' · ')))
  if ((view?.context ?? 0) > 0) info.push(tr('context %1 tokens', view!.context.toLocaleString('en-US')))
  if ((view?.tps ?? 0) > 0) info.push(tr('%1 tokens/s', view!.tps.toFixed(1)))
  const sandboxed = slots?.sandboxed ?? true
  const hint = isClaude
    ? (reads ? tr("Enter sends · Shift+Enter for a new line · Claude Code, on Anthropic's servers: reads Deepwater's data through its tools (each call shown here and journaled and sent to Anthropic), its own tools are off: no shell, files or web.")
      : tr("Enter sends · Shift+Enter for a new line · Claude Code, on Anthropic's servers: no access to Deepwater's data, its own tools are off: no shell, files or web."))
    : sandboxed
      ? (reads ? tr("Enter sends · Shift+Enter for a new line · runs on this computer, offline: reads Deepwater's data through its tools (each call shown here and journaled), no internet, no access to your files.")
        : tr("Enter sends · Shift+Enter for a new line · runs on this computer, offline: no internet, no access to Deepwater's data or your files."))
      : (reads ? tr("Enter sends · Shift+Enter for a new line · runs on this computer: reads Deepwater's data through its tools (each call shown here and journaled). Not sandboxed on this system: use models you trust.")
        : tr("Enter sends · Shift+Enter for a new line · runs on this computer, no access to Deepwater's data. Not sandboxed on this system: use models you trust."))
  const msgs = view?.messages ?? []
  const empty = !msgs.length ? (isClaude
    ? (reads ? tr("Ask Claude Code in environment %1 a question. It runs on Anthropic's servers and reads Deepwater's data through its tools only.", env + 1)
      : tr("Ask Claude Code in environment %1 a question. It runs on Anthropic's servers, without access to Deepwater's data: tick its box to let it read.", env + 1))
    : (reads ? tr("Ask the model of environment %1 a question. It runs on this computer, offline, and reads Deepwater's data through its tools.", env + 1)
      : tr("Ask the model of environment %1 a question. It runs on this computer, offline, without access to the internet, Deepwater's data or your files.", env + 1))) : ''
  const transcript = useMemo(() => msgs.map((m, i) => (
    <Message key={i} m={m} i={i} msgs={msgs} streaming={i === msgs.length - 1 && st === 'Busy'} open={open.has(i)}
      toggle={() => setOpen((s) => { const n = new Set(s); if (n.has(i)) n.delete(i); else n.add(i); return n })} />
  )), [view, open])

  const chatHost = (
    <div className="ch-left" style={web || phone ? { minWidth: 0 } : undefined}>
      <div ref={scroller} className="ch-view" onWheel={stopSlide} onPointerDown={stopSlide}
        onScroll={(e) => { if (slide.current) return; const el = e.currentTarget; follow.current = el.scrollTop >= el.scrollHeight - el.clientHeight - 8 }}>
        {empty ? <p style={{ color: p.textMute, marginTop: 0 }}>{empty}</p> : null}
        {transcript}
        {msgs.length && msgs[msgs.length - 1].role === 'user' && st === 'Starting' ? <p style={{ color: p.textMute, marginTop: 14 }}>{tr('Loading the model in memory…')}</p> : null}
      </div>
      <div className="ch-input">
        <textarea value={input} autoFocus onChange={(e) => setInput(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send() } }} />
        <button className="ai-btn go" onClick={() => (busy ? ai.cancel(env) : send())}>{busy ? tr('STOP') : tr('SEND')}</button>
      </div>
    </div>
  )
  // the line between the conversation and the activity panel drags
  const drag = (e: React.MouseEvent) => {
    const x0 = e.clientX, w0 = actW
    const move = (ev: MouseEvent) => setActW(Math.max(240, Math.min(W - 14 * 2 - CHAT_MIN - 12, w0 - (ev.clientX - x0))))
    const up = () => { window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up); setActW((w) => { set('ai.activityWidth', w); return w }) }
    window.addEventListener('mousemove', move); window.addEventListener('mouseup', up)
  }
  const envButtons = (slots?.slots ?? []).map((s) => (
    <Tip key={s.index} text={tr('Environment %1', s.index + 1)}>
      <button className={'ai-btn ch-env' + (s.index === env ? ' cur' : '')} style={phone ? { minHeight: 34 } : undefined} disabled={s.empty || s.index === env} onClick={() => onEnv(s.index)}>{s.index + 1}</button>
    </Tip>
  ))
  const webBox = (
    <Tip text={tr('The conversation in the middle, linked to what the agent does: the data it collects, its trainings, its comparisons')}>
      <label className={'ag-tick' + (web ? ' on' : '')} onClick={(e) => { e.preventDefault(); toggleWeb() }}><i className="b" />{tr('WEB')}</label>
    </Tip>
  )
  const stateEl = <span className="ch-state" style={{ color: sc, background: alpha(sc, 30), borderColor: alpha(sc, 130) }}>{'● ' + (view?.stateLabel ?? '')}</span>
  const clearBtn = <Tip text={tr("Empty this environment's conversation")}><button className="ai-btn" style={phone ? { minHeight: 34, padding: '4px 12px' } : { padding: '4px 12px' }} disabled={st === 'Busy' || !msgs.length} onClick={() => ai.clear(env)}>{tr('CLEAR')}</button></Tip>
  const skillRow = <div className="ch-skills" style={phone ? { flexDirection: 'column', gap: 4 } : undefined}>{skills.map((sk) => <SkillBox key={sk.id} env={env} skill={sk} on={slot?.skills.includes(sk.id) ?? false} />)}</div>
  const hasMl = slot?.skills.includes('ml') ?? false
  const head = <>
    <div className="ch-head" style={twoRows ? undefined : { padding: '6px 0 9px' }}>
      {/* phones: the arrow alone, the title beside it keeps its room */}
      <button className="ai-btn" style={phone ? { minHeight: 34, minWidth: 44, padding: '4px 12px', fontSize: 14 } : { padding: '4px 12px' }} title={phone ? tr('← ENVIRONMENTS') : undefined}
        aria-label={tr('← ENVIRONMENTS')} onClick={onBack}>{phone ? '←' : tr('← ENVIRONMENTS')}</button>
      <MiniCube on={!!slot && !slot.empty} state={st} />
      <div className="ch-titles">
        <span className="t">{tr('ENVIRONMENT %1', env + 1)}</span>
        <span className="m" title={slot?.displayName}>{(slot?.displayName ?? '') + (slot && slot.repo && !slot.integration ? '   ·   ' + slot.repo : '')}</span>
        <span className="i">{info.join('  ·  ')}</span>
        {!phone ? skillRow : null}
      </div>
      {!twoRows ? <>{webBox}<span style={{ width: 6 }} />{stateEl}{envButtons}{clearBtn}</> : null}
    </div>
    {twoRows ? <div className="ch-head" style={{ gap: phone ? 6 : 8 }}>{webBox}{stateEl}<span className="ai-stretch" />{envButtons}{clearBtn}</div> : null}
    {phone ? skillRow : null}
    {st === 'Failed' ? (
      <div className="ch-error"><p>{view?.error}</p><button className="ai-btn" style={{ color: 'var(--down)', borderColor: 'color-mix(in srgb, var(--down) 59%, transparent)', alignSelf: 'flex-start' }} onClick={() => ai.start(env)}>{tr('RETRY')}</button></div>
    ) : null}
  </>
  const hintEl = <div className="ch-hint">{hint}</div>
  // phones (and the WEB nodes stacked): the header, the conversation and its input take the visible page (and the WEB
  // nodes below them), the activity panel follows; the page scrolls
  if (stacked) return (
    <div ref={root} className="ch-root phone">
      <div className="ch-fit" style={{ height: fit + (web ? phoneNodesHeight() : 0) }}>
        {head}
        {web ? <Constellation env={env} view={view} hasMl={hasMl} chat={chatHost} /> : chatHost}
        {hintEl}
      </div>
      {!web ? <Activity env={env} view={view} hasMl={hasMl} width={W - 28} /> : null}
    </div>
  )
  return (
    <div ref={root} className="ch-root">
      {head}
      {web ? <Constellation env={env} view={view} hasMl={hasMl} chat={chatHost} />
        : (
          <div className="ch-split">
            {chatHost}
            <div className="ch-handle" title={tr('Drag to widen or narrow the activity panel')} onMouseDown={drag} />
            <Activity env={env} view={view} hasMl={hasMl} width={Math.max(240, Math.min(actW, W - 14 * 2 - CHAT_MIN - 12))} />
          </div>
        )}
      {hintEl}
    </div>
  )
}
