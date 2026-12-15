// A table block of a note (Editor.tsx does the editing): its cells are formatted text, each a RichText whose field id
// is "<block id>~<row>~<column>" (find.ts). Over the table while the caret is in it: ROW ▾ (add above / below, move up
// / down, delete), COLUMN ▾ (add left / right, move left / right, delete), HEADER (the first row in bold), DELETE.
// The menus act on the cell last written in.
import { memo, useEffect, useRef, useState, type KeyboardEvent as KEvent, type ClipboardEvent as CEvent } from 'react'
import { t } from '../../../core/i18n'
import type { Run, TableBlock } from '../../../api/notes'
import { RichText, type RichHandle } from './RichText'
import { runsOf } from './rich'
import { cellFid, cellOf } from './find'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)

export type TableOp = 'row-above' | 'row-below' | 'row-up' | 'row-down' | 'row-del' | 'col-left' | 'col-right' | 'col-move-left'
  | 'col-move-right' | 'col-del' | 'head' | 'delete'

interface Props {
  block: TableBlock
  readOnly: boolean
  register: (fid: string, h: RichHandle | null) => void
  onRuns: (fid: string, runs: Run[], sel: [number, number] | null, kind: string, data: string | null) => void
  onBefore: (fid: string, e: InputEvent) => boolean
  onKeyDown: (fid: string, e: KEvent<HTMLDivElement>) => void
  onPaste: (fid: string, e: CEvent<HTMLDivElement>) => void
  onClick: (fid: string, e: React.MouseEvent<HTMLDivElement>) => void
  onOp: (id: string, op: TableOp, r: number, c: number) => void
}

export const TableView = memo(function TableView(p: Props) {
  const b = p.block
  const at = useRef({ r: 0, c: 0 })   // the cell last written in
  const [menu, setMenu] = useState<'row' | 'col' | null>(null)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!menu) return
    const close = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setMenu(null) }
    window.addEventListener('pointerdown', close, true)
    return () => window.removeEventListener('pointerdown', close, true)
  }, [menu])
  const rows = b.rows.length, cols = b.rows[0]?.length ?? 0
  const op = (o: TableOp) => { setMenu(null); p.onOp(b.id, o, Math.min(at.current.r, rows - 1), Math.min(at.current.c, cols - 1)) }
  const keep = (e: React.PointerEvent) => e.preventDefault()
  const item = (o: TableOp, label: string, disabled = false) => <button disabled={disabled} onPointerDown={keep} onClick={() => op(o)}>{label}</button>
  return (
    <div ref={box} className={`nt-table${b.head ? ' head' : ''}`}
      onFocus={(e) => { const c = cellOf((e.target as HTMLElement).dataset.fid ?? ''); if (c) at.current = { r: c.r, c: c.c } }}>
      {!p.readOnly ? (
        <div className="nt-table-tools">
          <span className="nt-tmenu">
            <button className={menu === 'row' ? 'on' : ''} onPointerDown={keep} onClick={() => setMenu(menu === 'row' ? null : 'row')}>{nt('ROW')} ▾</button>
            {menu === 'row' ? (
              <div className="nt-pop in-table">
                {item('row-above', nt('Add a row above'))}
                {item('row-below', nt('Add a row below'))}
                {item('row-up', nt('Move the row up'), at.current.r === 0)}
                {item('row-down', nt('Move the row down'), at.current.r >= rows - 1)}
                {item('row-del', nt('Delete the row'), rows <= 1)}
              </div>
            ) : null}
          </span>
          <span className="nt-tmenu">
            <button className={menu === 'col' ? 'on' : ''} onPointerDown={keep} onClick={() => setMenu(menu === 'col' ? null : 'col')}>{nt('COLUMN')} ▾</button>
            {menu === 'col' ? (
              <div className="nt-pop in-table">
                {item('col-left', nt('Add a column to the left'))}
                {item('col-right', nt('Add a column to the right'))}
                {item('col-move-left', nt('Move the column left'), at.current.c === 0)}
                {item('col-move-right', nt('Move the column right'), at.current.c >= cols - 1)}
                {item('col-del', nt('Delete the column'), cols <= 1)}
              </div>
            ) : null}
          </span>
          <button className={b.head ? 'on' : ''} onPointerDown={keep} onClick={() => op('head')} title={nt('The first row as a header')}>{nt('HEADER')}</button>
          <span className="nt-sep" />
          <button className="nt-remove" onPointerDown={keep} onClick={() => op('delete')} title={nt('Delete the table')}>✕ {nt('DELETE')}</button>
        </div>
      ) : null}
      <div className="nt-table-scroll">
        <table style={{ minWidth: cols * 110 }}>
          <tbody>
            {b.rows.map((row, r) => (
              <tr key={r}>
                {row.map((cell, c) => (
                  <td key={c}>
                    <RichText id={cellFid(b.id, r, c)} runs={runsOf(cell)} placeholder="" register={p.register} editable={!p.readOnly}
                      onRuns={p.onRuns} onBefore={p.onBefore} onKeyDown={p.onKeyDown} onPaste={p.onPaste} onClick={p.onClick} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
})
