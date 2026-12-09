// Deck (constructor "ctor/deck"): several widgets in one window, one shown at a time, chosen in its menu (a column of
// names on its left; numbers when the Deck is narrow). The widgets are its own (customtabs Placed.items): a widget
// dragged onto the Deck in the edit mode goes in (CustomPage), and in that mode each name of the menu can be dragged
// to reorder, renamed by a double click, taken out to the grid (⇱) or removed (✕). The links of the Deck are its
// widgets' (a Market selector linked to the Deck drives every widget in it that shows a market); a widget shown again
// asks its group for the value (links.ts), so it opens on the market chosen meanwhile. Keys, the menu focused: ↑ ↓,
// 1–9. The Deck shown is remembered (setting widgets.<uid>.current).
import { Suspense, useContext, useRef, useState } from 'react'
import { t } from '../../core/i18n'
import { useSetting } from '../../core/settings'
import { type DeckItem, type Placed } from '../../shell/customtabs'
import { freeSpot, place } from '../layout'
import { GRID_COLS, WidgetContext, widgetComponent, widgetDef, type WidgetProps } from '../registry'
import { BoardContext, Boundary, deckRail, sendSym } from '../board'
import './ctor.css'

const tw = (s: string, ...a: unknown[]) => t('widgets', s, ...a)
export const itemLabel = (it: DeckItem) => it.label || (widgetDef(it.type) ? tw(widgetDef(it.type)!.title) : it.type)

export function DeckWidget({ w, h }: WidgetProps) {
  const { uid, links } = useContext(WidgetContext)
  const board = useContext(BoardContext)
  const me = board?.items.find((p) => p.uid === uid)
  const items = me?.items ?? []
  const [cur, setCur] = useSetting<string>(`widgets.${uid || 'deck'}.current`, '')
  const shown = items.find((it) => it.uid === cur) ?? items[0]
  const editing = !!board?.editing
  const rail = deckRail(w)
  const narrow = rail < 100
  const target = board?.deckTarget === uid
  const [renaming, setRenaming] = useState<string | null>(null)
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null)
  const railRef = useRef<HTMLDivElement>(null)

  const setItems = (next: DeckItem[]) => {
    if (!board || !me) return
    board.save(board.items.map((p) => (p.uid === uid ? { ...p, items: next } : p)))
  }
  const pick = (i: number) => { const it = items[i]; if (it) setCur(it.uid) }
  const idx = shown ? items.indexOf(shown) : -1
  const onKey = (e: React.KeyboardEvent) => {
    if (renaming) return
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); pick((idx + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % Math.max(1, items.length)) }
    else if (/^[1-9]$/.test(e.key)) { e.preventDefault(); pick(Number(e.key) - 1) }
  }
  /** Out to the grid, in its first free place at its own size. */
  const takeOut = (it: DeckItem) => {
    if (!board || !me) return
    const d = widgetDef(it.type)
    const size = { w: Math.min(GRID_COLS, d?.size.w ?? 8), h: d?.size.h ?? 12 }
    const rest = board.items.map((p): Placed => (p.uid === uid ? { ...p, items: (p.items ?? []).filter((x) => x.uid !== it.uid) } : p))
    const spot = freeSpot(rest, size.w, size.h)
    board.save(place(rest, { uid: it.uid, type: it.type, x: spot.x, y: spot.y, ...size }), it.uid)
  }
  const remove = (it: DeckItem) => setItems(items.filter((x) => x.uid !== it.uid))
  const rename = (it: DeckItem, label: string) => {
    const l = label.trim().slice(0, 40)
    const title = widgetDef(it.type) ? tw(widgetDef(it.type)!.title) : ''
    setItems(items.map((x) => (x.uid === it.uid ? (l && l !== title ? { ...x, label: l } : { uid: x.uid, type: x.type }) : x)))
    setRenaming(null)
  }
  // reorder: a name dragged up or down the menu, in the edit mode
  const grabRow = (e: React.PointerEvent, i: number) => {
    if (!editing || e.button !== 0 || (e.target as HTMLElement).closest('button,input')) return
    e.preventDefault(); e.stopPropagation()
    const rows = [...(railRef.current?.querySelectorAll<HTMLElement>('.dw-deck-item') ?? [])].map((r) => r.getBoundingClientRect())
    let to = i
    const move = (ev: PointerEvent) => {
      to = rows.reduce((best, r, j) => (Math.abs(ev.clientY - (r.top + r.height / 2)) < Math.abs(ev.clientY - (rows[best].top + rows[best].height / 2)) ? j : best), i)
      setDrag({ from: i, to })
    }
    const up = () => {
      window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up)
      setDrag(null)
      if (to !== i) { const next = [...items]; const [x] = next.splice(i, 1); next.splice(to, 0, x); setItems(next) }
    }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up)
  }

  const C = shown ? widgetComponent(shown.type) : null
  const def = shown ? widgetDef(shown.type) : undefined
  const vw = Math.max(0, w - rail), vh = h
  const stockSend = !editing && def?.links?.stock === 'send' && links?.stock
  return (
    <div className={`dw-deck${target ? ' target' : ''}${editing ? ' editing' : ''}`}>
      <div ref={railRef} className={`dw-deck-rail${narrow ? ' narrow' : ''}`} style={{ width: rail }} tabIndex={0} onKeyDown={onKey}
        title={narrow ? undefined : tw('↑ ↓ or 1–9 switch widgets')}>
        {!narrow ? <div className="dw-deck-head">{tw('DECK')} <span>{items.length}</span></div> : null}
        {items.map((it, i) => {
          const on = it === shown
          const cls = `dw-deck-item${on ? ' on' : ''}${drag && drag.to === i && drag.from !== i ? (drag.from < i ? ' drop-after' : ' drop-before') : ''}${drag?.from === i ? ' dragged' : ''}`
          return (
            <div key={it.uid} className={cls} title={narrow ? `${i + 1}. ${itemLabel(it)}` : itemLabel(it)}
              onClick={() => setCur(it.uid)} onPointerDown={(e) => grabRow(e, i)}
              onDoubleClick={editing && !narrow ? () => setRenaming(it.uid) : undefined}>
              <span className="n">{i + 1}</span>
              {narrow ? null : renaming === it.uid ? (
                <input className="ren" autoFocus defaultValue={itemLabel(it)} spellCheck={false}
                  onBlur={(e) => rename(it, e.currentTarget.value)}
                  onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') rename(it, e.currentTarget.value); else if (e.key === 'Escape') setRenaming(null) }} />
              ) : <span className="l">{itemLabel(it)}</span>}
              {editing && !narrow && renaming !== it.uid ? (
                <span className="acts">
                  <button title={tw('Take it out of the Deck, onto the grid')} onClick={(e) => { e.stopPropagation(); takeOut(it) }}>⇱</button>
                  <button title={tw('Remove it from the Deck')} onClick={(e) => { e.stopPropagation(); remove(it) }}>✕</button>
                </span>
              ) : null}
            </div>
          )
        })}
      </div>
      <div className="dw-deck-view" style={{ left: rail }} onClickCapture={stockSend ? (e) => sendSym(e, shown!.uid, links?.stock) : undefined}>
        {shown && C && vw > 0 && vh > 0 ? (
          <WidgetContext.Provider key={shown.uid} value={{ uid: shown.uid, links }}>
            <div data-uid={shown.uid} className="dw-deck-child"><Boundary><Suspense fallback={null}><C w={vw} h={vh} /></Suspense></Boundary></div>
          </WidgetContext.Provider>
        ) : shown && !C ? <div className="dw-wg-error">{tw('Unknown widget: %1', shown.type)}</div> : (
          <div className="dw-deck-empty">
            <div>{tw('An empty Deck.')}</div>
            <div className="sub">{board ? tw('In the edit mode, drop widgets onto it: they go in, one under another in its menu.') : tw('Several widgets in one window, chosen in its menu.')}</div>
          </div>
        )}
      </div>
    </div>
  )
}
