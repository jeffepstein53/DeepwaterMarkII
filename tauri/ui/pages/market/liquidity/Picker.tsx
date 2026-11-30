// Instrument button ("EUR/USD ⌄") and its dropdown (search field + scrollable list with asset-class tags), the Qt app's
// InstrumentPicker. The dropdown closes on a pick, Escape, a second click on the button or a click outside it.
import { useEffect, useRef, useState } from 'react'
import type { Instrument } from '../../../core/quotes'
import { Painted } from '../kit/Painted'
import { M, sans, mono, adv, textIn, rrect, AL, R } from '../kit/qp'
import { tt, SearchBox } from '../kit/mkit'
import { touchEnabled } from '../../../core/touch'

export function instrumentLabel(i: Instrument | undefined, s: string) {
  if (!i) return s
  if (i.category === 'Forex') return `${i.base}/${i.quote}`
  if (i.category === 'Crypto' && i.symbol.endsWith('USD')) return i.symbol.slice(0, -3) + '/USD'
  return i.name
}
const tagOf = (c: Instrument['category']) => ({ Forex: 'FX', Index: tt('INDEX'), Commodity: tt('CMDTY'), Stock: tt('STOCK'), Crypto: tt('CRYPTO'), Bond: tt('YIELD') }[c])
const FIRST = ['EURUSD', 'GBPUSD', 'USDJPY', 'USDCHF', 'USDCAD', 'AUDUSD', 'NZDUSD', 'EURGBP', 'EURJPY', 'GBPJPY']
const ORDER: Instrument['category'][] = ['Forex', 'Index', 'Commodity', 'Crypto', 'Stock', 'Bond']

export const buttonWidth = (s: string) => Math.floor(adv(sans(11, 500), s) + 32)
export function InstrumentButton({ text, open, onClick }: { text: string; open: boolean; onClick: () => void }) {
  const [hover, setHover] = useState(false)
  return (
    <div data-picker-button style={{ width: buttonWidth(text), height: 27, flex: 'none', cursor: 'pointer' }} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}
      onMouseDown={(e) => { e.preventDefault(); onClick() }}>
      <Painted deps={[text, open, hover]} paint={(g, W, H) => {
        rrect(g, 0.5, 0.5, W - 1, H - 1, 2); g.fillStyle = M('#0f0704'); g.fill(); g.strokeStyle = hover || open ? M('#6b6040') : M('#47412d'); g.lineWidth = 1; g.stroke()
        textIn(g, sans(11, 500), M('#e3e0db'), R(10, 0, W - 20, H), AL.L | AL.VC, text)
        const cx = W - 13, cy = H / 2
        g.strokeStyle = M('#c9c5bc'); g.lineWidth = 1.1; g.lineCap = 'round'; g.lineJoin = 'round'; g.beginPath()
        if (open) { g.moveTo(cx - 2.5, cy + 1.2); g.lineTo(cx, cy - 1.3); g.lineTo(cx + 2.5, cy + 1.2) } else { g.moveTo(cx - 2.5, cy - 1.2); g.lineTo(cx, cy + 1.3); g.lineTo(cx + 2.5, cy - 1.2) }
        g.stroke()
      }} />
    </div>
  )
}

export function InstrumentDropdown({ x, y, w, h, list, current, onPick, onClose }: { x: number; y: number; w: number; h: number; list: Instrument[]; current: string; onPick: (s: string) => void; onClose: () => void }) {
  const [filter, setFilter] = useState('')
  const [hover, setHover] = useState(-1)
  const [scroll, setScroll] = useState(0)
  const scrollRef = useRef(0)
  scrollRef.current = scroll
  const ref = useRef<HTMLDivElement>(null)
  const pitch = touchEnabled() ? 34 : 25.5   // row pitch: taller rows for fingers (Qt m_item, touch)
  const all = (() => {
    const out: { symbol: string; label: string; tag: string }[] = []
    for (const s of FIRST) { const i = list.find((x) => x.symbol === s); if (i) out.push({ symbol: i.symbol, label: instrumentLabel(i, i.symbol), tag: tagOf(i.category) }) }
    for (const c of ORDER) for (const i of list) if (i.category === c && !FIRST.includes(i.symbol)) out.push({ symbol: i.symbol, label: instrumentLabel(i, i.symbol), tag: tagOf(i.category) })
    return out
  })()
  const f = filter.toLowerCase()
  const items = f ? all.filter((it) => it.label.toLowerCase().includes(f) || it.symbol.toLowerCase().includes(f) || it.tag.toLowerCase().includes(f)) : all
  const listH = h - 38, maxScroll = Math.max(0, items.length * pitch - listH)
  useEffect(() => { setScroll(0); setHover(-1) }, [filter])
  useEffect(() => {
    const i = items.findIndex((it) => it.symbol === current)
    if (i >= 0) { const yy = i * pitch; if (yy < 0 || yy + pitch > listH) setScroll(Math.max(0, Math.min(maxScroll, yy - listH / 2))) }
    const md = (e: MouseEvent) => { const t = e.target as HTMLElement; if (!ref.current?.contains(t) && !t.closest('[data-picker-button]')) onClose() }
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }
    window.addEventListener('mousedown', md); window.addEventListener('keydown', k)
    return () => { window.removeEventListener('mousedown', md); window.removeEventListener('keydown', k) }
  }, [])
  const at = (py: number) => { const i = Math.floor((py + scroll) / pitch); return i >= 0 && i < items.length ? i : -1 }
  return (
    <div ref={ref} style={{ position: 'absolute', left: x, top: y, width: w, height: h, background: M('#0d0802'), border: `1px solid ${M('#433f20')}`, zIndex: 20, boxShadow: '0 8px 20px rgba(0,0,0,.5)' }}>
      <div style={{ position: 'absolute', left: 6, top: 6, width: w - 12, height: 25 }}>
        <SearchBox placeholder={tt('Search...')} upper={false} value={filter} onChange={setFilter} autoFocus />
      </div>
      <div style={{ position: 'absolute', left: 6, top: 35, width: w - 12, height: listH }}
        onWheel={(e) => setScroll((s) => Math.max(0, Math.min(maxScroll, s + (e.deltaMode === 1 ? e.deltaY * pitch : e.deltaY))))}>
        <Painted deps={[items, scroll, hover, current]} cursor="pointer" onMove={(m) => setHover(at(m.y))} onLeave={() => setHover(-1)}
          // a finger drags the list (kinetic; a tap still picks a row); the mouse keeps the wheel
          finger={{ get: () => scrollRef.current, max: () => maxScroll, set: (v) => { scrollRef.current = v; setScroll(v) } }}
          onDown={(m) => { const i = at(m.y); if (i >= 0) onPick(items[i].symbol) }}
          paint={(g, W, H) => {
            const a = Math.floor(scroll / pitch), b = Math.min(items.length - 1, Math.floor((scroll + H) / pitch))
            for (let i = a; i <= b; i++) {
              const r = R(0, i * pitch - scroll, W, pitch - 1.5), cur = items[i].symbol === current
              if (cur || i === hover) { rrect(g, r.x, r.y, r.w, r.h, 2); g.fillStyle = cur ? M('#29251d') : M('#18140c'); g.fill() }
              textIn(g, sans(11), cur ? M('#d1c78a') : M('#dddad6'), R(r.x + 6, r.y, r.w - 46, r.h), AL.L | AL.VC, items[i].label)
              textIn(g, mono(7, 400, 0.5), M('#454139'), R(r.x, r.y, r.w - 6, r.h), AL.R | AL.VC, items[i].tag)
            }
            if (!items.length) textIn(g, sans(11), M('#5f5b54'), R(6, 4, W, 20), AL.L | AL.VC, tt('No match'))
          }} />
      </div>
    </div>
  )
}
