// App header (the Qt app's src/app/Header.cpp): logo + wordmark, main tabs, clock, update / help / options on the first
// row (44 px); sub-tabs of the active tab and the page's description on the second (76 px in all). Narrow windows drop
// UTC, the date, then the wordmark, and tighten the tabs; a phone gets one compact row (NavDrawer, app shell).
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import logoSvg from '../../public/icon/deepwater.svg?raw'
import { t, locale, lang } from '../core/i18n'
import { FONT, map, isDefault, useThemeRevision } from '../core/theme'
import { TABS } from './nav'

export const HEADER_HEIGHT = 76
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
function fitFor(width: number): Fit {
  for (const f of FITS) if (tabsStart(f.word) + tabsWidth(f.pad, f.sp) + 24 <= width - 16 - GEAR_W - HELP_W - UPDATE_W - clockWidth(f.clock)) return f
  return FITS[FITS.length - 1]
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

export interface HeaderProps {
  main: number; sub: number
  onNavigate: (main: number, sub: number) => void
  onOptions?: () => void; onHelp?: () => void; onUpdate?: () => void
  /** Right of the clock, before the update icon (the app shell's ⚠ issues counter). */
  extra?: React.ReactNode
}

export function Header({ main, sub, onNavigate, onOptions, onHelp, onUpdate, extra }: HeaderProps) {
  const ref = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(1600)
  const [now, setNow] = useState(() => new Date())
  const lastSub = useRef<number[]>(TABS.map(() => 0))
  useThemeRevision()
  useLayoutEffect(() => {
    const el = ref.current!
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    setWidth(el.clientWidth)
    return () => ro.disconnect()
  }, [])
  useEffect(() => { const h = setInterval(() => setNow(new Date()), 1000); return () => clearInterval(h) }, [])
  lastSub.current[main] = sub
  const fit = useMemo(() => fitFor(width), [width, lang()])
  const subs = TABS[main].subs
  const sfit = useMemo(() => {
    for (const f of SUBFITS) {
      const w = subs.reduce((a, s) => a + measure(t('nav', s.label).toUpperCase(), subFont(f.px), f.sp) + f.pad + 4, 16)
      if (w <= width - 16) return f
    }
    return SUBFITS[2]
  }, [width, main, lang()])
  const loc = locale()
  const pad2 = (n: number) => String(n).padStart(2, '0')
  const hms = `${pad2(now.getHours())}:${pad2(now.getMinutes())}:${pad2(now.getSeconds())}`
  const dayMon = () => {
    const wd = new Intl.DateTimeFormat(loc, { weekday: 'short' }).format(now).replace('.', '')
    const mo = new Intl.DateTimeFormat(loc, { month: 'short' }).format(now).replace('.', '')
    return `${wd.charAt(0).toUpperCase() + wd.slice(1)} ${pad2(now.getDate())} ${mo.charAt(0).toUpperCase() + mo.slice(1)}  ${hms}`
  }
  const utc = `UTC ${pad2(now.getUTCHours())}:${pad2(now.getUTCMinutes())}`
  const tabX = tabsStart(fit.word)
  return (
    <div ref={ref} className="dw-header" style={{ height: HEADER_HEIGHT }}>
      <div className="row1">
        <Logo />
        {fit.word ? <span className="word">DEEPWATER</span> : null}
        <nav className="tabs" style={{ left: tabX }}>
          {TABS.map((tb, i) => (
            <button key={tb.id} className={`tab${i === main ? ' on' : ''}`} style={{ padding: `0 ${fit.pad / 2}px`, letterSpacing: fit.sp }}
              onClick={() => onNavigate(i, lastSub.current[i] ?? 0)}>
              {t('nav', tb.label).toUpperCase()}
            </button>
          ))}
        </nav>
        <div className="right">
          {fit.clock === 2 ? <span className="utc">{utc}</span> : null}
          <span className="clock">{fit.clock === 0 ? hms : dayMon()}</span>
          {extra}
          <button className="icon" title={t('update', 'Updates')} onClick={onUpdate} style={{ width: UPDATE_W - 4 }}>
            <svg width="22" height="22" viewBox="-11 -11 22 22" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
              <path d="M0 -7V3M-4 -1L0 3L4 -1M-7 2V7H7V2" />
            </svg>
          </button>
          <button className="icon help" onClick={onHelp} style={{ width: HELP_W - 4 }}>?</button>
          <button className="icon" onClick={onOptions} style={{ width: 26 }}><Gear /></button>
        </div>
      </div>
      <div className="row2">
        <nav className="subs">
          {subs.map((s, j) => (
            <button key={s.id} className={`sub${j === sub ? ' on' : ''}`} style={{ padding: `0 ${sfit.pad / 2}px`, letterSpacing: sfit.sp, fontSize: sfit.px }}
              onClick={() => onNavigate(main, j)}>
              {t('nav', s.label).toUpperCase()}
            </button>
          ))}
        </nav>
        <span className="desc">{t('nav', subs[sub].description)}</span>
      </div>
    </div>
  )
}
