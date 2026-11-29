// AI › ML › Runs, COMPARE (the Qt app's MlCompareView): ml::comparison's report drawn as tables in the interface
// language, the same figures the agents' ml_compare quotes. One block per group (SAME MARKET: ranked setups and the
// verdict; SEVERAL MARKETS: one setup, one row per market), then what was not compared and why. A click on a table row
// opens that training.
import { useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, pal, signColor } from '../../../core/theme'
import { locale } from '../../../core/i18n'
import { TipBox } from '../../../kit'
import type { Group, Report, Row, Run, Verdict } from '../../../api/ml'
import { T, runQuestion } from './common'
import { elideRight } from './charts'

type N = number | null | undefined
const fin = (v: N): v is number => typeof v === 'number' && Number.isFinite(v)
const num = (v: N, dec = 4) => (fin(v) ? v.toFixed(dec) : '—')
const pct = (v: N, dec = 1) => (fin(v) ? (v * 100).toFixed(dec) + '%' : '—')
const signedPct = (v: N, dec = 1) => (fin(v) ? (v >= 0 ? '+' : '−') + (Math.abs(v) * 100).toFixed(dec) + '%' : '—')
const points = (v: N) => (fin(v) ? (v >= 0 ? '+' : '−') + (Math.abs(v) * 100).toFixed(1) + ' pt' : '—')
const pval = (p: N) => (!fin(p) ? '—' : p < 0.001 ? '< 0.001' : p.toFixed(3))
/** the interface language's number format (QLocale().toString) */
const loc = (v: number, dec: number) => (fin(v) ? new Intl.NumberFormat(locale(), { minimumFractionDigits: dec, maximumFractionDigits: dec }).format(v) : '—')

interface Cell { text: string; color?: string; bold?: boolean }
interface Line { id: string; tip: string; cells: Cell[] }

function wrap(g: CanvasRenderingContext2D, s: string, w: number): string[] {
  const words = s.split(' ').filter(Boolean)
  const out: string[] = []
  let cur = ''
  for (const wd of words) {
    const t = cur ? cur + ' ' + wd : wd
    if (cur && g.measureText(t).width > w) { out.push(cur); cur = wd } else cur = t
  }
  if (cur) out.push(cur)
  return out.length ? out : ['']
}

const ROW = 22, PAD = 8, PAD2 = 4
/** A painted table: the run (or market) column takes the spare width and is elided; the others fit their widest cell.
 *  compact (phones): when the figures and a readable run column do not fit, each row takes two lines. */
function Table({ heads, stretch, lines, open, compact }: { heads: string[]; stretch: number; lines: Line[]; open: (id: string) => void; compact: boolean }) {
  const [width, setWidth] = useState(600)
  const [hover, setHover] = useState<{ i: number; x: number; y: number } | null>(null)
  const meas = document.createElement('canvas').getContext('2d')!
  const headFont = font.mono(9), headFont2 = font.mono(8)
  const tw = (f: string, s: string) => { meas.font = f; return meas.measureText(s).width }
  const widths = (w: number) => {
    const ws = heads.map((h) => Math.max(0, ...h.split(' ').filter(Boolean).map((x) => tw(headFont, x))))
    for (const l of lines) l.cells.forEach((c, k) => { if (k !== stretch && k < ws.length) ws[k] = Math.max(ws[k], tw(font.mono(10, c.bold ? 700 : 400), c.text)) })
    let used = 0
    ws.forEach((x, k) => { if (k !== stretch) used += x + 2 * PAD })
    ws[stretch] = Math.max(60, w - used - 2 * PAD)
    return ws
  }
  const skipped = (k: number) => k === stretch || (stretch === 1 && k === 0)
  const twoLine = (w: number) => {
    if (!compact) return false
    const ws = widths(w)
    let used = 0
    ws.forEach((x, k) => { if (k !== stretch) used += x + 2 * PAD })
    return used + 140 + 2 * PAD > w
  }
  const widths2 = (w: number) => {
    const ws = heads.map((h, k) => (skipped(k) ? 0 : Math.max(0, ...h.split(' ').filter(Boolean).map((x) => tw(headFont2, x)))))
    for (const l of lines) l.cells.forEach((c, k) => { if (!skipped(k) && k < ws.length) ws[k] = Math.max(ws[k], tw(font.mono(10, c.bold ? 700 : 400), c.text)) })
    let used = 0, n = 0
    ws.forEach((x, k) => { if (!skipped(k)) { used += x + 2 * PAD2; n++ } })
    const extra = n ? Math.max(0, w - used) / n : 0
    return ws.map((x, k) => (skipped(k) ? x : x + extra))
  }
  const headH = (w: number) => {
    const two = twoLine(w)
    const ws = two ? widths2(w) : widths(w)
    meas.font = two ? headFont2 : headFont
    const lh = two ? 10 : 11
    let h = 0
    heads.forEach((s, k) => { if (!two || !skipped(k)) h = Math.max(h, wrap(meas, s, ws[k] + 1).length * lh) })
    return Math.ceil(h) + 8
  }
  const two = twoLine(width)
  const head = headH(width)
  const rowH = two ? 2 * ROW : ROW
  const height = head + lines.length * rowH + 2
  const ref = useCanvas((g, w) => {
    if (Math.abs(w - width) > 0.5) { setWidth(w); return }
    const c = pal()
    g.strokeStyle = c.border; g.lineWidth = 1
    g.beginPath(); g.moveTo(0, head - 0.5); g.lineTo(w, head - 0.5); g.stroke()
    const drawHead = (s: string, x: number, cw: number, right: boolean, f: string, lh: number) => {
      g.font = f; g.fillStyle = c.textMute; g.textBaseline = 'alphabetic'
      const ls = wrap(g, s, cw + 1)
      ls.forEach((ln, j) => {
        g.textAlign = right ? 'right' : 'left'
        g.fillText(ln, right ? x + cw + 1 : x, head - 4 - (ls.length - 1 - j) * lh - 2)
      })
    }
    if (two) {
      const ws = widths2(w)
      let x = 0
      heads.forEach((h, k) => { if (skipped(k)) return; drawHead(h, x + PAD2, ws[k], true, headFont2, 10); x += ws[k] + 2 * PAD2 })
      lines.forEach((l, i) => {
        const top = head + i * 2 * ROW
        if (hover?.i === i && l.id) { g.fillStyle = c.panelAlt; g.fillRect(0, top, w, 2 * ROW) }
        g.strokeStyle = alpha(c.border, 120); g.beginPath(); g.moveTo(0, top + 2 * ROW - 0.5); g.lineTo(w, top + 2 * ROW - 0.5); g.stroke()
        g.textBaseline = 'middle'; g.textAlign = 'left'
        let rx = PAD2
        if (stretch === 1 && l.cells[0]) {
          g.font = font.mono(10); g.fillStyle = l.cells[0].color ?? c.text
          g.fillText(l.cells[0].text, rx, top + ROW / 2)
          rx += g.measureText(l.cells[0].text).width + 8
        }
        const run = l.cells[stretch]
        if (run) {
          g.font = font.mono(10, run.bold ? 700 : 400); g.fillStyle = run.color ?? c.text
          g.fillText(elideRight(g, run.text, w - rx - PAD2), rx, top + ROW / 2)
        }
        let xx = 0
        l.cells.forEach((cell, k) => {
          if (skipped(k) || k >= ws.length) return
          g.font = font.mono(10, cell.bold ? 700 : 400); g.fillStyle = cell.color ?? c.text; g.textAlign = 'right'
          g.fillText(elideRight(g, cell.text, ws[k]), xx + PAD2 + ws[k], top + ROW - 2 + ROW / 2)
          xx += ws[k] + 2 * PAD2
        })
      })
      return
    }
    const ws = widths(w)
    let x = 0
    heads.forEach((h, k) => { drawHead(h, x + PAD, ws[k], !(k === stretch || k === 0), headFont, 11); x += ws[k] + 2 * PAD })
    lines.forEach((l, i) => {
      const top = head + i * ROW
      if (hover?.i === i && l.id) { g.fillStyle = c.panelAlt; g.fillRect(0, top, w, ROW) }
      g.strokeStyle = alpha(c.border, 120); g.beginPath(); g.moveTo(0, top + ROW - 0.5); g.lineTo(w, top + ROW - 0.5); g.stroke()
      let xx = 0
      l.cells.forEach((cell, k) => {
        if (k >= ws.length) return
        g.font = font.mono(10, cell.bold ? 700 : 400); g.fillStyle = cell.color ?? c.text; g.textBaseline = 'middle'
        const left = k === stretch || k === 0
        g.textAlign = left ? 'left' : 'right'
        const s = elideRight(g, cell.text, ws[k])
        g.fillText(s, left ? xx + PAD : xx + PAD + ws[k], top + ROW / 2)
        xx += ws[k] + 2 * PAD
      })
    })
  }, [lines, heads, width, hover?.i, compact])
  const lineAt = (y: number) => { const i = Math.floor((y - head) / rowH); return y >= head && i >= 0 && i < lines.length ? i : -1 }
  return (
    <>
      <canvas ref={ref} style={{ width: '100%', height, display: 'block', flex: 'none', cursor: hover && hover.i >= 0 && lines[hover.i]?.id ? 'pointer' : 'default' }}
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setHover({ i: lineAt(e.clientY - r.top), x: e.clientX, y: e.clientY }) }}
        onMouseLeave={() => setHover(null)}
        onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); const i = lineAt(e.clientY - r.top); if (i >= 0 && lines[i].id) open(lines[i].id) }} />
      {hover && hover.i >= 0 && lines[hover.i]?.tip ? <TipBox x={hover.x} y={hover.y}>{lines[hover.i].tip}</TipBox> : null}
    </>
  )
}

function scoreHead(key: string) {
  if (key === 'balanced_accuracy') return T('BALANCED ACC.')
  if (key === 'mae') return T('MAE')
  if (key === 'probe_balanced_accuracy') return T('PROBE BAL. ACC.')
  if (key === 'probe_mae') return T('PROBE MAE')
  return key.toUpperCase()
}
/** a figure that beats its reference after the tries in green, one significantly worse in red */
function edgeColor(edge: N, adjP: N) {
  const c = pal()
  if (!fin(edge)) return c.textMute
  if (fin(adjP) && adjP < 0.05) return edge > 0 ? c.up : c.down
  return c.text
}
const pColor = (p: N) => (fin(p) && p < 0.05 ? pal().accentText : pal().textDim)

export function verdictText(g: Group): string {
  const tries = T('counting the %1 setup(s) tried', g.tries)
  switch (g.verdict) {
    case 'beatsBoth': return T('The best beats both no skill and persistence, %1.', tries)
    case 'beatsNoSkillOnly':
      return g.persBetter
        ? T('The best beats no skill (%1) but not persistence: the naive rule "what was last seen happens again" does better. Nothing a simple rule does not already give.', tries)
        : T('The best beats no skill (%1) but not persistence: the naive rule "what was last seen happens again" does as well. Nothing a simple rule does not already give.', tries)
    case 'beatsNoSkill': return T('The best beats no skill, %1 (no persistence on record for this run: made by an earlier version).', tries)
    case 'worse':
      return g.beatsPersistence ? T('Even the best does worse than no skill, and not by chance, though it beats persistence here: none of these setups shows skill.')
        : T('Even the best does worse than no skill, and not by chance: none of these setups shows skill.')
    case 'notBetter':
      return g.beatsPersistence ? T('Even the best does no better than no skill, though it beats persistence here: none of these setups shows skill.')
        : T('Even the best does no better than no skill: none of these setups shows skill.')
    case 'luck':
      return g.beatsPersistence ? T('After %1 setup(s) tried, the best is not distinguishable from no skill (adj. p %2): its edge can be luck, even though it beats persistence.', g.tries, pval(g.verdictAdjP))
        : T('After %1 setup(s) tried, the best is not distinguishable from no skill (adj. p %2): its edge can be luck.', g.tries, pval(g.verdictAdjP))
    case 'unknown': return T('No test against no skill for these runs: their no-skill prediction was not recorded (made by an earlier version).')
    default: return ''
  }
}
export function verdictTone(v: Verdict): string {
  const c = pal()
  return v === 'beatsBoth' || v === 'beatsNoSkill' ? c.up : v === 'worse' || v === 'notBetter' ? c.down : c.warn
}

const paramsOf = (json: string): Record<string, unknown> => { try { return JSON.parse(json) ?? {} } catch { return {} } }
function paramText(json: string, only: string[], all: boolean) {
  const o = paramsOf(json)
  return Object.keys(o).sort().filter((k) => all || only.includes(k)).map((k) => {
    const v = o[k]
    const val = typeof v === 'number' ? String(Number(v.toPrecision(6))) : typeof v === 'boolean' ? String(v) : typeof v === 'string' ? v : JSON.stringify(v)
    return `${k}=${val}`
  }).join(' · ')
}
/** the parameters whose values differ between the group's rows: what tells its setups apart */
function differing(rows: Row[]) {
  const keys = new Set<string>()
  for (const r of rows) for (const k of Object.keys(paramsOf(r.params))) keys.add(k)
  return [...keys].filter((k) => new Set(rows.map((r) => JSON.stringify(paramsOf(r.params)[k] ?? null))).size > 1).sort()
}
/** refs.json's reason (the trainer's English) in the interface language */
function whyText(w: string) {
  const fixedTexts = ["the test rows' dates differ from the run's: the data set was rebuilt since", "the test rows' actual values differ from the run's: the data set was rebuilt since",
    "the rebuilt no-skill class differs from the run's", 'its data set is no longer on disk', 'the trainer stopped while adding them']
  if (fixedTexts.includes(w)) return T(w)
  let m = /^the data set now gives (\d+) test rows, the run had (\d+): it was rebuilt since$/.exec(w)
  if (m) return T('the data set now gives %1 test rows, the run had %2: it was rebuilt since', m[1], m[2])
  m = /^the rebuilt no-skill (\S+) \((.*)\) differs from the run's \((.*)\)$/.exec(w)
  if (m) return T("the rebuilt no-skill %1 (%2) differs from the run's (%3)", m[1], m[2], m[3])
  return w
}

const Lbl = ({ s, cls, color }: { s: string; cls: string; color: string }) => <div className={'ml-t ' + cls} style={{ color, whiteSpace: 'pre-wrap' }}>{s}</div>

export function CompareView({ rep, runs, algoName, open, compact }: { rep: Report; runs: Run[]; algoName: (id: string) => string; open: (id: string) => void; compact: boolean }) {
  const c = pal()
  const byId = new Map(runs.map((r) => [r.id, r]))
  const runName = (id: string) => byId.get(id)?.name ?? id
  const questionOf = (id: string) => { const r = byId.get(id); return r ? runQuestion(r) : '' }
  const params = (p: string) => { const t = paramText(p, [], true); return t ? '  ' + t : '' }
  const out: React.ReactNode[] = []
  out.push(<Lbl key="t" s={T('COMPARISON · %1 TRAININGS', rep.compared)} cls="mono12 b" color={c.text} />)
  out.push(<Lbl key="d" s={T('Every figure is computed by Deepwater from the trainings\' own files, the same the agents quote. p: paired block bootstrap on the same test rows; adj. p: p × the setups tried on that market and question (re-runs of one setup count once). Under 0.05: unlikely to be chance. Click a row to open the training.')} cls="sans11" color={c.textMute} />)
  if (rep.leftOut.length)
    out.push(<Lbl key="lo" s={T('Left out, not finished: %1', rep.leftOut.slice(0, 6).map((s) => runName(s.split(' ')[0])).join(' · ')) + (rep.leftOut.length > 6 ? ' …' : '')} cls="mono10" color={c.textDim} />)
  rep.groups.forEach((g, gi) => {
    const k0 = 'g' + gi
    out.push(<div key={k0 + 's'} style={{ height: 10, flex: 'none' }} />)
    if (g.mode === 'oneSetupOnly') {
      out.push(<Lbl key={k0 + 'a'} s={T('SAME MARKET · %1', g.market)} cls="micro" color={c.accentText} />)
      out.push(<Lbl key={k0 + 'b'} s={questionOf(g.onlyRun)} cls="mono10" color={c.textDim} />)
      out.push(<Lbl key={k0 + 'c'} s={T('%1 runs of one setup only: the same result each time, nothing to rank.', g.copiesOnly)} cls="sans11" color={c.textDim} />)
      return
    }
    const same = g.mode === 'sameMarket'
    const first = g.rows[0]?.id ?? ''
    if (same) {
      out.push(<Lbl key={k0 + 'a'} s={T('SAME MARKET · %1', g.market)} cls="micro" color={c.accentText} />)
      let sub = questionOf(first)
      if (g.testPeriod) sub += ' · ' + T('test %1', g.testPeriod)
      sub += ' · ' + (g.dataHash ? T('data %1', g.dataHash) : T('data version not recorded (older runs)'))
      out.push(<Lbl key={k0 + 'b'} s={sub} cls="mono10" color={c.textDim} />)
      out.push(<Lbl key={k0 + 'c'} s={T('%1 setup(s) here; %2 different setup(s) tried on this market and question in all.', g.setups, g.tries)} cls="mono10" color={c.textMute} />)
    } else {
      out.push(<Lbl key={k0 + 'a'} s={T('SEVERAL MARKETS · %1', algoName(g.algorithm) + params(g.params))} cls="micro" color={c.accentText} />)
      out.push(<Lbl key={k0 + 'b'} s={questionOf(first)} cls="mono10" color={c.textDim} />)
      out.push(<Lbl key={k0 + 'c'} s={T('Each market against its own reference: raw scores do not compare across markets.')} cls="mono10" color={c.textMute} />)
    }
    const diff = differing(g.rows)
    const who = (r: Row) => {
      const d = paramText(r.params, diff, false)
      let s = same ? algoName(r.algorithm) + (d ? '  ' + d : '') : r.market
      if (same && r.copies > 1) s += ` ×${r.copies}`
      return s
    }
    const tip = (r: Row) => runName(r.id) + '\n' + algoName(r.algorithm) + params(r.params) + '\n' + r.id
    let heads: string[] = []
    const lines: Line[] = []
    if (g.kind === 'predict' || g.kind === 'probe') {
      if (same) heads.push('#')
      heads = heads.concat([same ? T('SETUP') : T('MARKET'), scoreHead(g.scoreKey), T('NO SKILL'), g.values ? T('ERROR REMOVED') : T('EDGE'), T('ADJ. P'), T('VS PERSISTENCE'), T('ADJ. P')])
      g.rows.forEach((r, i) => {
        const cells: Cell[] = []
        if (same) cells.push({ text: String(i + 1), color: c.textMute })
        cells.push({ text: who(r), color: c.text, bold: i === 0 && same })
        cells.push({ text: g.values ? num(r.value) : pct(r.value), color: c.text, bold: true })
        cells.push({ text: g.values ? num(r.reference) : pct(r.reference), color: c.textDim })
        cells.push({ text: g.values ? signedPct(r.edge) : points(r.edge), color: edgeColor(r.edge, r.adjP), bold: true })
        cells.push({ text: pval(r.adjP) + (same ? '' : ` (${r.tries})`), color: pColor(r.adjP) })
        cells.push({ text: g.values ? signedPct(r.persEdge) : points(r.persEdge), color: edgeColor(r.persEdge, r.persAdjP) })
        cells.push({ text: pval(r.persAdjP), color: pColor(r.persAdjP) })
        lines.push({ id: r.id, tip: tip(r), cells })
      })
    } else if (g.kind === 'trade') {
      if (same) heads.push('#')
      heads = heads.concat([same ? T('SETUP') : T('MARKET'), T('TEST RETURN'), T('BUY & HOLD'), T('EXCESS'), T('RANDOM BEATEN')])
      if (same) heads.push(T('SHARPE'), T('MAX DRAWDOWN'))
      g.rows.forEach((r, i) => {
        const cells: Cell[] = []
        if (same) cells.push({ text: String(i + 1), color: c.textMute })
        cells.push({ text: who(r), color: c.text, bold: i === 0 && same })
        cells.push({ text: signedPct(r.value), color: signColor(r.value ?? 0), bold: true })
        cells.push({ text: signedPct(r.reference), color: c.textDim })
        cells.push({ text: signedPct(r.edge), color: signColor(r.edge ?? 0), bold: true })
        cells.push({ text: pct(r.beaten, 0), color: fin(r.beaten) && r.beaten >= 0.95 ? c.up : c.textDim })
        if (same) cells.push({ text: num(r.sharpe, 2), color: c.textDim }, { text: signedPct(r.maxDrawdown), color: c.textDim })
        lines.push({ id: r.id, tip: tip(r), cells })
      })
    } else {
      if (same) heads.push('#')
      heads = heads.concat([same ? T('SETUP') : T('MARKET'), T('GROUPS'), T('SILHOUETTE')])
      if (same) heads.push(T('DAVIES-BOULDIN'), T('BIC')); else heads.push(T('LONGEST GROUP (ROWS)'))
      g.rows.forEach((r, i) => {
        const cells: Cell[] = []
        if (same) cells.push({ text: String(i + 1), color: c.textMute })
        cells.push({ text: who(r), color: c.text, bold: i === 0 && same })
        cells.push({ text: String(r.groups), color: c.text })
        cells.push({ text: num(r.silhouette, 3), color: c.text, bold: true })
        if (same) cells.push({ text: num(r.daviesBouldin, 3), color: c.textDim }, { text: num(r.bic, 0), color: c.textDim })
        else cells.push({ text: num(r.longest, 1), color: c.textDim })
        lines.push({ id: r.id, tip: tip(r), cells })
      })
    }
    out.push(<Table key={k0 + 't'} heads={heads} stretch={same ? 1 : 0} lines={lines} open={open} compact={compact} />)
    // what the table says
    if (same && (g.kind === 'predict' || g.kind === 'probe')) {
      if (g.topA) {
        const d = g.values ? T('MAE lower by %1', num(g.topDiff)) : T('balanced accuracy %1', points(g.topDiff))
        out.push(<Lbl key={k0 + 'top'} s={T('Best against second on their %1 shared test rows: %2, p %3. %4', g.topRows, d, pval(g.topP),
          fin(g.topP) && g.topP < 0.05 ? T('The best is really better on these rows.') : T('Not significantly different: choose on other grounds (simpler model, steadier folds).'))} cls="sans11" color={c.textDim} />)
      }
      out.push(<Lbl key={k0 + 'v'} s={verdictText(g)} cls="sans12 db" color={verdictTone(g.verdict)} />)
      const word = (p: N, pw: N) => (fin(p) && p < 0.05 ? T('better') : fin(pw) && pw < 0.05 ? T('worse') : T('no difference'))
      const vs = g.rows.filter((r) => fin(r.harP)).map((r) => r.algorithm + ' : HAR ' + word(r.harP, r.harPWorse) + ', EWMA ' + word(r.ewmaP, r.ewmaPWorse))
      if (vs.length) out.push(<Lbl key={k0 + 'vol'} s={T('Against the volatility references: %1.', vs.join(' · '))} cls="sans11" color={c.textDim} />)
      const money: string[] = []
      let bh: N = NaN, bp: N = NaN
      for (const r of g.rows) { if (!fin(r.tradeNet)) continue; money.push(r.algorithm + ' ' + signedPct(r.tradeNet)); bh = r.tradeBuyHold; bp = r.tradeCostBp }
      if (money.length) out.push(<Lbl key={k0 + 'm'} s={T('Traded after costs (%1 bp a side, long when the model says up): %2. Buy & hold on the same rows: %3.', loc(bp ?? NaN, 1), money.join(' · '), signedPct(bh))} cls="sans11" color={c.textDim} />)
      if (fin(g.pbo))
        out.push(<Lbl key={k0 + 'pbo'} s={T('Overfitting across these %1 setups (PBO, on their %2 shared test rows): %3 % chance that the setup best on half the rows is at or below the median on the other half. %4',
          g.setups, g.pboRows, loc(g.pbo * 100, 0), g.pbo > 0.5 ? T('Above 50 %: picking the best here is mostly picking luck.') : T('Under 50 %: the ranking holds from one half of the rows to the other.'))} cls="sans11" color={c.textDim} />)
    } else if (g.kind === 'trade') {
      if (same) out.push(<Lbl key={k0 + 'n'} s={T('Noise: random agents trading as often returned %1 to %2 (5th to 95th percentile); differences inside that band are chance. No paired test for simulated trading.', signedPct(g.noiseLo), signedPct(g.noiseHi))} cls="sans11" color={c.textDim} />)
      else out.push(<Lbl key={k0 + 'n'} s={T('Above buy & hold on %1 of %2 markets, beats 95 % of random agents on %3; mean excess %4.', g.beat, g.known, g.sig, signedPct(g.meanEdge))} cls="sans12 db"
        color={g.beat * 2 > g.known ? c.up : g.beat === 0 ? c.down : c.warn} />)
    } else if (g.kind === 'groups') {
      out.push(<Lbl key={k0 + 'n'} s={same ? T('Silhouette: higher means groups further apart (above 0.5 well apart, near 0 overlapping). Davies-Bouldin: lower is better. BIC: lower is better, between Gaussian-mixture runs only. No test of significance for groupings.')
        : T('Descriptive only: groupings on different markets have no common score; compare how many groups and how long they last.')} cls="sans11" color={c.textDim} />)
    }
    if (!same && (g.kind === 'predict' || g.kind === 'probe'))
      out.push(<Lbl key={k0 + 'sum'} s={T('Beats its own no skill on %1 of %2 markets, significantly (after tries) on %3; mean edge %4.', g.beat, g.known, g.sig, g.values ? signedPct(g.meanEdge) : points(g.meanEdge)) +
        (g.sig === 1 && g.known > 1 ? ' ' + T('Significant on one market only: a setup that works on one market only is likely fitted to it.') : g.beat === 0 ? ' ' + T('It shows skill on none of them.') : '')}
        cls="sans12 db" color={g.sig > 0 && g.sig * 2 >= g.known ? c.up : g.beat === 0 ? c.down : c.warn} />)
  })
  if (rep.notCompared.length) {
    out.push(<div key="ncs" style={{ height: 10, flex: 'none' }} />)
    out.push(<Lbl key="nc" s={T('NOT COMPARED')} cls="micro" color={c.textMute} />)
    const lines = rep.notCompared.slice(0, 15).map((e) => '• ' + runName(e.id) + ' — ' + (e.why === 'otherPeriod'
      ? T('same market and question as another training, but another test period: not the same rows.')
      : e.why === 'otherData' ? T('same market, question and test period as another training, but another version of the data set (rebuilt since, or not recorded for older runs): not the same rows.')
        : T('no other training of this question on this market, and its setup was not run on another market.')))
    if (rep.notCompared.length > 15) lines.push(T('… and %1 more', rep.notCompared.length - 15))
    out.push(<Lbl key="ncl" s={lines.join('\n')} cls="sans11" color={c.textDim} />)
  }
  if (rep.withoutRefs.length) {
    out.push(<div key="wrs" style={{ height: 10, flex: 'none' }} />)
    out.push(<Lbl key="wr" s={T('WITHOUT REFERENCES')} cls="micro" color={c.textMute} />)
    out.push(<Lbl key="wrl" s={T('These older trainings could not get their no-skill and persistence columns afterwards (their — above). Re-running the same setup on today\'s data set gives a training with them.') +
      '\n' + rep.withoutRefs.slice(0, 10).map(([id, why]) => '• ' + runName(id) + ' — ' + whyText(why)).join('\n')} cls="sans11" color={c.textDim} />)
  }
  if (rep.nothing) out.push(<Lbl key="no" s={T('Nothing to compare among these: tick trainings of the same question on one market, or one setup run on several markets.')} cls="sans12" color={c.warn} />)
  return <>{out}</>
}
