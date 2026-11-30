// QMenu-like popup (checkable items, separators) at a screen point, and a one-line text prompt (QInputDialog::getText).
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { M } from './qp'

export interface MenuItem { label?: string; key?: string; checked?: boolean; checkable?: boolean; disabled?: boolean; separator?: boolean }
export function PopupMenu({ x, y, items, onPick, onClose }: { x: number; y: number; items: MenuItem[]; onPick: (key: string) => void; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ x, y })
  const [hover, setHover] = useState(-1)
  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect()
    if (r) setPos({ x: Math.max(2, Math.min(x, window.innerWidth - r.width - 4)), y: Math.max(2, Math.min(y, window.innerHeight - r.height - 4)) })
  }, [x, y])
  useEffect(() => {
    const f = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) onClose() }
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }
    const t = setTimeout(() => window.addEventListener('mousedown', f), 0)
    window.addEventListener('keydown', k)
    return () => { clearTimeout(t); window.removeEventListener('mousedown', f); window.removeEventListener('keydown', k) }
  }, [onClose])
  const anyCheck = items.some((i) => i.checkable)
  return createPortal(
    <div ref={ref} style={{ position: 'fixed', left: pos.x, top: pos.y, zIndex: 7000, background: 'var(--menu-bg)', border: '1px solid var(--border)', padding: '4px 0',
      font: '400 13px var(--sans)', color: 'var(--text)', minWidth: 140, boxShadow: '0 6px 18px rgba(0,0,0,.45)' }}>
      {items.map((it, i) => it.separator ? <div key={i} style={{ height: 1, background: 'var(--border)', margin: '4px 0' }} /> : (
        <div key={i} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(-1)}
          onMouseDown={(e) => { e.preventDefault(); if (!it.disabled) { onPick(it.key ?? it.label ?? ''); onClose() } }}
          style={{ padding: '4px 16px 4px ' + (anyCheck ? 26 : 14) + 'px', position: 'relative', whiteSpace: 'nowrap', cursor: it.disabled ? 'default' : 'pointer',
            color: it.disabled ? 'var(--text-mute)' : undefined, background: hover === i && !it.disabled ? M('#2b2405') : undefined }}>
          {it.checked ? <span style={{ position: 'absolute', left: 9, color: 'var(--accent)' }}>✓</span> : null}
          {it.label}
        </div>
      ))}
    </div>, document.body)
}

export function Prompt({ x, y, title, label, onDone }: { x: number; y: number; title: string; label: string; onDone: (v: string | null) => void }) {
  const [v, setV] = useState('')
  const ref = useRef<HTMLInputElement>(null)
  useEffect(() => { ref.current?.focus() }, [])
  return createPortal(
    <div style={{ position: 'fixed', left: Math.min(x, window.innerWidth - 280), top: Math.min(y, window.innerHeight - 120), zIndex: 7000, width: 260, background: 'var(--panel)',
      border: '1px solid var(--border-hi)', padding: 12, font: '400 12px var(--sans)', color: 'var(--text)' }}>
      <div style={{ font: '700 12px var(--mono)', marginBottom: 6 }}>{title}</div>
      <div style={{ marginBottom: 6, color: 'var(--text-dim)' }}>{label}</div>
      <input ref={ref} value={v} onChange={(e) => setV(e.target.value)} style={{ width: '100%' }}
        onKeyDown={(e) => { if (e.key === 'Enter') onDone(v); else if (e.key === 'Escape') onDone(null) }} onBlur={() => onDone(null)} />
    </div>, document.body)
}
