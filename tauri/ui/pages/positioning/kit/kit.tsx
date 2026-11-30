// React parts of the Positioning kit (the Qt app's PosKit widgets): page root with the mapped colour variables, title
// bar, footer, segmented controls, section headings, a checkable popup menu.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react'
import { map, alpha, isDefault, onAccent, useThemeRevision } from '../../../core/theme'
import { t } from '../../../core/i18n'
import { useAnimationFrame } from '../../../core/page'
import { Tip } from '../../../kit/Tip'
import './kit.css'

/** The page root: sets the --pk-* colour variables (Deepwater-measured colours through map()). */
export function PkPage({ children, style, className }: { children: ReactNode; style?: CSSProperties; className?: string }) {
  useThemeRevision()
  const v: Record<string, string> = {
    '--pk-page': map('#050402'), '--pk-tb0': map('#100902'), '--pk-tb1': map('#1e1705'), '--pk-tbline': map('#2e2818'),
    '--pk-icon': map('#cbbf96'), '--pk-tbtext': map('#635f55'), '--pk-cursor': map('#fde78f'),
    '--pk-dotdim': map('#7e763c'), '--pk-dotbright': map('#f2dd64'), '--pk-dotglow': alpha(map('#f2dd64'), 70),
    '--pk-bdg-bd': map('#7a6a1a'), '--pk-bdg-bg': map('#3a3004'), '--pk-bdg-fg': map('#f6e29a'),
    '--pk-footline': map('#1e1a0f'), '--pk-foottext': map('#57554e'), '--pk-footnote': map('#45423b'),
    '--pk-bsub': map('#2b2a1d'), '--pk-input': map('#140f05'), '--pk-hov': map('#d8d3c8'), '--pk-yellow': map('#ffd706'),
    '--pk-onyellow': isDefault() ? '#0c0601' : onAccent(), '--pk-golddark2': map('#383004'), '--pk-goldtext': map('#dfcc80'),
    '--pk-goldbd': map('#43381e'), '--pk-greyon': map('#242020'), '--pk-greytext': map('#e8e3da'),
    '--pk-sec-dot': map('#f4df8d'), '--pk-sec-text': map('#f8e4a9'), '--pk-sec-rule': map('#25241b'),
    '--pk-btnbd': map('#272215'), '--pk-btntext': map('#7d7a74'), '--pk-golddark1': map('#302404'),
    '--pk-inputtext': map('#e8e3da'), '--pk-inputfocus': map('#5c4c14'),
  }
  return <div className={`pk-page ${className ?? ''}`} style={{ ...(v as CSSProperties), ...style }}>{children}</div>
}

export type IconKind = 'users' | 'gauge' | 'bank' | 'none'
export function Icon({ kind }: { kind: IconKind }) {
  const s = { fill: 'none', stroke: 'currentColor', strokeWidth: 1.2, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const }
  if (kind === 'users') return (
    <svg className="icon" viewBox="0 0 14 14"><circle cx="5" cy="4.5" r="2.4" {...s} /><path d="M0.8 12.5C0.8 8.6 9.2 8.6 9.2 12.5" {...s} />
      <path d="M9.6 2.3C12.4 2.6 12.4 6.6 9.6 6.9" {...s} /><path d="M11 8.8C12.8 9.4 13.4 10.8 13.4 12.5" {...s} /></svg>)
  if (kind === 'gauge') return (
    <svg className="icon" viewBox="0 0 14 14"><path d={arcPath(7, 8, 6, 20, 160)} {...s} /><path d="M7 8L9.6 5.4" {...s} /></svg>)
  if (kind === 'bank') return (
    <svg className="icon" viewBox="0 0 14 14"><path d="M1 5L7 1.5L13 5Z M2 12.5H12 M3 6.5V11 M5.7 6.5V11 M8.3 6.5V11 M11 6.5V11 M1.5 13H12.5" {...s} /></svg>)
  return null
}
function arcPath(cx: number, cy: number, r: number, a0: number, a1: number) {
  const p = (a: number) => `${cx + r * Math.cos((a * Math.PI) / 180)} ${cy - r * Math.sin((a * Math.PI) / 180)}`
  return `M${p(a1)}A${r} ${r} 0 0 1 ${p(a0)}`
}

/** The pulsing dots (CSS pk-pulse: a background and a shadow, which WebKit paints again on every display refresh, 60 to
 *  120 times a second) are held and stepped from here at 30 fps while the page is visible: the same keyframes and
 *  easing, sampled at 30 fps (the Qt app's animation rule). */
export function usePulse30(root: RefObject<HTMLElement | null>, enabled = true) {
  useAnimationFrame(() => {
    const el = root.current
    if (!el) return
    const now = performance.now()
    for (const a of el.getAnimations({ subtree: true })) {
      if ((a as CSSAnimation).animationName !== 'pk-pulse') continue
      if (a.playState !== 'paused') a.pause()
      a.currentTime = now % 2000
    }
  }, 30, enabled)
}

/** [icon] ● TITLE — SUBTITLE ▌ … [right]. */
export function TitleBar({ icon, title, pulse = false, badge, badgeDot = false, right, height = 34, cursor = true }: {
  icon: IconKind; title: string; pulse?: boolean; badge?: string; badgeDot?: boolean; right?: ReactNode; height?: number; cursor?: boolean
}) {
  const root = useRef<HTMLDivElement>(null)
  usePulse30(root, pulse)
  return (
    <div ref={root} className="pk-title" style={{ height }}>
      <Icon kind={icon} />
      <i className={`dot${pulse ? ' pulse' : ''}`} />
      <span className="name">{title}{cursor ? <i className="pk-cursor" /> : null}</span>
      <div className="right">
        {right}
        {badge ? <span className="pk-badge">{badgeDot ? <i className={pulse ? 'pulse' : ''} /> : null}{badge}</span> : null}
      </div>
    </div>
  )
}

export type FooterKind = 'delayed' | 'official' | 'muted'
export function Footer({ time, note, badge, kind = 'delayed', tip, height = 26 }: { time: string; note?: string; badge?: string; kind?: FooterKind; tip?: string; height?: number }) {
  useThemeRevision()
  const c = kind === 'delayed' ? ['#f3dc8a', '#352a00', '#3f3706', '#f0d04e'] : kind === 'official' ? ['#78ccd4', '#10241c', '#273b38', '#4fd8e4'] : ['#9e9990', '#181510', '#2b281e', '#7e7a70']
  return (
    <div className="pk-footer" style={{ height }}>
      <span>{t('positioning', 'Terminal Data · %1', time)}</span>
      {note ? <Tip text={note}><span className="note">{note}</span></Tip> : <span className="note" />}
      {badge ? (
        <Tip text={tip ?? ''}>
          <span className="fb" style={{ color: map(c[0]), background: map(c[1]), borderColor: map(c[2]) }}><i style={{ background: map(c[3]) }} />{badge}</span>
        </Tip>
      ) : null}
    </div>
  )
}

/** Segmented control: yellow (solid yellow active pill), gold (dark-gold active) or grey. */
export function Segmented({ items, current, onChange, kind = 'yellow', font = '500 12px var(--mono)', spacing = 0.25, pad = 7, itemH = 20, frame = true,
  inactive = '#817d75', gap = 0, inset = 0, style }: {
  items: string[]; current: number; onChange: (i: number) => void; kind?: 'yellow' | 'gold' | 'grey'; font?: string; spacing?: number; pad?: number
  itemH?: number; frame?: boolean; inactive?: string; gap?: number; inset?: number; style?: CSSProperties
}) {
  useThemeRevision()
  return (
    <div className={`pk-seg ${kind}${frame ? ' frame' : ''}`} style={{ gap, ...({ '--pad': `${pad}px`, '--ih': `${itemH}px`, '--inactive': map(inactive) } as CSSProperties), ...style }}>
      {items.map((s, i) => (
        <button key={i} className={i === current ? 'on' : ''} style={{ font, letterSpacing: spacing, ...(i === current && inset ? { marginInline: inset } : {}) }}
          onClick={() => i !== current && onChange(i)}>{s}</button>
      ))}
    </div>
  )
}

export function SectionHeading({ text, style, right }: { text: string; style?: CSSProperties; right?: ReactNode }) {
  return <div className="pk-section" style={style}><i /><span>{text}</span><b />{right}</div>
}

export interface MenuItem { label: string; checked?: boolean; disabled?: boolean; separator?: boolean; onPick?: () => void }
/** A popup menu at (x, y) that closes on any click outside or after a pick. */
export function PopupMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ x, y })
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const r = el.getBoundingClientRect()
    setPos({ x: Math.min(x, window.innerWidth - r.width - 4), y: Math.min(y, window.innerHeight - r.height - 4) })
  }, [x, y])
  useEffect(() => {
    const f = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) onClose() }
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose() }
    setTimeout(() => window.addEventListener('mousedown', f), 0)
    window.addEventListener('keydown', k)
    return () => { window.removeEventListener('mousedown', f); window.removeEventListener('keydown', k) }
  }, [onClose])
  return (
    <div ref={ref} className="pk-menu" style={{ left: pos.x, top: pos.y }}>
      {items.map((it, i) => it.separator ? <hr key={i} /> : (
        <div key={i} className={`${it.checked ? 'check' : ''}${it.disabled ? ' off' : ''}`} onClick={() => { if (!it.disabled) { it.onPick?.(); onClose() } }}>{it.label}</div>
      ))}
    </div>
  )
}

/** Width of the element (ResizeObserver). */
export function useWidth<T extends HTMLElement>(): [React.RefObject<T | null>, number, number] {
  const ref = useRef<T | null>(null)
  const [s, setS] = useState<[number, number]>([0, 0])
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const ro = new ResizeObserver(() => setS([el.clientWidth, el.clientHeight]))
    ro.observe(el)
    setS([el.clientWidth, el.clientHeight])
    return () => ro.disconnect()
  }, [])
  return [ref, s[0], s[1]]
}
