// AI › Agents (the Qt app's pages/ai/AgentsPage + VoxelCube): the downloaded local models (and the Claude Code integration)
// on the left; four isolated environments drawn as cubes on the right. Drag a model onto a cube to load it there: the cube
// lights up from its core. Drag a loaded cube onto another to move its model; EJECT turns the cube off. Each lit cube runs
// its model in its own sandboxed process; CHAT (or a double-click on the cube) opens the conversation of that environment.
// Test hooks: DW_AI_HOVER=<slot> (drop-target highlight), DW_AI_LIGHT=<0..1> (freeze every lit cube at that intensity),
// DW_AI_CHAT=<slot> (open its chat), DW_AI_ASK=<question> (with DW_AI_CHAT), DW_AI_EVALDLG=<slot> (its EVALUATION dialog);
// DW_AI_SLOTS / DW_AI_SKILLS / DW_AI_ASOF / DW_AI_BLIND / DW_AI_EVAL / DW_AI_TOOLTEST act in Rust at launch (dw-ai).
// Phones (< 1040 px): one column — the models, then the four cubes one under the other — and the page scrolls.
import { useEffect, useMemo, useRef, useState } from 'react'
import '../ai.css'
import { drawBrackets, useCanvas } from '../../../core/canvas'
import { hook, useAnimationFrame, useEvent } from '../../../core/page'
import { useFingerDragDrop } from '../../../core/touch'
import { alpha, font, mix, pal } from '../../../core/theme'
import { Panel } from '../../../kit'
import * as ai from '../../../api/ai'
import { bytes, compactWidth, tr, useSize } from '../common'
import { drawVoxel, lightOf, voxel } from './voxel'
import ChatView from './ChatView'
import EvalDialog from './EvalDialog'

export const DESKTOP = 1040
const MIME = 'application/x-deepwater-model'

/** Words wrapped to a width (canvas text): the lines. */
export function wrapLines(g: CanvasRenderingContext2D, text: string, width: number): string[] {
  const out: string[] = []
  for (const para of text.split('\n')) {
    let line = ''
    for (const w of para.split(' ')) {
      const t = line ? line + ' ' + w : w
      if (g.measureText(t).width > width && line) { out.push(line); line = w } else line = t
    }
    out.push(line)
  }
  return out
}
export function elide(g: CanvasRenderingContext2D, text: string, width: number, middle = false): string {
  if (g.measureText(text).width <= width) return text
  if (middle) {
    let a = Math.ceil(text.length / 2), b = Math.floor(text.length / 2)
    while (a > 1 && g.measureText(text.slice(0, a) + '…' + text.slice(text.length - b)).width > width) { a--; b = Math.max(1, b - 1) }
    return text.slice(0, a) + '…' + text.slice(text.length - b)
  }
  let n = text.length
  while (n > 0 && g.measureText(text.slice(0, n) + '…').width > width) n--
  return text.slice(0, n) + '…'
}

function chip(text: string): HTMLCanvasElement {
  const p = pal(), dpr = window.devicePixelRatio || 1
  const c = document.createElement('canvas')
  const g0 = c.getContext('2d')!
  g0.font = font.mono(12, 700)
  const w = Math.ceil(g0.measureText(text).width) + 34
  c.width = w * dpr; c.height = 30 * dpr; c.style.width = `${w}px`; c.style.height = '30px'
  const g = c.getContext('2d')!
  g.scale(dpr, dpr)
  g.strokeStyle = p.accent; g.fillStyle = alpha(p.panelAlt, 235)
  g.beginPath(); g.roundRect(0.5, 0.5, w - 1, 29, 3); g.fill(); g.stroke()
  g.fillStyle = p.up; g.beginPath(); g.arc(14, 15, 4, 0, Math.PI * 2); g.fill()
  g.font = font.mono(12, 700); g.fillStyle = p.text; g.textBaseline = 'middle'; g.fillText(text, 24, 15)
  c.style.position = 'fixed'; c.style.left = '-1000px'
  return c
}
function startDrag(e: React.DragEvent, repo: string, file: string, from: number, name: string) {
  e.dataTransfer.setData(MIME, `${repo}\n${file}\n${from}`)
  e.dataTransfer.effectAllowed = from >= 0 ? 'move' : 'copy'
  const c = chip(name)
  document.body.appendChild(c)
  e.dataTransfer.setDragImage(c, 14, 15)
  setTimeout(() => c.remove(), 0)
}

export function SkillBox({ env, skill, on, px = 11 }: { env: number; skill: ai.Skill; on: boolean; px?: number }) {
  return (
    <label className={'ag-skill' + (on ? ' on' : '')} title={skill.description} style={{ fontSize: px }} onClick={(e) => { e.preventDefault(); ai.setSkill(env, skill.id, !on) }}>
      <i className="b" /><span>{skill.label}</span>
    </label>
  )
}

function ModelList({ installed }: { installed: ai.LocalModel[] }) {
  const items = [...installed.map((m) => ({ ...m, integ: false })), { repo: ai.INTEGRATION.repo, file: ai.INTEGRATION.file, size: 0, quant: '', integ: true } as any]
  return (
    <div className="ai-scroll" style={{ flex: 1, display: 'flex', flexDirection: 'column' }}>
      {items.map((m) => {
        const name = m.integ ? 'Claude Code' : (m.file.split('/').pop() ?? m.file).replace(/\.[^.]*$/, '')
        return (
          <div key={m.repo + '/' + m.file} className={'ag-model' + (m.integ ? ' integ' : '')} draggable onDragStart={(e) => startDrag(e, m.repo, m.file, -1, name)}>
            <i className="grip" />
            <div className="n">{name}</div>
            <div className="r">{m.integ ? tr("integration · Anthropic's servers") : m.repo}</div>
            {m.integ ? <div className="q" style={{ top: 6 }}>{tr('INTEGRATION')}</div> : <><div className="sz">{bytes(m.size)}</div>{m.quant ? <div className="q">{m.quant}</div> : null}</>}
          </div>
        )
      })}
    </div>
  )
}

const EMPTY_NOTE = () => tr('Isolated environment, empty. Drag a downloaded model onto the cube.')

function CubeCard({ s, skills, memTotal, phone, evalBadge, onChat, onEval }: {
  s: ai.SlotView; skills: ai.Skill[]; memTotal: number; phone: boolean; evalBadge: string; onChat: () => void; onEval: () => void
}) {
  const [box, W, H] = useSize<HTMLDivElement>()
  const [drop, setDrop] = useState(() => hook('DW_AI_HOVER') === String(s.index))
  const loaded = !s.empty
  const frozen = hook('DW_AI_LIGHT')
  // the light: 1.4 s up when a model lands, 0.6 s down when it leaves
  const anim = useRef<{ from: number; to: number; t0: number; dur: number }>({ from: loaded ? 1 : 0, to: loaded ? 1 : 0, t0: 0, dur: 1 })
  const prevLoaded = useRef(loaded)
  if (prevLoaded.current !== loaded) {
    const cur = currentLight()
    anim.current = { from: cur, to: loaded ? 1 : 0, t0: performance.now(), dur: loaded ? 1400 : 600 }
    prevLoaded.current = loaded
  }
  function currentLight(): number {
    const a = anim.current, k = Math.min(1, (performance.now() - a.t0) / a.dur)
    const e = a.to > a.from ? 1 - Math.pow(1 - k, 3) : k * k
    return a.from + (a.to - a.from) * e
  }
  const n = skills.length
  const btnH = phone ? 34 : 22
  const metrics = () => {
    const g = document.createElement('canvas').getContext('2d')!
    g.font = font.sans(11)
    const noteH = wrapLines(g, EMPTY_NOTE(), Math.max(40, W - 32)).length * 14 + 2
    const showNote = loaded || H - 62 - noteH - 24 * n >= 120
    const compact = loaded && H - 126 - 24 * n < 90 && W >= 260
    const boxesBottom = loaded ? H - 12 - btnH - 6 : H - 10
    const firstBoxY = boxesBottom - 20 - 22 * (n - 1)
    let cr: [number, number, number]
    if (compact) {
      let side = Math.max(0, Math.min(W * 0.4, H - 100 - 22 * (n - 1)))
      if (phone) side = Math.max(0, Math.min(side, firstBoxY - 34 - 8))
      cr = [14, 34, side]
    } else {
      const below = loaded ? 126 : showNote ? 62 + noteH : 60
      const side = Math.max(0, Math.min(W - 24, H - below - 24 * n))
      cr = [(W - side) / 2, 34, side]
    }
    return { noteH, showNote, compact, boxesBottom, firstBoxY, cr }
  }
  const m = useMemo(metrics, [W, H, loaded, n, phone])
  const cv = useCanvas((g, w, h) => {
    const p = pal()
    const light0 = currentLight()
    // card
    g.lineWidth = drop ? 2 : 1
    g.strokeStyle = drop ? p.accent : loaded ? mix(p.border, p.up, 0.35 * light0) : p.border
    g.fillStyle = p.panel
    g.beginPath(); g.roundRect(0.5, 0.5, w - 1, h - 1, 4); g.fill(); g.stroke()
    drawBrackets(g, 3, 3, w - 6, h - 6, drop ? p.accent : p.bracket, 10)
    // title row
    g.font = font.mono(11, 700); g.letterSpacing = '2.4px'; g.fillStyle = p.accentText; g.textBaseline = 'alphabetic'
    const title = tr('ENVIRONMENT %1', s.index + 1)
    g.fillText(title, 16, 24)
    const titleW = g.measureText(title).width
    g.font = font.mono(9, 700); g.letterSpacing = '1.4px'
    const state = s.stateLabel
    const sw = g.measureText(state).width + 22
    const pill = { x: w - 14 - sw, y: 12, w: sw, h: 18 }
    const sc = !loaded ? p.textMute : s.state === 'Failed' ? p.down : s.state === 'Starting' ? p.warn : s.state === 'Off' ? p.textDim : p.up
    g.strokeStyle = alpha(sc, 130); g.fillStyle = alpha(sc, loaded ? 40 : 18); g.lineWidth = 1
    g.beginPath(); g.roundRect(pill.x + 0.5, pill.y + 0.5, pill.w - 1, pill.h - 1, 3); g.fill(); g.stroke()
    g.fillStyle = sc; g.beginPath(); g.arc(pill.x + 9, pill.y + 9, 3, 0, Math.PI * 2); g.fill()
    g.textBaseline = 'middle'; g.fillText(state, pill.x + 16, pill.y + 9.5)
    if (evalBadge) {
      const ew = g.measureText(evalBadge).width + 16
      const ex = pill.x - 8 - ew
      if (ex > 16 + titleW + 8) {
        g.strokeStyle = alpha(p.warn, 150); g.fillStyle = alpha(p.warn, 36)
        g.beginPath(); g.roundRect(ex + 0.5, 12.5, ew - 1, 17, 3); g.fill(); g.stroke()
        g.fillStyle = p.warn; g.textAlign = 'center'; g.fillText(evalBadge, ex + ew / 2, 21.5); g.textAlign = 'left'
      }
    }
    g.letterSpacing = '0px'
    // cube
    const [cx, cy, side] = m.cr
    if (side > 4) {
      const layers = voxel(side, side, window.devicePixelRatio || 1, p.up)
      let light = light0
      if (frozen != null && loaded) light = Number(frozen)
      else if (loaded && light0 > 0.999) light = lightOf(s.state === 'Off' ? 'Off' : s.state, performance.now())
      drawVoxel(g, layers, cx, cy, light)
    }
    if (!loaded) {
      g.font = font.mono(10, 500); g.letterSpacing = '1.6px'; g.fillStyle = drop ? p.accent : p.textMute
      g.textAlign = 'center'; g.textBaseline = 'middle'
      g.fillText(drop ? tr('RELEASE TO LOAD') : tr('DROP A MODEL HERE'), w / 2, cy + side - 4 + 9)
      g.textAlign = 'left'; g.letterSpacing = '0px'
    }
    // model line(s)
    const x0 = m.compact ? cx + side + 12 : 16, lw = w - x0 - 16
    const y0 = m.compact ? cy + side / 2 - 29 : cy + side + 18
    if (loaded) {
      g.font = font.mono(12, 700); g.fillStyle = p.text; g.textBaseline = 'middle'
      g.fillText(elide(g, s.displayName, lw, true), x0, y0 + 10)
      const meta: string[] = []
      if (s.integration) meta.push(tr('INTEGRATION'), tr("runs on Anthropic's servers"))
      else {
        if (s.quant) meta.push(s.quant)
        meta.push(bytes(s.size))
        if (memTotal > 0 && s.ramPct != null) meta.push(s.ramPct < 1 ? tr('< 1% of RAM') : tr('≈ %1% of RAM', Math.round(s.ramPct)))
      }
      g.font = font.mono(10); g.fillStyle = p.textDim
      if (m.compact) {
        const lines = wrapLines(g, meta.join('  ·  '), lw).slice(0, 3)
        lines.forEach((l, i) => g.fillText(l, x0, y0 + 22 + 7 + i * 14))
      } else g.fillText(elide(g, meta.join('  ·  '), w - 32), 16, y0 + 20 + 9)
    } else if (m.showNote) {
      g.font = font.sans(11); g.fillStyle = p.textMute; g.textBaseline = 'top'
      const bottom = m.firstBoxY - 4
      const lines = wrapLines(g, EMPTY_NOTE(), w - 32)
      lines.forEach((l, i) => { if (y0 + i * 14 + 14 <= Math.max(y0 + 20, bottom)) g.fillText(l, 16, y0 + i * 14) })
    }
  }, [s, drop, m, evalBadge, memTotal])
  // the pulse: 15 fps while lit and not steady (standby and failed are steady)
  const steady = s.state === 'Off' || s.state === 'Failed'
  const animating = performance.now() - anim.current.t0 < anim.current.dur + 50
  useAnimationFrame(() => cv.repaint(), 15, (loaded && !steady && frozen == null) || animating)
  // the frames stop once the light has arrived: one render then, else an emptied cube was redrawn 15 times a second
  // until something else re-rendered the card
  const [, setSettled] = useState(0)
  useEffect(() => {
    if (!animating) return
    const h = setTimeout(() => setSettled((x) => x + 1), anim.current.t0 + anim.current.dur + 60 - performance.now())
    return () => clearTimeout(h)
  }, [animating, anim.current.t0])

  const onDrop = (e: React.DragEvent) => {
    e.preventDefault(); setDrop(false)
    const d = e.dataTransfer.getData(MIME)
    if (!d) return
    const [repo, file, from] = d.split('\n')
    if (Number(from) >= 0) { if (Number(from) !== s.index) ai.move(Number(from), s.index) } else ai.load(s.index, repo, file)
  }
  const [cx, cy, side] = m.cr
  return (
    <div ref={box} className="ag-card" onDragOver={(e) => { if (e.dataTransfer.types.includes(MIME)) { e.preventDefault(); if (!drop) setDrop(true) } }}
      onDragLeave={(e) => { if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) setDrop(false) }} onDrop={onDrop}>
      <canvas ref={cv} />
      {loaded ? <div draggable style={{ position: 'absolute', left: cx, top: cy, width: side, height: side, cursor: 'grab' }}
        onDragStart={(e) => startDrag(e, s.repo, s.file, s.index, s.displayName)} onDoubleClick={onChat} /> : null}
      <div className="skills" style={{ top: m.firstBoxY }}>
        {skills.map((sk) => <SkillBox key={sk.id} env={s.index} skill={sk} on={s.skills.includes(sk.id)} />)}
      </div>
      {loaded ? (
        <div className="btns">
          <button className="ai-btn" title={tr('Evaluation mode: the environment\'s tools answer as of a past date, as if it were then. Nothing later can be read, and the tools that only know the present are off.')}
            style={{ minHeight: phone ? 34 : undefined, ...(s.asOf > 0 ? { color: 'var(--warn)', borderColor: alpha(pal().warn, 150), background: alpha(pal().warn, 40) } : {}) }} onClick={onEval}>{tr('EVALUATION')}</button>
          <button className="ai-btn go" style={{ minHeight: phone ? 34 : undefined }} onClick={onChat}>{tr('CHAT')}</button>
          <button className="ai-btn danger" style={{ minHeight: phone ? 34 : undefined }} onClick={() => ai.eject(s.index)}>{tr('EJECT')}</button>
        </div>
      ) : null}
    </div>
  )
}

export default function AgentsPage() {
  const [root, W, H] = useSize<HTMLDivElement>()
  const phone = compactWidth(W, DESKTOP)
  // a finger held on a model (or a lit cube) picks it up and drops it on a cube (Qt: the QDrag the touch's mouse events
  // start; a webview starts no HTML drag from a finger)
  const page = useRef<HTMLDivElement>(null)
  useFingerDragDrop(page)
  const scroll = phone || (H > 0 && H < 420)
  const [view, setView] = useState<ai.SlotsView | null>(null)
  const [skills, setSkills] = useState<ai.Skill[]>([])
  const [chatEnv, setChatEnv] = useState<number | null>(null)
  const [evalEnv, setEvalEnv] = useState<number | null>(null)
  const [evalSt, setEvalSt] = useState<ai.EvalStatus | null>(null)
  const [grid, gw, gh] = useSize<HTMLDivElement>()
  const refresh = () => ai.slots().then(setView).catch(() => {})
  const refreshEval = () => ai.evalStatus(0).then(setEvalSt).catch(() => {})
  useEffect(() => {
    refresh(); refreshEval()
    ai.skills().then(setSkills).catch(() => {})
    const c = hook('DW_AI_CHAT')
    if (c != null) {
      const k = Number(c)
      setTimeout(() => {
        openChat(k)
        const q = hook('DW_AI_ASK')
        if (q) ai.ask(k, q)
      }, 300)
    }
    const d = hook('DW_AI_EVALDLG')
    if (d != null) setTimeout(() => setEvalEnv(Number(d)), 1500)
  }, [])
  useEvent<{ kind: string; env?: number }>('ai', (e) => {
    if (['slots', 'skills', 'asof', 'engine', 'installed'].includes(e.kind)) refresh()
    if (e.kind === 'eval') refreshEval()
    if (e.kind === 'slots' && chatEnv != null && e.env === chatEnv) ai.slots().then((v) => { if (v.slots[chatEnv]?.empty) setChatEnv(null) })
  })
  const openChat = (k: number) => { ai.slots().then((v) => { if (!v.slots[k]?.empty) { setChatEnv(k); ai.start(k) } }) }

  const slots = view?.slots ?? []
  const loaded = slots.filter((s) => !s.empty).length
  let mem = tr('%1 / 4 environments loaded', loaded)
  const over = !!view && view.memoryTotal > 0 && view.memoryLoaded > view.memoryTotal * 0.75
  if (view && view.memoryTotal > 0) mem += '  ·  ' + tr('models ≈ %1 of %2 RAM', bytes(view.memoryLoaded), bytes(view.memoryTotal))
  // four in a row or 2 × 2: whichever gives the bigger cube; phones: one column
  const gap = 12
  const rowSide = Math.min((gw - 3 * gap) / 4 - 24, gh - 120)
  const gridSide = Math.min((gw - gap) / 2 - 24, (gh - gap) / 2 - 120)
  const mode = phone ? 2 : rowSide > gridSide && (gw - 3 * gap) / 4 >= 290 ? 1 : 0
  const cols = mode === 2 ? 1 : mode === 1 ? 4 : 2
  const badge = (s: ai.SlotView) => {
    const protocol = !!evalSt?.running && evalSt.env === s.index
    if (protocol) return evalSt!.probing ? tr('MEMORY PROBE') : tr('EVALUATION %1 / %2', evalSt!.done + 1, evalSt!.total)
    if (s.asOf > 0) return tr('EVALUATION · %1 UTC', new Date(s.asOf * 1000).toISOString().slice(0, 16).replace('T', ' '))
    return ''
  }
  const chatOpen = chatEnv != null
  const memEl = <span className="ai-mono10" title={over ? tr('The loaded models together need more than 3/4 of this computer\'s memory.') : undefined}
    style={{ color: over ? 'var(--warn)' : 'var(--text-dim)', whiteSpace: phone ? 'pre-wrap' : 'pre' }}>{mem}</span>
  const cardH = 270
  return (
    <div className="ai-page" ref={page}>
      <div ref={root} className="ai-root" style={scroll ? { overflowY: 'auto' } : undefined}>
        <div className="ai-head">
          <span className="ai-title">{tr('AGENTS')}</span>
          <span className="ai-sub">{tr('four isolated environments')}</span>
          <span className="ai-stretch" />
          {!phone ? memEl : null}
        </div>
        {phone ? memEl : null}
        <div className="ag-body" style={{ flexDirection: phone ? 'column' : 'row', flex: scroll ? 'none' : 1, ...(scroll && !phone && !chatOpen ? { height: cardH * 2 + 12 } : {}) }}>
          {!chatOpen ? (
            <Panel title={tr('Models & integrations')} className="ag-left" style={phone ? { flex: 'none' } : undefined}>
              <ModelList installed={view?.installed ?? []} />
              {!view?.installed.length ? <div className="ai-text12" style={{ color: 'var(--text-mute)' }}>{tr('No model downloaded yet: get one in AI › LLM › Local models, then drag it onto a cube.')}</div> : null}
              <div className="ai-note">{tr('Drag a model onto a cube to load it. Drag a lit cube onto another to move its model.')}</div>
            </Panel>
          ) : null}
          <div className="ag-right" style={phone && !chatOpen ? { height: cardH * 4 + 36, flex: 'none' } : chatOpen && scroll ? { height: Math.max(phone ? 320 : 460, H - 70) + (phone ? 440 : 0), flex: 'none' } : undefined}>
            {chatOpen ? <ChatView env={chatEnv!} slots={view} skills={skills} onBack={() => setChatEnv(null)} onEnv={(k) => openChat(k)} />
              : (
                <div ref={grid} className="ag-grid" style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, gridTemplateRows: `repeat(${4 / cols}, minmax(0, 1fr))` }}>
                  {slots.map((s) => <CubeCard key={s.index} s={s} skills={skills} memTotal={view?.memoryTotal ?? 0} phone={phone} evalBadge={badge(s)}
                    onChat={() => openChat(s.index)} onEval={() => setEvalEnv(s.index)} />)}
                </div>
              )}
          </div>
        </div>
        {!chatOpen ? <div className="ag-foot">{tr("Each cube is an isolated environment: its own folder and its own sandboxed process, with no internet, no access to your files, nothing shared with the other cubes. It reads Deepwater's data only when its box is ticked. A cube holding Claude Code runs it on Anthropic's servers: what it reads through its ticked boxes is sent there.")}</div> : null}
      </div>
      {evalEnv != null ? <EvalDialog env={evalEnv} slot={slots[evalEnv]} phone={phone} onClose={() => setEvalEnv(null)} onChat={() => { const k = evalEnv; setEvalEnv(null); openChat(k) }} /> : null}
    </div>
  )
}
