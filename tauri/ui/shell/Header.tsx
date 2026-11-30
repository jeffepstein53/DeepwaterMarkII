// App header (the Qt app's src/app/Header.cpp): logo + wordmark, main tabs, clock, the data check ⚠ (while the data has an
// issue: dw-app watchdog), update / help / options on the first row (44 px); sub-tabs of the active tab and the page's
// description on the second (76 px in all). Narrow windows drop UTC, the date, then the wordmark, and tighten the tabs.
// Compact (a phone: width < 760, tabs that do not fit even tightened, or a window under 500 px high): one 48 px row with
// ☰ (the NavDrawer), the current TAB › SUB-TAB, the time, ⚠, update, ? and the gear.
// It also hosts the shell's services (ShellLayer: documentation, updates, shortcuts, menu, notifications, preloads).
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import logoSvg from '../../public/icon/deepwater.svg?raw'
import { t, locale, lang } from '../core/i18n'
import { FONT, map, isDefault, useThemeRevision, pal, alpha } from '../core/theme'
import { useAppVisible, useEvent, useRpc } from '../core/page'
import { TipBox } from '../kit'
import { createPortal } from 'react-dom'
import { TABS, pageId } from './nav'
import { preloadPage } from './registry'
import { shellHooks } from './hooks'
import { NavDrawer } from './NavDrawer'
import { ShellLayer } from './ShellLayer'
import type { Issue, UpdateStatus } from '../api/app'

export const HEADER_HEIGHT = 76
export const COMPACT_HEIGHT = 48
const ROW1 = 44
const GEAR_W = 34, HELP_W = 30, UPDATE_W = 30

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
function tabsWidth(pad: number, sp: number) {
  return TABS.reduce((w, tb) => w + measure(t('nav', tb.label).toUpperCase(), mainFont, sp) + pad + 4, 0)
}
const fits = (f: Fit, width: number, checkW: number) => tabsStart(f.word) + tabsWidth(f.pad, f.sp) + 24 <= width - 16 - GEAR_W - HELP_W - UPDATE_W - checkW - clockWidth(f.clock)
function fitFor(width: number, checkW: number): Fit {
  for (const f of FITS) if (fits(f, width, checkW)) return f
  return FITS[FITS.length - 1]
}
/** A phone upright (narrow), or turned (low), or tabs that do not fit even in the tightest fit (a narrow window in French). */
export function isCompact(width: number, height: number, checkW = 0) {
  return (width > 0 && width < 760) || !fits(FITS[FITS.length - 1], width, checkW) || height < 500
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
  const lastSub = useRef<number[]>(TABS.map(() => 0))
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
  lastSub.current[main] = sub
  const compact = isCompact(width, winH, checkW)
  const fit = useMemo(() => fitFor(width, checkW), [width, lang(), checkW])
  const subs = TABS[main].subs
  const sfit = useMemo(() => {
    for (const f of SUBFITS) {
      const w = subs.reduce((a, s) => a + measure(t('nav', s.label).toUpperCase(), subFont(f.px), f.sp) + f.pad + 4, 16)
      if (w <= width - 16) return f
    }
    return SUBFITS[2]
  }, [width, main, lang()])
  const subsRight = subs.reduce((a, s) => a + measure(t('nav', s.label).toUpperCase(), subFont(sfit.px), sfit.sp) + sfit.pad + 4, 16) - 4
  const tabX = tabsStart(fit.word)
  const tipOn = (text: string) => ({
    onMouseEnter: (e: React.MouseEvent) => setTip({ x: e.clientX, y: e.clientY, text }),
    onMouseMove: (e: React.MouseEvent) => setTip({ x: e.clientX, y: e.clientY, text }),
    onMouseLeave: () => setTip(null),
  })
  const issuesTip = [...issues.slice(0, 8).map((i) => `${i.title}: ${i.detail}`), ...(issues.length > 8 ? ['…'] : [])].join('\n')
  // the Qt rectangles: 26 px squares 4 px apart (36 px on a phone: a finger's size), the ⚠ with its count left of them
  const box = compact ? { width: 36, height: 36 } : { width: 26, height: 26 }
  const icons = (
    <>
      {issues.length ? <button className="icon" style={{ width: checkW - 4, height: box.height, justifyContent: 'flex-start', paddingLeft: 3 }} onClick={() => shellHooks.navigate('sources/sources')} {...tipOn(issuesTip)}><CheckIcon issues={issues} /></button> : null}
      <button className="icon" onClick={onUpdate} style={box} {...tipOn(t('update', 'Updates'))}><UpdateIcon u={updR.data} /></button>
      <button className="icon" onClick={onHelp} style={box}><span className="ring">?</span></button>
      <button className="icon" onClick={onOptions} style={box}><Gear /></button>
    </>
  )
  const layer = <ShellLayer main={main} sub={sub} onNavigate={onNavigate} />
  const tipEl = tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null
  if (compact) {
    const mainLabel = t('nav', TABS[main].label).toUpperCase()
    const subLabel = subs.length > 1 ? t('nav', subs[sub].label).toUpperCase() : ''
    const c = pal()
    // the Qt layout: ☰ 4..48, the label from 56; the icons from the right (gear, ?, update 40 px apart, then ⚠); the time
    // when the label keeps more than 140 px beside it
    const hmW = measure('00:00', clockFont, 0.5)   // a monospaced clock: every time is as wide
    const left = 56
    let right = width - 8 - 36 - 2 * 40 - checkW - 10
    const showTime = right - hmW - left > 140
    if (showTime) right -= hmW + 14
    const whereFont = `700 12px ${FONT.mono}`
    const both = !subLabel || measure(`${mainLabel} › ${subLabel}`, whereFont, 1.4) <= right - left
    return (
      <div ref={ref} className="dw-header compact" style={{ height: COMPACT_HEIGHT }}>
        {/* a tap on the left half opens the menu, as the Qt header */}
        <div className="crow" onClick={(e) => { if (!(e.target as HTMLElement).closest('button') && e.clientX < width / 2) setDrawer(true) }}>
          <button className="menu" onClick={() => setDrawer(true)} aria-label="menu">
            <svg width="22" height="16" viewBox="-11 -8 22 16" stroke="currentColor" strokeWidth="2" strokeLinecap="round">{[-6, 0, 6].map((y) => <line key={y} x1={-9} y1={y} x2={9} y2={y} />)}</svg>
          </button>
          <span className="where">
            {!subLabel ? <span style={{ color: c.accent }}>{mainLabel}</span>
              : both ? <><span style={{ color: c.textDim }}>{mainLabel} › </span><span style={{ color: c.accent }}>{subLabel}</span></>
              : <span style={{ color: c.accent }}>{subLabel}</span>/* the page's own name first */}
          </span>
          {showTime ? <span className="ctime"><Clock mode="hm" /></span> : null}
          <div className="right">{extra}{icons}</div>
        </div>
        <NavDrawer open={drawer} main={main} sub={sub} onPick={onNavigate} onClose={() => setDrawer(false)} />
        {layer}{tipEl}
      </div>
    )
  }
  return (
    <div ref={ref} className="dw-header" style={{ height: HEADER_HEIGHT }}>
      <div className="row1">
        <Logo />
        {fit.word ? <span className="word">DEEPWATER</span> : null}
        <nav className="tabs" style={{ left: tabX }}>
          {TABS.map((tb, i) => (
            <button key={tb.id} className={`tab${i === main ? ' on' : ''}`} style={{ padding: `0 ${fit.pad / 2}px`, letterSpacing: fit.sp }}
              onPointerDown={() => warm(i, lastSub.current[i] ?? 0)} onClick={() => onNavigate(i, lastSub.current[i] ?? 0)}>
              {t('nav', tb.label).toUpperCase()}
            </button>
          ))}
        </nav>
        <div className="right">
          {fit.clock === 2 ? <span className="utc"><Clock mode="utc" /></span> : null}
          <span className="clock"><Clock mode={fit.clock === 0 ? 'hms' : 'full'} /></span>
          {extra}
          {icons}
        </div>
      </div>
      <div className="row2">
        <nav className="subs">
          {subs.map((s, j) => (
            <button key={s.id} className={`sub${j === sub ? ' on' : ''}`} style={{ padding: `0 ${sfit.pad / 2}px`, letterSpacing: sfit.sp, fontSize: sfit.px }}
              onPointerDown={() => warm(main, j)} onClick={() => onNavigate(main, j)}>
              {t('nav', s.label).toUpperCase()}
            </button>
          ))}
        </nav>
        {/* the page's description right of the sub-tabs, when it keeps more than 120 px */}
        {width - subsRight - 24 - 16 > 120 ? <span className="desc">{t('nav', subs[sub].description)}</span> : null}
      </div>
      {layer}{tipEl}
    </div>
  )
}
