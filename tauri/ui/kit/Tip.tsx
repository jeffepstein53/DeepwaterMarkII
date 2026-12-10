import { useEffect, useState, type ReactElement, type ReactNode } from 'react'
import { createPortal } from 'react-dom'

/** Tooltip in the app's style (plain text, never HTML), shown on hover after 400 ms. */
export function Tip({ text, children }: { text: ReactNode; children: ReactElement }) {
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null)
  const [timer, setTimer] = useState<number | null>(null)
  const on = text != null && text !== ''
  // turned off while hovered: nothing left pending to show later
  useEffect(() => { if (!on) { if (timer) clearTimeout(timer); setTimer(null); setPos(null) } }, [on])
  // the same wrapper with or without a text: returning the bare child for an empty one remounted it (its state, focus
  // and DOM node lost) each time the text came or went
  return (
    <span
      style={{ display: 'contents' }}
      onMouseEnter={on ? (e) => { const x = e.clientX, y = e.clientY; setTimer(window.setTimeout(() => setPos({ x, y }), 400)) } : undefined}
      onMouseMove={on ? (e) => { if (pos) setPos({ x: e.clientX, y: e.clientY }) } : undefined}
      onMouseLeave={on ? () => { if (timer) clearTimeout(timer); setTimer(null); setPos(null) } : undefined}
    >
      {children}
      {on && pos ? createPortal(<TipBox x={pos.x} y={pos.y}>{text}</TipBox>, document.body) : null}
    </span>
  )
}

/** The tooltip box itself, for canvases that compute their own hover text: <TipBox x={…} y={…}>text</TipBox>. */
export function TipBox({ x, y, children }: { x: number; y: number; children: ReactNode }) {
  const left = Math.min(x + 14, window.innerWidth - 300)
  const top = y + 18 > window.innerHeight - 80 ? y - 60 : y + 18
  return <div className="dw-tip" style={{ left, top }}>{children}</div>
}
