// App header (the Qt app's src/app/Header.cpp): logo + wordmark, main tabs, clock, the data check ⚠ (while the data has an
// issue: dw-app watchdog), update / help / options on the first row (44 px); sub-tabs of the active tab and the page's
// description on the second (76 px in all). Narrow windows drop UTC, the date, then the wordmark, and tighten the tabs.
// Compact (a phone: width < 760, tabs that do not fit even tightened, or a window under 500 px high): one 48 px row with
// ☰ (the NavDrawer), the current TAB › SUB-TAB, the time, ⚠, update, ? and the gear. Options › Menu (setting `ui.menu`):
// "classic" is the above; "accordion" keeps the compact header and its ☰ menu whatever the window's size.
// The pencil left of the time enters the edit mode: a ✕ on each tab and sub-tab hides it, the + left of the pencil lists
// what is hidden and brings it back (shell/hidden.ts, setting `ui.hidden`), and NEW TAB makes a custom tab
// (shell/customtabs.ts) that the user fills with widgets; a custom tab's name is renamed by a double click and its ✕
// deletes it (a second click confirms). Esc or the pencil leaves it. On a phone the same edit mode is in the ☰ menu.
// It also hosts the shell's services (ShellLayer: documentation, updates, shortcuts, menu, notifications, preloads).
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import logoSvg from '../../public/icon/deepwater.svg?raw'
import { t, tn, locale, lang } from '../core/i18n'
import { FONT, map, isDefault, useThemeRevision, pal, alpha } from '../core/theme'
import { useAppVisible, useEvent, useRpc } from '../core/page'
import { TipBox } from '../kit'
import { createPortal } from 'react-dom'
import { TABS, pageId, findPage, tabLabel, subLabel, subDescription, type MainTab } from './nav'
import { isCustomTab, createTab, renameTab, deleteTab, nextLabel, addSub, renameSub, deleteSub, nextSubLabel, deletedTabs, restoreTab, TRASH_KEY, TRASH_MAX } from './customtabs'
import { useEditing } from './editmode'
import { useHidden, hiddenNow, visibleMains, visibleSubs, fallback, canHideMain, canHideSub, mainKey, subKey, hide, show, showAll, restorable } from './hidden'
import { preloadPage } from './registry'
import { shellHooks } from './hooks'
import { useSetting } from '../core/settings'
import { NavDrawer } from './NavDrawer'
import { ShellLayer } from './ShellLayer'
import type { Issue, UpdateStatus } from '../api/app'

export const HEADER_HEIGHT = 76
export const COMPACT_HEIGHT = 48
const ROW1 = 44
const GEAR_W = 34, HELP_W = 30, UPDATE_W = 30, EDIT_W = 40, PLUS_W = 30   // EDIT_W: the pencil and the gap before the time

type Fit = { word: boolean; clock: 0 | 1 | 2; pad: number; sp: number }
const FITS: Fit[] = [{ word: true, clock: 2, pad: 30, sp: 2.4 }, { word: true, clock: 1, pad: 30, sp: 2.4 }, { word: true, clock: 1, pad: 20, sp: 1.6 },
  { word: true, clock: 0, pad: 20, sp: 1.6 }, { word: false, clock: 0, pad: 18, sp: 1.4 }, { word: false, clock: 0, pad: 12, sp: 0.8 }]
const SUBFITS = [{ pad: 24, sp: 1.2, px: 11 }, { pad: 16, sp: 0.8, px: 11 }, { pad: 12, sp: 0.4, px: 10 }]

let measureCtx: CanvasRenderingContext2D | null = null
function measure(text: string, f: string, sp = 0): number {
  measureCtx ??= document.createElement('canvas').getContext('2d')!
  measureCtx.font = f
  return measureCtx.measureText(text).width + sp * text.length
}
const mainFont = `700 12px ${FONT.mono}`, subFont = (px: number) => `500 ${px}px ${FONT.mono}`, wordFont = `800 15px ${FONT.mono}`
const clockFont = `500 12px ${FONT.mono}`

function clockWidth(mode: number) {
  if (mode === 0) return measure('00:00:00', clockFont, 0.5)
  const local = measure('Mon 00 Mon  00:00:00', clockFont, 0.5)
  return mode === 1 ? local : local + 16 + measure('UTC 00:00', `400 11px ${FONT.mono}`)
}
const tabsStart = (word: boolean) => (word ? 54 + measure('DEEPWATER', wordFont, 4.5) + 30 : 58)
function tabsWidth(tabs: MainTab[], pad: number, sp: number) {
  return tabs.reduce((w, tb) => w + measure(tabLabel(tb).toUpperCase(), mainFont, sp) + pad + 4, 0)
}
// the pencil and the + are counted whether the edit mode is on or not: entering it does not move the tabs
const fits = (f: Fit, width: number, checkW: number, tabs: MainTab[]) =>
  tabsStart(f.word) + tabsWidth(tabs, f.pad, f.sp) + 24 <= width - 16 - GEAR_W - HELP_W - UPDATE_W - EDIT_W - PLUS_W - checkW - clockWidth(f.clock)
function fitFor(width: number, checkW: number, tabs: MainTab[]): Fit {
  for (const f of FITS) if (fits(f, width, checkW, tabs)) return f
  return FITS[FITS.length - 1]
}
/** A phone upright (narrow), or turned (low), or tabs that do not fit even in the tightest fit (a narrow window in French). */
export function isCompact(width: number, height: number, checkW = 0, tabs: MainTab[] = visibleMains(hiddenNow()).map((i) => TABS[i])) {
  return (width > 0 && width < 760) || !fits(FITS[FITS.length - 1], width, checkW, tabs) || height < 500
}

function Logo() {
  const rev = useThemeRevision()
  const html = useMemo(() => {
    let s = logoSvg.replace(/viewBox="[^"]*"/, 'viewBox="100 100 824 824"').replace(/<svg /, '<svg width="30" height="30" ')
    if (!isDefault()) s = s.replace(/#[0-9a-fA-F]{6}\b/g, (c) => map(c))
    return s
  }, [rev])
  return <span style={{ position: 'absolute', left: 14, top: (ROW1 - 30) / 2, width: 30, height: 30, display: 'block' }} dangerouslySetInnerHTML={{ __html: html }} />
}

function Gear() {
  const teeth = Array.from({ length: 8 }, (_, i) => <rect key={i} x={-1.9} y={-8.2} width={3.8} height={3.6} transform={`rotate(${i * 45})`} />)
  return (
    <svg width="26" height="26" viewBox="-13 -13 26 26" fill="currentColor">
      <mask id="dw-gear-hole"><rect x="-13" y="-13" width="26" height="26" fill="white" /><circle r="2.4" fill="black" /></mask>
      <g mask="url(#dw-gear-hole)">{teeth}<circle r="5.9" /></g>
    </svg>
  )
}

/** The update button: an arrow into a tray; amber with a dot when a new version is available, a ring of progress while it downloads. */
function UpdateIcon({ u }: { u?: UpdateStatus }) {
  const c = pal()
  const avail = !!u && (u.state === 'available' || u.state === 'downloading' || u.state === 'installing')
  return (
    <svg width="26" height="26" viewBox="-13 -13 26 26" fill="none" stroke={avail ? c.accent : 'currentColor'} strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
      <path d="M0 -7V3M-4 -1L0 3L4 -1M-7 2V7H7V2" />
      {u?.state === 'downloading' ? <>
        <circle r="11" stroke={alpha(c.accent, 70)} strokeWidth="2" />
        <circle r="11" stroke={c.accent} strokeWidth="2" strokeDasharray={`${2 * Math.PI * 11 * u.progress} 1000`} transform="rotate(-90)" />
      </> : avail ? <circle cx="7.5" cy="-7" r="3.6" fill={c.accent} stroke={map('#050301')} strokeWidth="1.5" /> : null}
    </svg>
  )
}

/** The edit mode's pencil. */
function Pencil() {
  return (
    <svg width="26" height="26" viewBox="-13 -13 26 26" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
      <path d="M-6 6L-5.2 2.2L3.4 -6.4A1.6 1.6 0 0 1 5.7 -6.4L6.4 -5.7A1.6 1.6 0 0 1 6.4 -3.4L-2.2 5.2Z" /><path d="M1.6 -4.6L4.6 -1.6" />
    </svg>
  )
}
function Plus() {
  return <svg width="26" height="26" viewBox="-13 -13 26 26" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round"><path d="M0 -6.5V6.5M-6.5 0H6.5" /></svg>
}

/** The backup icon of the + list (a clock and the arrow turning back): the deleted custom tabs. */
function Backup() {
  return (
    <svg width="26" height="26" viewBox="-13 -13 26 26" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
      <path d="M-5.6 -2.6A6.2 6.2 0 1 1 -4.4 4.4" /><path d="M-6.6 -6.2L-5.6 -2.6L-2 -3.6" /><path d="M0 -3.4V0L2.4 1.6" />
    </svg>
  )
}
const deletedWhen = (ms: number) => new Intl.DateTimeFormat(locale(), { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(ms)

/** The list under the +: NEW TAB; what is hidden, a click brings one back; SHOW ALL brings back everything. The backup
 *  icon at the bottom right turns it into the last TRASH_MAX deleted custom tabs, a click brings one back whole. */
function HiddenMenu({ at, hidden, onClose, onNew, onRestore }: { at: DOMRect; hidden: string[]; onClose: () => void; onNew: () => void; onRestore: (page: string) => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [trashView, setTrashView] = useState(false)
  useSetting<unknown>(TRASH_KEY, null)   // re-reads the deleted tabs when they change
  const trash = deletedTabs()
  useEffect(() => {
    const down = (e: PointerEvent) => { if (!ref.current?.contains(e.target as Node) && !(e.target as HTMLElement).closest?.('.dw-plus')) onClose() }
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); onClose() } }
    window.addEventListener('pointerdown', down, true)
    window.addEventListener('keydown', key, true)
    return () => { window.removeEventListener('pointerdown', down, true); window.removeEventListener('keydown', key, true) }
  }, [onClose])
  const items = restorable(hidden)
  const backupTip = trashView ? t('header', 'Back to the hidden tabs') : t('header', 'Deleted tabs: the last %1 can be brought back', TRASH_MAX)
  return createPortal(
    <div ref={ref} className="dw-hidden-menu" style={{ top: at.bottom + 4, right: Math.max(8, window.innerWidth - at.right) }}>
      <button className="new" onClick={() => { onClose(); onNew() }}><Plus /><span>{t('header', 'NEW TAB')}</span></button>
      {trashView ? <>
        <div className="dw-micro head">{t('header', 'DELETED TABS')}</div>
        {trash.length ? trash.map((d) => {
          const n = d.tab.subs.reduce((a, b) => a + b.widgets.length, 0)
          return (
            <button key={d.tab.id} className="deleted" onClick={() => { const page = restoreTab(d.tab.id); onClose(); if (page) onRestore(page) }}>
              <Backup />
              <span><span>{d.tab.label.toUpperCase()}</span>
                <em>{tn('header', '%n widget(s)', n)}{d.tab.subs.length > 1 ? ' · ' + tn('header', '%n sub-tab(s)', d.tab.subs.length) : ''}{d.deleted ? ' · ' + deletedWhen(d.deleted) : ''}</em></span>
            </button>
          )
        }) : <div className="none">{t('header', 'No deleted tab.')}</div>}
      </> : <>
        <div className="dw-micro head">{t('header', 'HIDDEN TABS')}</div>
        {items.length ? items.map((it) => (
          <button key={it.key} onClick={() => show(it.key)}>
            <Plus />
            {it.sub == null ? <span>{tabLabel(TABS[it.main]).toUpperCase()}</span>
              : <span><em>{tabLabel(TABS[it.main]).toUpperCase()} › </em>{subLabel(TABS[it.main], TABS[it.main].subs[it.sub]).toUpperCase()}</span>}
          </button>
        )) : <div className="none">{t('header', 'Nothing is hidden.')}</div>}
      </>}
      <div className="foot">
        {!trashView && items.length > 1 ? <button className="all" onClick={() => showAll()}>{t('header', 'SHOW ALL')}</button> : <span className="fill" />}
        <button className={`backup${trashView ? ' on' : ''}`} title={backupTip} aria-label={backupTip} onClick={() => setTrashView(!trashView)}>
          <Backup />{trash.length ? <span className="n">{trash.length}</span> : null}
        </button>
      </div>
    </div>, document.body)
}

/** The ✕ of a tab in the edit mode (inside the tab's button: a span, it must not open the tab). */
function XMark({ onHide, tip, armed }: { onHide: () => void; tip: Record<string, unknown>; armed?: boolean }) {
  return (
    <span className={`dw-x${armed ? ' armed' : ''}`} role="button" {...tip}
      onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); onHide() }}>
      <svg width="8" height="8" viewBox="-4 -4 8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><path d="M-2.6 -2.6L2.6 2.6M2.6 -2.6L-2.6 2.6" /></svg>
    </span>
  )
}

/** The ⚠ and how many issues the data has now (red when a source, the connection or a result is concerned). */
function CheckIcon({ issues }: { issues: Issue[] }) {
  const c = pal()
  const bad = issues.some((i) => i.kind === 'network' || i.kind === 'source' || i.kind === 'result')
  const col = bad ? c.down : c.accent
  return (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4, color: col }}>
      <svg width="20" height="18" viewBox="-10 -9 20 18" fill="none" stroke={col} strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
        <polygon points="0,-7.5 8,6.5 -8,6.5" /><line x1="0" y1="-2.5" x2="0" y2="1.8" /><line x1="0" y1="4.2" x2="0" y2="4.2" />
      </svg>
      <span style={{ font: `700 11px ${FONT.mono}` }}>{issues.length}</span>
    </span>
  )
}

/** A press on a tab starts loading its page's code (the click that opens it comes some 50-100 ms later). */
const warm = (m: number, s: number) => { const sub = TABS[m]?.subs[s]; if (sub) preloadPage(pageId(TABS[m].id, sub.id)) }
const pad2 = (n: number) => String(n).padStart(2, '0')
const dayFormats = new Map<string, [Intl.DateTimeFormat, Intl.DateTimeFormat]>()
/** The header's clock text, its own component: only it re-renders each second (not the header), and it stands still
 *  while the window is out of sight (it shows the time again as the window comes back). */
function Clock({ mode }: { mode: 'hms' | 'full' | 'utc' | 'hm' }) {
  const shown = useAppVisible()
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    if (!shown) return
    setNow(new Date())
    const h = setInterval(() => setNow(new Date()), 1000)
    return () => clearInterval(h)
  }, [shown])
  if (mode === 'utc') return <>{`UTC ${pad2(now.getUTCHours())}:${pad2(now.getUTCMinutes())}`}</>
  if (mode === 'hm') return <>{`${pad2(now.getHours())}:${pad2(now.getMinutes())}`}</>
  const hms = `${pad2(now.getHours())}:${pad2(now.getMinutes())}:${pad2(now.getSeconds())}`
  if (mode === 'hms') return <>{hms}</>
  // QLocale's "ddd dd MMM": "Sun 29 Nov" in English, "dim. 29 nov." in French (as Intl writes them)
  const loc = locale()
  let f = dayFormats.get(loc)
  if (!f) dayFormats.set(loc, (f = [new Intl.DateTimeFormat(loc, { weekday: 'short' }), new Intl.DateTimeFormat(loc, { month: 'short' })]))
  return <>{`${f[0].format(now)} ${pad2(now.getDate())} ${f[1].format(now)}  ${hms}`}</>
}

export interface HeaderProps {
  main: number; sub: number
  onNavigate: (main: number, sub: number) => void
  onOptions?: () => void; onHelp?: () => void; onUpdate?: () => void
  /** Right of the clock, before the update icon (extra items). */
  extra?: React.ReactNode
}

export function Header({ main, sub, onNavigate, onOptions, onHelp, onUpdate, extra }: HeaderProps) {
  const ref = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(1600)
  const [winH, setWinH] = useState(window.innerHeight)
  const [drawer, setDrawer] = useState(false)
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)
  // each main tab's last sub-tab, by the tab's id: a custom tab deleted or restored moves the indexes of the ones after it
  const lastSub = useRef(new Map<string, number>())
  const hidden = useHidden()
  const [menuMode] = useSetting<string>('ui.menu', 'classic')
  const [editing, setEditing] = useEditing()
  const [plusAt, setPlusAt] = useState<DOMRect | null>(null)
  // a custom tab or one of its sub-tabs: renamed in place (a double click in the edit mode), deleted by a second click on
  // its ✕ within 3 s (`armed`: the tab's id, or the sub-tab's page id)
  const [renaming, setRenaming] = useState<{ id: string; sub?: string; text: string } | null>(null)
  const [armed, setArmed] = useState('')
  useEffect(() => { if (!armed) return; const h = setTimeout(() => setArmed(''), 3000); return () => clearTimeout(h) }, [armed])
  useEffect(() => { if (!editing) { setRenaming(null); setArmed('') } }, [editing])
  const newTab = () => {
    const id = createTab(nextLabel(t('header', 'My tab')))
    const p = findPage(id)
    if (p) onNavigate(p.main, p.sub)
  }
  const removeTab = (i: number) => {
    const id = TABS[i].id
    if (armed !== id) { setArmed(id); return }
    setArmed(''); setTip(null)
    // the page shown leaves first (the tabs' indexes change with the deletion)
    let to: string | null = null
    if (i === main) { const f = fallback(hiddenNow().concat(id), main, sub); to = pageId(TABS[f.main].id, TABS[f.main].subs[f.sub].id) }
    deleteTab(id)
    const p = to ? findPage(to) : null
    if (p) onNavigate(p.main, p.sub)
  }
  const commitRename = () => {
    if (renaming) { if (renaming.sub) renameSub(renaming.id, renaming.sub, renaming.text); else renameTab(renaming.id, renaming.text) }
    setRenaming(null)
  }
  /** A new sub-tab at the end of the current custom tab, opened. */
  const newSub = () => {
    setTip(null)
    const id = TABS[main].id
    const page = addSub(id, nextSubLabel(id, t('header', 'Sub-tab')))
    const p = page ? findPage(page) : null
    if (p) onNavigate(p.main, p.sub)
  }
  /** Deletes a custom tab's sub-tab (a second click confirms); the page shown stays, or moves to a neighbour. */
  const removeSub = (m: number, j: number) => {
    const tb = TABS[m]
    const key = pageId(tb.id, tb.subs[j].id)
    if (armed !== key) { setArmed(key); return }
    setArmed(''); setTip(null)
    const to = m === main && j === sub ? pageId(tb.id, tb.subs[j > 0 ? j - 1 : 1].id) : pageId(TABS[main].id, TABS[main].subs[sub].id)
    deleteSub(tb.id, tb.subs[j].id)
    const p = findPage(to)
    if (p) onNavigate(p.main, p.sub)
  }
  useEffect(() => {   // Esc leaves the edit mode (the + list closes first)
    if (!editing) { setPlusAt(null); return }
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape' && !(e.target as HTMLElement)?.closest?.('input')) setEditing(false) }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [editing])
  // the tabs shown: the ones not hidden, and the current page's even when hidden (a link opened it), marked
  const mainsIdx = useMemo(() => { const l = visibleMains(hidden); return l.includes(main) ? l : [...l, main].sort((a, b) => a - b) }, [hidden, main])
  const subsIdx = useMemo(() => { const l = visibleSubs(hidden, main); return l.includes(sub) ? l : [...l, sub].sort((a, b) => a - b) }, [hidden, main, sub])
  const shownTabs = mainsIdx.map((i) => TABS[i])
  /** Hides a tab or sub-tab; the current page leaves for a shown one when it was the one hidden. */
  const hideIt = (key: string) => {
    setTip(null)
    hide(key)
    if (key === mainKey(main) || key === subKey(main, sub)) {
      const f = fallback(hiddenNow(), main, sub)
      onNavigate(f.main, f.sub)
    }
  }
  /** A main tab's click: its last sub-tab, or its first shown one when that is hidden. */
  const openMain = (i: number) => {
    const last = lastSub.current.get(TABS[i].id) ?? 0
    const vis = visibleSubs(hidden, i)
    return vis.includes(last) || !vis.length ? last : vis[0]
  }
  useThemeRevision()
  // a face that loads later changes the measured widths (the sub-tabs, the description beside them)
  const [, fontsLoaded] = useState(0)
  useEffect(() => { const f = () => fontsLoaded((n) => n + 1); document.fonts?.addEventListener?.('loadingdone', f); return () => document.fonts?.removeEventListener?.('loadingdone', f) }, [])
  const issuesR = useRpc<Issue[]>('checks.issues', null, [])
  useEvent('checks', () => issuesR.reload())
  const updR = useRpc<UpdateStatus>('update.status', null, [])
  useEvent('update', () => updR.reload())
  const issues = issuesR.data ?? []
  const checkW = issues.length === 0 ? 0 : issues.length < 10 ? 38 : 46
  useLayoutEffect(() => {
    const el = ref.current!
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    setWidth(el.clientWidth)
    const r = () => setWinH(window.innerHeight)
    window.addEventListener('resize', r)
    return () => { ro.disconnect(); window.removeEventListener('resize', r) }
  }, [])
  lastSub.current.set(TABS[main].id, sub)
  // Options › Menu: "accordion" keeps the compact header and its ☰ menu at every window size
  const compact = menuMode === 'accordion' || isCompact(width, winH, checkW, shownTabs)
  const fit = useMemo(() => fitFor(width, checkW, shownTabs), [width, lang(), checkW, mainsIdx.join()])
  const allSubs = TABS[main].subs
  const subs = subsIdx.map((j) => allSubs[j])
  const sfit = useMemo(() => {
    for (const f of SUBFITS) {
      const w = subs.reduce((a, s) => a + measure(subLabel(TABS[main], s).toUpperCase(), subFont(f.px), f.sp) + f.pad + 4, 16)
      if (w <= width - 16) return f
    }
    return SUBFITS[2]
  }, [width, main, lang(), subsIdx.join()])
  const subsRight = subs.reduce((a, s) => a + measure(subLabel(TABS[main], s).toUpperCase(), subFont(sfit.px), sfit.sp) + sfit.pad + 4, 16) - 4
  const tabX = tabsStart(fit.word)
  const tipOn = (text: string) => ({
    onMouseEnter: (e: React.MouseEvent) => setTip({ x: e.clientX, y: e.clientY, text }),
    onMouseMove: (e: React.MouseEvent) => setTip({ x: e.clientX, y: e.clientY, text }),
    onMouseLeave: () => setTip(null),
  })
  const issuesTip = [...issues.slice(0, 8).map((i) => `${i.title}: ${i.detail}`), ...(issues.length > 8 ? ['…'] : [])].join('\n')
  // the Qt rectangles: 26 px squares 4 px apart (36 px on a phone: a finger's size), the ⚠ with its count left of them
  const box = compact ? { width: 36, height: 36 } : { width: 26, height: 26 }
  // the + left of the pencil, its slot kept outside the edit mode: neither the pencil nor the time moves when it comes
  const editIcons = compact ? null : (
    <>
      {editing ? <button className={`icon dw-plus${plusAt ? ' on' : ''}`} style={box} onClick={(e) => { setTip(null); setPlusAt(plusAt ? null : e.currentTarget.getBoundingClientRect()) }}
        {...tipOn(t('header', 'New tab, hidden tabs'))}><Plus /></button> : <span style={{ width: PLUS_W - 4 }} />}
      <button className={`icon dw-edit${editing ? ' on' : ''}`} style={box} onClick={() => { setTip(null); setEditing(!editing) }} aria-pressed={editing}
        {...tipOn(editing ? t('header', 'Leave the edit mode') : t('header', 'Edit the tabs: hide tabs, make your own tabs and fill them with widgets'))}><Pencil /></button>
    </>
  )
  const icons = (
    <>
      {issues.length ? <button className="icon" style={{ width: checkW - 4, height: box.height, justifyContent: 'flex-start', paddingLeft: 3 }} onClick={() => shellHooks.navigate('sources/sources')} {...tipOn(issuesTip)}><CheckIcon issues={issues} /></button> : null}
      <button className="icon" onClick={onUpdate} style={box} {...tipOn(t('update', 'Updates'))}><UpdateIcon u={updR.data} /></button>
      <button className="icon" onClick={onHelp} style={box}><span className="ring">?</span></button>
      <button className="icon" onClick={onOptions} style={box}><Gear /></button>
    </>
  )
  // keyed: the same element in both layouts (its place among the root's children differs), so a switch between them
  // (the width crossing, the tabs no longer fitting) keeps its state (help, the update dialog, the Claude window's draft)
  const layer = <ShellLayer key="layer" main={main} sub={sub} onNavigate={onNavigate} />
  const tipEl = tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null
  if (compact) {
    const mainLabel = tabLabel(TABS[main]).toUpperCase()
    const subText = subs.length > 1 ? subLabel(TABS[main], allSubs[sub]).toUpperCase() : ''
    const c = pal()
    // the Qt layout: ☰ 4..48, the label from 56; the icons from the right (gear, ?, update 40 px apart, then ⚠); the time
    // when the label keeps more than 140 px beside it
    const hmW = measure('00:00', clockFont, 0.5)   // a monospaced clock: every time is as wide
    const left = 56
    let right = width - 8 - 36 - 2 * 40 - checkW - 10
    const showTime = right - hmW - left > 140
    if (showTime) right -= hmW + 14
    const whereFont = `700 12px ${FONT.mono}`
    const both = !subText || measure(`${mainLabel} › ${subText}`, whereFont, 1.4) <= right - left
    return (
      <div ref={ref} className="dw-header compact" style={{ height: COMPACT_HEIGHT }}>
        {/* a tap on the left half opens the menu, as the Qt header */}
        <div className="crow" onClick={(e) => { if (!(e.target as HTMLElement).closest('button') && e.clientX < width / 2) setDrawer(true) }}>
          <button className="menu" onClick={() => setDrawer(true)} aria-label="menu">
            <svg width="22" height="16" viewBox="-11 -8 22 16" stroke="currentColor" strokeWidth="2" strokeLinecap="round">{[-6, 0, 6].map((y) => <line key={y} x1={-9} y1={y} x2={9} y2={y} />)}</svg>
          </button>
          <span className="where">
            {!subText ? <span style={{ color: c.accent }}>{mainLabel}</span>
              : both ? <><span style={{ color: c.textDim }}>{mainLabel} › </span><span style={{ color: c.accent }}>{subText}</span></>
              : <span style={{ color: c.accent }}>{subText}</span>/* the page's own name first */}
          </span>
          {showTime ? <span className="ctime"><Clock mode="hm" /></span> : null}
          <div className="right">{extra}{icons}</div>
        </div>
        <NavDrawer open={drawer} main={main} sub={sub} onPick={onNavigate} onClose={() => { setDrawer(false); setEditing(false) }}
          editing={editing} setEditing={setEditing} hidden={hidden} onHide={hideIt} onNew={newTab} onDelete={removeTab} armed={armed}
          onNewSub={(m) => { const id = TABS[m].id; const page = addSub(id, nextSubLabel(id, t('header', 'Sub-tab'))); const p = page ? findPage(page) : null; if (p) onNavigate(p.main, p.sub) }}
          onDeleteSub={removeSub} />
        {layer}{tipEl}
      </div>
    )
  }
  return (
    <div ref={ref} className={`dw-header${editing ? ' editing' : ''}`} style={{ height: HEADER_HEIGHT }}>
      <div className="row1">
        <Logo />
        {fit.word ? <span className="word">DEEPWATER</span> : null}
        <nav className="tabs" style={{ left: tabX }}>
          {mainsIdx.map((i) => {
            const tb = TABS[i]
            const hid = !visibleMains(hidden).includes(i)
            const custom = isCustomTab(tb.id)
            if (renaming && !renaming.sub && renaming.id === tb.id) return (
              <input key={tb.id} className="tab rename" autoFocus value={renaming.text} maxLength={40} size={Math.max(6, renaming.text.length + 1)}
                style={{ letterSpacing: fit.sp }} onChange={(e) => setRenaming({ id: tb.id, text: e.target.value })} onBlur={commitRename}
                onKeyDown={(e) => { if (e.key === 'Enter') commitRename(); else if (e.key === 'Escape') { e.stopPropagation(); setRenaming(null) } }} />
            )
            return (
              <button key={tb.id} className={`tab${i === main ? ' on' : ''}${hid ? ' hid' : ''}${custom ? ' custom' : ''}`} style={{ padding: `0 ${fit.pad / 2}px`, letterSpacing: fit.sp }}
                onPointerDown={() => warm(i, openMain(i))} onClick={() => onNavigate(i, openMain(i))}
                onDoubleClick={editing && custom ? () => { setTip(null); setRenaming({ id: tb.id, text: tb.label }) } : undefined}
                {...(hid ? tipOn(t('header', 'Hidden: shown while you are on it')) : editing && custom ? tipOn(t('header', 'Double-click to rename this tab')) : {})}>
                {tabLabel(tb).toUpperCase()}
                {editing && !hid && custom ? <XMark armed={armed === tb.id} onHide={() => removeTab(i)} tip={tipOn(armed === tb.id ? t('header', 'Click again to delete this tab and its widgets (the + list keeps the last %1 deleted)', TRASH_MAX) : t('header', 'Delete this tab'))} />
                  : editing && !hid && canHideMain(hidden, i) ? <XMark onHide={() => hideIt(mainKey(i))} tip={tipOn(t('header', 'Hide this tab'))} /> : null}
              </button>
            )
          })}
        </nav>
        <div className="right">
          {/* the edit mode's pencil (and its + beside it) left of the time */}
          {editIcons}
          <span style={{ width: 6 }} />
          {fit.clock === 2 ? <span className="utc"><Clock mode="utc" /></span> : null}
          <span className="clock"><Clock mode={fit.clock === 0 ? 'hms' : 'full'} /></span>
          {extra}
          {icons}
        </div>
      </div>
      <div className="row2">
        <nav className="subs">
          {subsIdx.map((j) => {
            const s = allSubs[j]
            const hid = !visibleSubs(hidden, main).includes(j)
            const customMain = isCustomTab(TABS[main].id)
            const key = pageId(TABS[main].id, s.id)
            if (customMain && renaming && renaming.id === TABS[main].id && renaming.sub === s.id) return (
              <input key={s.id} className="sub-rename" autoFocus value={renaming.text} maxLength={40} size={Math.max(6, renaming.text.length + 1)}
                style={{ letterSpacing: sfit.sp, fontSize: sfit.px }} onChange={(e) => setRenaming({ ...renaming, text: e.target.value })} onBlur={commitRename}
                onKeyDown={(e) => { if (e.key === 'Enter') commitRename(); else if (e.key === 'Escape') { e.stopPropagation(); setRenaming(null) } }} />
            )
            return (
              <button key={s.id} className={`sub${j === sub ? ' on' : ''}${hid ? ' hid' : ''}`} style={{ padding: `0 ${sfit.pad / 2}px`, letterSpacing: sfit.sp, fontSize: sfit.px }}
                onPointerDown={() => warm(main, j)} onClick={() => onNavigate(main, j)}
                onDoubleClick={editing && customMain ? () => { setTip(null); setRenaming({ id: TABS[main].id, sub: s.id, text: subLabel(TABS[main], s) }) } : undefined}
                {...(hid ? tipOn(t('header', 'Hidden: shown while you are on it')) : editing && customMain ? tipOn(t('header', 'Double-click to rename this sub-tab')) : {})}>
                {subLabel(TABS[main], s).toUpperCase()}
                {editing && !hid && customMain && allSubs.length > 1 ? <XMark armed={armed === key} onHide={() => removeSub(main, j)} tip={tipOn(armed === key ? t('header', 'Click again to delete this sub-tab and its widgets') : t('header', 'Delete this sub-tab'))} />
                  : editing && !hid && !customMain && canHideSub(hidden, main, j) ? <XMark onHide={() => hideIt(subKey(main, j))} tip={tipOn(t('header', 'Hide this sub-tab'))} /> : null}
              </button>
            )
          })}
          {editing && isCustomTab(TABS[main].id) ? (
            <button className="sub dw-subplus" onClick={newSub} {...tipOn(t('header', 'New sub-tab'))}>
              <svg width="10" height="10" viewBox="-5 -5 10 10" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><path d="M0 -4V4M-4 0H4" /></svg>
            </button>
          ) : null}
        </nav>
        {/* the page's description right of the sub-tabs, when it keeps more than 120 px */}
        {width - subsRight - 24 - 16 > 120 ? <span className="desc">{subDescription(allSubs[sub])}</span> : null}
      </div>
      {plusAt && editing ? <HiddenMenu at={plusAt} hidden={hidden} onClose={() => setPlusAt(null)} onNew={newTab} onRestore={(page) => { const p = findPage(page); if (p) onNavigate(p.main, p.sub) }} /> : null}
      {layer}{tipEl}
    </div>
  )
}
