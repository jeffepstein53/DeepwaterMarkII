// Data › Technical data, the collection's painted tables (the Qt app's CollectionView and FootprintCollectionView): one
// row per timeframe (bars, period, indicators, holes, state, history bar), one row per archive the pair records.
import { useCanvas } from '../../../core/canvas'
import { font, pal } from '../../../core/theme'
import type { ArchiveRow, Row } from '../../../api/technicaldata'
import { elide, footprintState, int, mb, num, stateOf, tr, when, dayText } from './common'

const HEAD = 26, ROW = 46

function heads(g: CanvasRenderingContext2D, x: number[], labels: string[], skip: number[], w: number) {
  const c = pal()
  g.font = font.mono(9); g.letterSpacing = '2.4px'; g.fillStyle = c.textMute; g.textBaseline = 'middle'
  labels.forEach((h, i) => { if (!skip.includes(i)) g.fillText(h, x[i] + 6, HEAD / 2) })
  g.letterSpacing = '0px'
  g.strokeStyle = c.divider; g.lineWidth = 1; g.beginPath(); g.moveTo(0, HEAD - 0.5); g.lineTo(w, HEAD - 0.5); g.stroke()
}
function bar(g: CanvasRenderingContext2D, x: number, y: number, w: number, done: number, full: boolean) {
  const c = pal()
  g.fillStyle = c.panelAlt; g.beginPath(); g.roundRect(x, y, w, 5, 2); g.fill()
  if (done > 0) { g.fillStyle = full ? c.up : c.accent; g.beginPath(); g.roundRect(x, y, w * done, 5, 2); g.fill() }
}

export function CollectionView({ rows, collecting }: { rows: Row[]; collecting: boolean }) {
  const ref = useCanvas((g, w) => {
    const c = pal()
    // TF | BARS | FROM → TO | INDICATORS | HOLES | STATE; a phone drops INDICATORS
    const phone = w < 520
    const x = phone ? [0, 38, 102, 216, 216, 268] : [0, 44, 128, 278, 394, 478]
    heads(g, x, [tr('TF'), tr('BARS'), tr('FROM → TO'), tr('INDICATORS'), tr('HOLES'), tr('STATE')], phone ? [3] : [], w)
    const nowS = Date.now() / 1000
    g.textBaseline = 'middle'
    rows.forEach((row, r) => {
      const y = HEAD + r * ROW, s = row.state, is = row.ind
      if (row.running) { g.fillStyle = c.rowSelected; g.fillRect(0, y, w, ROW) }
      g.font = font.mono(12, 700); g.fillStyle = c.accentText; g.fillText(row.tf, x[0] + 6, y + 14)
      g.font = font.mono(11); g.fillStyle = c.text; g.fillText(int(s.count), x[1] + 6, y + 14)
      g.fillStyle = c.textDim; g.font = font.mono(10)
      g.fillText(when(s.first, row.seconds), x[2] + 6, y + 14)
      g.fillText('→ ' + when(s.last, row.seconds), x[2] + 6, y + 31)
      g.font = font.mono(11)
      g.fillStyle = is.count >= s.count && s.count > 0 ? c.up : c.text
      if (!phone) g.fillText(int(is.count), x[3] + 6, y + 14)
      const h = row.holes
      g.fillStyle = h[2] ? c.warn : c.textDim
      g.fillText(h[0] ? String(h[0]) : '—', x[4] + 6, y + 14)
      if (h[0] && !phone) { g.font = font.mono(9); g.fillStyle = c.textMute; g.fillText(tr('%1 bars', int(h[1])), x[4] + 6, y + 31) }
      const [state, sc] = stateOf(row, collecting)
      g.fillStyle = sc; g.font = font.mono(10)
      g.fillText(elide(g, state, w - x[5] - 8), x[5] + 6, y + 14)
      // history bar: from the series' first bar to now
      const span = Math.max(1, nowS - s.first)
      const done = s.count === 0 ? 0 : s.historyDone ? 1 : Math.max(0, Math.min(1, (s.last - s.first) / span))
      bar(g, x[5] + 6, y + 27, w - x[5] - 14, done, s.historyDone)
      g.strokeStyle = c.divider; g.lineWidth = 1; g.beginPath(); g.moveTo(0, y + ROW - 0.5); g.lineTo(w, y + ROW - 0.5); g.stroke()
    })
  }, [rows, collecting])
  return <canvas ref={ref} style={{ width: '100%', height: HEAD + rows.length * ROW + 4, display: 'block', flex: 'none' }} />
}

const kindName = (k: string) => (k === 'spot' ? tr('Footprint spot') : k === 'perp' ? tr('Footprint perp.') : k === 'depth' ? tr('Depth perp.') : tr('Open interest'))

export function ArchivesView({ rows, collecting }: { rows: ArchiveRow[]; collecting: boolean }) {
  const ref = useCanvas((g, w) => {
    const c = pal()
    // ARCHIVES | DAYS | FROM → TO | MISSING | SIZE | STATE; a phone drops FROM → TO and SIZE
    const phone = w < 520
    const x = phone ? [0, 116, 166, 166, 232, 232] : [0, 128, 214, 334, 398, 478]
    heads(g, x, [tr('ARCHIVES'), tr('DAYS'), tr('FROM → TO'), tr('MISSING'), tr('SIZE'), tr('STATE')], phone ? [2, 4] : [], w)
    g.textBaseline = 'middle'
    rows.forEach((row, r) => {
      const y = HEAD + r * ROW
      if (row.running) { g.fillStyle = c.rowSelected; g.fillRect(0, y, w, ROW) }
      g.font = font.mono(11, 700); g.fillStyle = c.accentText; g.fillText(kindName(row.kind), x[0] + 6, y + 14)
      g.font = font.mono(9); g.fillStyle = c.textMute
      const what = row.kind === 'spot' || row.kind === 'perp' ? tr('%1 M trades', num(row.rows / 1e6, 1)) : row.kind === 'depth' ? tr('%1 snapshots', int(row.rows)) : tr('%1 rows', int(row.rows))
      g.fillText(phone ? elide(g, what, x[1] - x[0] - 6) : what, x[0] + 6, y + 31)
      g.font = font.mono(11); g.fillStyle = c.text; g.fillText(String(row.stored), x[1] + 6, y + 14)
      g.font = font.mono(9); g.fillStyle = c.textMute; g.fillText(tr('of %1', row.wanted), x[1] + 6, y + 31)
      g.font = font.mono(10); g.fillStyle = c.textDim
      if (!phone) { g.fillText(dayText(row.first), x[2] + 6, y + 14); g.fillText('→ ' + dayText(row.last), x[2] + 6, y + 31) }
      g.font = font.mono(11); g.fillStyle = row.missing ? c.warn : c.textDim
      g.fillText(row.missing ? String(row.missing) : '—', x[3] + 6, y + 14)
      if (!phone) {
        g.fillStyle = c.text; g.fillText(mb(row.bytes), x[4] + 6, y + 14)
        g.font = font.mono(9); g.fillStyle = c.textMute
        if (row.stored) g.fillText(tr('%1 KB a day', num(row.bytes / row.stored / 1e3, 0)), x[4] + 6, y + 31)
      }
      const [state, sc] = footprintState(row, collecting)
      g.fillStyle = sc; g.font = font.mono(10)
      g.fillText(elide(g, state, w - x[5] - 8), x[5] + 6, y + 14)
      const done = row.wanted > 0 ? Math.max(0, Math.min(1, (row.stored + row.missing) / row.wanted)) : 0
      bar(g, x[5] + 6, y + 27, w - x[5] - 14, done, done >= 1)
      g.strokeStyle = c.divider; g.lineWidth = 1; g.beginPath(); g.moveTo(0, y + ROW - 0.5); g.lineTo(w, y + ROW - 0.5); g.stroke()
    })
  }, [rows, collecting])
  return <canvas ref={ref} style={{ width: '100%', height: HEAD + rows.length * ROW + 4, display: 'block', flex: 'none' }} />
}
