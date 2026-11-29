// AI › ML › Runs: the trainings, newest first, one painted row each (the Qt app's RunList): a tick box for COMPARE (or
// ⌘-click / Ctrl-click a row), the name, the state pill, and the main score against its reference.
import { useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { alpha, font, onAccent, pal } from '../../../core/theme'
import { TipBox } from '../../../kit'
import type { Run } from '../../../api/ml'
import { T, created, fixed, isMac, jnum, pct, ret, stateName } from './common'
import { elideRight } from './charts'

const ROW = 50
const TEXT = 32

function secondLine(r: Run): string {
  let line = created(r.created)
  const res = r.result ?? {}
  const has = Object.keys(res).length > 0
  const fam = res.family
  if (has && fam === 'reinforcement') {
    const b = res.benchmarks ?? {}
    line += '  ·  ' + T('test %1 · buy & hold %2 · beats %3 of random agents', ret(jnum(res.test?.total_return)), ret(jnum(b.buy_hold?.total_return)), pct(jnum(b.random?.beaten), 0))
  } else if (has && fam === 'self_supervised') {
    const h = res.history ?? []
    if (h.length) line += '  ·  ' + T('loss %1 → %2', Number(h[0].train ?? 0).toFixed(3), Number(h[h.length - 1].train ?? 0).toFixed(3))
    const pr = res.probe ?? {}
    if (pr.task === 'classification') line += '  ·  ' + T('probe %1 (raw %2)', pct(jnum(pr.embeddings?.balanced_accuracy)), pct(jnum(pr.raw_now?.balanced_accuracy)))
  } else if (has && fam === 'unsupervised') {
    const kind = res.kind
    if (kind === 'clustering') {
      const groups = (res.groups ?? []).filter((g: any) => Number(g.label) >= 0).length
      line += '  ·  ' + T('%1 groups', groups)
      const sil = jnum(res.quality?.silhouette)
      if (Number.isFinite(sil)) line += '  ·  ' + T('silhouette %1', sil.toFixed(2))
    } else if (kind === 'anomaly') line += '  ·  ' + T('%1 unusual rows', pct(jnum(res.anomaly_share)))
    else if ((res.components ?? []).length) line += '  ·  ' + T('first axis explains %1', pct(jnum(res.components[0].explained)))
    else line += '  ·  ' + T('map of %1 rows', res.rows ?? 0)
  } else if (has) {
    const te = res.test ?? {}, base = res.baseline ?? {}
    line += '  ·  ' + (res.task === 'classification'
      ? T('balanced acc. %1 (no skill %2)', pct(jnum(te.balanced_accuracy)), pct(jnum(base.balanced_accuracy)))
      : T('MAE %1 (no skill %2)', fixed(jnum(te.mae)), fixed(jnum(base.mae))))
  } else if (r.error) line += '  ·  ' + r.error.split('\n')[0]
  else if (r.state === 'running') line += '  ·  ' + r.stage
  return line
}

export function RunList({ runs, selected, ticked, touchBox, onPick, onTick }: {
  runs: Run[]; selected: string; ticked: Set<string>; touchBox: boolean; onPick: (id: string) => void; onTick: (id: string) => void
}) {
  const [hover, setHover] = useState<{ i: number; box: boolean; x: number; y: number } | null>(null)
  const boxRect = (i: number) => ({ x: 10, y: i * ROW + 1 + 7, w: 14, h: 14 })
  const inBox = (x: number, y: number, i: number) => {
    if (touchBox) return i >= 0 && x < TEXT + 4
    const b = boxRect(i)
    return i >= 0 && x >= b.x - 6 && x <= b.x + b.w + 6 && y >= b.y - 6 && y <= b.y + b.h + 6
  }
  const ref = useCanvas((g, w) => {
    const c = pal()
    if (!runs.length) {
      g.font = font.sans(12); g.fillStyle = c.textMute; g.textBaseline = 'top'; g.textAlign = 'left'
      g.fillText(T('No training yet.'), 4, 6)
      return
    }
    runs.forEach((r, i) => {
      const row = { x: 0, y: i * ROW + 1, w, h: ROW - 4 }
      const sel = r.id === selected, hov = hover?.i === i, tick = ticked.has(r.id)
      g.lineWidth = 1
      g.fillStyle = sel ? alpha(c.accent, 22) : hov ? c.panelAlt : c.panel
      g.strokeStyle = sel ? c.accent : hov ? c.borderHi : c.border
      g.beginPath(); g.roundRect(row.x + 0.5, row.y + 0.5, row.w - 1, row.h - 1, 3); g.fill(); g.stroke()
      // the tick box: a run for COMPARE
      const b = boxRect(i)
      g.strokeStyle = tick ? c.accent : hov && hover?.box ? c.borderHi : alpha(c.textMute, 160)
      g.fillStyle = c.accent
      g.beginPath(); g.roundRect(b.x + 0.5, b.y + 0.5, b.w - 1, b.h - 1, 2)
      if (tick) g.fill()
      g.stroke()
      if (tick) {
        g.strokeStyle = onAccent(); g.lineWidth = 1.6; g.lineCap = 'round'; g.lineJoin = 'round'
        g.beginPath(); g.moveTo(b.x + 3, b.y + b.h / 2); g.lineTo(b.x + 5.5, b.y + b.h - 3.5); g.lineTo(b.x + b.w - 3, b.y + 3.5); g.stroke()
        g.lineCap = 'butt'
      }
      // state
      const sc = r.state === 'done' ? c.up : r.state === 'running' ? c.warn : r.state === 'stopped' ? c.textDim : c.down
      const st = r.state === 'running' ? `${Math.round(r.pct)}%` : stateName(r.state)
      g.font = font.mono(9, 700); g.letterSpacing = '1.2px'
      const sw = g.measureText(st).width + 14
      const pill = { x: row.x + row.w - 10 - sw, y: row.y + 7, w: sw, h: 16 }
      g.lineWidth = 1
      g.fillStyle = alpha(sc, 30); g.strokeStyle = alpha(sc, 140)
      g.beginPath(); g.roundRect(pill.x, pill.y, pill.w, pill.h, 3); g.fill(); g.stroke()
      g.fillStyle = sc; g.textAlign = 'center'; g.textBaseline = 'middle'
      g.fillText(st, pill.x + pill.w / 2 + 0.6, pill.y + pill.h / 2 + 0.5)
      g.letterSpacing = '0px'
      g.font = font.mono(11, 700); g.fillStyle = c.text; g.textAlign = 'left'
      const nw = row.w - sw - TEXT - 20
      g.fillText(elideRight(g, r.name, nw), row.x + TEXT, row.y + 5 + 10)
      // second line: the main score against the no-skill baseline
      g.font = font.mono(10); g.fillStyle = c.textDim
      g.fillText(elideRight(g, secondLine(r), row.w - TEXT - 10), row.x + TEXT, row.y + 25 + 9)
    })
  }, [runs, selected, ticked, hover?.i, hover?.box])
  const at = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect()
    const x = e.clientX - rect.left, y = e.clientY - rect.top
    const i = Math.floor(y / ROW)
    return { x, y, i: i >= 0 && i < runs.length ? i : -1 }
  }
  let tip = T('Tick trainings to compare them (or ⌘-click a row)')
  if (!isMac) tip = tip.replace('⌘', 'Ctrl')
  return (
    <>
      <canvas ref={ref} style={{ width: '100%', height: Math.max(runs.length * ROW + 2, 30), display: 'block', cursor: hover && hover.i >= 0 ? 'pointer' : 'default' }}
        onMouseMove={(e) => { const p = at(e); setHover({ i: p.i, box: inBox(p.x, p.y, p.i), x: e.clientX, y: e.clientY }) }}
        onMouseLeave={() => setHover(null)}
        onMouseDown={(e) => {
          const p = at(e)
          if (p.i < 0) return
          const id = runs[p.i].id
          if (inBox(p.x, p.y, p.i) || (isMac ? e.metaKey : e.ctrlKey)) { onTick(id); return }
          onPick(id)
        }} />
      {hover && hover.i >= 0 && hover.box ? <TipBox x={hover.x} y={hover.y}>{tip}</TipBox> : null}
    </>
  )
}
