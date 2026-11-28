import { useState, type ReactElement, type ReactNode } from 'react'
import { createPortal } from 'react-dom'

/** Tooltip in the app's style (plain text, never HTML), shown on hover after 400 ms. */
export function Tip({ text, children }: { text: ReactNode; children: ReactElement }) {
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null)
  const [timer, setTimer] = useState<number | null>(null)
  if (text == null || text === '') return children
  return (
    <span
      style={{ display: 'contents' }}
      onMouseEnter={(e) => { const x = e.clientX, y = e.clientY; setTimer(window.setTimeout(() => setPos({ x, y }), 400)) }}
      onMouseMove={(e) => { if (pos) setPos({ x: e.clientX, y: e.clientY }) }}
      onMouseLeave={() => { if (timer) clearTimeout(timer); setTimer(null); setPos(null) }}
    >
      {children}
      {pos ? createPortal(<TipBox x={pos.x} y={pos.y}>{text}</TipBox>, document.body) : null}
    </span>
  )
}

/** The tooltip box itself, for canvases that compute their own hover text: <TipBox x={…} y={…}>text</TipBox>. */
export function TipBox({ x, y, children }: { x: number; y: number; children: ReactNode }) {
  const left = Math.min(x + 14, window.innerWidth - 300)
  const top = y + 18 > window.innerHeight - 80 ? y - 60 : y + 18
  return <div className="dw-tip" style={{ left, top }}>{children}</div>
}
