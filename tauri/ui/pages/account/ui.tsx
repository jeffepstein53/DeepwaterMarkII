// DOM pieces of the Account pages: the app-styled menu (acct::styleMenu), the filter bar's combo chip (acct::ComboChip),
// dialogs in the Track Record's style (acct::dialogStyle), a plain question box (ui::askPlain) and the file pickers.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { map, onAccent, useThemeRevision } from '../../core/theme'
import { call, inTauri } from '../../core/ipc'
import { t, lang } from '../../core/i18n'
import './account.css'

/** The Account palette as CSS variables (mapped onto the theme), for the DOM parts. */
export function acctVars(): CSSProperties {
  const v: Record<string, string> = {
    '--a-bg': '#0c0601', '--a-page': '#040302', '--a-text': '#ece8de', '--a-grey': '#a29c8c', '--a-dim': '#8a8478', '--a-faint': '#5d584c',
    '--a-ghost': '#3d3a32', '--a-input': '#050401', '--a-input-b': '#2a2618', '--a-focus': '#7a6a20', '--a-value': '#fdfcf9',
    '--a-btn-b': '#3a3424', '--a-btn': '#a09988', '--a-btn-hb': '#6a5f3c', '--a-btn-db': '#24200f', '--a-btn-d': '#4a463c',
    '--a-accent': '#fdd51f', '--a-accent-h': '#ffe04a', '--a-accent-d': '#3a3218', '--a-accent-dt': '#6b6248',
    '--a-on-bg': '#2a2605', '--a-on-text': '#fde695', '--a-label': '#e6c200', '--a-long-bg': '#052423', '--a-long': '#25a2ae',
    '--a-long-b': '#1d7f88', '--a-short-bg': '#2f0a0a', '--a-short': '#e0605a', '--a-short-b': '#862d26', '--a-ok': '#3fc6d8',
    '--a-err': '#e0605a', '--a-menu-bg': '#0f0a03', '--a-menu-b': '#3a351b', '--a-menu-sel': '#433603', '--a-menu-selt': '#f0d040',
    '--a-divider': '#2d2a15', '--a-chip-bg': '#120d02', '--a-chip-b': '#2b2817', '--a-chip-hb': '#4a4428', '--a-chip-t': '#d6d0c0',
    '--a-sel': '#433603', '--a-rc-b': '#1b170d', '--a-rc-f': '#4a4224', '--a-rc-s': '#040300', '--a-rc-ph': '#4e4a40',
  }
  const out: Record<string, string> = {}
  for (const [k, c] of Object.entries(v)) out[k] = map(c)
  out['--a-on-accent'] = onAccent()
  return out as CSSProperties
}

// ------------------------------------------------------------------------------------------------- menu
export interface MenuItem { text: string; checked?: boolean; disabled?: boolean; separator?: boolean; onPick?: () => void }
let openMenu: ((m: { x: number; y: number; items: MenuItem[] } | null) => void) | null = null
export function MenuHost() {
  const [m, setM] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null)
  useThemeRevision()
  useEffect(() => { openMenu = setM; return () => { if (openMenu === setM) openMenu = null } }, [])
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null)
  useLayoutEffect(() => {
    if (!m || !ref.current) { setPos(null); return }
    const b = ref.current.getBoundingClientRect()
    setPos({ x: Math.max(4, Math.min(m.x, window.innerWidth - b.width - 4)), y: m.y + b.height > window.innerHeight - 4 ? Math.max(4, window.innerHeight - b.height - 4) : m.y })
  }, [m])
  if (!m) return null
  return createPortal(
    <div className="acct-menu-back" style={acctVars()} onMouseDown={(e) => { if (e.target === e.currentTarget) setM(null) }}>
      <div ref={ref} className="acct-menu" style={{ left: pos?.x ?? m.x, top: pos?.y ?? m.y, visibility: pos ? 'visible' : 'hidden' }}>
        {m.items.map((it, i) => it.separator ? <div key={i} className="sep" /> : (
          <div key={i} className={`item${it.disabled ? ' off' : ''}`} onMouseUp={() => { if (it.disabled) return; setM(null); it.onPick?.() }}>
            {it.checked !== undefined ? <i className={it.checked ? 'on' : ''} /> : <i className="none" />}
            {it.text}
          </div>
        ))}
      </div>
    </div>, document.body)
}
export function showMenu(x: number, y: number, items: MenuItem[]) { openMenu?.({ x, y, items }) }

// ------------------------------------------------------------------------------------------------- combo chip
export function ComboChip({ items, current, onChange, style }: { items: string[]; current: number; onChange: (i: number) => void; style?: CSSProperties }) {
  return (
    <button className="acct-chip" style={style} onClick={(e) => {
      const b = (e.currentTarget as HTMLElement).getBoundingClientRect()
      showMenu(b.left, b.bottom + 2, items.map((s, i) => ({ text: s, checked: i === current, onPick: () => { if (i !== current) onChange(i) } })))
    }}>
      <span>{items[current] ?? ''}</span>
      <svg width="10" height="7" viewBox="0 0 10 7"><path d="M1 1.5 L5 5.5 L9 1.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>
    </button>
  )
}

// ------------------------------------------------------------------------------------------------- dialogs
let pushDialog: ((n: ReactNode | null) => void) | null = null
export function DialogHost() {
  const [stack, setStack] = useState<ReactNode[]>([])
  useEffect(() => {
    const f = (n: ReactNode | null) => setStack((s) => (n === null ? s.slice(0, -1) : [...s, n]))
    pushDialog = f
    return () => { if (pushDialog === f) pushDialog = null }
  }, [])
  return <>{stack.map((n, i) => <div key={i}>{n}</div>)}</>
}
/** Shows a dialog; it calls close() when done. */
export function openDialog(render: (close: () => void) => ReactNode) {
  let closed = false
  const close = () => { if (!closed) { closed = true; pushDialog?.(null) } }
  pushDialog?.(render(close))
}

export function Dialog({ children, footer, width = 560, onClose, phone }: { children: ReactNode; footer?: ReactNode; width?: number; onClose: () => void; phone?: boolean }) {
  useThemeRevision()
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [onClose])
  return createPortal(
    <div className="acct-dlg-back" style={acctVars()} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className={`acct-dlg${phone ? ' phone' : ''}`} style={{ width: phone ? 'calc(100vw - 24px)' : width }}>
        <div className="body">{children}</div>
        {footer ? <div className="foot">{footer}</div> : null}
      </div>
    </div>, document.body)
}

export function Field({ label, children, style }: { label: string; children: ReactNode; style?: CSSProperties }) {
  return <label className="acct-field" style={style}><span>{label.toUpperCase()}</span>{children}</label>
}

/** A Yes / No question (ui::askPlain): resolves true on Yes. */
export function ask(title: string, text: string): Promise<boolean> {
  return new Promise((res) => {
    openDialog((close) => (
      <Dialog width={460} onClose={() => { close(); res(false) }} footer={<>
        <span style={{ flex: 1 }} />
        <button className="acct-btn" onClick={() => { close(); res(false) }}>{lang() === 'fr' ? 'NON' : 'NO'}</button>
        <button className="acct-btn primary" onClick={() => { close(); res(true) }}>{lang() === 'fr' ? 'OUI' : 'YES'}</button>
      </>}>
        <div className="acct-title">{title.toUpperCase()}</div>
        <div className="acct-note" style={{ whiteSpace: 'pre-wrap', color: 'var(--a-text)' }}>{text}</div>
      </Dialog>
    ))
  })
}
export function message(title: string, text: string) {
  openDialog((close) => (
    <Dialog width={520} onClose={close} footer={<><span style={{ flex: 1 }} /><button className="acct-btn primary" onClick={close}>OK</button></>}>
      <div className="acct-title">{title.toUpperCase()}</div>
      <div className="acct-note" style={{ whiteSpace: 'pre-wrap' }}>{text}</div>
    </Dialog>
  ))
}

// ------------------------------------------------------------------------------------------------- files
const isAndroid = typeof navigator !== 'undefined' && /Android/.test(navigator.userAgent)
/** A picked file that is a URI, not a path (Android content://, an iOS file URL): read with readPicked. */
export const isUri = (f: string) => /^[a-z][a-z0-9+.-]+:\/\//i.test(f)
/** The bytes (base64) of a picked URI, through plugin-fs (it opens Android content:// URIs), and a name to show. */
export async function readPicked(uri: string): Promise<{ data: string; name: string }> {
  const { readFile } = await import('@tauri-apps/plugin-fs')
  const bytes = await readFile(uri)
  let bin = ''
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  let name = ''
  try { name = isAndroid ? await call<string>('platform.displayName', { uri }) : decodeURIComponent(uri.split('/').pop() ?? '') } catch { /* no name */ }
  return { data: btoa(bin), name }
}
/** A file (Tauri dialog; in a browser the dev bridge needs a path typed by hand). */
export async function pickFile(title: string, filterName: string, exts: string[], start?: string): Promise<string | null> {
  if (inTauri) {
    const { open } = await import('@tauri-apps/plugin-dialog')
    // Android's picker filters by MIME type and has no "*" entry: every file is offered there (the '*' filter here)
    const filters = isAndroid ? undefined : [{ name: filterName, extensions: exts }, { name: '*', extensions: ['*'] }]
    const r = await open({ title, multiple: false, directory: false, defaultPath: isAndroid ? undefined : start, filters })
    // iOS: the picker copies the file into the app's sandbox and answers its file:// URL; the services read paths
    if (typeof r === 'string' && r.startsWith('file://')) { try { return decodeURIComponent(new URL(r).pathname) } catch { return null } }
    return typeof r === 'string' ? r : null
  }
  return window.prompt(title, start ?? '')
}
export async function pickFolder(title: string, start?: string): Promise<string | null> {
  if (inTauri) {
    const { open } = await import('@tauri-apps/plugin-dialog')
    const r = await open({ title, directory: true, multiple: false, defaultPath: start })
    return typeof r === 'string' ? r : null
  }
  return window.prompt(title, start ?? '')
}

/** Page element size (ResizeObserver). */
export function useSize(ref: React.RefObject<HTMLElement | null>): { w: number; h: number } {
  const [s, setS] = useState({ w: 0, h: 0 })
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const f = () => setS((o) => (o.w === el.clientWidth && o.h === el.clientHeight ? o : { w: el.clientWidth, h: el.clientHeight }))
    const ro = new ResizeObserver(f)
    ro.observe(el)
    f()
    return () => ro.disconnect()
  }, [])
  return s
}
