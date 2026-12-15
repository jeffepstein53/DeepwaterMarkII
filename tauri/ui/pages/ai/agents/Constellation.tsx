// AI › Agents, the conversation with one environment's agent, WEB ticked (TOILE in French; the Qt app's
// pages/ai/Constellation, after the user's hand drawing): the conversation in the middle, linked by lines to what the agent
// does around it. COLLECTION (left): the data its tools read, newest first, the running one on top with its clock.
// TRAINING (upper right): its ML trainings (the activity panel's stack). COMPARISON (lower right): its last ml_compare —
// the comparison the app computed, as the agent read it (each group's question, best and verdict). A line lights up and
// carries moving points while its node's work runs. Phones: the conversation on top, the three nodes stacked under it.
import { useMemo, type ReactNode } from 'react'
import { useAnimationFrame } from '../../../core/page'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, pal } from '../../../core/theme'
import type { ChatView } from '../../../api/ai'
import { tr, useSize, compactWidth } from '../common'
import { toolLabel, Trainings, useAgentRuns } from './Activity'

const CAPTION = 24
const PHONE_NODE = [300, 340, 260]
const PHONE_GUTTER = 26, PHONE_GAP = 12
/** Narrower than this, the three nodes do not fit beside the conversation (180 + 380 + 220 px and the links): stacked
 *  under it as on a phone (a split view's half, a small window). */
export const WEB_MIN = 800
export const stacked = (w: number) => compactWidth(w) || (w > 0 && w < WEB_MIN)
export const phoneNodesHeight = () => PHONE_GAP + 3 * (CAPTION + PHONE_GAP) + PHONE_NODE[0] + PHONE_NODE[1] + PHONE_NODE[2]

const isCollect = (n: string) => n.startsWith('get_') || n.startsWith('read_') || ['ml_datasets', 'ml_load_dataset', 'ml_read_dataset', 'golden_series', 'bt_indicators'].includes(n)
function askedFor(args: Record<string, unknown> | undefined): string {
  const parts: string[] = []
  for (const k of ['symbol', 'symbols', 'market', 'ticker', 'dataset', 'key', 'country', 'series', 'indicator', 'source', 'query', 'currency', 'bank', 'timeframe', 'interval', 'page']) {
    const v = args?.[k]
    if (typeof v === 'string' && v) parts.push(v)
    else if (Array.isArray(v) && v.length) parts.push(v.slice(0, 4).map(String).join(', ') + (v.length > 4 ? ' …' : ''))
    else if (typeof v === 'number') parts.push(String(v))
    if (parts.length >= 3) break
  }
  return parts.join(' · ')
}
const agoText = (ms: number) => {
  const s = Math.floor((Date.now() - ms) / 1000)
  if (s < 60) return tr('just now')
  if (s < 3600) return tr('%1 min ago', Math.floor(s / 60))
  if (s < 86400) return tr('%1 h ago', Math.floor(s / 3600))
  return new Date(ms).toLocaleString(undefined, { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' })
}

type R = { x: number; y: number; w: number; h: number }
function place(W: number, H: number): { chat: R; collect: R; train: R; compare: R } {
  const m = 6, gapMin = 44
  if (stacked(W)) {
    const chat = { x: m, y: m, w: W - 2 * m, h: Math.max(120, H - 2 * m - phoneNodesHeight()) }
    let y = chat.y + chat.h + PHONE_GAP
    const nodes: R[] = []
    for (let k = 0; k < 3; k++) { y += CAPTION; nodes.push({ x: m + PHONE_GUTTER, y, w: W - 2 * m - PHONE_GUTTER, h: PHONE_NODE[k] }); y += PHONE_NODE[k] + PHONE_GAP }
    return { chat, collect: nodes[0], train: nodes[1], compare: nodes[2] }
  }
  const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v))
  let leftW = clamp(Math.trunc(W * 0.2), 180, 320), rightW = clamp(Math.trunc(W * 0.27), 220, 440)
  let chatW = clamp(Math.trunc(W * 0.4), 380, 680)
  let spare = W - 2 * m - leftW - rightW - chatW - 2 * gapMin
  if (spare < 0) { const cut = Math.min(-spare, chatW - 360); chatW -= cut; spare += cut }
  if (spare < 0) { const cut = -spare; leftW = Math.max(150, leftW - Math.trunc(cut / 2)); rightW = Math.max(180, rightW - (cut - Math.trunc(cut / 2))); spare = 0 }
  const extra = Math.min(Math.trunc(spare / 2), 70)
  chatW += Math.max(0, spare - 2 * extra)
  const gap = gapMin + extra
  const top = m + CAPTION, bottom = H - m
  const ch = clamp(Math.trunc(H * 0.46), 180, 420)
  const collect = { x: m, y: clamp(Math.trunc(H * 0.55) - Math.trunc(ch / 2), top, bottom - ch), w: leftW, h: ch }
  const chat = { x: collect.x + leftW + gap, y: m, w: chatW, h: H - 2 * m }
  const rx = chat.x + chatW + gap, rw = W - m - rx
  const avail = bottom - top
  let th = clamp(Math.trunc(avail * 0.52), 220, 520), cmh = clamp(Math.trunc(avail * 0.34), 150, 360)
  const vgap = CAPTION + 22
  if (th + vgap + cmh > avail) { const k = (avail - vgap) / (th + cmh); th = Math.trunc(th * k); cmh = Math.trunc(cmh * k) }
  const ind = Math.min(28, Math.trunc(rw / 10))
  const train = { x: rx + ind, y: top + Math.trunc((avail - th - vgap - cmh) * 0.15), w: rw - ind, h: th }
  const compare = { x: rx, y: train.y + th + vgap, w: rw - ind, h: cmh }
  if (compare.y + compare.h > bottom) compare.y = bottom - compare.h
  return { chat, collect, train, compare }
}

function Collect({ view }: { view: ChatView | null }) {
  const tool = view?.activeTool
  const live = !!tool && isCollect(tool.name)
  const msgs = (view?.messages ?? []).filter((m) => m.role === 'tool' && isCollect(m.call?.name ?? ''))
  const failed = msgs.filter((m) => !m.ok).length
  const p = pal()
  const secs = live && view?.activeSince ? Math.floor((Date.now() - view.activeSince) / 1000) : 0
  return (
    <div style={{ position: 'absolute', inset: '10px 12px', display: 'flex', flexDirection: 'column', overflow: 'hidden' }}>
      {live ? <>
        <div style={{ display: 'flex', height: 18, alignItems: 'center' }}>
          <span style={{ font: '600 12px var(--sans)', color: p.accentText, flex: 1, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }}>{'● ' + toolLabel(tool!.name)}</span>
          <span style={{ font: '10px var(--mono)', color: p.textDim }}>{`${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`}</span>
        </div>
        {askedFor(tool!.arguments) ? <div style={{ font: '10px var(--mono)', color: p.textDim, marginLeft: 14, height: 16, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }}>{askedFor(tool!.arguments)}</div> : null}
        <div style={{ borderTop: `1px solid ${p.divider}`, margin: '6px 0 8px' }} />
      </> : null}
      {!msgs.length && !live ? <div className="ai-note">{tr('Nothing collected yet. The data this agent reads (prices, macro series, news, data sets for training) shows here, newest first.')}</div> : null}
      {msgs.length ? <div style={{ font: '700 9px var(--mono)', letterSpacing: 1.2, color: p.textMute, height: 20, whiteSpace: 'pre' }}>{tr('%1 READ(S)', msgs.length) + (failed ? '  ·  ' + tr('%1 REFUSED', failed) : '')}</div> : null}
      {[...msgs].reverse().map((m) => (
        <div key={m.index} style={{ height: 36, flex: 'none', position: 'relative' }}>
          <b style={{ position: 'absolute', left: 0, top: 0, font: '700 10px var(--mono)', color: m.ok ? p.up : p.down }}>{m.ok ? '✓' : '✕'}</b>
          <span style={{ position: 'absolute', left: 16, right: 40, top: 0, font: '11px var(--sans)', color: m.ok ? p.text : p.down, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }}>{toolLabel(m.call?.name ?? '')}</span>
          <span style={{ position: 'absolute', right: 0, top: 0, font: '9px var(--mono)', color: p.textMute }}>{new Date(m.atMs).toTimeString().slice(0, 5)}</span>
          <span style={{ position: 'absolute', left: 16, right: 0, top: 16, font: '9px var(--mono)', color: p.textDim, overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }}>{askedFor(m.call?.arguments) || m.call?.name}</span>
        </div>
      ))}
    </div>
  )
}

function Compare({ view, hasMl }: { view: ChatView | null; hasMl: boolean }) {
  const p = pal()
  const live = view?.activeTool?.name === 'ml_compare'
  const msgs = view?.messages ?? []
  let m = null as (typeof msgs)[number] | null
  for (let i = msgs.length - 1; i >= 0; i--) if (msgs[i].role === 'tool' && msgs[i].call?.name === 'ml_compare') { m = msgs[i]; break }
  return (
    <div style={{ position: 'absolute', inset: '10px 12px', display: 'flex', flexDirection: 'column', overflow: 'hidden', gap: 4 }}>
      {live ? <div style={{ font: '600 12px var(--sans)', color: p.accentText, height: 26 }}>{'● ' + toolLabel('ml_compare') + '…'}</div> : null}
      {!m ? <div className="ai-note">{hasMl ? tr('No comparison yet. When this agent compares its trainings, each group\'s best and the verdict show here.') : tr('Tick “Machine learning” to let this agent train and compare models.')}</div> : <>
        <div style={{ font: '700 9px var(--mono)', letterSpacing: 1.2, color: p.textMute, height: 20 }}>{agoText(m.atMs).toUpperCase()}</div>
        <div style={{ font: '10px var(--mono)', color: m.ok ? p.textDim : p.down, whiteSpace: 'pre-wrap', lineHeight: 1.4, overflow: 'hidden' }}>{m.ok ? m.text : m.text.split('\n')[0]}</div>
      </>}
    </div>
  )
}

export default function Constellation({ env, view, hasMl, chat }: { env: number; view: ChatView | null; hasMl: boolean; chat: ReactNode }) {
  const [box, W, H] = useSize<HTMLDivElement>()
  const L = useMemo(() => place(W, H), [W, H])
  const [runs] = useAgentRuns(env)
  const tool = view?.activeTool?.name ?? ''
  const active = [isCollect(tool), tool === 'ml_train' || runs.some((r) => r.state === 'running'), tool === 'ml_compare']
  const phone = stacked(W)
  const lines = (): [number, number, number, number][] => {
    const { chat: c, collect, train, compare } = L
    if (phone) return [collect, train, compare].map((r, k) => [6 + [16, 10, 4][k], c.y + c.h + 1, r.x, r.y + 16])
    const cy = Math.max(c.y + 30, Math.min(c.y + c.h - 30, collect.y + collect.h / 2))
    return [
      [c.x, cy, collect.x + collect.w + 1, collect.y + collect.h / 2],
      [c.x + c.w + 1, c.y + c.h * 0.3, train.x, train.y + train.h / 2],
      [c.x + c.w + 1, c.y + c.h * 0.68, compare.x, compare.y + compare.h / 2],
    ]
  }
  const cv = useCanvas((g, w, h) => {
    const p = pal()
    g.fillStyle = p.bg; g.fillRect(0, 0, w, h)
    // the star field, faint (seeded: the same at each paint)
    let seed = 20261119
    const rnd = (n: number) => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return (seed >>> 8) % n }
    const n = Math.trunc((w * h) / 7000)
    for (let i = 0; i < n; i++) {
      const x = rnd(Math.max(1, Math.trunc(w))), y = rnd(Math.max(1, Math.trunc(h)))
      const big = rnd(12) === 0
      g.fillStyle = alpha(big ? p.accentText : p.textMute, big ? 70 : 25 + rnd(45))
      g.beginPath(); g.arc(x, y, big ? 1.3 : 0.7, 0, Math.PI * 2); g.fill()
    }
    const t = performance.now() / 1000
    lines().forEach(([ax, ay, bx, by], k) => {
      const on = active[k]
      g.strokeStyle = on ? alpha(p.accent, 170) : alpha(p.borderHi, 150); g.lineWidth = on ? 1.6 : 1.1
      g.beginPath(); g.moveTo(ax, ay); g.lineTo(bx, by); g.stroke()
      for (const [ex, ey] of [[ax, ay], [bx, by]]) {
        g.fillStyle = alpha(on ? p.accent : p.borderHi, 60); g.beginPath(); g.arc(ex, ey, 5, 0, Math.PI * 2); g.fill()
        g.fillStyle = on ? p.accentText : p.textDim; g.beginPath(); g.arc(ex, ey, 2.2, 0, Math.PI * 2); g.fill()
      }
      if (on) for (let j = 0; j < 2; j++) {   // a point travels from the conversation to the node
        const f = (t / 1.3 + j * 0.5) % 1
        const x = ax + (bx - ax) * f, y = ay + (by - ay) * f
        const gr = g.createRadialGradient(x, y, 0, x, y, 9)
        gr.addColorStop(0, alpha(p.accentText, 220)); gr.addColorStop(1, alpha(p.accentText, 0))
        g.fillStyle = gr; g.beginPath(); g.arc(x, y, 9, 0, Math.PI * 2); g.fill()
      }
    })
    // the nodes' names above them
    g.font = font.mono(10, 700); g.letterSpacing = '2.2px'; g.textBaseline = 'bottom'
    const cap = (r: R, name: string, on: boolean) => { g.fillStyle = on ? p.accentText : p.textDim; g.fillText(name, r.x + 2, r.y - 6) }
    cap(L.collect, tr('COLLECTION'), active[0]); cap(L.train, tr('TRAINING'), active[1]); cap(L.compare, tr('COMPARISON'), active[2])
    g.letterSpacing = '0px'
  }, [L, active.join(), view])
  useAnimationFrame(() => cv.repaint(), 30, active.some(Boolean))
  const rs = (r: R) => ({ left: r.x, top: r.y, width: r.w, height: r.h })
  return (
    <div ref={box} className="cn">
      <canvas ref={cv} className="bg" />
      <div className="cn-chat" style={rs(L.chat)}>{chat}</div>
      <div className={'cn-node' + (active[0] ? ' lit' : '')} style={rs(L.collect)}><Collect view={view} /></div>
      <div className={'cn-node' + (active[1] ? ' lit' : '')} style={{ ...rs(L.train), overflowY: 'auto', paddingTop: 10 }}><Trainings env={env} hasMl={hasMl} only /></div>
      <div className={'cn-node' + (active[2] ? ' lit' : '')} style={rs(L.compare)}><Compare view={view} hasMl={hasMl} /></div>
    </div>
  )
}
